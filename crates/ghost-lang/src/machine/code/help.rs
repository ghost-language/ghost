//! What machine code calls for all that it doesn't do itself.
//!
//! Each of these finds the call that is running on top of the machine's frames, with
//! everything it still uses in its registers.

use super::super::class::Called;
use super::super::frames::Frame;
use super::super::types::{Place, fits};
use super::super::{Flow, Machine, compare, stack_address};
use super::{Answer, FAILED, GAVE_UP, code_fn};
use crate::bytecode::{NO_REGISTER, Op, Reg};
use crate::class::Class;
use crate::fault::Fault;
use crate::host::{HostMethod, HostObject};
use crate::library::{Args, Method};
use crate::map::Key;
use crate::ops;
use crate::tree::BinaryOp;
use crate::value::{Gc, Instance, List, Map, Native, Outcome, Str, Value};
use std::mem::MaybeUninit;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The bit for the kind of a value, which is the number that Rust gives it.
pub(super) fn kind_of(value: Value) -> u32 {
    // SAFETY: that number comes first in it.
    1 << unsafe { *(&raw const value).cast::<u64>() }
}

/// How an instruction has gone that machine code left to one of these.
enum Went {
    Well,
    /// Something began that the interpreter has to go on with.
    Off,
    Wrong(Box<Fault>),
    /// It is something that it called which has failed, and still is in progress.
    WrongInside,
}

impl From<Outcome<()>> for Went {
    fn from(outcome: Outcome<()>) -> Went {
        match outcome {
            Ok(()) => Went::Well,
            Err(fault) => Went::Wrong(fault),
        }
    }
}

/// Runs some of the interpreter for machine code, through which no panic can go.
///
/// # Safety
///
/// The machine has to be the one that runs the code that calls this.
unsafe fn shielded<T>(machine: *mut Machine, failed: T, work: impl FnOnce(&mut Machine) -> T) -> T {
    // SAFETY: machine code keeps nothing that points into it but what stays where it is.
    let machine = unsafe { &mut *machine };
    match catch_unwind(AssertUnwindSafe(|| work(machine))) {
        Ok(answer) => answer,
        Err(panic) => {
            machine.code.panic = Some(panic);
            failed
        }
    }
}

const FAILURE: Answer = Answer { kind: FAILED, payload: MaybeUninit::uninit() };
const PAUSE: Answer = Answer { kind: GAVE_UP, payload: MaybeUninit::uninit() };

code_fn! {
    /// Interprets a call that has begun. This is what machine code calls where there is none.
    unsafe fn interpret(machine: *mut Machine, _base: *mut Value, _frame: *mut Frame) -> Answer {
        // SAFETY: up to whoever made the code.
        unsafe {
            shielded(machine, FAILURE, |machine| {
                let floor = machine.frames.len() - 1;
                machine.begin_top();
                if stack_address() < machine.code.lowest {
                    return PAUSE;
                }
                machine.interpret_top(floor)
            })
        }
    }
}

code_fn! {
    /// Does what an instruction does. Answers nought if the program can go on after it.
    unsafe fn slow(machine: *mut Machine, at: *const Op) -> i64 {
        // SAFETY: as above.
        unsafe {
            shielded(machine, FAILED, |machine| {
                machine.code.lent = false;
                let has_site = matches!(*at.add(1), Op::Site(_));
                machine.frames.top().pc = at.add(1 + usize::from(has_site));
                match machine.do_slowly(at) {
                    Went::Well if machine.code.lent => GAVE_UP,
                    Went::Well => 0,
                    Went::Off => GAVE_UP,
                    Went::WrongInside => FAILED,
                    Went::Wrong(fault) => {
                        machine.frames.top().pc = at.add(1);
                        machine.code.fault = Some(fault);
                        FAILED
                    }
                }
            })
        }
    }
}

/// Puts the answer of something written in Rust where the call was, and in halves.
///
/// # Safety
///
/// The instruction has to be one of the call on top, and to have a site.
unsafe fn answered(machine: &mut Machine, at: *const Op, first: i64, outcome: Outcome) -> Answer {
    match outcome {
        Ok(value) if machine.code.lent => {
            machine.set(first as Reg, value);
            PAUSE
        }
        Ok(value) => in_halves(value),
        Err(fault) => {
            // SAFETY: up to the caller.
            unsafe { machine.frames.top().pc = at.add(1) };
            machine.code.fault = Some(fault);
            FAILURE
        }
    }
}

