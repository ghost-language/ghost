//! Which registers of a function are still used after each of its instructions.
//!
//! Machine code writes a register only when somebody may look at it. That is whoever goes on
//! from here: the rest of the function, what catches a fault, and whatever asks for the
//! variables by name, as reports do. So a variable counts as used for as long as its name can
//! be.

use crate::bytecode::{Chunk, Location, NO_REGISTER, Op, Reg, Shared};

/// The most registers and instructions that are looked at. A function with more is one that
/// a program has made, or a table.
const MOST_REGISTERS: usize = 1000;
const MOST_CODE: usize = 6000;

pub(super) struct Live {
    /// How many numbers each instruction has, one bit for each register.
    width: usize,
    /// Those used from each instruction on, itself included.
    before: Vec<u64>,
}

/// Where the program can go after an instruction.
pub(super) enum Next {
    /// To the one so many further on.
    On(u32),
    /// There or, if something holds, to another place.
    Either {
        on: u32,
        to: u32,
    },
    To(u32),
    Nowhere,
}

/// Where the program can go after the instruction at a place.
pub(super) fn next(chunk: &Chunk, at: u32) -> Next {
    let target = |at: u32, distance: i32| (at as i32 + 1 + distance) as u32;
    let after = |at: u32| match chunk.code[at as usize + 1] {
        Op::Jump(distance) => Next::Either { on: at + 2, to: target(at + 1, distance) },
        _ => unreachable!("the verifier checked"),
    };
    match chunk.code[at as usize] {
        Op::Jump(distance) => Next::To(target(at, distance)),
        Op::JumpTrue(_, distance)
        | Op::JumpFalse(_, distance)
        | Op::JumpSet(_, distance)
        | Op::JumpNull(_, distance)
        | Op::JumpNotNull(_, distance) => Next::Either { on: at + 1, to: target(at, distance) },
        Op::JumpEqual(..)
        | Op::JumpNotEqual(..)
        | Op::JumpLess(..)
        | Op::JumpLessEqual(..)
        | Op::JumpGreater(..)
        | Op::JumpGreaterEqual(..)
        | Op::JumpEqualK(..)
        | Op::JumpLessK(..)
        | Op::JumpLessEqualK(..)
        | Op::JumpGreaterK(..)
        | Op::JumpGreaterEqualK(..)
        | Op::JumpIs(..)
        | Op::JumpSame(..)
        | Op::TrySetGlobal(..)
        | Op::Next(..) => after(at),
        Op::GetProperty(..)
        | Op::SetProperty(..)
        | Op::InitProperty(..)
        | Op::GetSuper(..)
        | Op::SetSuper(..)
        | Op::CallMethod(..)
        | Op::CallMethodSpread(_)
        | Op::CallSuper(..)
        | Op::CallSuperSpread(_) => Next::On(2),
        Op::Return(_)
        | Op::ReturnKind(..)
        | Op::ReturnType(..)
        | Op::ReturnNull
        | Op::Answer(_)
        | Op::Settle(_)
        | Op::Throw(_)
        | Op::Unmet(..)
        | Op::Untrue(..)
        | Op::Undefined(_)
        | Op::Fail(_)
        | Op::Over => Next::Nowhere,
        _ => Next::On(1),
    }
}

/// What an instruction does with registers.
#[derive(Default)]
struct Effect {
    /// Those it reads, as the first of some and how many.
    reads: [(Reg, u16); 3],
    /// The one that it writes in any case.
    writes: Option<Reg>,
    /// From this one on, all are gone after it, because a call has used them.
    clobbers: Option<Reg>,
    /// Whether it may look at any register.
    reads_all: bool,
}

