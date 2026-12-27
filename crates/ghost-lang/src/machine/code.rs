//! Machine code for what runs often.
//!
//! Everything begins in the interpreter. Each chunk counts how often it is called and how
//! often it goes round a loop, and once that is often enough the interpreter watches it for a
//! while: which kinds of value each instruction gives, and which classes it meets. From
//! that [`make`] makes a [`Unit`] of machine code, for the function from its start or for one of
//! its loops. The code counts on what was seen and checks it where it matters. When
//! something else turns up it gives up: it puts all it knows back into the registers of the
//! call, and the interpreter goes on with the very instruction that it stopped at.
//!
//! So machine code never says what is wrong with a program. It leaves that to the interpreter,
//! and a report is the same whether there was any or not.
//!
//! What gave up is watched again, so that the next code for it knows better.
//!
//! This is one of the few modules allowed `unsafe`. What makes it sound:
//!
//! - Machine code is made from chunks that [`Chunk::verify`] has checked, and touches only the
//!   registers of its own call, those of the calls it makes, and objects whose kind it has
//!   checked. The offsets it uses are worked out from the types themselves, in [`make`].
//! - It is only run with the machine that it was made by, whose engine keeps the memory it is in.
//! - Before anything that could collect it writes to the registers whatever it still uses,
//!   and objects do not move.
//! - What it has been told of is traced with the chunk, so an address in it is never that of
//!   another object.
//!
//! [`Chunk::verify`]: crate::bytecode::Chunk::verify
#![allow(unsafe_code)]

mod help;
mod live;
mod make;
mod seen;
mod worker;

use super::frames::Frame;
use super::{Heated, Machine};
use crate::bytecode::Chunk;
use crate::fault::Fault;
use crate::heap::Marker;
use crate::value::{Function, Gc, Outcome, Value};
use make::Maker;
use seen::Seen;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::mem::MaybeUninit;
use std::ops::Range;
use std::ptr;
use std::rc::Rc;
use std::sync::OnceLock;

/// How often a chunk is called or goes round a loop before anything is done about it.
const WARM: u32 = 1200;

/// How often it does so again while it is watched.
const LOOKS: u32 = 24;

/// How many instructions are watched at a time.
const SPAN: u32 = 4000;

/// How often a unit may give up before it is made again. Each time it may do so more often.
const PATIENCE: u32 = 6;

/// How often a chunk is used before it is asked again whether its code is there.
const GLANCE: u32 = 48;

/// How often a unit is made again.
const MOST_TIMES: u32 = 7;

/// How much of the machine's own stack calls between machine code can use, in bytes. It leaves
/// enough of [`super::MAX_STACK`] for functions written in Rust that call back.
const STACK: usize = 320 << 10;

/// What machine code answers instead of a value, in the place of its kind.
const GAVE_UP: i64 = 64;
const FAILED: i64 = 65;

/// What machine code and the functions for it answer: a value in two halves, or one of the
/// above.
#[repr(C)]
#[derive(Clone, Copy)]
struct Answer {
    kind: i64,
    payload: MaybeUninit<i64>,
}

