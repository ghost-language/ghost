//! What the interpreter sees while it watches a chunk.

use super::Machine;
use super::help::kind_of;
use crate::bytecode::{Chunk, Op, Reg};
use crate::class::Class;
use crate::heap::Marker;
use crate::value::{Function, Gc, Kinds, Value};

/// How many classes are told apart at one place.
const MOST: usize = 4;

/// That an instruction has run. The other bits are the kinds that it gave.
pub(super) const RAN: u32 = 1 << 31;

/// What has been seen of one chunk.
pub(super) struct Seen {
    /// For each instruction, the kinds that it gave and whether it ran.
    pub gave: Vec<u32>,
    /// The kinds of what it was used on, and of what else it takes.
    pub on: Vec<u32>,
    pub by: Vec<u32>,
    /// The kinds of the first registers when a call began.
    pub given: Vec<u32>,
    /// What it was used on, for each instruction that looks it up.
    pub met: Vec<(u32, Met)>,
}

/// One thing that an instruction was used on.
#[derive(Clone, Copy)]
pub(super) struct Met {
    /// The class of an instance, of a program's or of the host's, the class, the module or the function itself.
    pub what: Value,
    /// Whether it was an instance.
    pub is_instance: bool,
    /// Where the field is.
    pub place: Option<u32>,
    /// The same if it has a type, and the kinds that can be in it.
    pub typed: Option<(u32, Kinds)>,
    /// The method that is called, or the getter that is read.
    pub method: Option<Gc<Function>>,
}

impl Seen {
    fn new(chunk: &Chunk) -> Seen {
        let nothing = vec![0; chunk.code.len()];
        let given = vec![0; 1 + chunk.parameters + usize::from(chunk.rest)];
        Seen { gave: nothing.clone(), on: nothing.clone(), by: nothing, given, met: Vec::new() }
    }

    pub fn trace(&self, marker: &mut Marker) {
        for (_, met) in &self.met {
            marker.value(met.what);
            marker.mark_all(&met.method);
        }
    }

    /// Everything that an instruction has been used on, or nothing if that was too much.
    pub fn met(&self, at: u32) -> Vec<Met> {
        let found: Vec<_> = self.met.iter().filter(|met| met.0 == at).map(|met| met.1).collect();
        if found.len() > MOST { Vec::new() } else { found }
    }
}

/// The last instruction that was watched, whose outcome is only seen at the next.
pub(super) struct Last {
    depth: usize,
    chunk: *const Chunk,
    at: u32,
    on: Option<Value>,
}

/// The register that an instruction puts something in, if it says too little about its kind.
pub(super) fn result(op: Op) -> Option<Reg> {
    Some(match op {
        Op::GetGlobal(to, _)
        | Op::PeekGlobal(to, _)
        | Op::GetCell(to, _)
        | Op::GetUpvalue(to, _)
        | Op::Add(to, ..)
        | Op::Subtract(to, ..)
        | Op::Multiply(to, ..)
        | Op::Divide(to, ..)
        | Op::Remainder(to, ..)
        | Op::AddK(to, ..)
        | Op::SubtractK(to, ..)
        | Op::MultiplyK(to, ..)
        | Op::DivideK(to, ..)
        | Op::RemainderK(to, ..)
        | Op::GetIndex(to, ..)
        | Op::GetProperty(to, _)
        | Op::GetSuper(to, _)
        | Op::Next(_, to, _)
        | Op::Call(to, _)
        | Op::CallSpread(to)
        | Op::CallMethod(to, _)
        | Op::CallMethodSpread(to)
        | Op::CallSuper(to, _)
        | Op::CallSuperSpread(to) => to,
        _ => return None,
    })
}

/// The register that holds what an instruction is used on.
fn object(op: Op) -> Option<Reg> {
    Some(match op {
        Op::GetProperty(_, object)
        | Op::SetProperty(object, _)
        | Op::InitProperty(object, _)
        | Op::Call(object, _)
        | Op::CallMethod(object, _)
        | Op::New(_, object, _)
        | Op::Walk(_, object)
        | Op::JumpIs(object, ..)
        | Op::Next(object, ..) => object,
        _ => return None,
    })
}

/// The registers with the values that an instruction takes, where their kinds matter.
fn operands(op: Op) -> [Option<Reg>; 2] {
    match op {
        Op::Add(_, a, b)
        | Op::Subtract(_, a, b)
        | Op::Multiply(_, a, b)
        | Op::Divide(_, a, b)
        | Op::Remainder(_, a, b)
        | Op::JumpEqual(a, b, _)
        | Op::JumpNotEqual(a, b, _)
        | Op::JumpLess(a, b, _)
        | Op::JumpLessEqual(a, b, _)
        | Op::JumpGreater(a, b, _)
        | Op::JumpGreaterEqual(a, b, _)
        | Op::GetIndex(_, a, b)
        | Op::SetIndex(a, b, _)
        | Op::WalkRange(_, a, b)
        | Op::WalkRangeBelow(_, a, b) => [Some(a), Some(b)],
        Op::AddK(_, a, _)
        | Op::SubtractK(_, a, _)
        | Op::MultiplyK(_, a, _)
        | Op::DivideK(_, a, _)
        | Op::RemainderK(_, a, _)
        | Op::JumpEqualK(a, ..)
        | Op::JumpLessK(a, ..)
        | Op::JumpLessEqualK(a, ..)
        | Op::JumpGreaterK(a, ..)
        | Op::JumpGreaterEqualK(a, ..)
        | Op::Negate(_, a)
        | Op::Step(a, _) => [Some(a), None],
        _ => [object(op), None],
    }
}

