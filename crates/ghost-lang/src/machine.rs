//! Runs bytecode.
//!
//! This is one of the few modules allowed `unsafe`, for speed: instructions are
//! read and registers reached without checking bounds. What makes that sound is
//! that [`Chunk::verify`] has checked every operand of every function, that
//! [`Machine::enter`] makes room for a function's registers before it starts,
//! and that `enter` is the only way to start one.
//!
//! Calls between Ghost functions do not use the machine's own stack, so how
//! deep they can go does not depend on where Ghost runs.
#![allow(unsafe_code)]

pub(crate) mod check;
mod class;
#[cfg(all(
    feature = "machine-code",
    not(miri),
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(crate) mod code;
#[cfg(not(all(
    feature = "machine-code",
    not(miri),
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
#[path = "machine/code/none.rs"]
pub(crate) mod code;
mod collect;
mod execute;
mod frames;
mod html;
pub(crate) mod import;
mod inspect;
pub(crate) mod reload;
mod tag;
mod types;
pub(crate) mod wait;

use crate::broadcast;
use crate::bytecode::{Chunk, Handler, Location, NO_REGISTER, Op, Reg, Shared};
use crate::bytes::MAX_BYTES;
use crate::class::{Class, Site};
use crate::color::Profile;
use crate::compiler::Strings;
use crate::difference;
use crate::display;
use crate::fault::{Clue, Fault, Frame as TraceFrame, Kind, Part};
use crate::heap::STOP;
use crate::host::Host;
use crate::library::arguments::check_count;
use crate::library::random::Random;
use crate::library::{self, Args, Methods, Patterns, Scheme};
use crate::matrix;
use crate::names::{Names, Symbol};
use crate::ops::{self, fault};
use crate::render::Look;
use crate::source::{Position, SourceId, Sources, Span};
use crate::suggest::nearest;
use crate::tree::{BinaryOp, Tree};
use crate::value::{
    Function, Gc, Globals, Heap, Instance, Key, Kinds, List, Map, Member, Module, Native, Outcome,
    Run, Str, Value, whole,
};
use class::Called;
use frames::{Frame, Frames};
use import::Files;
use std::cell::Cell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{self, AtomicU8};
use types::{Place, fits};
use wait::{Page, Waited, Waits};

/// Finds the first number of a range and how many there are.
type Counted = fn(Value, Value) -> Outcome<(i64, i64)>;

/// How deeply calls can nest.
const MAX_CALLS: usize = 4096;

/// The one method that every value has.
const TO_STRING: &str = "toString";

/// How deeply functions written in Rust can call back into the program. Each of
/// these does use the machine's own stack, and a host may have a small one.
const MAX_CALLBACKS: usize = 200;

/// How much of that stack they can use, in bytes. An optimised build never comes
/// near this, but one that is not needs twenty times as much for each call.
const MAX_STACK: usize = 768 << 10;

/// Why the interpreter has stopped going on.
enum Flow {
    /// The call has returned. It is `Unset` if it is the program and it waits.
    Done(Value),
    Failed(Box<Fault>),
    /// It is time to watch the program or to stop doing so.
    Switch,
}

/// What has come of looking into code that runs often.
#[allow(dead_code)]
enum Heated {
    /// Nothing.
    GoOn,
    /// Machine code did some of the work, and the call on top goes on from where it is.
    Moved,
    /// It did all of it, for the call on top.
    Returned(Value),
    Failed(Box<Fault>),
    Switch,
}

/// Everything a running program needs.
pub(crate) struct Machine {
    pub heap: Heap,
    pub names: Names,
    pub sources: Sources,
    pub strings: Strings,
    pub builtins: HashMap<Symbol, Value>,
    /// What can be imported as `scheme:name`.
    pub schemes: Vec<Scheme>,
    pub host: Host,
    /// What random numbers come from.
    pub random: Random,
    /// The tests of a program.
    pub tests: library::test::Tests,
    /// The files that have been imported.
    pub files: Files,
    /// What the last program declared, for text that is run after it.
    pub session: Option<Gc<Globals>>,
    pub out: Box<dyn Write>,
    /// How to style what is written there.
    pub profile: Profile,
    /// Whether that is a terminal, which can be cleared.
    pub on_terminal: bool,
    pub terminal: library::terminal::Terminal,
    pub timing: library::timer::Timing,
    /// Where problems go that do not stop the program, and how they look, if the host has said.
    pub reports: Option<(Box<dyn Write>, Look)>,
    /// What `ghost:http` serves.
    #[cfg(feature = "http")]
    pub serving: library::http::Serving,
    pub programs: library::process::Programs,
    /// Whether there is something to attend to: see [`STOP`] and [`COLLECT`].
    ///
    /// [`COLLECT`]: crate::heap::COLLECT
    signal: Arc<AtomicU8>,
    /// What the program was started with, the name of its own file first.
    pub arguments: Vec<String>,
    /// The status the program ended itself with, if it did.
    pub exit: Option<i32>,
    /// The regular expressions used so far.
    pub patterns: Patterns,
    methods: Methods,
    /// The registers of every call in progress.
    pub stack: Vec<Value>,
    frames: Frames,
    /// The calls below this many are none of what is running now: a function written in Rust
    /// has called it.
    floor: usize,
    code: code::Engine,
    /// How many functions written in Rust are waiting for one they called.
    callbacks: usize,
    /// What the next short string is put together in.
    pub(crate) scratch: String,
    /// Where the machine's own stack was when the program started.
    stack_start: usize,
    /// What those are still using.
    pub held: Vec<Value>,
    /// What is known about a change to the program that is being made while it runs.
    pub renewal: Option<Box<reload::Renewal>>,
    /// The functions of the host that may be called again when a program is changed.
    pub repeated: Vec<Gc<Native>>,
    /// The trees of files that a tool has looked at.
    pub looked_at: Vec<Rc<Tree>>,
    /// The file that the last program was, or what has become of it since.
    pub program: Option<SourceId>,
    /// The code that `ghost check` is looking at, which is not being run.
    pub checking: Option<Position>,
    /// The class of errors.
    pub error: Option<Gc<Class>>,
    /// The error that is on its way to whatever catches it.
    pub thrown: Option<Gc<Instance>>,
    /// The classes of what `async` functions and generators answer.
    pub promise: Option<Gc<Class>>,
    pub generator: Option<Gc<Class>>,
    /// Everything that the program waits for.
    pub waits: Waits,
    /// Where what is printed is kept, if it is not written to `out`.
    pub page: Option<Page>,
}

impl Machine {
    pub fn new(out: Box<dyn Write>) -> Machine {
        let mut heap = Heap::default();
        let mut names = Names::default();
        let (library, builtins) = library::everything(&mut heap, &mut names);
        let mut machine = Machine {
            signal: heap.signal.clone(),
            builtins,
            schemes: vec![library],
            host: Host::default(),
            random: Random::default(),
            tests: Default::default(),
            files: Files::default(),
            session: None,
            methods: Methods::new(&mut names),
            heap,
            names,
            sources: Sources::default(),
            strings: Strings::default(),
            out,
            profile: Profile::Plain,
            on_terminal: false,
            terminal: Default::default(),
            timing: Default::default(),
            reports: None,
            #[cfg(feature = "http")]
            serving: library::http::Serving::default(),
            programs: library::process::Programs::default(),
            arguments: Vec::new(),
            exit: None,
            patterns: Patterns::default(),
            stack: Vec::new(),
            frames: Frames::default(),
            floor: 0,
            code: Default::default(),
            callbacks: 0,
            scratch: String::new(),
            stack_start: 0,
            held: Vec::new(),
            renewal: None,
            repeated: Vec::new(),
            looked_at: Vec::new(),
            program: None,
            checking: None,
            error: None,
            thrown: None,
            promise: None,
            generator: None,
            waits: Waits::default(),
            page: None,
        };
        machine.make_error_class();
        machine.make_waiting_classes();
        machine
    }

    /// Runs a file from its first statement to its last, or some text, which has
    /// an answer. If it waits before that, what is noted in `waits` goes on with it.
    pub fn execute(&mut self, chunk: Rc<Chunk>, globals: Gc<Globals>) -> Outcome<()> {
        let file = self.file(chunk, globals);
        self.waits.floor = Some((0, 0));
        let outcome = self.start(Value::Function(file), "the program", &[]);
        self.waits.floor = None;
        self.note_answer(outcome?);
        Ok(())
    }

    /// Calls something with nothing else in progress. `name` is what messages call
    /// it.
    pub fn start(&mut self, callee: Value, name: &str, given: &[Value]) -> Outcome {
        // The last program may have been cut short.
        self.frames.clear();
        self.files.forget_unfinished();
        self.held.clear();
        self.thrown = None;
        self.page = None;
        self.callbacks = 0;
        self.stack_start = stack_address();
        self.code.begins_at(self.stack_start);
        self.floor = 0;
        if given.len() >= self.stack.len() {
            self.grow(given.len() + 1);
        }
        self.stack[1..=given.len()].copy_from_slice(given);
        match callee {
            Value::Function(function) if given.len() < function.chunk.required => {
                Err(library::arguments::too_few(name, given.len(), function.chunk.required))
            }
            Value::Function(function) => {
                self.enter::<false>(function, 0, given.len())?;
                self.run_new(0)
            }
            Value::Native(native) => {
                let args = Args { name: native.name, start: 1, count: given.len() };
                self.call_rust(&native, args)
            }
            other => Err(not_callable(other)),
        }
    }

    /// The function that runs a file.
    fn file(&mut self, chunk: Rc<Chunk>, globals: Gc<Globals>) -> Gc<Function> {
        let (cells, home) = (Box::default(), Cell::new(None));
        self.heap.add(Function { chunk, cells, globals, home, receiver: Value::Null })
    }

    /// Calls something from a function written in Rust, whose own arguments are
    /// `caller`. One that is also written in Rust is given only as many of the
    /// arguments as it takes, as a Ghost function uses only as many as it names.
    pub fn call(&mut self, caller: Args, callee: Value, given: &[Value]) -> Outcome {
        // The first place that nothing in progress is using.
        let base = self.above().max(caller.start + caller.count);
        let start = base + 1;
        if start + given.len() > self.stack.len() {
            self.grow(start + given.len());
        }
        // There are one or two, for which copying all at once is slower.
        for (place, value) in self.stack[start..].iter_mut().zip(given) {
            // SAFETY: both are places for a value.
            unsafe { Value::copy(value, place) };
        }
        self.check_callbacks(caller)?;
        self.callbacks += 1;
        let answer = match callee {
            Value::Function(function) if given.len() < function.chunk.required => {
                let name = format!("the function given to `{}`", caller.name);
                Err(library::arguments::too_few(&name, given.len(), function.chunk.required))
            }
            Value::Function(function) => {
                let floor = self.frames.len();
                match self.enter::<false>(function, base, given.len()) {
                    Ok(()) if self.is_signalled() && self.attend() => {
                        self.frames.pop();
                        Err(stopped())
                    }
                    Ok(()) => self.run_new(floor),
                    Err(fault) => Err(fault),
                }
            }
            Value::Native(native) => {
                let count = given.len().min(native.arity.1.into());
                self.call_rust(&native, Args { name: native.name, start, count })
            }
            other => Err(not_callable(other)),
        };
        self.callbacks -= 1;
        answer
    }

    /// Checks that there is room for a function written in Rust to call back into
    /// the program.
    fn check_callbacks(&self, caller: Args) -> Outcome<()> {
        let used = self.stack_start.abs_diff(stack_address());
        if self.callbacks >= MAX_CALLBACKS || used > MAX_STACK {
            return Err(too_many_callbacks(caller.name));
        }
        Ok(())
    }