code_fn! {
    /// Calls a method of a list, or of anything else that is one pointer. Its arguments are in the
    /// registers after the first, and as many as it takes.
    unsafe fn method(
        machine: *mut Machine,
        method: *const Method<Gc<List>>,
        object: *const List,
        at: *const Op,
        first: i64,
        count: i64
    ) -> Answer {
        // SAFETY: as above, and the method is for objects like this one.
        unsafe {
            shielded(machine, FAILURE, |machine| {
                machine.code.lent = false;
                machine.frames.top().pc = at.add(2);
                let object = std::mem::transmute::<*const List, Gc<List>>(object);
                let start = machine.base() + first as usize + 1;
                let args = Args { name: (*method).name, start, count: count as usize };
                let held = machine.held.len();
                let outcome = ((*method).run)(machine, object, args);
                machine.held.truncate(held);
                answered(machine, at, first, outcome)
            })
        }
    }
}

code_fn! {
    /// Calls a method of a number, which is in the first register and its arguments after it.
    unsafe fn number_method(
        machine: *mut Machine,
        method: *const Method<Value>,
        at: *const Op,
        first: i64,
        count: i64
    ) -> Answer {
        // SAFETY: as above.
        unsafe {
            shielded(machine, FAILURE, |machine| {
                machine.code.lent = false;
                machine.frames.top().pc = at.add(2);
                let start = machine.base() + first as usize + 1;
                let args = Args { name: (*method).name, start, count: count as usize };
                let outcome = ((*method).run)(machine, machine.get(first as Reg), args);
                answered(machine, at, first, outcome)
            })
        }
    }
}

code_fn! {
    /// Calls a method of an instance of the host's.
    unsafe fn host_method(
        machine: *mut Machine,
        method: *const HostMethod,
        object: Gc<HostObject>,
        at: *const Op,
        first: i64,
        count: i64
    ) -> Answer {
        // SAFETY: as above.
        unsafe {
            shielded(machine, FAILURE, |machine| {
                machine.code.lent = false;
                machine.frames.top().pc = at.add(2);
                let start = machine.base() + first as usize + 1;
                let outcome = machine.call_host_method(object, &*method, start, count as usize);
                answered(machine, at, first, outcome)
            })
        }
    }
}

code_fn! {
    /// Calls a function of a module.
    unsafe fn native(
        machine: *mut Machine,
        native: *const Native,
        at: *const Op,
        first: i64,
        count: i64
    ) -> Answer {
        // SAFETY: as above.
        unsafe {
            shielded(machine, FAILURE, |machine| {
                machine.code.lent = false;
                machine.frames.top().pc = at.add(2);
                let start = machine.base() + first as usize + 1;
                let native = &*native;
                let args = Args { name: native.name, start, count: count as usize };
                let outcome = machine.call_rust(native, args);
                answered(machine, at, first, outcome)
            })
        }
    }
}

code_fn! {
    /// Puts one string behind another. Answers with nothing if that is too long.
    unsafe fn join(machine: *mut Machine, left: Gc<Str>, right: Gc<Str>) -> Option<Gc<Str>> {
        if left.len() + right.len() > ops::MAX_TEXT {
            return None;
        }
        // SAFETY: as above.
        match unsafe { (*machine).heap.joined(left, &right) } {
            Value::String(joined) => Some(joined),
            _ => None,
        }
    }
}

code_fn! {
    /// An integer as a string.
    unsafe fn digits(machine: *mut Machine, number: i64) -> Option<Gc<Str>> {
        // SAFETY: as above.
        let machine = unsafe { &mut *machine };
        machine.scratch.clear();
        crate::display::integer(&mut machine.scratch, number);
        match machine.heap.string(machine.scratch.as_str()) {
            Value::String(made) => Some(made),
            _ => None,
        }
    }
}

code_fn! {
    /// How many characters a string has.
    unsafe fn length(text: Gc<Str>) -> i64 { text.length() as i64 }
}

code_fn! {
    /// `map[key]`, for a key that is an integer or a string.
    unsafe fn look_up(map: Gc<Map>, kind: i64, payload: i64) -> Answer {
        // SAFETY: it is a value in two halves.
        let key = unsafe { std::mem::transmute::<Answer, Value>(Answer { kind, payload: MaybeUninit::new(payload) }) };
        in_halves(Key::new(key).and_then(|key| map.get(key)).unwrap_or(Value::Null))
    }
}