impl Machine {
    /// Looks at the call on top just before an instruction, and answers whether that was
    /// enough.
    #[inline(never)]
    pub(crate) fn watch(&mut self, at: *const Op) -> bool {
        self.see_last(at);
        if self.code.watching == 0 {
            self.code.returned = false;
            return true;
        }
        self.code.watching -= 1;

        let depth = self.frames.len();
        let Some(frame) = self.frames.last() else { return true };
        let (function, base) = (frame.function, frame.base);
        let chunk = &*function.chunk;
        // SAFETY: it is one of its instructions.
        let index = unsafe { at.offset_from(chunk.code.as_ptr()) } as usize;
        let mut seen = chunk.own_code.seen.borrow_mut();
        let seen = seen.get_or_insert_with(|| Box::new(Seen::new(chunk)));
        if std::mem::take(&mut self.code.returned) {
            // It goes on after a call, which has a site of its own after it or not.
            let call = [1, 2].into_iter().find_map(|back| {
                let call = index.checked_sub(back)?;
                Some((call, result(chunk.code[call])?))
            });
            if let Some((call, to)) = call {
                seen.gave[call] |= kind_of(self.stack[base + to as usize]);
            }
        }
        seen.gave[index] |= RAN;
        if index == 0 {
            for (kinds, value) in seen.given.iter_mut().zip(&self.stack[base..]) {
                *kinds |= kind_of(*value);
            }
        }
        let op = chunk.code[index];
        let [first, second] = operands(op).map(|register| {
            register.map_or(0, |register| kind_of(self.stack[base + register as usize]))
        });
        seen.on[index] |= first;
        seen.by[index] |= second;
        let on = object(op).map(|object| self.stack[base + object as usize]);
        self.code.last = Some(Last { depth, chunk, at: index as u32, on });
        false
    }

    /// Notes what has become of the last instruction.
    fn see_last(&mut self, now: *const Op) {
        let Some(Last { depth, chunk, at, on }) = self.code.last.take() else { return };
        // The call may be over by now.
        let Some(frame) = self.frames.get(depth.wrapping_sub(1)) else { return };
        if !std::ptr::eq(&*frame.function.chunk, chunk) {
            return;
        }
        let chunk = &*frame.function.chunk;
        let mut seen = chunk.own_code.seen.borrow_mut();
        let Some(seen) = &mut *seen else { return };
        let op = chunk.code[at as usize];
        if let Some(on) = on {
            seen.meet(chunk, at, op, on);
        }
        // A loop that has ended gives nothing.
        let is_over = matches!(op, Op::Next(..)) && now == &raw const chunk.code[at as usize + 2];
        if self.frames.len() == depth
            && !is_over
            && let Some(to) = result(op)
        {
            seen.gave[at as usize] |= kind_of(self.stack[frame.base + to as usize]);
        }
    }
}

impl Seen {
    fn meet(&mut self, chunk: &Chunk, at: u32, op: Op, on: Value) {
        let what = match on {
            Value::Instance(instance) => Value::Class(instance.class),
            Value::Object(object) => Value::Maker(object.class),
            Value::Class(_) | Value::Module(_) | Value::Function(_) | Value::Native(_) => on,
            _ => return,
        };
        let is_instance = matches!(on, Value::Instance(_) | Value::Object(_));
        let mut met = Met { what, is_instance, place: None, typed: None, method: None };
        if let Value::Instance(instance) = on {
            met.look(chunk, at, op, instance.class);
        }
        let is_same = |known: &Met| {
            is_instance == known.is_instance
                && match (known.what, what) {
                    (Value::Class(a), Value::Class(b)) => a == b,
                    (Value::Module(a), Value::Module(b)) => a == b,
                    (Value::Native(a), Value::Native(b)) => a == b,
                    (Value::Maker(a), Value::Maker(b)) => a == b,
                    // Many functions can have the same code.
                    (Value::Function(a), Value::Function(b)) => std::ptr::eq(&*a.chunk, &*b.chunk),
                    _ => false,
                }
        };
        let mut count = 0;
        for (place, known) in &mut self.met {
            if *place == at {
                if is_same(known) {
                    *known = met;
                    return;
                }
                count += 1;
            }
        }
        if count <= MOST {
            self.met.push((at, met));
        }
    }
}

impl Met {
    /// Takes what the site of an instruction has just found.
    fn look(&mut self, chunk: &Chunk, at: u32, op: Op, class: Gc<Class>) {
        let Some(Op::Site(site)) = chunk.code.get(at as usize + 1) else { return };
        let site = &chunk.sites[*site as usize];
        match op {
            Op::CallMethod(..) => self.method = site.method(class),
            Op::GetProperty(..) => {
                self.place = site.place(class);
                self.method = site.accessor(class);
            }
            _ => {
                self.place = site.place(class);
                self.typed = site.typed_place(class);
            }
        }
    }
}