    /// Makes a list that is safe from being reclaimed until the function written
    /// in Rust that is running now has finished.
    pub fn hold(&mut self, items: Vec<Value>) -> Gc<List> {
        let list = self.heap.list(items);
        self.held.push(list);
        let Value::List(list) = list else { unreachable!("it was made just now") };
        list
    }

    /// Starts a call. Its arguments are already in the registers after `base`,
    /// and if it is `METHOD` what it is called on is in that one.
    #[inline(always)]
    fn enter<const METHOD: bool>(
        &mut self,
        function: Gc<Function>,
        base: usize,
        count: usize,
    ) -> Outcome<()> {
        let chunk = &*function.chunk;
        if self.frames.len() > MAX_CALLS {
            return Err(too_deep());
        }
        let end = base + chunk.registers;
        if end > self.stack.len() {
            self.grow(end);
        }
        // More than it names are of no use to it, and are written over.
        if count < chunk.parameters || chunk.rest {
            self.fit_arguments(chunk, base, count)?;
        }
        if !METHOD && chunk.is_method {
            // A method by itself is one that was read from something.
            self.stack[base] = function.receiver;
        }
        // SAFETY: the stack was just made long enough.
        let registers = unsafe { self.stack.as_mut_ptr().add(base) };
        for register in 1 + chunk.parameters + usize::from(chunk.rest)..chunk.registers {
            // SAFETY: as above.
            unsafe { *registers.add(register) = Value::Unset };
        }
        self.frames.push(Frame { function, pc: chunk.code.as_ptr(), base });
        Ok(())
    }

    #[cold]
    fn grow(&mut self, length: usize) {
        self.stack.resize(length.next_power_of_two().max(256), Value::Unset);
        self.code.stack_moved(&mut self.stack);
    }

    /// Makes a call's arguments match the parameters: too many are dropped or
    /// gathered into `...rest`, and too few are left for the defaults.
    #[cold]
    fn fit_arguments(&mut self, chunk: &Chunk, base: usize, count: usize) -> Outcome<()> {
        if count < chunk.required {
            let name = format!("`{}`", self.call_name());
            return Err(library::arguments::too_few(&name, count, chunk.required));
        }
        let first = base + 1;
        let end = first + chunk.parameters;
        let given = first + count;
        let rest = if given > end { self.stack[end..given].to_vec() } else { Vec::new() };
        if given < end {
            self.stack[given..end].fill(Value::Unset);
        }
        if chunk.rest {
            self.stack[end] = self.heap.list(rest);
        }
        Ok(())
    }

    /// Runs until the call that is now on top has returned, and answers its value.
    fn run(&mut self, floor: usize) -> Outcome {
        self.run_from(floor, None)
    }

    /// The same, for a call in which something has failed already, if that is so. The answer
    /// is `Unset` if it is the program and it waits.
    fn run_from(&mut self, floor: usize, mut failed: Option<Box<Fault>>) -> Outcome {
        let outside = std::mem::replace(&mut self.floor, floor);
        let outcome = loop {
            let flow = match failed.take() {
                Some(fault) => Flow::Failed(fault),
                None if self.code.is_watching() => self.go_on::<true>(floor),
                None => self.go_on::<false>(floor),
            };
            match flow {
                Flow::Done(answer) => break Ok(answer),
                Flow::Switch => {}
                Flow::Failed(fault) => match self.unwind(fault, floor) {
                    Ok(None) => {}
                    Ok(Some(answer)) => break Ok(answer),
                    Err(fault) => break Err(fault),
                },
            }
        };
        self.floor = outside;
        outcome
    }