fn effect(chunk: &Chunk, op: Op) -> Effect {
    let mut effect = Effect::default();
    let reads = &mut effect.reads;
    match op {
        Op::Constant(to, _)
        | Op::Integer(to, _)
        | Op::Null(to)
        | Op::Bool(to, _)
        | Op::Unset(to)
        | Op::NewCell(to)
        | Op::Map(to)
        | Op::GetGlobal(to, _)
        | Op::PeekGlobal(to, _)
        | Op::GetUpvalue(to, _) => effect.writes = Some(to),
        Op::Move(to, from) | Op::GetCell(to, from) | Op::Negate(to, from) => {
            reads[0] = (from, 1);
            effect.writes = Some(to);
        }
        Op::GetProperty(to, object) => {
            reads[0] = (object, 1);
            effect.writes = Some(to);
        }
        Op::Add(to, a, b)
        | Op::Subtract(to, a, b)
        | Op::Multiply(to, a, b)
        | Op::Divide(to, a, b)
        | Op::Remainder(to, a, b)
        | Op::Range(to, a, b)
        | Op::RangeBelow(to, a, b)
        | Op::GetIndex(to, a, b) => {
            (reads[0], reads[1]) = ((a, 1), (b, 1));
            effect.writes = Some(to);
        }
        Op::AddK(to, a, _)
        | Op::SubtractK(to, a, _)
        | Op::MultiplyK(to, a, _)
        | Op::DivideK(to, a, _)
        | Op::RemainderK(to, a, _) => {
            reads[0] = (a, 1);
            effect.writes = Some(to);
        }
        Op::SetGlobal(a, _)
        | Op::TrySetGlobal(a, _)
        | Op::SetUpvalue(_, a)
        | Op::Share(a)
        | Op::Renew(a)
        | Op::Step(a, _)
        | Op::JumpTrue(a, _)
        | Op::JumpFalse(a, _)
        | Op::JumpSet(a, _)
        | Op::JumpNull(a, _)
        | Op::JumpNotNull(a, _)
        | Op::JumpEqualK(a, ..)
        | Op::JumpLessK(a, ..)
        | Op::JumpLessEqualK(a, ..)
        | Op::JumpGreaterK(a, ..)
        | Op::JumpGreaterEqualK(a, ..)
        | Op::Expect(a, _)
        | Op::ExpectType(a, _)
        | Op::ExpectAll(a, _)
        | Op::ExpectMap(a)
        | Op::Tag(a, _)
        | Op::Super(a)
        | Op::Return(a)
        | Op::ReturnKind(a, _)
        | Op::ReturnType(a, _)
        | Op::Answer(a)
        | Op::Throw(a) => reads[0] = (a, 1),
        Op::JumpEqual(a, b, _)
        | Op::JumpNotEqual(a, b, _)
        | Op::JumpLess(a, b, _)
        | Op::JumpLessEqual(a, b, _)
        | Op::JumpGreater(a, b, _)
        | Op::JumpGreaterEqual(a, b, _)
        | Op::JumpIs(a, b, _)
        | Op::JumpSame(a, b)
        | Op::Unmet(a, b, _)
        | Op::SetCell(a, b)
        | Op::Spread(a, b)
        | Op::SetProperty(a, b)
        | Op::InitProperty(a, b)
        | Op::GetSuper(a, b)
        | Op::SetSuper(a, b) => (reads[0], reads[1]) = ((a, 1), (b, 1)),
        Op::Untrue(a, b) => {
            reads[0] = (a, 1);
            if b != NO_REGISTER {
                reads[1] = (b, 1);
            }
        }
        Op::SetEntry(a, b, c) | Op::SetIndex(a, b, c) => {
            *reads = [(a, 1), (b, 1), (c, 1)];
        }
        Op::Template(to, first, count) | Op::List(to, first, count) => {
            reads[0] = (first, count);
            effect.writes = Some(to);
        }
        Op::Append(to, first, count) | Op::Children(to, first, count) => {
            (reads[0], reads[1]) = ((to, 1), (first, count));
        }
        Op::Record(to, count, _) => {
            reads[0] = (to + 1, count);
            effect.writes = Some(to);
        }
        Op::Unpack(first, from, count) => {
            (reads[0], reads[1]) = ((from, 1), (first, count));
        }
        Op::RestOfList(to, from, _) => (reads[0], reads[1]) = ((from, 1), (to, 1)),
        Op::RestOfMap(to, from, count) => (reads[0], reads[1]) = ((from, 1), (to, count + 1)),
        Op::Walk(_, from) => reads[0] = (from, 1),
        Op::WalkRange(_, a, b) | Op::WalkRangeBelow(_, a, b) => {
            (reads[0], reads[1]) = ((a, 1), (b, 1));
        }
        Op::Next(place, ..) => reads[0] = (place, 3),
        Op::Call(first, count) | Op::CallMethod(first, count) | Op::CallSuper(first, count) => {
            reads[0] = (first, count + 1);
            effect.writes = Some(first);
            effect.clobbers = Some(first);
        }
        Op::CallSpread(first) | Op::CallMethodSpread(first) | Op::CallSuperSpread(first) => {
            reads[0] = (first, 2);
            effect.writes = Some(first);
            effect.clobbers = Some(first);
        }
        Op::New(to, first, count) => {
            reads[0] = (first, count + 1);
            effect.writes = Some(to);
            effect.clobbers = Some(first);
        }
        Op::NewSpread(to, first) => {
            reads[0] = (first, 2);
            effect.writes = Some(to);
            effect.clobbers = Some(first);
        }
        // What it shares is in registers.
        Op::Function(to, index) => {
            let shares = |shared: &Shared| matches!(shared, Shared::Register(_));
            effect.reads_all = chunk.functions[index as usize].shared.iter().any(shares);
            effect.writes = (!effect.reads_all).then_some(to);
        }
        Op::Jump(_) | Op::ReturnNull | Op::Undefined(_) | Op::Fail(_) | Op::Site(_) => {}
        _ => effect.reads_all = true,
    }
    effect
}