code_fn! {
    /// `map[key] = value`, for a key that is an integer or a string.
    unsafe fn set_entry(
        machine: *mut Machine,
        map: Gc<Map>,
        key_kind: i64,
        key: i64,
        kind: i64,
        payload: i64
    ) {
        // SAFETY: as above, and they are values in two halves.
        let (machine, key, value) = unsafe {
            let halves = [(key_kind, key), (kind, payload)];
            let [key, value] = halves.map(|(kind, half)| {
                std::mem::transmute::<Answer, Value>(Answer { kind, payload: MaybeUninit::new(half) })
            });
            (&mut *machine, key, value)
        };
        if let Some(key) = Key::new(key) {
            map.set(&mut machine.heap, key, value);
        }
    }
}

code_fn! {
    /// `number.clamp()` for three numbers of any kind. Pauses if there is something to report.
    unsafe fn clamp(
        kind: i64,
        number: i64,
        low_kind: i64,
        low: i64,
        high_kind: i64,
        high: i64
    ) -> Answer {
        // SAFETY: they are values in two halves.
        let [number, low, high] = [(kind, number), (low_kind, low), (high_kind, high)].map(|(kind, half)| unsafe {
            std::mem::transmute::<Answer, Value>(Answer { kind, payload: MaybeUninit::new(half) })
        });
        ops::clamp(number, low, high, "number.clamp()").map_or(PAUSE, in_halves)
    }
}

code_fn! {
    /// Says that enough has been allocated to look for what nobody uses.
    unsafe fn ask(machine: *mut Machine) {
        // SAFETY: as above.
        unsafe { (*machine).heap.ask() };
    }
}

code_fn! {
    /// Whether a comparison takes the jump after it, or something fits its type.
    unsafe fn test(machine: *mut Machine, at: *const Op) -> i64 {
        // SAFETY: as above.
        unsafe {
            shielded(machine, FAILED, |machine| match machine.holds(at) {
                Ok(holds) => holds.into(),
                Err(fault) => {
                    machine.frames.top().pc = at.add(1);
                    machine.code.fault = Some(fault);
                    FAILED
                }
            })
        }
    }
}

code_fn! {
    /// Sees to whatever the machine was signalled for. Answers whether the program has to stop.
    unsafe fn attend(machine: *mut Machine) -> i64 {
        // SAFETY: as above.
        unsafe { shielded(machine, FAILED, |machine| machine.attend().into()) }
    }
}

code_fn! {
    /// Tells the heap of a value that is about to be overwritten.
    unsafe fn lose(machine: *mut Machine, kind: i64, payload: i64) {
        // SAFETY: as above, and it is a value in two halves.
        unsafe {
            let value = std::mem::transmute::<Answer, Value>(Answer { kind, payload: MaybeUninit::new(payload) });
            shielded(machine, (), |machine| machine.heap.lose(value));
        }
    }
}

code_fn! {
    /// Makes an instance of a class, before anything sets it up.
    unsafe fn instance(machine: *mut Machine, class: Gc<Class>) -> Gc<Instance> {
        // SAFETY: as above.
        unsafe { (*machine).heap.instance(class) }
    }
}

code_fn! {
    /// `math.sin()` and others like it.
    unsafe fn sin(x: f64) -> f64 { x.sin() }
}

code_fn! {
    unsafe fn cos(x: f64) -> f64 { x.cos() }
}

code_fn! {
    unsafe fn remainder(a: f64, b: f64) -> f64 { a % b }
}

impl Machine {
    /// Makes the registers of the call on top what they are when one begins, but for its
    /// arguments.
    fn begin_top(&mut self) {
        let Some(frame) = self.frames.last_mut() else { return };
        let chunk = &*frame.function.chunk;
        frame.pc = chunk.code.as_ptr();
        let first = 1 + chunk.parameters + usize::from(chunk.rest);
        self.stack[frame.base + first..frame.base + chunk.registers].fill(Value::Unset);
    }