    /// The same, or until something fails.
    ///
    /// Only what programs do most is written out here. Everything else is a call
    /// to a function that is never inlined, because what this loop keeps in the
    /// processor's registers is what decides how fast it is.
    ///
    /// If it `WATCHES`, it lets [`code`] look at each instruction. `floor` is where it stops,
    /// which is above that of the machine if machine code called what it runs.
    #[inline(never)]
    fn go_on<const WATCHES: bool>(&mut self, floor: usize) -> Flow {
        // The state of the call on top, kept out of its frame while it runs.
        let mut pc: *const Op;
        let mut base: *mut Value;
        let mut constants: *const Value;
        let mut sites: *const Site;
        // The instruction being run.
        let mut at: *const Op;

        // SAFETY, for every `unsafe` below: see the top of this file. `pc` is
        // inside verified code, which never runs off its end, and `base` is
        // renewed whenever the stack may have moved.
        macro_rules! frame {
            () => {
                unsafe { self.frames.last_mut().unwrap_unchecked() }
            };
        }
        // Finds the registers again after something that may have moved them.
        macro_rules! rebase {
            () => {{
                let start = frame!().base;
                base = unsafe { self.stack.as_mut_ptr().add(start) };
            }};
        }
        macro_rules! load {
            () => {{
                rebase!();
                pc = frame!().pc;
                constants = frame!().function.chunk.constants.as_ptr();
                sites = frame!().function.chunk.sites.as_ptr();
            }};
        }
        load!();

        let fault = loop {
            if WATCHES && self.watch(pc) {
                frame!().pc = pc;
                return Flow::Switch;
            }
            at = pc;
            pc = unsafe { at.add(1) };

            macro_rules! at {
                ($register:expr) => {
                    base.wrapping_add($register as usize)
                };
            }
            macro_rules! get {
                ($register:expr) => {
                    unsafe { *base.add($register as usize) }
                };
            }
            macro_rules! set {
                ($register:expr, $value:expr) => {{
                    let value = $value;
                    unsafe { base.add($register as usize).write(value) }
                }};
            }
            // `set!(to, get!(from))`, quicker.
            macro_rules! copy {
                ($to:expr, $from:expr) => {{
                    let from: *const Value = $from;
                    unsafe { Value::copy(from, base.add($to as usize)) }
                }};
            }
            macro_rules! constant {
                ($index:expr) => {
                    constants.wrapping_add($index as usize)
                };
            }
            macro_rules! attempt {
                ($outcome:expr) => {
                    match $outcome {
                        Ok(value) => value,
                        Err(fault) => break Some(fault),
                    }
                };
            }
            // Goes on in machine code once the call has begun or gone round a loop often
            // enough.
            macro_rules! hot {
                ($is_start:literal) => {
                    if frame!().function.chunk.own_code.is_warm() {
                        frame!().pc = pc;
                        match self.heated($is_start, WATCHES) {
                            Heated::GoOn => {}
                            Heated::Moved => load!(),
                            Heated::Returned(value) => {
                                rebase!();
                                set!(0, value);
                                finish!();
                            }
                            Heated::Failed(fault) => return Flow::Failed(fault),
                            Heated::Switch => return Flow::Switch,
                        }
                    }
                };
            }
            macro_rules! jump {
                ($distance:expr) => {{
                    let distance = $distance;
                    pc = unsafe { pc.offset(distance as isize) };
                    // Whatever runs for long goes backwards.
                    if distance < 0 {
                        if self.is_signalled() && self.attend() {
                            break Some(stopped());
                        }
                        hot!(false);
                    }
                }};
            }
            // Takes or passes over the jump that completes an instruction.
            macro_rules! jump_when {
                ($condition:expr) => {{
                    if $condition {
                        let Op::Jump(distance) = (unsafe { *pc }) else { unreachable!() };
                        jump!(distance + 1);
                    } else {
                        pc = unsafe { pc.add(1) };
                    }
                }};
            }
            // The use of a property or method that completes an instruction.
            macro_rules! site {
                () => {{
                    let Op::Site(index) = (unsafe { *pc }) else { unreachable!() };
                    pc = unsafe { pc.add(1) };
                    unsafe { &*sites.add(index as usize) }
                }};
            }
            macro_rules! arithmetic {
                ($to:expr, $left:expr, $right:expr, $checked:ident, $symbol:tt, $operator:expr) => {{
                    let (left, right): (*const Value, *const Value) = ($left, $right);
                    match unsafe { (*left, *right) } {
                        (Value::Integer(a), Value::Integer(b)) if let Some(c) = a.$checked(b) => {
                            set!($to, Value::Integer(c));
                        }
                        (Value::Decimal(a), Value::Decimal(b)) => {
                            set!($to, Value::Decimal(a $symbol b));
                        }
                        (Value::Decimal(a), Value::Integer(b)) => {
                            set!($to, Value::Decimal(a $symbol b as f64));
                        }
                        (Value::Integer(a), Value::Decimal(b)) => {
                            set!($to, Value::Decimal(a as f64 $symbol b));
                        }
                        _ => attempt!(unsafe { self.operate($operator, $to, left, right) }),
                    }
                }};
            }
            macro_rules! divide {
                ($to:expr, $left:expr, $right:expr) => {{
                    let (left, right): (*const Value, *const Value) = ($left, $right);
                    match unsafe { (*left, *right) } {
                        (Value::Integer(a), Value::Integer(b)) if b != 0 => {
                            set!($to, Value::Decimal(a as f64 / b as f64));
                        }
                        (Value::Decimal(a), Value::Decimal(b)) if b != 0.0 => {
                            set!($to, Value::Decimal(a / b));
                        }
                        _ => attempt!(unsafe { self.operate(BinaryOp::Divide, $to, left, right) }),
                    }
                }};
            }
            macro_rules! remainder {
                ($to:expr, $left:expr, $right:expr) => {{
                    let (left, right): (*const Value, *const Value) = ($left, $right);
                    match unsafe { (*left, *right) } {
                        (Value::Integer(a), Value::Integer(b)) if b > 0 => {
                            set!($to, Value::Integer(a % b));
                        }
                        _ => {
                            attempt!(unsafe { self.operate(BinaryOp::Remainder, $to, left, right) })
                        }
                    }
                }};
            }
            macro_rules! compare {
                ($left:expr, $right:expr, $wanted:expr, $symbol:tt, $operator:expr) => {{
                    let (left, right): (*const Value, *const Value) = ($left, $right);
                    let holds = match unsafe { (*left, *right) } {
                        (Value::Integer(a), Value::Integer(b)) => a $symbol b,
                        (Value::Decimal(a), Value::Decimal(b)) => a $symbol b,
                        _ => attempt!(unsafe { compare($operator, left, right) }),
                    };
                    jump_when!(holds == $wanted);
                }};
            }
            macro_rules! equal {
                ($left:expr, $right:expr, $wanted:expr, $operator:expr) => {{
                    let (left, right): (*const Value, *const Value) = ($left, $right);
                    let holds = match unsafe { (*left, *right) } {
                        (Value::Integer(a), Value::Integer(b)) => a == b,
                        _ => attempt!(unsafe { compare($operator, left, right) }),
                    };
                    jump_when!(holds == $wanted);
                }};
            }
            // Starts a Ghost function whose arguments are in the registers after
            // the first.
            macro_rules! start {
                ($method:literal, $callee:expr, $first:expr, $count:expr) => {{
                    let callee: Gc<Function> = $callee;
                    let start = frame!().base + $first as usize;
                    attempt!(self.enter::<$method>(callee, start, $count as usize));
                    // Its arguments are safe in its registers now.
                    if self.is_signalled() && self.attend() {
                        self.frames.pop();
                        break Some(stopped());
                    }
                    let chunk = &*callee.chunk;
                    pc = chunk.code.as_ptr();
                    constants = chunk.constants.as_ptr();
                    sites = chunk.sites.as_ptr();
                    base = unsafe { self.stack.as_mut_ptr().add(start) };
                    hot!(true);
                }};
            }
            // Goes on with a method call once it is known what is called.
            macro_rules! go_on {
                ($called:expr, $first:expr, $count:expr) => {
                    match $called {
                        Called::Done => rebase!(),
                        Called::Function => {
                            rebase!();
                            call!($first, $count);
                        }
                        Called::Method(method) => start!(true, method, $first, $count),
                    }
                };
            }
            // Runs whatever is in a register, with the arguments after it. The
            // call is over at once if it is written in Rust.
            macro_rules! call {
                ($first:expr, $count:expr) => {{
                    let first = $first;
                    frame!().pc = pc;
                    if let Value::Function(callee) = get!(first) {
                        start!(false, callee, first, $count);
                    } else {
                        attempt!(self.call_native(first, $count as usize));
                        rebase!();
                    }
                }};
            }
            // Leaves the answer where the function was and carries on with the
            // call below.
            macro_rules! finish {
                () => {{
                    self.frames.pop();
                    if self.frames.len() == floor {
                        return Flow::Done(get!(0));
                    }
                    load!();
                    if WATCHES {
                        self.code.returned = true;
                    }
                }};
            }

            match unsafe { *at } {
                Op::Constant(to, index) => copy!(to, constant!(index)),
                Op::Integer(to, value) => set!(to, Value::Integer(value.into())),
                Op::Null(to) => set!(to, Value::Null),
                Op::Bool(to, value) => set!(to, Value::Bool(value)),
                Op::Move(to, from) => copy!(to, at!(from)),
                Op::Function(to, index) => self.make_function(to, index),
                Op::Template(to, first, count) => {
                    frame!().pc = pc;
                    attempt!(self.template(to, first, count));
                    // It may have called the program's own `toString()`.
                    rebase!();
                }

                Op::Unset(to) => set!(to, Value::Unset),
                Op::GetGlobal(to, place) => {
                    let globals = frame!().function.globals;
                    let value = unsafe { globals.at(place) };
                    if unsafe { *value }.is_unset() {
                        break Some(self.undefined(globals.name(place), at));
                    }
                    copy!(to, value);
                }
                Op::PeekGlobal(to, place) => {
                    let globals = frame!().function.globals;
                    copy!(to, unsafe { globals.at(place) });
                }
                Op::SetGlobal(from, place) => {
                    let globals = frame!().function.globals;
                    let place = unsafe { globals.at(place) };
                    self.heap.lose(unsafe { *place });
                    unsafe { Value::copy(at!(from), place) };
                }
                Op::TrySetGlobal(from, place) => {
                    let globals = frame!().function.globals;
                    let place = unsafe { globals.at(place) };
                    let is_set = !unsafe { *place }.is_unset();
                    if is_set {
                        self.heap.lose(unsafe { *place });
                        unsafe { Value::copy(at!(from), place) };
                    }
                    jump_when!(is_set);
                }
                Op::NewCell(to) => self.share(to, Value::Unset),
                Op::Share(register) => self.share(register, get!(register)),
                Op::Renew(register) => self.share(register, cell(get!(register)).get()),
                Op::GetCell(to, from) => set!(to, cell(get!(from)).get()),
                Op::SetCell(to, from) => self.heap.assign(&cell(get!(to)), get!(from)),
                Op::GetUpvalue(to, index) => {
                    let cells = &frame!().function.cells;
                    let value = unsafe { cells.get_unchecked(index as usize) }.get();
                    set!(to, value);
                }
                Op::SetUpvalue(index, from) => {
                    let value = get!(from);
                    let cells = &frame!().function.cells;
                    self.heap.assign(unsafe { cells.get_unchecked(index as usize) }, value);
                }
                Op::Undefined(name) => break Some(self.undefined(name, at)),
                Op::Throw(from) => break Some(self.throw(get!(from))),
                Op::Unmet(left, right, wanted) => {
                    break Some(unmet(get!(left), get!(right), wanted));
                }
                Op::Untrue(value, object) => {
                    let object = if object == NO_REGISTER { None } else { Some(get!(object)) };
                    break Some(untrue(get!(value), object));
                }
                Op::Fail(index) => {
                    let why = frame!().function.chunk.failures[index as usize];
                    break Some(fault(Kind::Name, why));
                }

                Op::Add(to, a, b) => arithmetic!(to, at!(a), at!(b), checked_add, +, BinaryOp::Add),
                Op::Subtract(to, a, b) => {
                    arithmetic!(to, at!(a), at!(b), checked_sub, -, BinaryOp::Subtract);
                }
                Op::Multiply(to, a, b) => {
                    arithmetic!(to, at!(a), at!(b), checked_mul, *, BinaryOp::Multiply);
                }
                Op::AddK(to, a, b) => {
                    arithmetic!(to, at!(a), constant!(b), checked_add, +, BinaryOp::Add);
                }
                Op::SubtractK(to, a, b) => {
                    arithmetic!(to, at!(a), constant!(b), checked_sub, -, BinaryOp::Subtract);
                }
                Op::MultiplyK(to, a, b) => {
                    arithmetic!(to, at!(a), constant!(b), checked_mul, *, BinaryOp::Multiply);
                }
                Op::Divide(to, a, b) => divide!(to, at!(a), at!(b)),
                Op::DivideK(to, a, b) => divide!(to, at!(a), constant!(b)),
                Op::Remainder(to, a, b) => remainder!(to, at!(a), at!(b)),
                Op::RemainderK(to, a, b) => remainder!(to, at!(a), constant!(b)),
                Op::Range(to, a, b) => attempt!(self.range(to, a, b, ops::range)),
                Op::RangeBelow(to, a, b) => attempt!(self.range(to, a, b, ops::range_below)),
                Op::Negate(to, from) => attempt!(self.negate(to, from)),
                Op::Step(register, increase) => {
                    let change = if increase { 1 } else { -1 };
                    match get!(register) {
                        Value::Integer(value) if let Some(value) = value.checked_add(change) => {
                            set!(register, Value::Integer(value));
                        }
                        _ => attempt!(self.step(register, increase)),
                    }
                }

                Op::Jump(distance) => jump!(distance),
                Op::JumpTrue(register, distance) => {
                    if get!(register).is_true() {
                        jump!(distance);
                    }
                }
                Op::JumpFalse(register, distance) => {
                    if !get!(register).is_true() {
                        jump!(distance);
                    }
                }
                Op::JumpSet(register, distance) => {
                    if !get!(register).is_unset() {
                        jump!(distance);
                    }
                }
                Op::JumpNull(register, distance) => {
                    if matches!(get!(register), Value::Null) {
                        jump!(distance);
                    }
                }
                Op::JumpNotNull(register, distance) => {
                    if !matches!(get!(register), Value::Null) {
                        jump!(distance);
                    }
                }
                Op::JumpEqual(a, b, wanted) => equal!(at!(a), at!(b), wanted, BinaryOp::Equal),
                Op::JumpEqualK(a, b, wanted) => {
                    equal!(at!(a), constant!(b), wanted, BinaryOp::Equal);
                }
                Op::JumpNotEqual(a, b, wanted) => {
                    equal!(at!(a), at!(b), !wanted, BinaryOp::NotEqual);
                }
                Op::JumpLess(a, b, wanted) => {
                    compare!(at!(a), at!(b), wanted, <, BinaryOp::Less);
                }
                Op::JumpLessK(a, b, wanted) => {
                    compare!(at!(a), constant!(b), wanted, <, BinaryOp::Less);
                }
                Op::JumpLessEqual(a, b, wanted) => {
                    compare!(at!(a), at!(b), wanted, <=, BinaryOp::LessEqual);
                }
                Op::JumpLessEqualK(a, b, wanted) => {
                    compare!(at!(a), constant!(b), wanted, <=, BinaryOp::LessEqual);
                }
                Op::JumpGreater(a, b, wanted) => {
                    compare!(at!(a), at!(b), wanted, >, BinaryOp::Greater);
                }
                Op::JumpGreaterK(a, b, wanted) => {
                    compare!(at!(a), constant!(b), wanted, >, BinaryOp::Greater);
                }
                Op::JumpGreaterEqual(a, b, wanted) => {
                    compare!(at!(a), at!(b), wanted, >=, BinaryOp::GreaterEqual);
                }
                Op::JumpGreaterEqualK(a, b, wanted) => {
                    compare!(at!(a), constant!(b), wanted, >=, BinaryOp::GreaterEqual);
                }
                Op::JumpIs(a, b, wanted) => {
                    let holds = attempt!(self.is_a(get!(a), get!(b)));
                    jump_when!(holds == wanted);
                }
                Op::JumpSame(a, b) => jump_when!(ops::same(get!(a), get!(b))),

                Op::List(to, first, count) => self.make_list(to, first, count),
                Op::Append(to, first, count) => self.append(to, first, count),
                Op::Children(to, first, count) => attempt!(self.add_children(to, first, count)),
                Op::Tag(callee, index) => {
                    let function = frame!().function;
                    let plan = &function.chunk.tags[index as usize];
                    if !matches!(get!(callee), Value::Function(f) if plan.is_known(&f.chunk)) {
                        attempt!(self.check_tag(callee, plan));
                    }
                }
                Op::Page(first, index) => {
                    frame!().pc = pc;
                    let function = frame!().function;
                    attempt!(self.make_page(first, &function.chunk.pages[index as usize]));
                    rebase!();
                }
                Op::Spread(to, from) => {
                    frame!().pc = pc;
                    attempt!(self.spread(to, from));
                    // It may have gone on with a generator.
                    rebase!();
                }
                Op::Map(to) => self.make_map(to),
                Op::SetEntry(to, key, value) => attempt!(self.set_entry(to, key, value)),
                Op::Record(to, _, index) => {
                    let function = frame!().function;
                    self.make_record(to, &function.chunk.records[index as usize]);
                }
                Op::GetIndex(to, object, index) => match (get!(object), get!(index)) {
                    (Value::List(list), Value::Integer(index)) => {
                        // A negative index becomes one far past the end.
                        if !unsafe { list.copy(index as usize, at!(to)) } {
                            set!(to, Value::Null);
                        }
                    }
                    _ => attempt!(self.get_index(to, object, index)),
                },
                Op::SetIndex(object, index, value) => match (get!(object), get!(index)) {
                    (Value::List(list), Value::Integer(index))
                        if list.set(&mut self.heap, index as usize, get!(value)) => {}
                    _ => attempt!(self.set_index(object, index, value)),
                },
                Op::GetProperty(to, object) => {
                    let site = site!();
                    match get!(object) {
                        Value::Instance(instance)
                            if let Some(place) = site.place(instance.class) =>
                        {
                            unsafe { instance.copy(place, at!(to)) };
                        }
                        Value::Map(map)
                            if let Some((name, place)) = site.entry()
                                && let Some(value) = map.at(place, name) =>
                        {
                            set!(to, value);
                        }
                        _ => {
                            frame!().pc = pc;
                            if attempt!(self.get_property(to, object, site)) {
                                load!();
                            }
                        }
                    }
                }
                Op::SetProperty(object, value) | Op::InitProperty(object, value) => {
                    let site = site!();
                    match get!(object) {
                        Value::Instance(instance)
                            if let Some(place) = site.place(instance.class) =>
                        {
                            instance.set(&mut self.heap, place, get!(value));
                        }
                        Value::Instance(instance)
                            if let Some((place, kinds)) = site.typed_place(instance.class)
                                && kinds.has(Kinds::of(unsafe { &*at!(value) })) =>
                        {
                            instance.set(&mut self.heap, place, get!(value));
                        }
                        Value::Instance(instance)
                            if site.is_typed(instance.class)
                                && self.set_fitting(instance, site, get!(value)) => {}
                        Value::Map(map)
                            if let Some((name, place)) = site.entry()
                                && map.set_at(&mut self.heap, place, name, get!(value)) => {}
                        _ => {
                            frame!().pc = pc;
                            let is_first = matches!(unsafe { *at }, Op::InitProperty(..));
                            if attempt!(self.set_property(object, value, site, is_first)) {
                                load!();
                            }
                        }
                    }
                }
                Op::Unpack(first, from, count) => attempt!(self.unpack(first, from, count)),
                Op::RestOfList(to, from, count) => self.rest_of_list(to, from, count),
                Op::RestOfMap(to, from, count) => attempt!(self.rest_of_map(to, from, count)),
                Op::ExpectMap(register) => attempt!(self.expect_map(register)),
                Op::Expect(register, kinds) => {
                    if !kinds.has(Kinds::of(unsafe { &*at!(register) })) {
                        break None;
                    }
                }
                Op::ExpectType(register, plan) => {
                    let function = frame!().function;
                    let plan = unsafe { function.chunk.types.get_unchecked(plan as usize) };
                    if !fits(Place::of(&function), plan, get!(register)) {
                        break None;
                    }
                }
                Op::ExpectHere(register, plan) => {
                    if !self.fits_here(register, plan) {
                        break None;
                    }
                }
                Op::ExpectAll(list, plan) => {
                    if !self.are_fit(list, plan) {
                        break None;
                    }
                }

                Op::Walk(place, from) => attempt!(self.walk(place, from)),
                Op::WalkRange(place, first, last) => {
                    attempt!(self.walk_range(place, first, last, ops::range));
                }
                Op::WalkRangeBelow(place, first, last) => {
                    attempt!(self.walk_range(place, first, last, ops::range_below));
                }
                Op::Next(place, value, key) => {
                    if self.next(place, value, key) {
                        jump_when!(true);
                    } else if matches!(get!(place), Value::Instance(_)) {
                        frame!().pc = pc;
                        if attempt!(self.next_generated(place)) {
                            load!();
                        } else {
                            jump_when!(false);
                        }
                    } else {
                        jump_when!(false);
                    }
                }

                Op::Call(first, count) => call!(first, count),
                Op::CallSpread(first) => {
                    let count = self.spread_arguments(first);
                    rebase!();
                    call!(first, count);
                }
                Op::CallMethod(first, count) => {
                    let site = site!();
                    frame!().pc = pc;
                    match get!(first) {
                        Value::Instance(instance)
                            if let Some(method) = site.method(instance.class) =>
                        {
                            start!(true, method, first, count);
                        }
                        _ => {
                            let called = attempt!(self.call_method(first, count as usize, site));
                            go_on!(called, first, count);
                        }
                    }
                }
                // One arm, since each copy of `go_on!` makes the frame of this function
                // larger, and callbacks nest it.
                Op::CallMethodSpread(first)
                | Op::CallSuper(first, _)
                | Op::CallSuperSpread(first) => {
                    let site = site!();
                    let count = match unsafe { *at } {
                        Op::CallSuper(_, count) => count as usize,
                        _ => self.spread_arguments(first),
                    };
                    frame!().pc = pc;
                    let called = attempt!(match unsafe { *at } {
                        Op::CallMethodSpread(_) => self.call_method(first, count, site),
                        _ => self.find_super(first, count, site),
                    });
                    go_on!(called, first, count);
                }
                Op::New(to, first, _) | Op::NewSpread(to, first) => {
                    if self.is_signalled() && self.attend() {
                        break Some(stopped());
                    }
                    let count = match unsafe { *at } {
                        Op::New(_, _, count) => count as usize,
                        _ => self.spread_arguments(first),
                    };
                    frame!().pc = pc;
                    attempt!(self.construct(to, first, count));
                    load!();
                }
                Op::Return(from) => {
                    copy!(0, at!(from));
                    finish!();
                }
                Op::ReturnKind(from, kinds) => {
                    if !kinds.has(Kinds::of(unsafe { &*at!(from) })) {
                        break None;
                    }
                    copy!(0, at!(from));
                    finish!();
                }
                Op::ReturnType(from, plan) => {
                    let function = frame!().function;
                    let plan = unsafe { function.chunk.types.get_unchecked(plan as usize) };
                    if !fits(Place::of(&function), plan, get!(from)) {
                        break None;
                    }
                    copy!(0, at!(from));
                    finish!();
                }
                Op::ReturnNull => {
                    set!(0, Value::Null);
                    finish!();
                }

                Op::Answer(from) => {
                    let answer = get!(from);
                    self.frames.pop();
                    if self.frames.len() == floor {
                        return Flow::Done(answer);
                    }
                    load!();
                    if WATCHES {
                        self.code.returned = true;
                    }
                    // The site of whatever wanted it is in between.
                    if let Op::GetProperty(to, _) | Op::GetSuper(to, _) = unsafe { *pc.sub(2) } {
                        set!(to, answer);
                    }
                }

                Op::Begin(own) => self.begin_waiting(own),
                Op::Await(to, from) => {
                    let value = get!(from);
                    if let Value::Instance(_) = value {
                        frame!().pc = pc;
                        match attempt!(self.wait(to, value)) {
                            Waited::No => {}
                            Waited::Function => finish!(),
                            Waited::Program => return Flow::Done(Value::Unset),
                        }
                    } else {
                        set!(to, value);
                    }
                }
                Op::Settle(from) => {
                    self.settle_own(get!(from));
                    finish!();
                }
                Op::Generate(own) => {
                    frame!().pc = pc;
                    self.begin_generator(own);
                    finish!();
                }
                Op::Yield(_) | Op::Over => {
                    let given = match unsafe { *at } {
                        Op::Yield(from) => Some(get!(from)),
                        _ => None,
                    };
                    frame!().pc = pc;
                    if given.is_some() {
                        self.pause_generator();
                    } else {
                        self.end_generator();
                        self.frames.pop();
                    }
                    if self.frames.len() == floor {
                        return Flow::Done(given.unwrap_or(Value::Null));
                    }
                    load!();
                    // Only a loop goes on with a generator where it is.
                    if let Some(given) = given
                        && let Op::Next(place, value, key) = unsafe { *pc.sub(1) }
                    {
                        if let Value::Integer(index) = get!(place + 1) {
                            set!(place + 1, Value::Integer(index + 1));
                            if key != NO_REGISTER {
                                set!(key, Value::Integer(index));
                            }
                        }
                        set!(value, given);
                    }
                    jump_when!(given.is_some());
                }

                Op::Class(first, index) => attempt!(self.make_class(first, index)),
                Op::SetUp(class) => {
                    frame!().pc = pc;
                    attempt!(self.set_up_class(class));
                    load!();
                }
                Op::Super(object) => attempt!(self.check_super(object)),
                Op::GetSuper(to, object) => {
                    let site = site!();
                    frame!().pc = pc;
                    if attempt!(self.get_super(to, object, site)) {
                        load!();
                    }
                }
                Op::SetSuper(object, value) => {
                    let site = site!();
                    frame!().pc = pc;
                    if attempt!(self.set_super(object, value, site)) {
                        load!();
                    }
                }

                Op::Import(first, index) => {
                    frame!().pc = pc;
                    attempt!(self.import(first, index));
                    load!();
                }
                Op::Imported(first, index) => attempt!(self.imported(first, index)),

                Op::Site(_) => unreachable!("the verifier checked"),
            }
        };

        // Only a check of a type leaves it to this to say what was wrong.
        let Some(fault) = fault else { return Flow::Failed(self.unfit(at)) };
        frame!().pc = unsafe { at.add(1) };
        Flow::Failed(fault)
    }