impl Live {
    /// Looks at a whole function, unless it is too large for that to be worth it.
    pub fn of(chunk: &Chunk) -> Option<Live> {
        let (len, registers) = (chunk.code.len(), chunk.registers);
        if registers > MOST_REGISTERS || len > MOST_CODE {
            return None;
        }
        let width = registers.div_ceil(64);
        let mut live = Live { width, before: vec![0; len * width] };
        let named = live.named(chunk);
        let mut row = vec![0; width];
        // Loops need a second look, and those inside of others no more than that, mostly.
        loop {
            let mut has_changed = false;
            for at in (0..len as u32).rev() {
                let op = chunk.code[at as usize];
                if matches!(op, Op::Site(_)) {
                    continue;
                }
                row.fill(0);
                match next(chunk, at) {
                    Next::On(count) => live.join(&mut row, at + count),
                    Next::To(to) => live.join(&mut row, to),
                    Next::Either { on, to } => {
                        live.join(&mut row, to);
                        // Only one of the two ways gets the next item.
                        if let Op::Next(_, value, key) = op {
                            clear(&mut row, value);
                            if key != NO_REGISTER {
                                clear(&mut row, key);
                            }
                        }
                        live.join(&mut row, on);
                    }
                    Next::Nowhere => {}
                }
                let effect = effect(chunk, op);
                if let Some(first) = effect.clobbers {
                    (first..registers as Reg).for_each(|register| clear(&mut row, register));
                }
                if let Some(to) = effect.writes {
                    clear(&mut row, to);
                }
                if let Op::Walk(place, _)
                | Op::WalkRange(place, ..)
                | Op::WalkRangeBelow(place, ..) = op
                {
                    (place..place + 3).for_each(|register| clear(&mut row, register));
                }
                for (first, count) in effect.reads {
                    (first..first + count).for_each(|register| set(&mut row, register));
                }
                if effect.reads_all {
                    (0..registers as Reg).for_each(|register| set(&mut row, register));
                }
                for handler in &chunk.handlers {
                    if (handler.start..handler.end).contains(&at) {
                        let target = handler.target as usize * width;
                        let wanted = &live.before[target..target + width];
                        for (place, (bits, wanted)) in row.iter_mut().zip(wanted).enumerate() {
                            let is_here = handler.error as usize / 64 == place;
                            let error = u64::from(is_here) << (handler.error % 64);
                            *bits |= wanted & !error;
                        }
                    }
                }
                let start = at as usize * width;
                for (bits, named) in row.iter_mut().zip(&named[start..]) {
                    *bits |= named;
                }
                let before = &mut live.before[start..start + width];
                if before != row {
                    before.copy_from_slice(&row);
                    has_changed = true;
                }
            }
            if !has_changed {
                return Some(live);
            }
        }
    }

    /// The registers with variables that have a name at each instruction.
    fn named(&self, chunk: &Chunk) -> Vec<u64> {
        let mut named = vec![0; self.before.len()];
        let mut starts = chunk.scope_starts.iter().peekable();
        let mut scope = None;
        for at in 0..chunk.code.len() as u32 {
            while let Some(start) = starts.next_if(|start| start.0 <= at) {
                scope = start.1;
            }
            let row = &mut named[at as usize * self.width..][..self.width];
            if chunk.is_method {
                set(row, 0);
            }
            let mut around = scope;
            while let Some(index) = around {
                let scope = &chunk.scopes[index as usize];
                for &(_, location, since) in &scope.names {
                    if let Location::Register(register) | Location::Cell(register) = location
                        && since <= at
                    {
                        set(row, register);
                    }
                }
                around = scope.outer;
            }
        }
        named
    }

    fn join(&self, row: &mut [u64], at: u32) {
        let start = at as usize * self.width;
        for (bits, more) in row.iter_mut().zip(&self.before[start..]) {
            *bits |= more;
        }
    }

    /// Whether what is in a register is still used by an instruction or anything after it.
    pub fn is_live(&self, at: u32, register: Reg) -> bool {
        let bits = self.before[at as usize * self.width + register as usize / 64];
        bits >> (register % 64) & 1 != 0
    }
}

fn set(row: &mut [u64], register: Reg) {
    row[register as usize / 64] |= 1 << (register % 64);
}

fn clear(row: &mut [u64], register: Reg) {
    row[register as usize / 64] &= !(1 << (register % 64));
}