    /// Runs the call on top until it has returned. Whatever fails is left in progress.
    fn interpret_top(&mut self, floor: usize) -> Answer {
        let is_warm = self.frames.last().is_some_and(|top| top.function.chunk.own_code.is_warm());
        if is_warm {
            match self.heated(true, false) {
                super::Heated::Returned(value) => return in_halves(value),
                super::Heated::Failed(fault) => {
                    self.code.fault = Some(fault);
                    return FAILURE;
                }
                _ => {}
            }
        }
        loop {
            let flow = match self.code.is_watching() {
                true => self.go_on::<true>(floor),
                false => self.go_on::<false>(floor),
            };
            match flow {
                Flow::Done(value) => return in_halves(value),
                Flow::Switch => {}
                Flow::Failed(fault) => {
                    self.code.fault = Some(fault);
                    return FAILURE;
                }
            }
        }
    }

    /// Runs the calls that have just begun above a number of others, the last first, and
    /// answers with what the last to run gives.
    fn finish_new(&mut self, depth: usize) -> Result<Value, Went> {
        let mut last = Value::Null;
        while self.frames.len() > depth {
            if stack_address() < self.code.lowest {
                return Err(Went::Off);
            }
            let place = self.frames.len() - 1;
            // SAFETY: there is such a call, and its registers are there.
            let answer = unsafe {
                let frame: *mut Frame = self.frames.top();
                let base = self.stack.as_mut_ptr().add((*frame).base);
                let function = (*frame).function;
                let entry = function.chunk.own_code.entry.get();
                entry(self, base, frame)
            };
            match answer.kind {
                GAVE_UP => return Err(Went::Off),
                FAILED => return Err(Went::WrongInside),
                // SAFETY: it is a value in two halves.
                _ => last = unsafe { std::mem::transmute::<Answer, Value>(answer) },
            }
            self.frames.truncate(place);
        }
        Ok(last)
    }

    /// Runs a call that has just begun, if there is one, and puts its answer in a register.
    fn finish_into(&mut self, to: Reg, depth: usize) -> Went {
        if self.frames.len() > depth {
            match self.finish_new(depth) {
                Ok(value) => self.set(to, value),
                Err(went) => return went,
            }
        }
        Went::Well
    }

    /// Calls what is in a register.
    fn call_slowly(&mut self, first: Reg, count: usize) -> Went {
        if let Value::Function(callee) = self.get(first) {
            let start = self.base() + first as usize;
            return self.enter_slowly::<false>(callee, start, first, count);
        }
        self.call_native(first, count).into()
    }

    fn enter_slowly<const METHOD: bool>(
        &mut self,
        callee: Gc<crate::value::Function>,
        start: usize,
        first: Reg,
        count: usize,
    ) -> Went {
        let depth = self.frames.len();
        match self.enter::<METHOD>(callee, start, count) {
            Ok(()) => self.finish_into(first, depth),
            Err(fault) => Went::Wrong(fault),
        }
    }

    fn call_found(&mut self, called: Outcome<Called>, first: Reg, count: usize) -> Went {
        match called {
            Ok(Called::Done) => Went::Well,
            Ok(Called::Function) => self.call_slowly(first, count),
            Ok(Called::Method(method)) => {
                let start = self.base() + first as usize;
                self.enter_slowly::<true>(method, start, first, count)
            }
            Err(fault) => Went::Wrong(fault),
        }
    }