    /// Whether to call `attend`, which has to wait until everything the program
    /// uses is in registers.
    #[inline(always)]
    fn is_signalled(&self) -> bool {
        self.signal.load(atomic::Ordering::Relaxed) != 0
    }

    /// Whether the host wants the program to stop.
    pub fn is_stopped(&self) -> bool {
        self.signal.load(atomic::Ordering::Relaxed) & STOP != 0
    }

    // The rest of the instructions, in the order of `Op`. Where one writes comes
    // first here too.

    /// A register of the call on top.
    #[inline(always)]
    fn get(&self, register: Reg) -> Value {
        self.stack[self.base() + register as usize]
    }

    #[inline(always)]
    fn set(&mut self, register: Reg, value: Value) {
        let place = self.base() + register as usize;
        self.stack[place] = value;
    }

    fn base(&self) -> usize {
        self.frames[self.frames.len() - 1].base
    }

    #[inline(never)]
    fn make_function(&mut self, to: Reg, index: u32) {
        let around = self.frames[self.frames.len() - 1].function;
        let made = self.close_over(around, index);
        self.set(to, Value::Function(made));
    }

    /// Makes one of the functions written inside the one on top.
    fn close_over(&mut self, around: Gc<Function>, index: u32) -> Gc<Function> {
        let chunk = around.chunk.functions[index as usize].clone();
        let cells = chunk
            .shared
            .iter()
            .map(|shared| match *shared {
                Shared::Register(register) => cell(self.get(register)),
                Shared::Upvalue(index) => around.cells[index as usize],
            })
            .collect();
        let (globals, home) = (around.globals, around.home.clone());
        self.heap.add(Function { chunk, cells, globals, home, receiver: Value::Null })
    }

    #[inline(never)]
    fn template(&mut self, to: Reg, first: Reg, count: u16) -> Outcome<()> {
        let start = self.base() + first as usize;
        let args = Args { name: "a template", start, count: count.into() };
        // What begins with a string may be one that grows.
        let whole = match self.get(first) {
            Value::String(text) => Some(text),
            _ => None,
        };
        let mut text = std::mem::take(&mut self.scratch);
        text.clear();
        for register in first + u16::from(whole.is_some())..first + count {
            self.write(args, &mut text, self.get(register))?;
        }
        let made = match whole {
            Some(whole) => self.joined(whole, &text)?,
            None => self.copied(&text)?,
        };
        self.set(to, made);
        self.keep_scratch(text);
        Ok(())
    }

    #[inline(never)]
    fn share(&mut self, to: Reg, value: Value) {
        let cell = Value::Cell(self.heap.add(Cell::new(value)));
        self.set(to, cell);
    }

    /// Arithmetic that the quick paths leave: overflow, division by zero, and
    /// anything but numbers.
    ///
    /// # Safety
    ///
    /// The operands have to be a register or a constant.
    #[inline(never)]
    unsafe fn operate(
        &mut self,
        operator: BinaryOp,
        to: Reg,
        left: *const Value,
        right: *const Value,
    ) -> Outcome<()> {
        // SAFETY: up to the caller.
        let (left, right) = unsafe { (*left, *right) };
        let answer = if let Some(answer) = ops::arithmetic(operator, left, right) {
            answer.map_err(|fault| Box::new(fault.about(Part::Right, right)))?
        } else {
            match (operator, left, right) {
                (BinaryOp::Add, Value::String(a), Value::String(b)) => self.joined(a, &b)?,
                (_, Value::List(_), Value::List(_) | Value::Integer(_) | Value::Decimal(_))
                | (_, Value::Integer(_) | Value::Decimal(_), Value::List(_)) => {
                    broadcast::operate(&mut self.heap, operator, left, right)?
                }
                (_, Value::Matrix(_), Value::Matrix(_) | Value::List(_))
                | (_, Value::Matrix(_), Value::Integer(_) | Value::Decimal(_))
                | (_, Value::Integer(_) | Value::Decimal(_) | Value::List(_), Value::Matrix(_)) => {
                    matrix::operate(&mut self.heap, operator, left, right)?
                }
                _ => match self.host_arithmetic(operator, left, right)? {
                    Some(answer) => answer,
                    None => return Err(ops::unsuited(operator, left, right)),
                },
            }
        };
        self.set(to, answer);
        Ok(())
    }