// The same rules for calls are used on every system, because those of Windows have no room for
// an answer in two registers.
#[cfg(target_arch = "x86_64")]
macro_rules! code_fn {
    ($(#[$note:meta])* unsafe fn $name:ident($($given:ident: $type:ty),*) $(-> $answer:ty)? $body:block) => {
        $(#[$note])*
        pub(super) unsafe extern "sysv64" fn $name($($given: $type),*) $(-> $answer)? $body
    };
    (type $($type:ty),* => $answer:ty) => { unsafe extern "sysv64" fn($($type),*) -> $answer };
}
#[cfg(not(target_arch = "x86_64"))]
macro_rules! code_fn {
    ($(#[$note:meta])* unsafe fn $name:ident($($given:ident: $type:ty),*) $(-> $answer:ty)? $body:block) => {
        $(#[$note])*
        pub(super) unsafe extern "C" fn $name($($given: $type),*) $(-> $answer)? $body
    };
    (type $($type:ty),* => $answer:ty) => { unsafe extern "C" fn($($type),*) -> $answer };
}
use code_fn;

/// Machine code for a call that has begun: the machine, the call's registers and its frame.
type Entry = code_fn!(type *mut Machine, *mut Value, *mut Frame => Answer);

/// What a chunk has of its own.
pub(crate) struct Own {
    /// How often it can still be called or go round a loop before that is looked into.
    left: Cell<u32>,
    /// What machine code calls to call it. There is always something.
    entry: Cell<Entry>,
    seen: RefCell<Option<Box<Seen>>>,
    units: RefCell<Vec<Unit>>,
    /// Everything whose address is in any of its machine code.
    known: RefCell<Vec<Value>>,
    chunks: RefCell<Vec<Rc<Chunk>>>,
}

impl Default for Own {
    fn default() -> Own {
        Own {
            left: Cell::new(warm()),
            entry: Cell::new(help::interpret),
            seen: RefCell::default(),
            units: RefCell::default(),
            known: RefCell::default(),
            chunks: RefCell::default(),
        }
    }
}

/// Code from one place in a chunk on.
struct Unit {
    /// Where it begins, and whether that is where a call does. A loop can be there too.
    at: u32,
    is_start: bool,
    stage: Stage,
    /// Which of the chunk's this is, counting those there were before.
    number: u32,
    /// How often it was made, and how often it has given up since.
    times: u32,
    given_up: u32,
    /// The kinds that registers have had when it began.
    kinds: Vec<u32>,
}

#[derive(Clone, Copy)]
enum Stage {
    /// It is watched, for as many rounds as this.
    Watched(u32),
    /// Its code is being made.
    Awaited,
    Ready(Entry),
    /// There is no machine code for it and there won't be.
    Refused,
}

/// Where a unit is that has no code yet.
struct Awaited {
    number: u32,
    chunk: Rc<Chunk>,
    at: u32,
    is_start: bool,
}

/// How often a chunk has to be used first. For tests, `GHOST_MACHINE_CODE` can be `eager`, which
/// makes code for everything at once, or `off`.
fn warm() -> u32 {
    static WANTED: OnceLock<u32> = OnceLock::new();
    *WANTED.get_or_init(|| match std::env::var("GHOST_MACHINE_CODE").as_deref() {
        Ok("eager") => 1,
        Ok("off") => NEVER,
        _ => WARM,
    })
}

const NEVER: u32 = u32::MAX;

impl Own {
    /// Whether it has been used often enough to look into. If not, this was once more.
    #[inline(always)]
    pub fn is_warm(&self) -> bool {
        match self.left.get().checked_sub(1) {
            Some(left) => {
                self.left.set(left);
                false
            }
            None => true,
        }
    }

    pub fn trace(&self, marker: &mut Marker) {
        marker.values(&self.known.borrow());
        self.seen.borrow().iter().for_each(|seen| seen.trace(marker));
        self.chunks.borrow().iter().for_each(|chunk| marker.chunk(chunk));
    }

    /// Forgets everything, because the program has changed.
    pub fn forget(&self) {
        self.left.set(warm());
        self.entry.set(help::interpret);
        self.seen.take();
        self.units.take();
        self.known.take();
        self.chunks.take();
    }
}

/// What the machine has for its machine code.
pub(super) struct Engine {
    /// Where the machine's registers are and where they end, which machine code can't ask
    /// a vector for.
    stack: *mut Value,
    stack_end: *mut Value,
    /// How far down the machine's own stack may grow for calls between machine code.
    lowest: usize,
    /// Which unit gave up, unless it was for another reason than that it was wrong.
    wrong: u32,
    /// Whether the call before this instruction has just answered.
    pub returned: bool,
    /// Whether registers of a call have been changed by something it called.
    lent: bool,
    /// What went wrong, for an answer that is [`FAILED`].
    fault: Option<Box<Fault>>,
    panic: Option<Box<dyn Any + Send>>,
    /// How many instructions are still to be watched, and the last that was.
    watching: u32,
    last: Option<seen::Last>,
    maker: Option<Box<Maker>>,
    /// The units whose code is being made.
    awaited: Vec<Awaited>,
    /// Whether there can't be any machine code here.
    is_off: bool,
    /// How many units there have been.
    count: u32,
}

impl Default for Engine {
    fn default() -> Engine {
        Engine {
            stack: ptr::null_mut(),
            stack_end: ptr::null_mut(),
            lowest: 0,
            wrong: 0,
            returned: false,
            lent: false,
            fault: None,
            panic: None,
            watching: 0,
            last: None,
            maker: None,
            awaited: Vec::new(),
            is_off: warm() == NEVER,
            count: 0,
        }
    }
}

impl Engine {
    /// Has to be told whenever the registers are somewhere else.
    pub fn stack_moved(&mut self, stack: &mut [Value]) {
        let Range { start, end } = stack.as_mut_ptr_range();
        (self.stack, self.stack_end) = (start, end);
    }

    /// Notes where the machine's own stack is as a program starts.
    pub fn begins_at(&mut self, address: usize) {
        self.lowest = address.saturating_sub(STACK);
    }

    /// Notes that registers of a call in progress have been changed.
    pub fn lends(&mut self) {
        self.lent = true;
    }

    #[inline(always)]
    pub fn is_watching(&self) -> bool {
        self.watching > 0
    }
}

/// How a call of machine code has ended.
enum Ended {
    Returned(Value),
    GaveUp,
    Failed(Box<Fault>),
}

impl Machine {
    /// Looks into the call on top, which has become warm: it is where a loop begins again, or
    /// where the call itself begins if it `is_start`.
    #[cold]
    #[inline(never)]
    pub(super) fn heated(&mut self, is_start: bool, watches: bool) -> Heated {
        let Some(frame) = self.frames.last() else { return Heated::GoOn };
        let (function, at) = (frame.function, frame.next() as u32);
        let own = &function.chunk.own_code;
        if self.code.is_off {
            own.left.set(NEVER);
            return Heated::GoOn;
        }
        if !self.code.awaited.is_empty() {
            self.take_finished();
        }
        let stage = own.stage(at, is_start);
        match stage {
            Stage::Ready(entry) => return self.run_unit(entry),
            Stage::Watched(0) => {
                self.make_unit(function, at, is_start);
                // It may have been made at once.
                self.take_finished();
                if let Stage::Ready(entry) = own.stage(at, is_start) {
                    return self.run_unit(entry);
                }
            }
            Stage::Watched(left) => {
                own.change(at, is_start, |unit| unit.stage = Stage::Watched(left - 1));
                self.code.watching = SPAN;
                if !watches {
                    return Heated::Switch;
                }
            }
            Stage::Awaited => own.left.set(GLANCE),
            Stage::Refused if own.is_hopeless() => own.left.set(NEVER),
            // There may be another loop.
            Stage::Refused => own.left.set(warm()),
        }
        Heated::GoOn
    }

    /// Runs machine code for the call on top.
    fn run_unit(&mut self, entry: Entry) -> Heated {
        match self.enter_code(entry) {
            Ended::Returned(value) => Heated::Returned(value),
            Ended::Failed(fault) => Heated::Failed(fault),
            Ended::GaveUp => {
                if cfg!(debug_assertions) {
                    self.tell_why();
                }
                self.learn();
                if self.code.is_watching() { Heated::Switch } else { Heated::Moved }
            }
        }
    }

    fn enter_code(&mut self, entry: Entry) -> Ended {
        // SAFETY: something is running, and its registers are there.
        let answer = unsafe {
            let frame: *mut Frame = self.frames.top();
            let base = self.stack.as_mut_ptr().add((*frame).base);
            entry(self, base, frame)
        };
        match answer.kind {
            GAVE_UP => Ended::GaveUp,
            FAILED => {
                if let Some(panic) = self.code.panic.take() {
                    std::panic::resume_unwind(panic);
                }
                Ended::Failed(self.code.fault.take().expect("something has failed"))
            }
            // SAFETY: it is a value in two halves.
            _ => Ended::Returned(unsafe { std::mem::transmute::<Answer, Value>(answer) }),
        }
    }

    /// Writes why machine code gave up, for whoever works on it.
    fn tell_why(&self) {
        static WANTED: OnceLock<bool> = OnceLock::new();
        if !*WANTED.get_or_init(|| std::env::var_os("GHOST_TELL_WHY").is_some()) {
            return;
        }
        let Some(frame) = self.frames.last() else { return };
        let chunk = &frame.function.chunk;
        let name = chunk.name.map_or("a file", |name| self.names.text(name));
        let at = frame.next();
        eprintln!("{} gave up in {name} at {at} {:?}", self.code.wrong, chunk.code[at]);
    }

    /// Sees to it that a unit which was wrong too often is made again.
    fn learn(&mut self) {
        let number = std::mem::take(&mut self.code.wrong);
        if number == 0 {
            return;
        }
        // The call that gave up is on top.
        let Some(frame) = self.frames.last() else { return };
        let own = &frame.function.chunk.own_code;
        let mut units = own.units.borrow_mut();
        let Some(unit) = units.iter_mut().find(|unit| unit.number == number) else { return };
        unit.given_up += 1;
        // There is something to see now.
        self.code.watching = self.code.watching.max(SPAN / 16);
        if unit.given_up >= PATIENCE << unit.times && unit.times < MOST_TIMES {
            unit.stage = Stage::Watched(LOOKS / 4);
            if unit.is_start {
                own.entry.set(help::interpret);
            }
        }
    }

    /// Makes machine code for the call on top, or sees that there can't be any.
    fn make_unit(&mut self, function: Gc<Function>, at: u32, is_start: bool) {
        let own = &function.chunk.own_code;
        self.code.count += 1;
        let number = self.code.count;
        let kinds = own.change(at, is_start, |unit| std::mem::take(&mut unit.kinds));
        let mut maker = match self.code.maker.take() {
            Some(maker) => maker,
            None => match Maker::new(self) {
                Some(maker) => Box::new(maker),
                None => {
                    self.code.is_off = true;
                    return;
                }
            },
        };
        let wish = make::Wish { function, at, is_start, number, kinds };
        let made = maker.make(self, wish);
        if cfg!(debug_assertions) && std::env::var_os("GHOST_TELL_WHY").is_some() {
            let name = function.chunk.name.map_or("a file", |name| self.names.text(name));
            let has = if made.is_some() { "made" } else { "refused" };
            eprintln!("{has} {number} of {name} at {at} {:?}", function.chunk.code[at as usize]);
        }
        self.code.maker = Some(maker);
        if made.is_some() {
            let chunk = function.chunk.clone();
            self.code.awaited.push(Awaited { number, chunk, at, is_start });
        }
        own.change(at, is_start, |unit| {
            unit.number = number;
            unit.times += 1;
            unit.given_up = 0;
            match made {
                Some(made) => {
                    unit.stage = Stage::Awaited;
                    unit.kinds = made.kinds;
                    own.known.borrow_mut().extend(made.known);
                    own.chunks.borrow_mut().extend(made.chunks);
                }
                None => unit.stage = Stage::Refused,
            }
        });
    }

    /// Puts code that is finished where it is wanted.
    fn take_finished(&mut self) {
        while let Some((number, entry)) = self.code.maker.as_mut().and_then(|it| it.take()) {
            let place = self.code.awaited.iter().position(|unit| unit.number == number);
            let Some(place) = place else { continue };
            let Awaited { chunk, at, is_start, .. } = self.code.awaited.swap_remove(place);
            let own = &chunk.own_code;
            let mut units = own.units.borrow_mut();
            // The program may have changed since, which has made it forget its units.
            let Some(unit) = units.iter_mut().find(|unit| unit.number == number) else { continue };
            debug_assert!((unit.at, unit.is_start) == (at, is_start));
            unit.stage = entry.map_or(Stage::Refused, Stage::Ready);
            if let Some(entry) = entry
                && is_start
            {
                own.entry.set(entry);
            }
        }
        if self.code.maker.as_ref().is_some_and(|maker| maker.is_refused) {
            self.code.is_off = true;
        }
    }

    /// Runs the call on top, which has just begun, until it has returned, and answers its value.
    pub(super) fn run_new(&mut self, floor: usize) -> Outcome {
        let Some(frame) = self.frames.last() else { return self.run(floor) };
        let own = &frame.function.chunk.own_code;
        if !own.is_warm() {
            return self.run(floor);
        }
        let entry = own.entry.get();
        if entry as usize != help::interpret as *const () as usize {
            return match self.enter_code(entry) {
                Ended::Returned(value) => {
                    self.frames.pop();
                    Ok(value)
                }
                Ended::Failed(fault) => self.run_from(floor, Some(fault)),
                Ended::GaveUp => {
                    self.learn();
                    self.run(floor)
                }
            };
        }
        match self.heated(true, false) {
            Heated::Returned(value) => {
                self.frames.pop();
                Ok(value)
            }
            Heated::Failed(fault) => self.run_from(floor, Some(fault)),
            Heated::GoOn | Heated::Moved | Heated::Switch => self.run(floor),
        }
    }
}

impl Own {
    /// How far it has got with one place.
    fn stage(&self, at: u32, is_start: bool) -> Stage {
        let mut units = self.units.borrow_mut();
        if let Some(unit) = units.iter().find(|unit| (unit.at, unit.is_start) == (at, is_start)) {
            return unit.stage;
        }
        let stage = Stage::Watched(if warm() == 1 { 1 } else { LOOKS });
        let (number, times, given_up, kinds) = (0, 0, 0, Vec::new());
        units.push(Unit { at, is_start, stage, number, times, given_up, kinds });
        stage
    }

    fn change<T>(&self, at: u32, is_start: bool, change: impl FnOnce(&mut Unit) -> T) -> T {
        let mut units = self.units.borrow_mut();
        let unit = units.iter_mut().find(|unit| (unit.at, unit.is_start) == (at, is_start));
        change(unit.expect("it was asked for before"))
    }

    /// Whether there is nothing in it that machine code could be made for.
    fn is_hopeless(&self) -> bool {
        self.units.borrow().iter().all(|unit| matches!(unit.stage, Stage::Refused))
    }
}