    /// # Safety
    ///
    /// It has to be an instruction of the call on top.
    unsafe fn do_slowly(&mut self, at: *const Op) -> Went {
        let depth = self.frames.len();
        let function = self.frames[depth - 1].function;
        let chunk = &*function.chunk;
        // SAFETY: up to the caller, and the verifier checked what follows.
        let (op, next) = unsafe { (*at, *at.add(1)) };
        let site = || match next {
            Op::Site(index) => &chunk.sites[index as usize],
            _ => unreachable!("the verifier checked"),
        };
        let base = self.base();
        let place = |register: Reg| base + register as usize;
        macro_rules! operate {
            ($operator:ident, $to:expr, $a:expr, $b:expr) => {{
                let (left, right) = (self.stack[place($a)], $b);
                // SAFETY: both are places with a value.
                unsafe { self.operate(BinaryOp::$operator, $to, &left, &right) }.into()
            }};
        }
        macro_rules! register {
            ($register:expr) => {
                self.stack[place($register)]
            };
        }
        // Goes on with an accessor if one has begun.
        macro_rules! finish {
            ($began:expr, $to:expr) => {
                match $began {
                    Ok(false) => Went::Well,
                    Ok(true) => self.finish_into($to, depth),
                    Err(fault) => Went::Wrong(fault),
                }
            };
        }
        macro_rules! drop_answer {
            ($began:expr) => {
                match $began {
                    Ok(false) => Went::Well,
                    Ok(true) => match self.finish_new(depth) {
                        Ok(_) => Went::Well,
                        Err(went) => went,
                    },
                    Err(fault) => Went::Wrong(fault),
                }
            };
        }
        match op {
            Op::Function(to, index) => {
                self.make_function(to, index);
                Went::Well
            }
            Op::Template(to, first, count) => self.template(to, first, count).into(),
            Op::NewCell(to) => {
                self.share(to, Value::Unset);
                Went::Well
            }
            Op::Share(to) => {
                self.share(to, self.get(to));
                Went::Well
            }
            Op::Renew(to) => {
                self.share(to, super::super::cell(self.get(to)).get());
                Went::Well
            }
            Op::Add(to, a, b) => operate!(Add, to, a, register!(b)),
            Op::Subtract(to, a, b) => operate!(Subtract, to, a, register!(b)),
            Op::Multiply(to, a, b) => operate!(Multiply, to, a, register!(b)),
            Op::Divide(to, a, b) => operate!(Divide, to, a, register!(b)),
            Op::Remainder(to, a, b) => operate!(Remainder, to, a, register!(b)),
            Op::AddK(to, a, b) => operate!(Add, to, a, chunk.constants[b as usize]),
            Op::SubtractK(to, a, b) => operate!(Subtract, to, a, chunk.constants[b as usize]),
            Op::MultiplyK(to, a, b) => operate!(Multiply, to, a, chunk.constants[b as usize]),
            Op::DivideK(to, a, b) => operate!(Divide, to, a, chunk.constants[b as usize]),
            Op::RemainderK(to, a, b) => operate!(Remainder, to, a, chunk.constants[b as usize]),
            Op::Range(to, a, b) => self.range(to, a, b, ops::range).into(),
            Op::RangeBelow(to, a, b) => self.range(to, a, b, ops::range_below).into(),
            Op::Negate(to, from) => self.negate(to, from).into(),
            Op::Step(register, increase) => self.step(register, increase).into(),
            Op::List(to, first, count) => {
                self.make_list(to, first, count);
                Went::Well
            }
            Op::Append(to, first, count) => {
                self.append(to, first, count);
                Went::Well
            }
            Op::Children(to, first, count) => self.add_children(to, first, count).into(),
            Op::Tag(callee, index) => {
                let plan = &chunk.tags[index as usize];
                match self.get(callee) {
                    Value::Function(f) if plan.is_known(&f.chunk) => Went::Well,
                    _ => self.check_tag(callee, plan).into(),
                }
            }
            Op::Page(first, index) => self.make_page(first, &chunk.pages[index as usize]).into(),
            Op::Spread(to, from) => self.spread(to, from).into(),
            Op::Map(to) => {
                self.make_map(to);
                Went::Well
            }
            Op::SetEntry(to, key, value) => self.set_entry(to, key, value).into(),
            Op::Record(to, _, index) => {
                self.make_record(to, &chunk.records[index as usize]);
                Went::Well
            }
            Op::GetIndex(to, object, index) => self.get_index(to, object, index).into(),
            Op::SetIndex(object, index, value) => self.set_index(object, index, value).into(),
            Op::GetProperty(to, object) => finish!(self.get_property(to, object, site()), to),
            Op::SetProperty(object, value) | Op::InitProperty(object, value) => {
                let is_first = matches!(op, Op::InitProperty(..));
                drop_answer!(self.set_property(object, value, site(), is_first))
            }
            Op::GetSuper(to, object) => finish!(self.get_super(to, object, site()), to),
            Op::SetSuper(object, value) => drop_answer!(self.set_super(object, value, site())),
            Op::Super(object) => self.check_super(object).into(),
            Op::Unpack(first, from, count) => self.unpack(first, from, count).into(),
            Op::RestOfList(to, from, count) => {
                self.rest_of_list(to, from, count);
                Went::Well
            }
            Op::RestOfMap(to, from, count) => self.rest_of_map(to, from, count).into(),
            Op::ExpectMap(register) => self.expect_map(register).into(),
            Op::Walk(place, from) => self.walk(place, from).into(),
            Op::WalkRange(place, first, last) => {
                self.walk_range(place, first, last, ops::range).into()
            }
            Op::WalkRangeBelow(place, first, last) => {
                self.walk_range(place, first, last, ops::range_below).into()
            }
            Op::Call(first, count) => self.call_slowly(first, count.into()),
            Op::CallSpread(first) => {
                let count = self.spread_arguments(first);
                self.call_slowly(first, count)
            }
            Op::CallMethod(first, count) => {
                let called = self.call_method(first, count.into(), site());
                self.call_found(called, first, count.into())
            }
            Op::CallMethodSpread(first) => {
                let count = self.spread_arguments(first);
                let called = self.call_method(first, count, site());
                self.call_found(called, first, count)
            }
            Op::CallSuper(first, count) => {
                let called = self.find_super(first, count.into(), site());
                self.call_found(called, first, count.into())
            }
            Op::CallSuperSpread(first) => {
                let count = self.spread_arguments(first);
                let called = self.find_super(first, count, site());
                self.call_found(called, first, count)
            }
            Op::New(to, first, _) | Op::NewSpread(to, first) => {
                let count = match op {
                    Op::New(_, _, count) => count as usize,
                    _ => self.spread_arguments(first),
                };
                drop_answer!(self.construct(to, first, count).map(|()| self.frames.len() > depth))
            }
            _ => unreachable!("machine code does it, or leaves it to the interpreter"),
        }
    }