    #[inline(never)]
    fn range(&mut self, to: Reg, first: Reg, last: Reg, count: Counted) -> Outcome<()> {
        let (first, count) = count(self.get(first), self.get(last))?;
        if count > ops::MAX_ITEMS as i64 {
            return Err(library::too_long());
        }
        let numbers = (first..).take(count as usize).map(Value::Integer).collect();
        let numbers = self.heap.list(numbers);
        self.set(to, numbers);
        Ok(())
    }

    #[inline(never)]
    fn negate(&mut self, to: Reg, from: Reg) -> Outcome<()> {
        let value = self.get(from);
        let answer = match self.host_negated(value)? {
            Some(answer) => answer,
            None => ops::negate(value)?,
        };
        self.set(to, answer);
        Ok(())
    }

    #[inline(never)]
    fn step(&mut self, register: Reg, increase: bool) -> Outcome<()> {
        self.set(register, ops::step(self.get(register), increase)?);
        Ok(())
    }

    #[inline(never)]
    fn make_list(&mut self, to: Reg, first: Reg, count: u16) {
        let first = self.base() + first as usize;
        let items = self.stack[first..first + count as usize].to_vec();
        let made = self.heap.list(items);
        self.set(to, made);
    }

    #[inline(never)]
    fn append(&mut self, to: Reg, first: Reg, count: u16) {
        let list = list(self.get(to));
        self.heap.count(count as usize * size_of::<Value>());
        for register in first..first + count {
            list.push(self.get(register));
        }
    }

    #[inline(never)]
    fn spread(&mut self, to: Reg, from: Reg) -> Outcome<()> {
        let value = self.get(from);
        if let Value::Map(to) = self.get(to) {
            let Value::Map(more) = value else {
                let message = format!("can't spread {} in a map, only a map", value.described());
                let help = "`...` puts in all that a map has, as in `{ ...map, key: value }`";
                let fault = Fault::new(Kind::Type, message).with_help(help);
                return Err(Box::new(fault.about(Part::Operand, value)));
            };
            for (key, value) in more.snapshot() {
                to.set(&mut self.heap, map_key(key)?, value);
            }
            return Ok(());
        }
        if let Some(generator) = self.generator_in(value) {
            let args = Args { name: "...", start: self.above(), count: 0 };
            while let Some(item) = self.next_of(args, generator)? {
                let to = list(self.get(to));
                if to.len() >= ops::MAX_ITEMS {
                    return Err(library::too_long());
                }
                self.heap.count(size_of::<Value>());
                to.push(item);
            }
            return Ok(());
        }
        let value = match value {
            Value::Set(set) => self.heap.list(set.keys()),
            Value::Bytes(bytes) => self.heap.list(bytes_in(&bytes)),
            _ => value,
        };
        let Value::List(items) = value else {
            let message = format!("can't spread {}, only a list", value.described());
            let help =
                "`...` expands a list's elements in place, as in `f(...list)` or `[...list, 1]`";
            let fault = Fault::new(Kind::Type, message).with_help(help);
            return Err(Box::new(fault.about(Part::Operand, value)));
        };
        let to = list(self.get(to));
        if to.len() + items.len() > ops::MAX_ITEMS {
            return Err(library::too_long());
        }
        self.heap.count(items.len() * size_of::<Value>());
        items.snapshot().into_iter().for_each(|item| to.push(item));
        Ok(())
    }

    #[inline(never)]
    fn make_map(&mut self, to: Reg) {
        let made = Value::Map(self.heap.add(Map::default()));
        self.set(to, made);
    }

    /// Makes a map of names and the values behind a register.
    #[inline(never)]
    fn make_record(&mut self, to: Reg, names: &[Value]) {
        let first = self.base() + to as usize + 1;
        let values = &self.stack[first..first + names.len()];
        let pairs = names.iter().copied().zip(values.iter().copied()).collect();
        let made = Value::Map(self.heap.add(Map::of_few(pairs)));
        self.set(to, made);
    }

    #[inline(never)]
    fn set_entry(&mut self, to: Reg, key: Reg, value: Reg) -> Outcome<()> {
        let Value::Map(map) = self.get(to) else { unreachable!("the register holds a map") };
        let (key, value) = (map_key(self.get(key))?, self.get(value));
        map.set(&mut self.heap, key, value);
        Ok(())
    }

    /// `object[index]`, for what the quick path leaves.
    #[inline(never)]
    fn get_index(&mut self, to: Reg, object: Reg, index: Reg) -> Outcome<()> {
        let (object, index) = (self.get(object), self.get(index));
        let found = match object {
            Value::List(list) => position(object, index)?.and_then(|index| list.get(index)),
            Value::String(text) => position(object, index)?
                .and_then(|index| text.character(index))
                .map(|character| self.heap.character(character)),
            Value::Map(map) => map.get(map_key(index)?),
            Value::Bytes(bytes) => position(object, index)?
                .and_then(|index| bytes.get(index))
                .map(|byte| Value::Integer(byte.into())),
            _ => return Err(not_indexable(object)),
        };
        self.set(to, found.unwrap_or(Value::Null));
        Ok(())
    }

    /// `object[index] = value`, for what the quick path leaves.
    #[inline(never)]
    fn set_index(&mut self, object: Reg, index: Reg, value: Reg) -> Outcome<()> {
        let (object, index, value) = (self.get(object), self.get(index), self.get(value));
        match object {
            Value::List(list) => {
                let Some(place) = position(object, index)? else {
                    return Err(before_the_start(index, "the list"));
                };
                if place >= ops::MAX_ITEMS {
                    return Err(library::too_long());
                }
                if place >= list.len() {
                    list.grow(&mut self.heap, place + 1);
                }
                list.set(&mut self.heap, place, value);
                Ok(())
            }
            Value::Map(map) => {
                map.set(&mut self.heap, map_key(index)?, value);
                Ok(())
            }
            Value::Bytes(bytes) => {
                let Some(place) = position(object, index)? else {
                    return Err(before_the_start(index, "the bytes"));
                };
                let byte = library::bytes::byte(value)
                    .map_err(|fault| Box::new(fault.about(Part::Assigned, value)))?;
                if !bytes.set(place, byte) {
                    if place >= MAX_BYTES {
                        return Err(library::bytes::too_long());
                    }
                    bytes.write(&mut self.heap, place, &[byte]);
                }
                Ok(())
            }
            Value::String(_) => {
                let message = "can't assign into a string";
                let help = "only lists, maps and bytes can be assigned into by index";
                let fault = Fault::new(Kind::Type, message).with_help(help);
                Err(Box::new(fault.about(Part::Object, object)))
            }
            _ => Err(not_indexable(object)),
        }
    }

    /// Reads a property, or starts the getter that does. It answers whether it did
    /// that.
    #[inline(never)]
    fn get_property(&mut self, to: Reg, object: Reg, site: &Site) -> Outcome<bool> {
        let (object, name) = (self.get(object), site.name);
        match object {
            Value::Instance(_) | Value::Class(_) => self.read_member(object, to, site),
            Value::Map(map) => {
                let place = self.find_entry(map, site);
                let value = place.and_then(|(name, place)| map.at(place, name));
                // One made while the program ran is the same name in another string.
                let value = value.or_else(|| self.entry(map, name)).unwrap_or(Value::Null);
                self.set(to, value);
                Ok(false)
            }
            Value::Module(module) => {
                if let Some(member) = module.member(name) {
                    let value = match member {
                        Member::Method(native) => Value::Native(native),
                        Member::Property(get) => get(self)?,
                        Member::Part(part) => part.get(self)?,
                        Member::Host(get) => self.read_from_host(get)?,
                        Member::Class(class) => Value::Maker(class),
                    };
                    self.set(to, value);
                    return Ok(false);
                }
                Err(self.no_property(object, name))
            }
            Value::Object(host) if let Some(answer) = self.host_property(host, name) => {
                self.set(to, answer?);
                Ok(false)
            }
            Value::Matrix(matrix) => {
                let text = self.names.text(name);
                let own = library::properties_of(object).iter().find(|own| **own == text);
                let value = own.and_then(|own| library::matrix::property(self, matrix, own));
                let value = value.ok_or_else(|| self.no_property(object, name))?;
                self.set(to, value);
                Ok(false)
            }
            _ => Err(self.no_property(object, name)),
        }
    }

    /// Whether a value that is no instance has a property of this name.
    fn has_property(&self, object: Value, name: Symbol) -> bool {
        library::properties_of(object).contains(&self.names.text(name))
    }

    #[cold]
    fn no_property(&self, object: Value, name: Symbol) -> Box<Fault> {
        let name = self.names.text(name);
        if let Value::Module(module) = object {
            let message = format!("module `{}` has no property `{name}`", module.name);
            let mut fault = Fault::new(Kind::Property, message);
            let known = module.members.iter().map(|member| self.names.text(member.0));
            if let Some(help) = library::moved(module.name, name) {
                fault = fault.with_help(help);
            } else if let Some(meant) = nearest(name, known) {
                fault = fault.meaning(&format!("{}.{meant}", module.name));
            }
            // This one is about the name, which the machine has just read, and
            // not about the dot.
            fault.position = self.position();
            return Box::new(fault);
        }
        let message = format!("{} no property `{name}`", has(object));
        let fault = Fault::new(Kind::Property, message).about(Part::Object, object);
        let fault = fault.with_clue(Clue::So(format!("it has no `{name}`")));
        let methods = match object {
            Value::Object(host) => self.host_names(host.class, true),
            _ => self.methods.names_for(object),
        };
        if let Some(meant) = library::known_as(object, name) {
            return Box::new(fault.meaning(&format!("{meant}()")));
        }
        let properties = match object {
            Value::Object(host) => self.host_names(host.class, false),
            _ => library::properties_of(object).to_vec(),
        };
        if let Some(meant) = nearest(name, properties) {
            return Box::new(fault.meaning(meant));
        }
        Box::new(match nearest(name, methods.iter().copied()) {
            _ if matches!(object, Value::Null) => fault,
            _ if methods.contains(&name) => {
                fault.with_help(format!("it is a method, so call it: `{name}()`"))
            }
            Some(meant) => fault.meaning(&format!("{meant}()")),
            None => fault,
        })
    }

    /// Assigns to a property, or starts the setter that does. It answers whether it
    /// did that.
    #[inline(never)]
    fn set_property(
        &mut self,
        object: Reg,
        value: Reg,
        site: &Site,
        is_first: bool,
    ) -> Outcome<bool> {
        match self.get(object) {
            object @ (Value::Instance(_) | Value::Class(_)) => {
                return self.assign_member(object, self.get(value), site, is_first);
            }
            Value::Map(map) => {
                let key = self.strings.get(site.name, &self.names, &mut self.heap);
                let value = self.get(value);
                map.set(&mut self.heap, map_key(key)?, value);
                self.find_entry(map, site);
            }
            object => {
                let name = self.names.text(site.name);
                let message = format!("can't set a property on {}", object.described());
                let help = "properties can be set on class instances and on maps";
                let fault = Fault::new(Kind::Type, message).with_help(help);
                let so = Clue::So(format!("`{name}` can't be set on it"));
                return Err(Box::new(fault.about(Part::Object, object).with_clue(so)));
            }
        }
        Ok(false)
    }

    #[inline(never)]
    fn unpack(&mut self, first: Reg, from: Reg, count: u16) -> Outcome<()> {
        let value = self.get(from);
        let Value::List(list) = value else { return Err(wrong_pattern(value, "list")) };
        for index in 0..count {
            self.set(first + index, list.get(index as usize).unwrap_or(Value::Null));
        }
        Ok(())
    }

    /// What a list has after its first elements. It is known to be one by now.
    #[inline(never)]
    fn rest_of_list(&mut self, to: Reg, from: Reg, count: u16) {
        let items = list(self.get(from)).snapshot();
        let rest = items.into_iter().skip(count as usize).collect();
        let rest = self.heap.list(rest);
        self.set(to, rest);
    }

    /// What a map has besides the keys in the registers after `to`.
    #[inline(never)]
    fn rest_of_map(&mut self, to: Reg, from: Reg, count: u16) -> Outcome<()> {
        let value = self.get(from);
        let Value::Map(map) = value else {
            let message = format!("can't take the rest of {}, only of a map", value.described());
            let help = "name what you need from it instead of using `...`";
            let fault = Fault::new(Kind::Type, message).with_help(help);
            return Err(Box::new(fault.about(Part::Operand, value)));
        };
        self.make_map(to);
        let Value::Map(rest) = self.get(to) else { unreachable!("it was just made") };
        let named = |machine: &Self, key: &str| {
            (to + 1..=to + count)
                .any(|named| matches!(machine.get(named), Value::String(name) if **name == *key))
        };
        for (key, value) in map.snapshot() {
            if !matches!(key, Value::String(key) if named(self, &key)) {
                rest.set(&mut self.heap, map_key(key)?, value);
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn expect_map(&mut self, register: Reg) -> Outcome<()> {
        match self.get(register) {
            Value::Map(_)
            | Value::Instance(_)
            | Value::Class(_)
            | Value::Module(_)
            | Value::Object(_) => Ok(()),
            value => Err(wrong_pattern(value, "map")),
        }
    }

    /// Begins a loop. The three registers hold a copy of the items, the place of
    /// the next, and how far apart they are: a map's are two apart, each key
    /// before its value.
    #[inline(never)]
    fn walk(&mut self, place: Reg, from: Reg) -> Outcome<()> {
        let (items, stride) = match self.get(from) {
            Value::List(list) => (list.snapshot(), 1),
            Value::Set(set) => (set.keys(), 1),
            // A copy, so that none is missed or seen twice if the loop changes them.
            Value::Bytes(bytes) => {
                let copy = self.heap.bytes(bytes.read().clone());
                self.set(place, copy);
                self.set(place + 1, Value::Integer(0));
                self.set(place + 2, Value::Integer(1));
                return Ok(());
            }
            // The last of the three is how far into the text it is.
            text @ Value::String(_) => {
                self.set(place, text);
                self.set(place + 1, Value::Integer(0));
                self.set(place + 2, Value::Integer(0));
                return Ok(());
            }
            Value::Map(map) => {
                (map.snapshot().into_iter().flat_map(|(key, value)| [key, value]).collect(), 2)
            }
            // Its values come from `next_generated`, and only their number is counted.
            generator if self.generator_in(generator).is_some() => {
                self.set(place, generator);
                self.set(place + 1, Value::Integer(0));
                self.set(place + 2, Value::Integer(0));
                return Ok(());
            }
            other => {
                let message = format!("can't loop over {}", other.described());
                let help = match other {
                    Value::Matrix(_) => "`matrix.toList()` makes a list of its rows",
                    _ => "`for ... in` walks a list, a map, a set, a string or bytes",
                };
                let fault = Fault::new(Kind::Type, message).with_help(help);
                let so = Clue::So("there is nothing to loop over".into());
                return Err(Box::new(fault.about(Part::Operand, other).with_clue(so)));
            }
        };
        let items = self.heap.list(items);
        self.set(place, items);
        self.set(place + 1, Value::Integer(0));
        self.set(place + 2, Value::Integer(stride));
        Ok(())
    }

    /// Begins a loop over numbers. The three registers hold the next one, its
    /// place, and how many are left.
    #[inline(never)]
    fn walk_range(&mut self, place: Reg, first: Reg, last: Reg, count: Counted) -> Outcome<()> {
        let (first, count) = count(self.get(first), self.get(last))?;
        self.set(place, Value::Integer(first));
        self.set(place + 1, Value::Integer(0));
        self.set(place + 2, Value::Integer(count));
        Ok(())
    }

    /// Takes the next item, answering false when there are no more.
    #[inline(never)]
    fn next(&mut self, place: Reg, value: Reg, key: Reg) -> bool {
        let (Value::Integer(index), Value::Integer(count)) =
            (self.get(place + 1), self.get(place + 2))
        else {
            unreachable!("only `Walk` and `WalkRange` write these")
        };
        let found = match self.get(place) {
            Value::Integer(next) if count > 0 => {
                self.set(place, Value::Integer(next.wrapping_add(1)));
                self.set(place + 1, Value::Integer(index + 1));
                self.set(place + 2, Value::Integer(count - 1));
                Some((Value::Integer(index), Value::Integer(next)))
            }
            Value::List(items) => {
                self.set(place + 1, Value::Integer(index + count));
                let index = index as usize;
                match (count, items.get(index)) {
                    (2, Some(key)) => items.get(index + 1).map(|value| (key, value)),
                    (_, item) => item.map(|value| (Value::Integer(index as i64), value)),
                }
            }
            Value::String(text) => text[count as usize..].chars().next().map(|character| {
                self.set(place + 1, Value::Integer(index + 1));
                self.set(place + 2, Value::Integer(count + character.len_utf8() as i64));
                (Value::Integer(index), self.heap.character(character))
            }),
            Value::Bytes(bytes) => {
                self.set(place + 1, Value::Integer(index + 1));
                let byte = bytes.get(index as usize);
                byte.map(|byte| (Value::Integer(index), Value::Integer(byte.into())))
            }
            _ => None,
        };
        let Some(found) = found else { return false };
        if key != NO_REGISTER {
            self.set(key, found.0);
        }
        self.set(value, found.1);
        true
    }

    /// Goes on with the generator that a loop is over, answering false when it has ended.
    #[inline(never)]
    fn next_generated(&mut self, place: Reg) -> Outcome<bool> {
        let generator = self.generator_in(self.get(place));
        self.resume_generator(generator.expect("`Walk` put it there"), 0)
    }

    /// Calls something that is not a Ghost function, leaving its answer where
    /// the callee was.
    #[inline(never)]
    fn call_native(&mut self, first: Reg, count: usize) -> Outcome<()> {
        match self.get(first) {
            Value::Native(callee) => {
                let start = self.base() + first as usize + 1;
                let answer = self.call_rust(&callee, Args { name: callee.name, start, count })?;
                self.set(first, answer);
                Ok(())
            }
            other => Err(not_callable(other)),
        }
    }

    #[inline(always)]
    pub fn call_rust(&mut self, native: &Native, args: Args) -> Outcome {
        check_count(args.name, native.arity, args.count)?;
        let held = self.held.len();
        let answer = match &native.run {
            Run::Own(run) => run(self, args),
            Run::Host(run) => self.call_host(run, args),
            Run::Style(look) => {
                let look = look.clone();
                library::terminal::look::paint(self, args, &look)
            }
        };
        self.held.truncate(held);
        answer
    }

    /// Reads a property that the host adds to a module.
    pub(crate) fn read_from_host(&mut self, get: Gc<Native>) -> Outcome {
        self.call_rust(&get, Args { name: get.name, start: 0, count: 0 })
    }

    /// Puts the arguments of a spread call where a call expects them, which can
    /// be past the caller's own registers, and answers how many there are.
    #[inline(never)]
    fn spread_arguments(&mut self, first: Reg) -> usize {
        let args = list(self.get(first + 1)).snapshot();
        let start = self.base() + first as usize + 1;
        let end = start + args.len();
        if end > self.stack.len() {
            self.grow(end);
        }
        self.stack[start..end].copy_from_slice(&args);
        args.len()
    }

    /// Calls a method written in Rust, or finds the one written in Ghost.
    #[inline(never)]
    fn call_method(&mut self, first: Reg, count: usize, site: &Site) -> Outcome<Called> {
        let (object, name) = (self.get(first), site.name);
        let start = self.base() + first as usize + 1;
        // Calls the method if the type has it, and otherwise carries on.
        macro_rules! try_method {
            ($methods:ident, $receiver:expr) => {
                if let Some(method) = self.methods.$methods.get(name) {
                    let args = Args { name: method.name, start, count };
                    check_count(method.name, method.arity, count)?;
                    let held = self.held.len();
                    let answer = (method.run)(self, $receiver, args);
                    self.held.truncate(held);
                    self.set(first, answer?);
                    return Ok(Called::Done);
                }
            };
        }
        match object {
            Value::Instance(_) | Value::Class(_) => {
                if let Some(called) = self.find_method(object, site, first, count)? {
                    return Ok(called);
                }
            }
            Value::List(list) => try_method!(list, list),
            Value::Map(map) => {
                // A function the map holds goes before a method of the same name.
                let entry = self.entry(map, name);
                if let Some(entry @ (Value::Function(_) | Value::Native(_))) = entry {
                    self.set(first, entry);
                    return Ok(Called::Function);
                }
                try_method!(map, map);
                if let Some(entry) = entry {
                    return Err(not_callable(entry));
                }
            }
            Value::String(text) => try_method!(string, text),
            Value::Integer(_) | Value::Decimal(_) => try_method!(number, object),
            Value::Duration(duration) => try_method!(duration, duration),
            Value::Set(set) => try_method!(set, set),
            Value::Bytes(bytes) => try_method!(bytes, bytes),
            Value::Matrix(matrix) => try_method!(matrix, matrix),
            Value::Module(module)
                if let Some(native) = site.native(module).or_else(|| find_native(module, site)) =>
            {
                let args = Args { name: native.name, start, count };
                let answer = self.call_rust(&native, args)?;
                self.set(first, answer);
                return Ok(Called::Done);
            }
            Value::Module(module) if let Some(Member::Part(part)) = module.member(name) => {
                // Loading it runs code, which could write over what is past the registers.
                let held = self.held.len();
                let given = self.stack[start..start + count].to_vec();
                let given = self.hold(given);
                let part = part.get(self);
                self.stack[start..start + count].copy_from_slice(&given.snapshot());
                self.held.truncate(held);
                let part = part?;
                if !matches!(part, Value::Function(_)) {
                    return Err(not_callable(part));
                }
                self.set(first, part);
                return Ok(Called::Function);
            }
            Value::Object(host) => {
                if let Some(answer) = self.host_method(host, name, start, count) {
                    self.set(first, answer?);
                    return Ok(Called::Done);
                }
            }
            _ => {}
        }
        self.universal_method(object, first, count, name)
    }

    /// Calls the one method that every value has, or one that every enum has.
    fn universal_method(
        &mut self,
        object: Value,
        first: Reg,
        count: usize,
        name: Symbol,
    ) -> Outcome<Called> {
        if let Value::Class(class) = object
            && class.is_enum()
            && self.call_enum(class, name, first, count)?
        {
            return Ok(Called::Done);
        }
        if name != Symbol::TO_STRING {
            return Err(self.no_method(object, name));
        }
        let start = self.base() + first as usize + 1;
        let args = Args { name: TO_STRING, start, count };
        let answer = library::to_string(self, object, args)?;
        self.set(first, answer);
        Ok(Called::Done)
    }

    #[cold]
    fn no_method(&self, object: Value, name: Symbol) -> Box<Fault> {
        if let Value::Instance(_) | Value::Class(_) = object {
            return self.no_such_method(object, name);
        }
        let name = self.names.text(name);
        if let Value::Module(module) = object {
            let message = format!("module `{}` has no method `{name}`", module.name);
            let fault = Fault::new(Kind::Property, message);
            if let Some(help) = library::moved(module.name, name) {
                return Box::new(fault.with_help(help));
            }
            let is_called = |member| matches!(member, Member::Method(_) | Member::Part(_));
            let known = module.members.iter().filter(|member| is_called(member.1));
            let known = known.map(|member| self.names.text(member.0));
            return Box::new(match nearest(name, known) {
                Some(meant) => fault.meaning(&format!("{}.{meant}()", module.name)),
                None => fault,
            });
        }
        let message = format!("{} no method `{name}`", has(object));
        let fault = Fault::new(Kind::Property, message).about(Part::Object, object);
        let fault = fault.with_clue(Clue::So(format!("it has no `{name}()`")));
        let methods = match object {
            Value::Object(host) => self.host_names(host.class, true),
            _ => self.methods.names_for(object),
        };
        if let Some(meant) = library::known_as(object, name) {
            return Box::new(fault.meaning(&format!("{meant}()")));
        }
        if let Value::Matrix(_) = object {
            if library::properties_of(object).contains(&name) {
                return Box::new(fault.with_help(format!("it is no method: write `{name}`")));
            }
            if library::math::has(name) {
                let help = format!("`ghost:math` does that: `math.{name}(matrix)`");
                return Box::new(fault.with_help(help));
            }
        }
        if let Value::Pattern(_) = object {
            let meant = match name {
                "test" => "matches",
                "exec" | "match" => "groups",
                "matchAll" => "allGroups",
                _ => name,
            };
            if self.methods.string.names().any(|name| name == meant) {
                let help = format!("strings do that: `text.{meant}(pattern)`");
                return Box::new(fault.with_help(help));
            }
        }
        // A file that was imported whole is a map with functions.
        let entries = match object {
            Value::Map(map) => map.snapshot(),
            _ => Vec::new(),
        };
        let functions = entries.iter().filter_map(|entry| match entry {
            (Value::String(name), Value::Function(_) | Value::Native(_)) => Some(&***name),
            _ => None,
        });
        Box::new(match nearest(name, methods.into_iter().chain(functions)) {
            Some(meant) if !matches!(object, Value::Null) => fault.meaning(&format!("{meant}()")),
            _ => fault,
        })
    }

    /// Finds the entry a place in the program is about, noting where it is.
    fn find_entry(&mut self, map: Gc<Map>, site: &Site) -> Option<(Gc<Str>, usize)> {
        let key = self.strings.get(site.name, &self.names, &mut self.heap);
        let Value::String(name) = key else { return None };
        let place = map.find(Key::new(key)?)?;
        site.found_entry(name, place);
        Some((name, place))
    }

    /// A map's value under a name.
    fn entry(&mut self, map: Gc<Map>, name: Symbol) -> Option<Value> {
        let key = self.strings.get(name, &self.names, &mut self.heap);
        Key::new(key).and_then(|key| map.get(key))
    }

    /// The same, of text that somebody else keeps.
    pub(crate) fn copied(&mut self, text: &str) -> Outcome {
        if text.len() > ops::MAX_TEXT {
            return Err(library::string::too_long());
        }
        Ok(self.heap.string(text))
    }

    /// Keeps what a string was put together in for the next one, unless it got large.
    pub(crate) fn keep_scratch(&mut self, text: String) {
        if text.capacity() <= 4096 {
            self.scratch = text;
        }
    }

    /// Two strings, one behind the other, if that is not absurdly long.
    fn joined(&mut self, left: Gc<Str>, right: &str) -> Outcome {
        if left.len() + right.len() > ops::MAX_TEXT {
            return Err(library::string::too_long());
        }
        Ok(self.heap.joined(left, right))
    }

    /// A string made by the program, if it is not absurdly long.
    pub fn text(&mut self, text: String) -> Outcome {
        if text.len() > ops::MAX_TEXT {
            return Err(library::string::too_long());
        }
        Ok(self.heap.string(text))
    }

    // Faults

    /// Goes back to the nearest call that has something to do about a fault, and
    /// makes it go on from there. Otherwise gives up every call down to a number of
    /// them. The fault notes each that is given up. An `async` function hands it to its
    /// promise, which is the answer if nothing is left to go on with.
    #[cold]
    #[inline(never)]
    fn unwind(&mut self, mut fault: Box<Fault>, floor: usize) -> Outcome<Option<Value>> {
        if fault.position.is_none() {
            fault.position = self.attribute_at_fault(&fault).or_else(|| self.position());
        }
        while self.frames.len() > floor {
            if !fault.is_final
                && let Some(handler) = self.handler()
            {
                let error = self.caught(fault);
                self.set(handler.error, error);
                let frame = self.frames.last_mut().expect("it has the handler");
                // From the start of the code, because it goes on from there to any
                // other part of it.
                frame.pc = frame.function.chunk.code.as_ptr().wrapping_add(handler.target as usize);
                return Ok(None);
            }
            let base = self.base();
            fault = match self.fail_own(fault) {
                Ok(()) => return Ok((self.frames.len() == floor).then_some(self.stack[base])),
                Err(fault) => fault,
            };
            let generator = self.frames.last().map(|frame| frame.function);
            let generator = generator.filter(|_| self.end_generator());
            let is_hidden = self.frames.last().is_some_and(|f| f.function.chunk.source.is_none());
            // What sets fields is not a call the program wrote, and neither is a
            // constructor that was still waiting for it.
            let ended = self.frames.pop();
            let is_call = ended.as_ref().is_some_and(|frame| {
                let chunk = &frame.function.chunk;
                !chunk.is_initializer && !is_hidden && frame.pc != chunk.code.as_ptr()
            });
            if is_hidden && fault.position.is_none() {
                fault.position = self.position();
            }
            if self.frames.len() > floor && self.importing().is_some() {
                self.files.give_up();
            }
            if is_call && self.frames.len() > floor {
                let position = self.position();
                // How code of the library calls something is nothing to see.
                let by_itself =
                    generator.or(ended.filter(|_| position.is_none()).map(|it| it.function));
                let name = match by_itself {
                    Some(function) => self.called(function),
                    None => Some(self.call_name()),
                };
                *fault = fault.with_frame(TraceFrame::new(name, position));
            }
        }
        Err(fault)
    }

    /// What to do about a fault in the instruction that the call on top has got to.
    fn handler(&self) -> Option<Handler> {
        let at = self.reached();
        let handlers = &self.frames.last()?.function.chunk.handlers;
        handlers.iter().find(|handler| (handler.start..handler.end).contains(&at)).copied()
    }

    /// The instruction that the call on top has got to.
    fn reached(&self) -> u32 {
        let Some(frame) = self.frames.last() else { return u32::MAX };
        // SAFETY: `pc` is inside the code of its own function, or just past it.
        let next = unsafe { frame.pc.offset_from(frame.function.chunk.code.as_ptr()) };
        // One that has not started has not got to any.
        (next as u32).wrapping_sub(1)
    }

    /// Where the call on top has got to.
    pub fn position(&self) -> Option<Position> {
        if self.checking.is_some() {
            return self.checking;
        }
        let chunk = &self.frames.last()?.function.chunk;
        let span = *chunk.spans.get(self.reached() as usize)?;
        (span != Span::default()).then_some(Position { source: chunk.source?, span })
    }

    /// The name of the function being called: its class and name for a method,
    /// and otherwise as the call is written.
    fn call_name(&self) -> String {
        if let Some(name) = self.importing().or_else(|| self.method_name()) {
            return name;
        }
        let written = self
            .position()
            .map(|position| position.span.of(self.sources.text(position.source)))
            .filter(|text| display::is_name(text));
        format!("{}()", written.unwrap_or("function"))
    }

    /// The name of the method being called, if it is one.
    fn method_name(&self) -> Option<String> {
        let frame = self.frames.last()?;
        let chunk = &frame.function.chunk;
        // SAFETY: as for `position`.
        let next = unsafe { frame.pc.offset_from(chunk.code.as_ptr()) } as usize;
        let class = |register: Reg| match self.stack[frame.base + register as usize] {
            Value::Instance(instance) => Some(instance.class),
            Value::Class(class) => Some(class),
            _ => None,
        };
        if let Op::New(instance, ..) | Op::NewSpread(instance, _) =
            *chunk.code.get(next.checked_sub(1)?)?
        {
            return Some(format!("{}()", class(instance)?.body.name));
        }
        let (class, brackets) = match *chunk.code.get(next.checked_sub(2)?)? {
            Op::CallMethod(first, _) | Op::CallMethodSpread(first) => (class(first)?, "()"),
            Op::GetProperty(_, object)
            | Op::SetProperty(object, _)
            | Op::InitProperty(object, _) => (class(object)?, ""),
            Op::CallSuper(..) | Op::CallSuperSpread(_) => (self.parent()?, "()"),
            Op::GetSuper(..) | Op::SetSuper(..) => (self.parent()?, ""),
            _ => return None,
        };
        let Op::Site(site) = chunk.code[next - 1] else { return None };
        let (class, name) = (&class.body.name, chunk.sites[site as usize].name);
        Some(match name {
            Symbol::CONSTRUCTOR => format!("{class}()"),
            _ => format!("{class}.{}{brackets}", self.names.text(name)),
        })
    }

    #[cold]
    #[inline(never)]
    fn undefined(&self, name: Symbol, at: *const Op) -> Box<Fault> {
        let symbol = name;
        let name = self.names.text(name);
        let frame = &self.frames[self.frames.len() - 1];
        let chunk = &frame.function.chunk;
        // SAFETY: `at` is the instruction the call has got to.
        let index = unsafe { at.offset_from(chunk.code.as_ptr()) } as usize;
        if self.is_declared_later(symbol, index as u32) {
            let message = format!("`{name}` is used before it is declared");
            let help = "its declaration has not run yet";
            let fault = Fault::new(Kind::Name, message).with_help(help);
            return Box::new(fault.with_clue(Clue::Declared));
        }
        // Text that is run while a program goes on only finds out here.
        let assigns = index.checked_sub(2).map(|before| chunk.code[before]);
        if let Some(Op::TrySetGlobal(..)) = assigns {
            let visible = self.visible_names(at);
            let known = visible.iter().map(|name| self.names.text(*name));
            let fault = Fault::unknown(name);
            return Box::new(match nearest(name, known) {
                Some(meant) => fault.meaning(meant),
                None => fault.with_help(format!("write `let {name} = …` to make it")),
            });
        }
        let home = self.frames.last().and_then(|frame| frame.function.home.get());
        self.unknown_name(symbol, home, &self.visible_names(at))
    }

    /// Reports a name that nothing declares, in the code of a class if it is `home`.
    #[cold]
    fn unknown_name(
        &self,
        symbol: Symbol,
        home: Option<Gc<Class>>,
        visible: &[Symbol],
    ) -> Box<Fault> {
        let name = self.names.text(symbol);
        let fault = Fault::unknown(name);
        let import = |module: &str| format!("import it: `import \"ghost:{module}\"`");
        if library::MODULES.contains(&name) {
            let help = format!("`{name}` is not a global — {}", import(name));
            return Box::new(fault.with_help(help));
        }
        // The same for a module of the host's.
        for scheme in &self.schemes[1..] {
            if scheme.entries.iter().any(|entry| entry.0 == name) {
                let import = format!("import it: `import \"{}:{name}\"`", scheme.name);
                let help = format!("`{name}` is not a global — {import}");
                return Box::new(fault.with_help(help));
            }
        }
        // A method is not a variable, and it is easy to think it is.
        if let Some(home) = home
            && let is_static = home.statics.contains_key(&symbol)
            && (is_static || home.members.contains_key(&symbol))
        {
            let class = &home.body.name;
            let of = if is_static { class } else { "this" };
            let help = format!("`{name}` is a member of `{class}`; reach it through `{of}.{name}`");
            return Box::new(fault.with_help(help));
        }
        let known = visible.iter().map(|name| self.names.text(*name));
        if let Some(meant) = nearest(name, known) {
            return Box::new(fault.meaning(meant));
        }
        let help = if let Some(meant) = nearest(name, library::MODULES) {
            format!("did you mean `{meant}`? {}", import(meant))
        } else {
            return Box::new(fault);
        };
        Box::new(fault.with_help(help))
    }

    /// Whether a name that has no value means something whose declaration is still
    /// to come.
    fn is_declared_later(&self, name: Symbol, at: u32) -> bool {
        let function = &self.frames[self.frames.len() - 1].function;
        let starts = &function.chunk.scope_starts;
        let last = starts.partition_point(|start| start.0 <= at);
        let mut scope = last.checked_sub(1).and_then(|index| starts[index].1);
        while let Some(index) = scope {
            let found = &function.chunk.scopes[index as usize];
            if found.names.iter().any(|known| known.0 == name) {
                return true;
            }
            scope = found.outer;
        }
        function.globals.find(name).is_some_and(|place| function.globals.is_declared(place))
    }

    /// Every name an instruction of the call on top could have used.
    fn visible_names(&self, at: *const Op) -> Vec<Symbol> {
        let frame = &self.frames[self.frames.len() - 1];
        let chunk = &frame.function.chunk;
        // SAFETY: `at` is the instruction the call has got to.
        let at = unsafe { at.offset_from(chunk.code.as_ptr()) } as u32;
        let (known, _) = self.visible_variables(at);
        let mut visible: Vec<_> = known.into_iter().map(|variable| variable.name).collect();
        visible.retain(|name| *name != Symbol::THIS);

        let globals = frame.function.globals;
        let set = (0..globals.len() as u32).filter(|place| globals.is_set(*place));
        visible.extend(set.map(|place| globals.name(place)));
        visible.extend(self.builtins.keys());
        visible
    }

    /// The variables of functions and blocks that an instruction of the call on
    /// top could use, the nearest first, and which are constant. Also whether it is
    /// inside one at all.
    fn visible_variables(&self, at: u32) -> (Vec<Visible>, bool) {
        let frame = &self.frames[self.frames.len() - 1];
        let chunk = &frame.function.chunk;
        let mut visible = Vec::new();
        let starts = &chunk.scope_starts;
        let last = starts.partition_point(|start| start.0 <= at);
        let mut scope = last.checked_sub(1).and_then(|index| starts[index].1);
        let inside = scope.is_some();
        while let Some(index) = scope {
            let found = &chunk.scopes[index as usize];
            for &(name, location, since) in &found.names {
                let is_set = match location {
                    Location::Outside => true,
                    Location::Upvalue(index) => {
                        !frame.function.cells[index as usize].get().is_unset()
                    }
                    _ if since > at => false,
                    Location::Register(register) => {
                        !self.stack[frame.base + register as usize].is_unset()
                    }
                    Location::Cell(register) => match self.stack[frame.base + register as usize] {
                        Value::Cell(cell) => !cell.get().is_unset(),
                        _ => false,
                    },
                };
                if is_set {
                    let constant = found.constants.contains(&name);
                    let wanted = found.typed.iter().find(|known| known.0 == name);
                    let wanted = wanted.map(|known| known.1);
                    visible.push(Visible { name, location, constant, wanted });
                }
            }
            scope = found.outer;
        }
        (visible, inside)
    }
}

/// A variable that an instruction could use.
pub(crate) struct Visible {
    pub name: Symbol,
    pub location: Location,
    pub constant: bool,
    /// Which of the chunk's types it has.
    pub wanted: Option<u32>,
}

/// Compares two values that are not both whole numbers or both decimals.
///
/// # Safety
///
/// Each has to be a register or a constant.
#[inline(never)]
unsafe fn compare(operator: BinaryOp, left: *const Value, right: *const Value) -> Outcome<bool> {
    // SAFETY: up to the caller.
    let (left, right) = unsafe { (*left, *right) };
    if matches!(operator, BinaryOp::Equal | BinaryOp::NotEqual) {
        return ops::equal(operator, left, right);
    }
    let order = ops::order(operator, left, right)?;
    Ok(order.is_some_and(|order| match operator {
        BinaryOp::Less => order.is_lt(),
        BinaryOp::LessEqual => order.is_le(),
        BinaryOp::Greater => order.is_gt(),
        _ => order.is_ge(),
    }))
}

// What the compiler puts in a register, it can be relied on to be there.

fn cell(value: Value) -> Gc<Cell<Value>> {
    let Value::Cell(cell) = value else { unreachable!("the register holds a shared variable") };
    cell
}

fn list(value: Value) -> Gc<List> {
    let Value::List(list) = value else { unreachable!("the register holds a list") };
    list
}

fn bytes_in(bytes: &crate::value::Bytes) -> Vec<Value> {
    bytes.read().iter().map(|byte| Value::Integer((*byte).into())).collect()
}

#[cold]
fn before_the_start(index: Value, what: &str) -> Box<Fault> {
    let mut message = String::from("can't assign to index ");
    display::write(&mut message, index);
    message.push_str(", which is before the start of ");
    message.push_str(what);
    fault(Kind::Index, message)
}

/// An index into a list or string. One before the start is no index at all.
fn position(object: Value, index: Value) -> Outcome<Option<usize>> {
    let what = || if let Value::Bytes(_) = object { "byte" } else { object.type_name() };
    let index = match index {
        Value::Integer(index) => index,
        Value::Decimal(number) => match whole(number) {
            Some(index) => index,
            // Past either end, whichever way it is looked at.
            None if number.trunc() == number => return Ok(None),
            None => {
                let message = format!("a {} index has to be a whole number", what());
                return Err(Box::new(Fault::new(Kind::Index, message).about(Part::Index, index)));
            }
        },
        _ => {
            let (object, got) = (what(), index.described());
            let message = format!("a {object} index has to be a number, got {got}");
            return Err(Box::new(Fault::new(Kind::Type, message).about(Part::Index, index)));
        }
    };
    Ok(usize::try_from(index).ok())
}

/// A value as a map's key.
fn map_key(value: Value) -> Outcome<Key> {
    if let Some(key) = Key::new(value) {
        return Ok(key);
    }
    Err(match value {
        Value::Decimal(_) => fault(Kind::Value, "NaN can't be used as a map key"),
        _ => {
            let message = format!("{} can't be used as a map key", value.described());
            let fault = Fault::new(Kind::Type, message).with_help(library::KEY_HELP);
            Box::new(fault.about(Part::Index, value))
        }
    })
}

#[cold]
fn too_deep() -> Box<Fault> {
    let message = format!("more than {MAX_CALLS} calls are waiting for each other");
    let help = "check the condition that should end it";
    Box::new(Fault::new(Kind::Overflow, message).with_help(help).with_clue(Clue::Depth))
}

/// Roughly where the machine's own stack has got to.
fn stack_address() -> usize {
    // Miri gives every variable an address of its own choosing.
    if cfg!(miri) {
        return 0;
    }
    let here = 0_u8;
    (&raw const here).addr()
}

#[cold]
fn too_many_callbacks(name: &str) -> Box<Fault> {
    if name == TO_STRING {
        let fault =
            Fault::new(Kind::Overflow, "`toString()` is called from inside itself too many times");
        return Box::new(
            fault.with_help("it probably shows the value that it belongs to, which calls it again"),
        );
    }
    let message = "functions given to methods are nested too deeply";
    let help =
        format!("the function given to `{name}` probably leads back to this call every time");
    Box::new(Fault::new(Kind::Overflow, message).with_help(help))
}

/// Looks up a function of a module, noting it where it is called.
fn find_native(module: Gc<Module>, site: &Site) -> Option<Gc<Native>> {
    let native = *module.methods.get(&site.name)?;
    site.found_native(module, native);
    Some(native)
}

/// A value as the subject of a sentence about what it does not have.
fn has(value: Value) -> String {
    let verb = if let Value::Bytes(_) = value { "have" } else { "has" };
    format!("{} {verb}", value.described())
}

fn not_indexable(object: Value) -> Box<Fault> {
    let message = format!("can't index {}", object.described());
    if let Value::Matrix(_) = object {
        // A row would be a copy, and what is assigned to a place in it would be lost.
        let help = "`read(row, column)` and `write(row, column, number)` are for one number, and \
                    `pickRows([row])` answers a row";
        let fault = Fault::new(Kind::Type, message).with_help(help);
        return Box::new(fault.about(Part::Object, object));
    }
    let help = "indexing works on lists, maps, strings and bytes";
    let so = Clue::So("there is nothing to look up in it".into());
    let fault = Fault::new(Kind::Type, message).with_help(help);
    Box::new(fault.about(Part::Object, object).with_clue(so))
}

#[cold]
fn not_callable(value: Value) -> Box<Fault> {
    let message = format!("can't call {}, which is not a function", value.described());
    let mut fault = Fault::new(Kind::Type, message).about(Part::Callee, value);
    if let Value::Class(class) = value
        && !class.is_enum()
    {
        fault = fault.with_help(format!("make an instance of it with `new {}()`", class.body.name));
    }
    if let Value::Maker(class) = value {
        fault = fault.with_help(format!("make one with `new {}()`", class.name));
    }
    Box::new(fault.with_clue(Clue::So("it can't be called".into())))
}

#[cold]
pub(crate) fn stopped() -> Box<Fault> {
    fault(Kind::System, "the program was stopped").finally()
}

#[cold]
fn wrong_pattern(value: Value, wanted: &str) -> Box<Fault> {
    let message = format!("can't take {} apart as a {wanted}", value.described());
    let help = match wanted {
        "map" => "`{…}` takes apart a map or an instance",
        _ => "`[…]` takes apart a list",
    };
    Box::new(Fault::new(Kind::Type, message).with_help(help).about(Part::Operand, value))
}

/// The fault of an assertion about two values.
#[cold]
fn unmet(left: Value, right: Value, wanted: bool) -> Box<Fault> {
    let fault = Fault::new(Kind::Assertion, "an assertion does not hold");
    let mut fault = fault.about(Part::Left, left).about(Part::Right, right);
    if !ops::same(left, right) {
        fault.differences = difference::between(left, right);
    }
    Box::new(fault.with_clue(Clue::Compared(wanted)))
}

/// The fault of any other assertion, and what its method was called on if that says
/// anything.
#[cold]
fn untrue(value: Value, object: Option<Value>) -> Box<Fault> {
    let mut fault = Fault::new(Kind::Assertion, "an assertion does not hold");
    fault = fault.about(Part::Operand, value);
    let is_worth_it = |object: &Value| {
        !matches!(object, Value::Module(_) | Value::Class(_) | Value::Maker(_) | Value::Instance(_))
    };
    if let Some(object) = object.filter(is_worth_it) {
        fault = fault.about(Part::Object, object);
    }
    Box::new(fault.with_clue(Clue::Asserted(!value.is_true())))
}