    /// Whether a comparison takes the jump after it, or a value is of a type.
    ///
    /// # Safety
    ///
    /// It has to be an instruction of the call on top.
    unsafe fn holds(&mut self, at: *const Op) -> Outcome<bool> {
        let function = self.frames[self.frames.len() - 1].function;
        let chunk = &*function.chunk;
        // SAFETY: up to the caller.
        let op = unsafe { *at };
        let (operator, a, b, wanted) = match op {
            Op::JumpEqual(a, b, wanted) => (BinaryOp::Equal, a, self.get(b), wanted),
            Op::JumpNotEqual(a, b, wanted) => (BinaryOp::NotEqual, a, self.get(b), !wanted),
            Op::JumpLess(a, b, wanted) => (BinaryOp::Less, a, self.get(b), wanted),
            Op::JumpLessEqual(a, b, wanted) => (BinaryOp::LessEqual, a, self.get(b), wanted),
            Op::JumpGreater(a, b, wanted) => (BinaryOp::Greater, a, self.get(b), wanted),
            Op::JumpGreaterEqual(a, b, wanted) => (BinaryOp::GreaterEqual, a, self.get(b), wanted),
            Op::JumpEqualK(a, b, wanted) => {
                (BinaryOp::Equal, a, chunk.constants[b as usize], wanted)
            }
            Op::JumpLessK(a, b, wanted) => (BinaryOp::Less, a, chunk.constants[b as usize], wanted),
            Op::JumpLessEqualK(a, b, wanted) => {
                (BinaryOp::LessEqual, a, chunk.constants[b as usize], wanted)
            }
            Op::JumpGreaterK(a, b, wanted) => {
                (BinaryOp::Greater, a, chunk.constants[b as usize], wanted)
            }
            Op::JumpGreaterEqualK(a, b, wanted) => {
                (BinaryOp::GreaterEqual, a, chunk.constants[b as usize], wanted)
            }
            Op::JumpIs(a, b, wanted) => {
                return Ok(self.is_a(self.get(a), self.get(b))? == wanted);
            }
            Op::JumpSame(a, b) => return Ok(ops::same(self.get(a), self.get(b))),
            Op::Next(place, value, key) => {
                debug_assert!(key == NO_REGISTER || key != value);
                return Ok(self.next(place, value, key));
            }
            Op::ExpectType(register, plan) | Op::ReturnType(register, plan) => {
                return Ok(fits(
                    Place::of(&function),
                    &chunk.types[plan as usize],
                    self.get(register),
                ));
            }
            Op::ExpectAll(register, plan) => return Ok(self.are_fit(register, plan)),
            _ => unreachable!("nothing else is a question"),
        };
        let left = self.get(a);
        // SAFETY: both are places with a value.
        Ok(unsafe { compare(operator, &left, &b) }? == wanted)
    }
}

fn in_halves(value: Value) -> Answer {
    // SAFETY: a value is two of these, and the second may have nothing in it.
    unsafe { std::mem::transmute::<Value, Answer>(value) }
}
