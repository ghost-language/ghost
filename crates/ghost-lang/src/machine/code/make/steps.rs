//! What each instruction becomes.

use super::super::help;
use super::*;
use crate::bytecode::{NO_REGISTER, Wanted};
use crate::host::HostClass;
use crate::machine::code::seen::Met;
use crate::ops::MAX_ITEMS;
use crate::value::{Arity, Member, Module};
use cranelift_codegen::ir::condcodes::CondCode;

/// How the program goes on after an instruction.
enum Then {
    /// So many instructions further on.
    On(u32),
    /// Every way has been seen to.
    Ended,
}

/// What is added to a number or compared with one.
#[derive(Clone, Copy)]
enum Operand {
    Register(Reg),
    Constant(Value),
}

#[derive(Clone, Copy, PartialEq)]
enum Sum {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Clone, Copy, PartialEq)]
enum Order {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// How a number becomes a whole one.
#[derive(Clone, Copy)]
enum Whole {
    Floor,
    Ceil,
    Truncate,
    Round,
}

/// How a property of an instance is read.
#[derive(Clone, Copy)]
enum Way {
    Field(u32),
    Getter(Gc<Function>),
}

/// The most registers that are cleared for a call that has to wait for others.
const MOST_CLEARED: usize = 40;

impl Making<'_> {
    /// Makes the instructions from one on up to where the next block begins. Answers nothing
    /// if the whole is not worth it.
    pub(super) fn make_block(&mut self, start: u32) -> Option<()> {
        let mut at = start;
        loop {
            self.at = at;
            let op = self.chunk.code[at as usize];
            if self.seen.gave[at as usize] & RAN == 0 {
                self.leave(at, Why::Wrong);
                return Some(());
            }
            if is_failure(op) {
                self.leave(at, Why::Pause);
                return Some(());
            }
            match self.step(at, op)? {
                Then::On(count) => at += count,
                Then::Ended => return Some(()),
            }
            if self.order.places.contains_key(&at) {
                self.go_to(at, false);
                return Some(());
            }
        }
    }

    fn leave(&mut self, at: u32, why: Why) {
        let exit = self.exit(at, why);
        self.builder.ins().jump(exit, &[]);
    }

    fn gave(&self, at: u32) -> u32 {
        self.seen.gave[at as usize] & kinds::ALL
    }

    fn step(&mut self, at: u32, op: Op) -> Option<Then> {
        let target = |distance: i32| (at as i32 + 1 + distance) as u32;
        match op {
            Op::Constant(to, index) => self.constant(to, self.chunk.constants[index as usize]),
            Op::Integer(to, value) => self.constant(to, Value::Integer(value.into())),
            Op::Null(to) => self.constant(to, Value::Null),
            Op::Bool(to, value) => self.constant(to, Value::Bool(value)),
            Op::Unset(to) => self.constant(to, Value::Unset),
            Op::Move(to, from) => {
                let slot = self.hold(from);
                self.slots[to as usize] = Slot { is_new: true, ..slot };
            }

            Op::GetGlobal(to, place) | Op::PeekGlobal(to, place) => {
                self.get_global(at, to, place, matches!(op, Op::GetGlobal(..)));
            }
            Op::SetGlobal(from, place) => {
                let slot = self.hold(from);
                let values = self.globals();
                self.assign(values, place as i32 * 16, slot);
            }
            Op::GetCell(to, from) => {
                self.narrow(from, kinds::CELL, at, Why::Wrong);
                let cell = self.hold(from);
                let cell = self.half(cell);
                self.read_into(to, In::Heap, cell, BODY as i32, at);
            }
            Op::SetCell(to, from) => {
                self.narrow(to, kinds::CELL, at, Why::Wrong);
                let (cell, slot) = (self.hold(to), self.hold(from));
                let cell = self.half(cell);
                self.assign(cell, BODY as i32, slot);
            }
            Op::GetUpvalue(to, index) => {
                let cell = self.upvalue(index);
                self.read_into(to, In::Heap, cell, BODY as i32, at);
            }
            Op::SetUpvalue(index, from) => {
                let slot = self.hold(from);
                let cell = self.upvalue(index);
                self.assign(cell, BODY as i32, slot);
            }

            Op::Add(to, a, b) => self.sum(at, Sum::Add, to, a, Operand::Register(b)),
            Op::Subtract(to, a, b) => self.sum(at, Sum::Subtract, to, a, Operand::Register(b)),
            Op::Multiply(to, a, b) => self.sum(at, Sum::Multiply, to, a, Operand::Register(b)),
            Op::Divide(to, a, b) => self.sum(at, Sum::Divide, to, a, Operand::Register(b)),
            Op::Remainder(to, a, b) => self.sum(at, Sum::Remainder, to, a, Operand::Register(b)),
            Op::AddK(to, a, b) => self.sum(at, Sum::Add, to, a, self.fixed(b)),
            Op::SubtractK(to, a, b) => self.sum(at, Sum::Subtract, to, a, self.fixed(b)),
            Op::MultiplyK(to, a, b) => self.sum(at, Sum::Multiply, to, a, self.fixed(b)),
            Op::DivideK(to, a, b) => self.sum(at, Sum::Divide, to, a, self.fixed(b)),
            Op::RemainderK(to, a, b) => self.sum(at, Sum::Remainder, to, a, self.fixed(b)),
            Op::Step(register, increase) => {
                let sum = if increase { Sum::Add } else { Sum::Subtract };
                self.sum(at, sum, register, register, Operand::Constant(Value::Integer(1)));
            }
            Op::Negate(to, from) => self.negate(at, to, from),

            Op::Jump(distance) => {
                self.go_to(target(distance), distance < 0);
                return Some(Then::Ended);
            }
            Op::JumpTrue(register, distance) => {
                self.jump_true(at, register, distance, true);
                return Some(Then::Ended);
            }
            Op::JumpFalse(register, distance) => {
                self.jump_true(at, register, distance, false);
                return Some(Then::Ended);
            }
            Op::JumpSet(register, distance) => {
                self.jump_kind(at, register, distance, kinds::ALL & !kinds::UNSET);
                return Some(Then::Ended);
            }
            Op::JumpNull(register, distance) => {
                self.jump_kind(at, register, distance, kinds::NULL);
                return Some(Then::Ended);
            }
            Op::JumpNotNull(register, distance) => {
                self.jump_kind(at, register, distance, kinds::ALL & !kinds::NULL);
                return Some(Then::Ended);
            }
            Op::JumpEqual(a, b, wanted) => {
                return Some(self.compare(at, Order::Equal, a, Operand::Register(b), wanted));
            }
            Op::JumpNotEqual(a, b, wanted) => {
                return Some(self.compare(at, Order::NotEqual, a, Operand::Register(b), wanted));
            }
            Op::JumpLess(a, b, wanted) => {
                return Some(self.compare(at, Order::Less, a, Operand::Register(b), wanted));
            }
            Op::JumpLessEqual(a, b, wanted) => {
                return Some(self.compare(at, Order::LessEqual, a, Operand::Register(b), wanted));
            }
            Op::JumpGreater(a, b, wanted) => {
                return Some(self.compare(at, Order::Greater, a, Operand::Register(b), wanted));
            }
            Op::JumpGreaterEqual(a, b, wanted) => {
                return Some(self.compare(
                    at,
                    Order::GreaterEqual,
                    a,
                    Operand::Register(b),
                    wanted,
                ));
            }
            Op::JumpEqualK(a, b, wanted) => {
                return Some(self.compare(at, Order::Equal, a, self.fixed(b), wanted));
            }
            Op::JumpLessK(a, b, wanted) => {
                return Some(self.compare(at, Order::Less, a, self.fixed(b), wanted));
            }
            Op::JumpLessEqualK(a, b, wanted) => {
                return Some(self.compare(at, Order::LessEqual, a, self.fixed(b), wanted));
            }
            Op::JumpGreaterK(a, b, wanted) => {
                return Some(self.compare(at, Order::Greater, a, self.fixed(b), wanted));
            }
            Op::JumpGreaterEqualK(a, b, wanted) => {
                return Some(self.compare(at, Order::GreaterEqual, a, self.fixed(b), wanted));
            }
            Op::JumpIs(a, b, wanted) => {
                return Some(self.jump_is(at, a, b, wanted));
            }
            Op::JumpSame(a, b) => {
                let holds = self.test(at, &[a, b]);
                self.jump_if(at, holds);
                return Some(Then::Ended);
            }

            Op::GetIndex(to, object, index) => self.get_index(at, to, object, index),
            Op::SetIndex(object, index, value) => self.set_index(at, object, index, value),
            Op::GetProperty(to, object) => {
                self.get_property(at, to, object);
                return Some(Then::On(2));
            }
            Op::SetProperty(object, value) | Op::InitProperty(object, value) => {
                self.set_property(at, object, value);
                return Some(Then::On(2));
            }
            Op::GetSuper(to, _) => {
                self.slow_into(at, to, 2);
                return Some(Then::On(2));
            }
            Op::SetSuper(..) => {
                self.slow(at);
                return Some(Then::On(2));
            }

            Op::Function(to, _) => self.slow_giving(at, to, kinds::FUNCTION),
            Op::Template(to, ..) => self.slow_giving(at, to, kinds::STRING),
            Op::List(to, ..) | Op::Range(to, ..) | Op::RangeBelow(to, ..) => {
                self.slow_giving(at, to, kinds::LIST);
            }
            Op::RestOfList(to, ..) => self.slow_giving(at, to, kinds::LIST),
            Op::Map(to) | Op::Record(to, ..) | Op::RestOfMap(to, ..) => {
                self.slow_giving(at, to, kinds::MAP);
            }
            Op::NewCell(to) | Op::Share(to) | Op::Renew(to) => {
                self.slow_giving(at, to, kinds::CELL);
            }
            Op::Page(first, _) => self.slow_giving(at, first, kinds::ALL),
            Op::Append(..)
            | Op::Children(..)
            | Op::Tag(..)
            | Op::Spread(..)
            | Op::SetEntry(..)
            | Op::ExpectMap(_)
            | Op::Super(_) => self.slow(at),
            Op::Unpack(first, _, count) => {
                self.slow(at);
                (first..first + count).for_each(|register| self.forget(register));
            }

            Op::Expect(register, wanted) => {
                if !self.narrow(register, allowed(wanted), at, Why::Pause) {
                    self.leave(at, Why::Pause);
                    return Some(Then::Ended);
                }
            }
            Op::ExpectType(register, plan) => self.expect_type(at, register, plan),
            Op::ExpectAll(list, _) => {
                let holds = self.test(at, &[list]);
                self.check(holds, at, Why::Pause);
            }

            Op::Walk(place, from) => self.walk(at, place, from),
            Op::WalkRange(place, first, last) => self.walk_range(at, place, first, last, true),
            Op::WalkRangeBelow(place, first, last) => {
                self.walk_range(at, place, first, last, false);
            }
            Op::Next(place, value, key) => return self.next(at, place, value, key),

            Op::Call(first, count) => self.call(at, first, count),
            Op::CallMethod(first, count) => {
                self.call_method(at, first, count);
                return Some(Then::On(2));
            }
            Op::CallSpread(first) => self.slow_call(at, first, 1),
            Op::CallMethodSpread(first) | Op::CallSuper(first, _) | Op::CallSuperSpread(first) => {
                self.slow_call(at, first, 2);
                return Some(Then::On(2));
            }
            Op::New(to, first, count) => self.make_new(at, to, first, count),
            Op::NewSpread(to, first) => {
                self.slow(at);
                self.forget_from(first);
                self.slots[to as usize] = Slot { kinds: kinds::ALL, ..GONE };
            }

            Op::Return(from) | Op::Answer(from) => {
                // The interpreter takes the answer of an accessor in another way.
                if matches!(op, Op::Answer(_)) && !self.wish.is_start {
                    return None;
                }
                self.give(from);
                return Some(Then::Ended);
            }
            Op::ReturnKind(from, wanted) => {
                if self.narrow(from, allowed(wanted), at, Why::Pause) {
                    self.give(from);
                } else {
                    self.leave(at, Why::Pause);
                }
                return Some(Then::Ended);
            }
            Op::ReturnType(from, plan) => {
                self.expect_type(at, from, plan);
                self.give(from);
                return Some(Then::Ended);
            }
            Op::ReturnNull => {
                let kind = self.number(1);
                let nothing = self.number(0);
                self.builder.ins().return_(&[kind, nothing]);
                return Some(Then::Ended);
            }

            // These are never asked for.
            Op::Site(_)
            | Op::Throw(_)
            | Op::Unmet(..)
            | Op::Untrue(..)
            | Op::Undefined(_)
            | Op::Fail(_) => return None,
            Op::TrySetGlobal(..)
            | Op::ExpectHere(..)
            | Op::Begin(_)
            | Op::Generate(_)
            | Op::Await(..)
            | Op::Settle(_)
            | Op::Yield(_)
            | Op::Over
            | Op::Class(..)
            | Op::SetUp(_)
            | Op::Import(..)
            | Op::Imported(..) => return None,
        }
        Some(Then::On(1))
    }

    fn give(&mut self, from: Reg) {
        let slot = self.hold(from);
        let (kind, bits) = (self.kind(slot), self.bits(slot));
        self.builder.ins().return_(&[kind, bits]);
    }

    // Values

    fn fixed(&self, index: u16) -> Operand {
        Operand::Constant(self.chunk.constants[index as usize])
    }

    fn constant(&mut self, to: Reg, value: Value) {
        self.slots[to as usize] = self.constant_slot(value);
    }

    fn constant_slot(&mut self, value: Value) -> Slot {
        let (kind, half) = halves(value);
        let held = match value {
            Value::Unset | Value::Null => Held::Bare,
            Value::Decimal(number) => Held::Decimal(self.builder.ins().f64const(number)),
            _ => Held::Half(self.number(half as i64)),
        };
        let exact = match value {
            Value::Unset | Value::Null | Value::Decimal(_) => Exact::Unknown,
            _ => Exact::Same(half),
        };
        Slot { exact, ..Slot::new(kind, held) }
    }

    fn operand(&mut self, operand: Operand) -> Slot {
        match operand {
            Operand::Register(register) => self.hold(register),
            Operand::Constant(value) => self.constant_slot(value),
        }
    }

    /// Reads a value into a register, counting on it being of a kind that it was before. If
    /// it isn't, the instruction is done again.
    fn read_into(&mut self, to: Reg, part: In, from: ir::Value, place: i32, at: u32) {
        let seen = self.gave(at);
        let is_sure = seen.count_ones() == 1 || seen == kinds::NUMBER;
        if !is_sure {
            let held = self.load_as(part, kinds::ALL, from, place);
            self.set(to, kinds::ALL, held);
            return;
        }
        let kind = self.load(part, from, place);
        let is_it = self.is_among(kind, seen);
        self.check(is_it, at, Why::Wrong);
        let held = match shape(seen) {
            Shape::Both => Held::Both(kind, self.load(part, from, place + 8)),
            _ => self.load_as(part, seen, from, place),
        };
        self.set(to, seen, held);
    }

    /// Writes a value inside an object, telling the heap of the old one if it wants to know.
    fn assign(&mut self, to: ir::Value, place: i32, slot: Slot) {
        let flags = MemFlagsData::trusted();
        let is_marking = self.builder.ins().uload8(I64, flags, self.engine, self.places.marking);
        let (tells, on) = (self.builder.create_block(), self.builder.create_block());
        self.builder.set_cold_block(tells);
        let looks = self.builder.create_block();
        self.builder.set_cold_block(looks);
        self.builder.ins().brif(is_marking, looks, &[], on, &[]);
        self.builder.switch_to_block(looks);
        // Numbers and the like are nothing to the heap.
        let kind = self.load(In::Heap, to, place);
        let last = i64::from(kinds::DECIMAL.trailing_zeros());
        let is_object = self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, kind, last);
        self.builder.ins().brif(is_object, tells, &[], on, &[]);
        self.builder.switch_to_block(tells);
        let half = self.load(In::Heap, to, place + 8);
        self.help(help::lose as *const () as usize, &[self.engine, kind, half], &[]);
        self.builder.ins().jump(on, &[]);
        self.builder.switch_to_block(on);
        self.put(In::Heap, to, place, slot.kinds, slot.held);
    }

    /// Forgets what is known of a register that something else has written.
    fn forget(&mut self, register: Reg) {
        self.slots[register as usize] = GONE;
    }

    fn forget_from(&mut self, first: Reg) {
        self.slots[first as usize..].fill(GONE);
    }

    // Variables

    /// Where the values of the file's names are, which moves when there are more.
    fn globals(&mut self) -> ir::Value {
        let globals = self.wish.function.globals.address();
        let globals = self.number(globals as i64);
        self.load(In::Heap, globals, self.places.globals)
    }

    fn get_global(&mut self, at: u32, to: Reg, place: u32, has_to_be_set: bool) {
        let globals = self.wish.function.globals;
        let now = globals.get(place);
        if has_to_be_set && globals.is_constant(place) && !now.is_unset() {
            // It stays what it is for as long as this code is there.
            self.knows(now);
            self.constant(to, now);
            return;
        }
        let values = self.globals();
        self.read_into(to, In::Heap, values, place as i32 * 16, at);
        // What is called is nearly always the same.
        if let Value::Function(_) | Value::Class(_) | Value::Module(_) = now
            && self.gave(at) == help::kind_of(now)
        {
            self.expect_same(to, now, at);
        }
    }

    /// Counts on a register having this very object in it.
    fn expect_same(&mut self, register: Reg, wanted: Value, at: u32) {
        let (kind, half) = halves(wanted);
        if self.slots[register as usize].exact == Exact::Same(half) {
            return;
        }
        self.narrow(register, kind, at, Why::Wrong);
        self.knows(wanted);
        let slot = self.hold(register);
        let held = self.half(slot);
        let wanted = self.number(half as i64);
        let is_it = self.builder.ins().icmp(IntCC::Equal, held, wanted);
        self.check(is_it, at, Why::Wrong);
        self.slots[register as usize].exact = Exact::Same(half);
    }

    fn upvalue(&mut self, index: u16) -> ir::Value {
        let function =
            self.load_fixed(self.frame, offset_of!(super::super::Frame, function) as i32);
        let cells = self.load_fixed(function, self.places.cells);
        self.load_fixed(cells, i32::from(index) * 8)
    }

    // Arithmetic

    /// Counts on an operand being a number, if it was one before. Answers false otherwise.
    fn expect_number(&mut self, at: u32, operand: Operand, seen: u32) -> bool {
        match operand {
            Operand::Constant(value) => help::kind_of(value) & kinds::NUMBER != 0,
            Operand::Register(register) => {
                let seen = seen & kinds::ALL;
                if seen == 0 || seen & !kinds::NUMBER != 0 {
                    return self.slots[register as usize].is(kinds::NUMBER);
                }
                let slot = self.slots[register as usize];
                // It may be known to be something that it wasn't while it was watched.
                let wanted = if slot.can_be(seen) { seen } else { kinds::NUMBER };
                self.narrow(register, wanted, at, Why::Wrong)
            }
        }
    }

    /// Puts one string behind another.
    fn join(&mut self, at: u32, to: Reg, a: Reg, b: Operand) {
        let is_text = match b {
            Operand::Register(b) => self.narrow(b, kinds::STRING, at, Why::Wrong),
            Operand::Constant(value) => matches!(value, Value::String(_)),
        };
        if !is_text || !self.narrow(a, kinds::STRING, at, Why::Wrong) {
            return self.slow_into(at, to, 1);
        }
        let (left, right) = (self.operand(Operand::Register(a)), self.operand(b));
        let (left, right) = (self.half(left), self.half(right));
        let given = [self.engine, left, right];
        let joined = self.help(help::join as *const () as usize, &given, &[I64])[0];
        let [fails, on] = [(); 2].map(|()| self.builder.create_block());
        self.builder.set_cold_block(fails);
        self.builder.ins().brif(joined, on, &[], fails, &[]);
        self.builder.switch_to_block(fails);
        let before = (self.slots.clone(), self.base);
        // This says what is wrong.
        self.slow(at);
        self.builder.ins().jump(on, &[]);
        (self.slots, self.base) = before;
        self.builder.switch_to_block(on);
        self.set(to, kinds::STRING, Held::Half(joined));
    }

    fn as_decimal(&mut self, slot: Slot) -> ir::Value {
        if slot.kinds == kinds::INTEGER {
            let half = self.half(slot);
            return self.builder.ins().fcvt_from_sint(F64, half);
        }
        if slot.kinds == kinds::DECIMAL {
            return self.decimal(slot);
        }
        let (kind, bits) = (self.kind(slot), self.bits(slot));
        let is_whole = self.builder.ins().icmp_imm_s(IntCC::Equal, kind, 3);
        let from_whole = self.builder.ins().fcvt_from_sint(F64, bits);
        let as_it_is = self.builder.ins().bitcast(F64, MemFlagsData::new(), bits);
        self.builder.ins().select(is_whole, from_whole, as_it_is)
    }

    fn sum(&mut self, at: u32, sum: Sum, to: Reg, a: Reg, b: Operand) {
        let (on, by) = (self.seen.on[at as usize], self.seen.by[at as usize]);
        let left = Operand::Register(a);
        if sum == Sum::Add && on == kinds::STRING && by == kinds::STRING {
            return self.join(at, to, a, b);
        }
        if !(self.expect_number(at, left, on) && self.expect_number(at, b, by)) {
            self.slow_into(at, to, 1);
            return;
        }
        let (left, right) = (self.operand(left), self.operand(b));
        let gives = self.gave(at) & kinds::NUMBER;
        if sum == Sum::Divide {
            self.divide(at, to, left, right);
            return;
        }
        if left.is(kinds::DECIMAL) || right.is(kinds::DECIMAL) {
            if sum == Sum::Remainder {
                let (left, right) = (self.as_decimal(left), self.as_decimal(right));
                let nought = self.builder.ins().f64const(0.0);
                let is_fine = self.builder.ins().fcmp(FloatCC::NotEqual, right, nought);
                self.check(is_fine, at, Why::Pause);
                let function = help::remainder as *const () as usize;
                let answer = self.help(function, &[left, right], &[F64])[0];
                self.set(to, kinds::DECIMAL, Held::Decimal(answer));
                return;
            }
            let (left, right) = (self.as_decimal(left), self.as_decimal(right));
            let answer = self.sum_of_decimals(sum, left, right);
            self.set(to, kinds::DECIMAL, Held::Decimal(answer));
            return;
        }
        // Neither is known to be a decimal.
        if left.is(kinds::INTEGER) && right.is(kinds::INTEGER) {
            let answer = self.sum_of_integers(at, sum, left, right, b);
            self.set(to, kinds::INTEGER, Held::Half(answer));
            return;
        }
        if sum == Sum::Remainder {
            self.slow_into(at, to, 1);
            return;
        }
        let (left_kind, right_kind) = (self.kind(left), self.kind(right));
        // The number for a decimal has a bit that the one for an integer has not.
        let either = self.builder.ins().bor(left_kind, right_kind);
        let has_decimal = self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, either, 3);
        if gives == kinds::DECIMAL {
            self.check(has_decimal, at, Why::Wrong);
            let (left, right) = (self.as_decimal(left), self.as_decimal(right));
            let answer = self.sum_of_decimals(sum, left, right);
            self.set(to, kinds::DECIMAL, Held::Decimal(answer));
            return;
        }
        let both_whole = |slot: Slot| Slot { kinds: kinds::INTEGER, ..slot };
        if gives == kinds::INTEGER {
            self.check_not(has_decimal, at, Why::Wrong);
            let answer = self.sum_of_integers(at, sum, both_whole(left), both_whole(right), b);
            self.set(to, kinds::INTEGER, Held::Half(answer));
            return;
        }
        let [decimal, whole, on] = [(); 3].map(|()| self.builder.create_block());
        let kind = self.builder.append_block_param(on, I64);
        let bits = self.builder.append_block_param(on, I64);
        self.builder.ins().brif(has_decimal, decimal, &[], whole, &[]);
        self.builder.switch_to_block(whole);
        let answer = self.sum_of_integers(at, sum, both_whole(left), both_whole(right), b);
        let three = self.number(3);
        self.builder.ins().jump(on, &[three.into(), answer.into()]);
        self.builder.switch_to_block(decimal);
        let (left, right) = (self.as_decimal(left), self.as_decimal(right));
        let answer = self.sum_of_decimals(sum, left, right);
        let (four, answer) =
            (self.number(4), self.builder.ins().bitcast(I64, MemFlagsData::new(), answer));
        self.builder.ins().jump(on, &[four.into(), answer.into()]);
        self.builder.switch_to_block(on);
        self.set(to, kinds::NUMBER, Held::Both(kind, bits));
    }

    fn sum_of_decimals(&mut self, sum: Sum, left: ir::Value, right: ir::Value) -> ir::Value {
        match sum {
            Sum::Add => self.builder.ins().fadd(left, right),
            Sum::Subtract => self.builder.ins().fsub(left, right),
            Sum::Multiply => self.builder.ins().fmul(left, right),
            Sum::Divide | Sum::Remainder => unreachable!("they are made elsewhere"),
        }
    }

    /// What is too large is a fault, which the interpreter reports.
    fn sum_of_integers(
        &mut self,
        at: u32,
        sum: Sum,
        left: Slot,
        right: Slot,
        operand: Operand,
    ) -> ir::Value {
        let (left, right) = (self.bits(left), self.bits(right));
        let (answer, is_too_large) = match sum {
            Sum::Add => self.builder.ins().sadd_overflow(left, right),
            Sum::Subtract => self.builder.ins().ssub_overflow(left, right),
            Sum::Multiply => self.builder.ins().smul_overflow(left, right),
            Sum::Remainder => {
                if !matches!(operand, Operand::Constant(Value::Integer(1..))) {
                    let is_fine = self.builder.ins().icmp_imm_s(IntCC::SignedGreaterThan, right, 0);
                    self.check(is_fine, at, Why::Pause);
                }
                return self.builder.ins().srem(left, right);
            }
            Sum::Divide => unreachable!("it is made elsewhere"),
        };
        self.check_not(is_too_large, at, Why::Pause);
        answer
    }

    fn divide(&mut self, at: u32, to: Reg, left: Slot, right: Slot) {
        let (left, right) = (self.as_decimal(left), self.as_decimal(right));
        let nought = self.builder.ins().f64const(0.0);
        let is_fine = self.builder.ins().fcmp(FloatCC::NotEqual, right, nought);
        self.check(is_fine, at, Why::Pause);
        let answer = self.builder.ins().fdiv(left, right);
        self.set(to, kinds::DECIMAL, Held::Decimal(answer));
    }

    fn negate(&mut self, at: u32, to: Reg, from: Reg) {
        if !self.expect_number(at, Operand::Register(from), self.seen.on[at as usize]) {
            self.slow_into(at, to, 1);
            return;
        }
        let slot = self.hold(from);
        if slot.kinds == kinds::DECIMAL {
            let half = self.decimal(slot);
            let answer = self.builder.ins().fneg(half);
            self.set(to, kinds::DECIMAL, Held::Decimal(answer));
        } else if slot.kinds == kinds::INTEGER {
            let (half, nought) = (self.half(slot), self.number(0));
            let (answer, is_too_large) = self.builder.ins().ssub_overflow(nought, half);
            self.check_not(is_too_large, at, Why::Pause);
            self.set(to, kinds::INTEGER, Held::Half(answer));
        } else {
            self.slow_into(at, to, 1);
        }
    }

    // Jumps

    /// Takes the jump that completes an instruction if something holds.
    fn jump_if(&mut self, at: u32, holds: ir::Value) {
        let (to, on) = self.ways(at);
        let (takes, goes_on) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(holds, takes, &[], goes_on, &[]);
        self.go_from(takes, to.0, to.1);
        self.go_from(goes_on, on, false);
    }

    /// Where such a jump goes and whether that is back, and where the program goes otherwise.
    fn ways(&self, at: u32) -> ((u32, bool), u32) {
        let Next::Either { on, to } = live::next(self.chunk, at) else {
            unreachable!("it has two ways to go on")
        };
        ((to, to <= at), on)
    }

    /// Jumps if a register is one of some kinds.
    fn jump_kind(&mut self, at: u32, register: Reg, _: i32, wanted: u32) {
        let (to, on) = self.ways(at);
        let slot = self.slots[register as usize];
        if slot.is(wanted) {
            return self.go_to(to.0, to.1);
        }
        if !slot.can_be(wanted) {
            return self.go_to(on, false);
        }
        let slot = self.hold(register);
        let kind = self.kind(slot);
        let holds = match wanted.count_ones() {
            1 => self.is_among(kind, wanted),
            _ => {
                let other = i64::from((kinds::ALL & !wanted).trailing_zeros());
                self.builder.ins().icmp_imm_s(IntCC::NotEqual, kind, other)
            }
        };
        let (takes, goes_on) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(holds, takes, &[], goes_on, &[]);
        self.slots[register as usize].kinds = slot.kinds & wanted;
        self.go_from(takes, to.0, to.1);
        self.slots[register as usize].kinds = slot.kinds & !wanted;
        self.go_from(goes_on, on, false);
    }

    fn jump_true(&mut self, at: u32, register: Reg, _: i32, wanted: bool) {
        const NEVER: u32 = kinds::BARE;
        let (to, on) = self.ways(at);
        let slot = self.hold(register);
        if !slot.can_be(NEVER | kinds::BOOL) || slot.is(NEVER) {
            let is_true = !slot.is(NEVER);
            return match is_true == wanted {
                true => self.go_to(to.0, to.1),
                false => self.go_to(on, false),
            };
        }
        let holds = if slot.kinds == kinds::BOOL {
            self.half(slot)
        } else if !slot.can_be(kinds::BOOL) {
            let kind = self.kind(slot);
            self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, kind, 1)
        } else {
            let (kind, bits) = (self.kind(slot), self.bits(slot));
            let half = self.builder.ins().band_imm_u(bits, 0xff);
            let is_yes = self.builder.ins().icmp_imm_s(IntCC::NotEqual, half, 0);
            let is_bool = self.builder.ins().icmp_imm_s(IntCC::Equal, kind, 2);
            let is_other = self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, kind, 2);
            self.builder.ins().select(is_bool, is_yes, is_other)
        };
        let (yes, no) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(holds, yes, &[], no, &[]);
        let ways = [(yes, slot.kinds & !NEVER), (no, slot.kinds & (NEVER | kinds::BOOL))];
        for (is_true, (block, kinds)) in [true, false].into_iter().zip(ways) {
            self.slots[register as usize].kinds = kinds;
            match is_true == wanted {
                true => self.go_from(block, to.0, to.1),
                false => self.go_from(block, on, false),
            }
        }
    }

    fn compare(&mut self, at: u32, order: Order, a: Reg, b: Operand, wanted: bool) -> Then {
        let (on, by) = (self.seen.on[at as usize], self.seen.by[at as usize]);
        let left = Operand::Register(a);
        let is_equality = matches!(order, Order::Equal | Order::NotEqual);
        // `!=` asks the same as `==`, and wants the other answer.
        let wanted = wanted != (order == Order::NotEqual);
        let holds = if self.expect_number(at, left, on) && self.expect_number(at, b, by) {
            let (left, right) = (self.operand(left), self.operand(b));
            let can_be_whole = left.can_be(kinds::INTEGER) && right.can_be(kinds::INTEGER);
            let as_whole = can_be_whole.then(|| {
                let (left, right) = (self.bits(left), self.bits(right));
                let order = match order {
                    Order::Equal | Order::NotEqual => IntCC::Equal,
                    Order::Less => IntCC::SignedLessThan,
                    Order::LessEqual => IntCC::SignedLessThanOrEqual,
                    Order::Greater => IntCC::SignedGreaterThan,
                    Order::GreaterEqual => IntCC::SignedGreaterThanOrEqual,
                };
                let order = if wanted { order } else { order.complement() };
                self.builder.ins().icmp(order, left, right)
            });
            let as_decimals = (left.kinds | right.kinds != kinds::INTEGER).then(|| {
                let (left, right) = (self.as_decimal(left), self.as_decimal(right));
                let order = match order {
                    Order::Equal | Order::NotEqual => FloatCC::Equal,
                    Order::Less => FloatCC::LessThan,
                    Order::LessEqual => FloatCC::LessThanOrEqual,
                    Order::Greater => FloatCC::GreaterThan,
                    Order::GreaterEqual => FloatCC::GreaterThanOrEqual,
                };
                let holds = self.builder.ins().fcmp(order, left, right);
                self.unless(holds, wanted)
            });
            match (as_whole, as_decimals) {
                (Some(as_whole), Some(as_decimals)) => {
                    // Two whole numbers are not always what they are as decimals. The number for a
                    // decimal has a bit that the one for an integer has not.
                    let (left, right) = (self.kind(left), self.kind(right));
                    let either = self.builder.ins().bor(left, right);
                    let has_decimal =
                        self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, either, 3);
                    self.builder.ins().select(has_decimal, as_decimals, as_whole)
                }
                (Some(holds), None) | (None, Some(holds)) => holds,
                (None, None) => unreachable!("both are numbers"),
            }
        } else if is_equality && let Some(holds) = self.same(at, a, b, wanted) {
            holds
        } else {
            self.test_operands(at, a, b)
        };
        self.jump_if(at, holds);
        Then::Ended
    }

    fn unless(&mut self, holds: ir::Value, wanted: bool) -> ir::Value {
        if wanted { holds } else { self.builder.ins().icmp_imm_s(IntCC::Equal, holds, 0) }
    }

    fn test_operands(&mut self, at: u32, a: Reg, b: Operand) -> ir::Value {
        match b {
            Operand::Register(b) => self.test(at, &[a, b]),
            Operand::Constant(_) => self.test(at, &[a]),
        }
    }

    /// Whether two values that are no numbers are equal, where that is quick to say.
    fn same(&mut self, at: u32, a: Reg, b: Operand, wanted: bool) -> Option<ir::Value> {
        let (left, right) = (self.operand(Operand::Register(a)), self.operand(b));
        for (one, other) in [(left, right), (right, left)] {
            if one.is(kinds::NULL) {
                let kind = self.kind(other);
                let order = if wanted { IntCC::Equal } else { IntCC::NotEqual };
                return Some(self.builder.ins().icmp_imm_s(order, kind, 1));
            }
        }
        if left.is(kinds::BOOL) && right.is(kinds::BOOL) {
            let (left, right) = (self.half(left), self.half(right));
            let order = if wanted { IntCC::Equal } else { IntCC::NotEqual };
            return Some(self.builder.ins().icmp(order, left, right));
        }
        // The same string or instance is equal to itself.
        let seen = self.seen.on[at as usize] & kinds::ALL;
        if seen != kinds::STRING && seen != kinds::INSTANCE {
            return None;
        }
        let (left_kind, right_kind) = (self.kind(left), self.kind(right));
        let (left_half, right_half) = (self.bits(left), self.bits(right));
        let kinds = self.builder.ins().bxor(left_kind, right_kind);
        let halves = self.builder.ins().bxor(left_half, right_half);
        let differs = self.builder.ins().bor(kinds, halves);
        // Values without another half, or with one that is not all written, are none of these.
        let wanted_kind = self.is_among(left_kind, seen);
        let is_same = self.builder.ins().icmp_imm_s(IntCC::Equal, differs, 0);
        let is_same = self.builder.ins().band(is_same, wanted_kind);
        let [asks, on] = [(); 2].map(|()| self.builder.create_block());
        let holds = self.builder.append_block_param(on, I8);
        let answer = self.builder.ins().iconst(I8, i64::from(wanted));
        self.builder.ins().brif(is_same, on, &[answer.into()], asks, &[]);
        self.builder.switch_to_block(asks);
        // What it writes is written on this way only.
        let slots = self.slots.clone();
        let answer = self.test_operands(at, a, b);
        self.slots = slots;
        self.builder.ins().jump(on, &[answer.into()]);
        self.builder.switch_to_block(on);
        Some(holds)
    }

    /// Has the machine answer whether a comparison takes its jump.
    fn test(&mut self, at: u32, registers: &[Reg]) -> ir::Value {
        registers.iter().for_each(|register| self.write_one(*register));
        let place = self.place_of(at);
        let answer = self.help(help::test as *const () as usize, &[self.engine, place], &[I64])[0];
        let has_failed = self.builder.ins().icmp_imm_s(IntCC::Equal, answer, super::super::FAILED);
        self.check_not(has_failed, at, Why::Failed);
        self.builder.ins().icmp_imm_s(IntCC::NotEqual, answer, 0)
    }

    fn place_of(&mut self, at: u32) -> ir::Value {
        let place = &raw const self.chunk.code[at as usize];
        self.number(place.addr() as i64)
    }

    fn jump_is(&mut self, at: u32, a: Reg, b: Reg, wanted: bool) -> Then {
        if let Exact::Same(half) = self.slots[b as usize].exact
            && self.slots[b as usize].kinds == kinds::CLASS
            && let Some(met) = self.only_met(at)
            && met.is_instance
            && let Value::Class(class) = met.what
        {
            let is_it = class.kinds.iter().any(|kind| {
                // The class is known, so it is there.
                let wanted = self.known.iter().find_map(|value| match value {
                    Value::Class(class) if class.address() as u64 == half => Some(class.body),
                    _ => None,
                });
                wanted == Some(*kind)
            });
            self.expect_class(at, a, class);
            let (to, on) = self.ways(at);
            match is_it == wanted {
                true => self.go_to(to.0, to.1),
                false => self.go_to(on, false),
            }
            return Then::Ended;
        }
        let holds = self.test(at, &[a, b]);
        self.jump_if(at, holds);
        Then::Ended
    }

    // What is left to the machine

    /// Has the machine do an instruction, which finds everything in its registers.
    fn slow(&mut self, at: u32) {
        self.write_all(at);
        self.slow_written(at);
    }

    fn slow_written(&mut self, at: u32) {
        let place = self.place_of(at);
        let went = self.help(help::slow as *const () as usize, &[self.engine, place], &[I64])[0];
        self.pass_on(went);
        self.rebase();
    }

    /// Ends this call as well if one that it made has not simply answered. Everything has
    /// to be written by then.
    fn pass_on(&mut self, went: ir::Value) {
        let (stops, on) = (self.builder.create_block(), self.builder.create_block());
        self.builder.set_cold_block(stops);
        self.builder.ins().brif(went, stops, &[], on, &[]);
        self.builder.switch_to_block(stops);
        let nothing = self.number(0);
        self.builder.ins().return_(&[went, nothing]);
        self.builder.switch_to_block(on);
    }

    /// Finds the registers again after something that may have moved them.
    fn rebase(&mut self) {
        let start =
            self.load(In::Registers, self.frame, offset_of!(super::super::Frame, base) as i32);
        let flags = MemFlagsData::trusted();
        let stack = self.builder.ins().load(I64, flags, self.engine, self.places.stack);
        let start = self.builder.ins().ishl_imm_u(start, 4);
        self.base = self.builder.ins().iadd(stack, start);
    }

    /// The same for one whose answer is of a kind that is known.
    fn slow_giving(&mut self, at: u32, to: Reg, kinds: u32) {
        self.slow(at);
        self.slots[to as usize] = Slot { kinds, ..GONE };
    }

    /// The same for one whose answer is of the kind that it was before, going on so many
    /// instructions after it.
    fn slow_into(&mut self, at: u32, to: Reg, count: u32) {
        self.slow(at);
        self.forget(to);
        self.expect_answer(at, to, at + count);
    }

    /// Counts on an answer that is there already.
    fn expect_answer(&mut self, at: u32, to: Reg, next: u32) {
        if self.live.is_live(next, to) {
            self.expect(to, self.gave(at), next, Why::WrongAnswer);
        }
    }

    fn slow_call(&mut self, at: u32, first: Reg, count: u32) {
        self.slow(at);
        self.forget_from(first);
        self.expect_answer(at, first, at + count);
    }

    // Lists

    fn get_index(&mut self, at: u32, to: Reg, object: Reg, index: Reg) {
        let (on, by) = (self.seen.on[at as usize], self.seen.by[at as usize]);
        if self.is_plain_key(on, by)
            && self.narrow(object, kinds::MAP, at, Why::Wrong)
            && self.narrow(index, by, at, Why::Wrong)
        {
            let (map, key) = (self.hold(object), self.hold(index));
            let given = [self.half(map), self.kind(key), self.bits(key)];
            let found = self.help(help::look_up as *const () as usize, &given, &[I64, I64]);
            self.set(to, kinds::ALL, Held::Both(found[0], found[1]));
            return self.expect_answer(at, to, at + 1);
        }
        let is_list = on == kinds::LIST && by == kinds::INTEGER;
        if !is_list
            || !self.narrow(object, kinds::LIST, at, Why::Wrong)
            || !self.narrow(index, kinds::INTEGER, at, Why::Wrong)
        {
            return self.slow_into(at, to, 1);
        }
        let (list, index) = (self.hold(object), self.hold(index));
        let (list, index) = (self.half(list), self.half(index));
        let len = self.load(In::Heap, list, self.places.list_len);
        let is_inside = self.builder.ins().icmp(IntCC::UnsignedLessThan, index, len);
        let seen = self.gave(at);
        if seen & kinds::NULL == 0 {
            self.check(is_inside, at, Why::Wrong);
            let place = self.item(list, index);
            return self.read_into(to, In::Heap, place, 0, at);
        }
        let [reads, on] = [(); 2].map(|()| self.builder.create_block());
        let kind = self.builder.append_block_param(on, I64);
        let half = self.builder.append_block_param(on, I64);
        let (null, nothing) = (self.number(1), self.number(0));
        self.builder.ins().brif(is_inside, reads, &[], on, &[null.into(), nothing.into()]);
        self.builder.switch_to_block(reads);
        let place = self.item(list, index);
        let found = (self.load(In::Heap, place, 0), self.load(In::Heap, place, 8));
        self.builder.ins().jump(on, &[found.0.into(), found.1.into()]);
        self.builder.switch_to_block(on);
        self.set(to, kinds::ALL, Held::Both(kind, half));
    }

    /// Whether something was always the index of a map, and one that can only be found or not.
    fn is_plain_key(&self, on: u32, by: u32) -> bool {
        on == kinds::MAP && matches!(by, kinds::STRING | kinds::INTEGER)
    }

    /// Where an item of a list is.
    fn item(&mut self, list: ir::Value, index: ir::Value) -> ir::Value {
        let first = self.load(In::Heap, list, self.places.list_first);
        let far = self.builder.ins().ishl_imm_u(index, 4);
        self.builder.ins().iadd(first, far)
    }

    fn set_index(&mut self, at: u32, object: Reg, index: Reg, value: Reg) {
        let (on, by) = (self.seen.on[at as usize], self.seen.by[at as usize]);
        if self.is_plain_key(on, by)
            && self.narrow(object, kinds::MAP, at, Why::Wrong)
            && self.narrow(index, by, at, Why::Wrong)
        {
            let (map, key, value) = (self.hold(object), self.hold(index), self.hold(value));
            let (map, key) = (self.half(map), (self.kind(key), self.bits(key)));
            let given = [self.engine, map, key.0, key.1, self.kind(value), self.bits(value)];
            self.help(help::set_entry as *const () as usize, &given, &[]);
            return;
        }
        let is_list = on == kinds::LIST && by == kinds::INTEGER;
        if !is_list
            || !self.narrow(object, kinds::LIST, at, Why::Wrong)
            || !self.narrow(index, kinds::INTEGER, at, Why::Wrong)
        {
            return self.slow(at);
        }
        let slot = self.hold(value);
        let (list, index) = (self.hold(object), self.hold(index));
        let (list, index) = (self.half(list), self.half(index));
        let len = self.load(In::Heap, list, self.places.list_len);
        let is_inside = self.builder.ins().icmp(IntCC::UnsignedLessThan, index, len);
        let [writes, grows, on] = [(); 3].map(|()| self.builder.create_block());
        let base = self.builder.append_block_param(on, I64);
        self.builder.set_cold_block(grows);
        self.builder.ins().brif(is_inside, writes, &[], grows, &[]);

        self.builder.switch_to_block(grows);
        let before = (self.slots.clone(), self.base);
        self.slow(at);
        self.builder.ins().jump(on, &[self.base.into()]);
        (self.slots, self.base) = before;

        self.builder.switch_to_block(writes);
        let place = self.item(list, index);
        self.assign(place, 0, slot);
        self.builder.ins().jump(on, &[self.base.into()]);
        self.builder.switch_to_block(on);
        self.base = base;
    }

    // Properties

    /// The one thing that an instruction was ever used on.
    fn only_met(&self, at: u32) -> Option<Met> {
        match self.seen.met(at)[..] {
            [met] if self.seen.on[at as usize].count_ones() == 1 => Some(met),
            _ => None,
        }
    }

    /// Counts on a register having an instance of a class.
    fn expect_class(&mut self, at: u32, register: Reg, class: Gc<Class>) {
        self.narrow(register, kinds::INSTANCE, at, Why::Wrong);
        let wanted = Exact::Of(address(class));
        if self.slots[register as usize].exact == wanted {
            return;
        }
        let is_it = self.is_of(register, class);
        self.check(is_it, at, Why::Wrong);
        self.slots[register as usize].exact = wanted;
    }

    fn is_of(&mut self, register: Reg, class: Gc<Class>) -> ir::Value {
        self.knows(Value::Class(class));
        let slot = self.hold(register);
        let instance = self.half(slot);
        let found = self.load_fixed(instance, self.places.class);
        let wanted = self.number(address(class) as i64);
        self.builder.ins().icmp(IntCC::Equal, found, wanted)
    }

    fn fields(&mut self, object: Reg) -> ir::Value {
        let slot = self.hold(object);
        let instance = self.half(slot);
        self.load_fixed(instance, self.places.fields)
    }

    /// Where a map is expected to have the value for the name of a property, from what the
    /// interpreter found last. Goes to a block if it isn't there.
    fn entry(&mut self, at: u32, object: Reg, other: Block) -> Option<ir::Value> {
        const PAIR: i64 = size_of::<(Value, Value)>() as i64;
        let Op::Site(site) = self.chunk.code[at as usize + 1] else { return None };
        let (name, place) = self.chunk.sites[site as usize].entry()?;
        self.knows(Value::String(name));
        let slot = self.hold(object);
        let map = self.half(slot);
        let len = self.load(In::Heap, map, self.places.map_len);
        let is_inside =
            self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, len, place as i64);
        let looks = self.builder.create_block();
        self.builder.ins().brif(is_inside, looks, &[], other, &[]);
        self.builder.switch_to_block(looks);
        let pairs = self.load(In::Heap, map, self.places.map_pairs);
        let pair = self.builder.ins().iadd_imm_s(pairs, place as i64 * PAIR);
        let key_at = offset_of!((Value, Value), 0) as i32;
        let (kind, half) =
            (self.load(In::Heap, pair, key_at), self.load(In::Heap, pair, key_at + 8));
        let is_text = self.is_among(kind, kinds::STRING);
        let wanted = self.number(name.address() as i64);
        let is_name = self.builder.ins().icmp(IntCC::Equal, half, wanted);
        let is_it = self.builder.ins().band(is_text, is_name);
        let finds = self.builder.create_block();
        self.builder.ins().brif(is_it, finds, &[], other, &[]);
        self.builder.switch_to_block(finds);
        Some(self.builder.ins().iadd_imm_s(pair, offset_of!((Value, Value), 1) as i64))
    }

    /// Whether an instruction has only been used on maps, and is now.
    fn expect_map(&mut self, at: u32, object: Reg) -> bool {
        self.seen.on[at as usize] == kinds::MAP
            && matches!(self.chunk.code[at as usize + 1],
                Op::Site(site) if self.chunk.sites[site as usize].entry().is_some())
            && self.narrow(object, kinds::MAP, at, Why::Wrong)
    }

    fn get_entry(&mut self, at: u32, to: Reg, object: Reg) {
        let [other, on] = [(); 2].map(|()| self.builder.create_block());
        self.builder.set_cold_block(other);
        let [base, kind, half] = [(); 3].map(|()| self.builder.append_block_param(on, I64));
        self.hold(object);
        let found = self.entry(at, object, other).expect("it was found before");
        let value = (self.load(In::Heap, found, 0), self.load(In::Heap, found, 8));
        self.builder.ins().jump(on, &[self.base.into(), value.0.into(), value.1.into()]);
        let before = self.slots.clone();
        self.builder.switch_to_block(other);
        self.slow(at);
        let place = i32::from(to) * 16;
        let value = (
            self.load(In::Registers, self.base, place),
            self.load(In::Registers, self.base, place + 8),
        );
        self.builder.ins().jump(on, &[self.base.into(), value.0.into(), value.1.into()]);
        self.builder.switch_to_block(on);
        (self.slots, self.base) = (before, base);
        self.set(to, kinds::ALL, Held::Both(kind, half));
        self.expect_answer(at, to, at + 2);
    }

    fn set_entry_of(&mut self, at: u32, object: Reg, value: Reg) {
        let [other, on] = [(); 2].map(|()| self.builder.create_block());
        self.builder.set_cold_block(other);
        let base = self.builder.append_block_param(on, I64);
        self.hold(object);
        let slot = self.hold(value);
        let found = self.entry(at, object, other).expect("it was found before");
        self.assign(found, 0, slot);
        self.builder.ins().jump(on, &[self.base.into()]);
        let before = self.slots.clone();
        self.builder.switch_to_block(other);
        self.slow(at);
        self.builder.ins().jump(on, &[self.base.into()]);
        self.builder.switch_to_block(on);
        (self.slots, self.base) = (before, base);
    }

    fn get_property(&mut self, at: u32, to: Reg, object: Reg) {
        if self.expect_map(at, object) {
            return self.get_entry(at, to, object);
        }
        let met = self.seen.met(at);
        if let [Met { what: Value::Module(module), .. }] = met[..]
            && self.seen.on[at as usize] == kinds::MODULE
            && self.slots[object as usize].can_be(kinds::MODULE)
            && let Op::Site(site) = self.chunk.code[at as usize + 1]
            && let Some(Member::Host(get)) = module.member(self.chunk.sites[site as usize].name)
        {
            // The host works it out each time.
            self.expect_same(object, Value::Module(module), at);
            self.write_all(at);
            let get = self.number((&raw const *get).addr() as i64);
            let place = self.place_of(at);
            let (to_at, count) = (self.number(to.into()), self.number(0));
            let given = [self.engine, get, place, to_at, count];
            let answer = self.answer_of(help::native as *const () as usize, &given);
            self.set(to, kinds::ALL, Held::Both(answer.0, answer.1));
            return self.expect_answer(at, to, at + 2);
        }
        if met.iter().any(|met| met.is_instance && met.method.is_some()) {
            return self.get_through(at, to, object, &met);
        }
        let is_plain = self.seen.on[at as usize] == kinds::INSTANCE
            && !met.is_empty()
            && met.iter().all(|met| met.is_instance && met.place.is_some())
            && self.slots[object as usize].can_be(kinds::INSTANCE);
        if !is_plain {
            return self.slow_into(at, to, 2);
        }
        let classes: Vec<_> = met
            .iter()
            .filter_map(|met| match met.what {
                Value::Class(class) => Some((class, met.place? as i32 * 16)),
                _ => None,
            })
            .collect();
        if let Exact::Of(known) = self.slots[object as usize].exact
            && let Some((class, place)) = classes.iter().find(|class| address(class.0) == known)
        {
            self.knows(Value::Class(*class));
            let fields = self.fields(object);
            return self.read_into(to, In::Heap, fields, *place, at);
        }
        if let [(class, place)] = classes[..] {
            self.expect_class(at, object, class);
            let fields = self.fields(object);
            return self.read_into(to, In::Heap, fields, place, at);
        }
        self.narrow(object, kinds::INSTANCE, at, Why::Wrong);
        let on = self.builder.create_block();
        let far = self.builder.append_block_param(on, I64);
        for (place, (class, far)) in classes.iter().enumerate() {
            let far = self.number((*far).into());
            let is_it = self.is_of(object, *class);
            if place + 1 == classes.len() {
                self.check(is_it, at, Why::Wrong);
                self.builder.ins().jump(on, &[far.into()]);
            } else {
                let other = self.builder.create_block();
                self.builder.ins().brif(is_it, on, &[far.into()], other, &[]);
                self.builder.switch_to_block(other);
            }
        }
        self.builder.switch_to_block(on);
        let fields = self.fields(object);
        let place = self.builder.ins().iadd(fields, far);
        self.read_into(to, In::Heap, place, 0, at);
    }

    /// Reads a property that a getter works out, for some of the classes at least.
    fn get_through(&mut self, at: u32, to: Reg, object: Reg, met: &[Met]) {
        let ways: Vec<_> = met
            .iter()
            .filter_map(|met| match (met.what, met.method, met.place) {
                (Value::Class(class), Some(getter), _) if can_take(&getter.chunk, 0) => {
                    Some((class, Way::Getter(getter)))
                }
                (Value::Class(class), None, Some(place)) => Some((class, Way::Field(place))),
                _ => None,
            })
            .collect();
        let is_known = self.seen.on[at as usize] == kinds::INSTANCE
            && ways.len() == met.len()
            && self.slots[object as usize].can_be(kinds::INSTANCE);
        if !is_known {
            return self.slow_into(at, to, 2);
        }

        // Its registers are after all of this call's.
        let above = self.chunk.registers;
        let needed = ways.iter().filter_map(|(_, way)| match way {
            Way::Getter(getter) => Some(getter.chunk.registers),
            Way::Field(_) => None,
        });
        let needed = above + needed.max().unwrap_or(0);
        if let [(class, Way::Getter(getter))] = ways[..] {
            self.expect_class(at, object, class);
            self.check_room(at, needed, 1);
            self.begin_calls(at, above as Reg, 0, true);
            let answer = self.run_getter(at, object, getter);
            self.set(to, kinds::ALL, Held::Both(answer.0, answer.1));
            return self.expect_answer(at, to, at + 2);
        }

        // One after the other, until there is one that it is.
        self.narrow(object, kinds::INSTANCE, at, Why::Wrong);
        self.hold(object);
        self.check_room(at, needed, 1);
        self.begin_calls(at, above as Reg, 0, true);
        let on = self.builder.create_block();
        let [base, kind, half] = [(); 3].map(|()| self.builder.append_block_param(on, I64));
        let before = self.base;
        for (class, way) in ways {
            let is_it = self.is_of(object, class);
            let [reads, other] = [(); 2].map(|()| self.builder.create_block());
            self.builder.ins().brif(is_it, reads, &[], other, &[]);
            self.builder.switch_to_block(reads);
            let answer = match way {
                Way::Getter(getter) => self.run_getter(at, object, getter),
                Way::Field(place) => {
                    let (fields, place) = (self.fields(object), place as i32 * 16);
                    let kind = self.load(In::Heap, fields, place);
                    (kind, self.load(In::Heap, fields, place + 8))
                }
            };
            self.builder.ins().jump(on, &[self.base.into(), answer.0.into(), answer.1.into()]);
            self.builder.switch_to_block(other);
            self.base = before;
        }
        self.slow_written(at);
        let place = i32::from(to) * 16;
        let kind_now = self.load(In::Registers, self.base, place);
        let half_now = self.load(In::Registers, self.base, place + 8);
        self.builder.ins().jump(on, &[self.base.into(), kind_now.into(), half_now.into()]);
        self.builder.switch_to_block(on);
        self.base = base;
        self.set(to, kinds::ALL, Held::Both(kind, half));
        self.expect_answer(at, to, at + 2);
    }

    /// Calls a getter once everything is written and there is room for it.
    fn run_getter(&mut self, at: u32, object: Reg, getter: Gc<Function>) -> (ir::Value, ir::Value) {
        self.knows(Value::Function(getter));
        let above = self.chunk.registers;
        let slot = self.hold(object);
        self.put(In::Registers, self.base, above as i32 * 16, slot.kinds, slot.held);
        let function = self.number(getter.address() as i64);
        self.run_calls(at, &[(function, getter.chunk.clone(), above, 0)])
    }

    fn set_property(&mut self, at: u32, object: Reg, value: Reg) {
        if self.expect_map(at, object) {
            return self.set_entry_of(at, object, value);
        }
        let met = match self.only_met(at) {
            Some(met) if met.is_instance => met,
            _ => return self.slow(at),
        };
        let Value::Class(class) = met.what else { return self.slow(at) };
        let place = match (met.place, met.typed) {
            (Some(place), _) => place,
            (None, Some((place, wanted))) => {
                let wanted = allowed(wanted);
                if !self.slots[value as usize].can_be(wanted) {
                    return self.slow(at);
                }
                self.narrow(value, wanted, at, Why::Pause);
                place
            }
            (None, None) => return self.slow(at),
        };
        if !self.slots[object as usize].can_be(kinds::INSTANCE) {
            return self.slow(at);
        }
        self.expect_class(at, object, class);
        let slot = self.hold(value);
        let fields = self.fields(object);
        self.assign(fields, place as i32 * 16, slot);
    }

    // Types

    /// Goes on only if a register is of a type.
    fn expect_type(&mut self, at: u32, register: Reg, plan: u32) {
        let plan = &self.chunk.types[plan as usize];
        let wanted = allowed(plan.kinds);
        if self.slots[register as usize].is(wanted) {
            return;
        }
        let globals = self.wish.function.globals;
        // The class that it nearly always is, as long as its name still means the same.
        if let Some(class) = plan.met.class.get()
            && let Some(known) = plan.met.known.get()
            && let Some(place) = plan.classes.iter().find_map(|(_, wanted)| match wanted {
                Wanted::Global(place) if *place == plan.met.place.get() => Some(*place),
                _ => None,
            })
            && matches!(globals.get(place), Value::Class(now) if now == known)
            && self.slots[register as usize].can_be(kinds::INSTANCE)
            && self.wish.kinds.is_empty()
        {
            self.expect_class(at, register, class);
            if !globals.is_constant(place) {
                self.knows(Value::Class(known));
                let values = self.globals();
                let now = self.load(In::Heap, values, place as i32 * 16 + 8);
                let wanted = self.number(address(known) as i64);
                let is_it = self.builder.ins().icmp(IntCC::Equal, now, wanted);
                self.check(is_it, at, Why::Wrong);
            }
            return;
        }
        let holds = self.test(at, &[register]);
        self.check(holds, at, Why::Pause);
    }

    // Loops

    fn walk(&mut self, at: u32, place: Reg, from: Reg) {
        let seen = self.seen.on[at as usize];
        let is_sure = seen.count_ones() == 1
            && self.slots[from as usize].can_be(seen)
            && self.narrow(from, seen, at, Why::Wrong);
        self.slow(at);
        (place..place + 3).for_each(|register| self.forget(register));
        if !is_sure {
            return;
        }
        let stride = match seen {
            kinds::LIST | kinds::SET => 1,
            kinds::MAP => 2,
            _ => return,
        };
        self.slots[place as usize].kinds = kinds::LIST;
        let (nought, step) = (self.number(0), self.number(stride));
        for (register, held, exact) in
            [(place + 1, nought, Exact::Unknown), (place + 2, step, Exact::Same(stride as u64))]
        {
            let held = Held::Half(held);
            self.slots[register as usize] =
                Slot { kinds: kinds::INTEGER, exact, held, is_new: false };
        }
    }

    fn walk_range(&mut self, at: u32, place: Reg, first: Reg, last: Reg, is_whole: bool) {
        let (on, by) = (self.seen.on[at as usize], self.seen.by[at as usize]);
        if on != kinds::INTEGER
            || by != kinds::INTEGER
            || !self.narrow(first, kinds::INTEGER, at, Why::Wrong)
            || !self.narrow(last, kinds::INTEGER, at, Why::Wrong)
        {
            self.slow(at);
            for register in place..place + 3 {
                self.slots[register as usize] = Slot { kinds: kinds::INTEGER, ..GONE };
            }
            return;
        }
        let (first, last) = (self.hold(first), self.hold(last));
        let (first, last) = (self.half(first), self.half(last));
        let (apart, is_too_far) = self.builder.ins().ssub_overflow(last, first);
        self.check_not(is_too_far, at, Why::Pause);
        let count = match is_whole {
            true => {
                let (count, is_too_far) = {
                    let one = self.number(1);
                    self.builder.ins().sadd_overflow(apart, one)
                };
                self.check_not(is_too_far, at, Why::Pause);
                count
            }
            false => apart,
        };
        let nought = self.number(0);
        let count = self.builder.ins().smax(count, nought);
        self.set(place, kinds::INTEGER, Held::Half(first));
        self.set(place + 1, kinds::INTEGER, Held::Half(nought));
        self.set(place + 2, kinds::INTEGER, Held::Half(count));
    }

    fn next(&mut self, at: u32, place: Reg, value: Reg, key: Reg) -> Option<Then> {
        let (to, on) = self.ways(at);
        let seen = self.seen.on[at as usize];
        if seen & kinds::INSTANCE != 0 {
            // A generator goes on in the interpreter.
            return None;
        }
        if seen == 0 || !self.narrow(place, seen, at, Why::Wrong) {
            return None;
        }
        let slot = self.slots[place as usize];
        let stride = match self.slots[place as usize + 2].exact {
            Exact::Same(stride) => stride,
            _ => 0,
        };
        let [takes, goes_on] = [(); 2].map(|()| self.builder.create_block());
        if slot.kinds == kinds::INTEGER {
            for register in place + 1..place + 3 {
                self.narrow(register, kinds::INTEGER, at, Why::Wrong);
            }
            let [next, index, count] = [place, place + 1, place + 2].map(|register| {
                let slot = self.hold(register);
                self.half(slot)
            });
            let holds = self.builder.ins().icmp_imm_s(IntCC::SignedGreaterThan, count, 0);
            self.builder.ins().brif(holds, takes, &[], goes_on, &[]);
            self.go_from(goes_on, on, false);
            self.builder.switch_to_block(takes);
            let after = self.builder.ins().iadd_imm_s(next, 1);
            let index_after = self.builder.ins().iadd_imm_s(index, 1);
            let left = self.builder.ins().iadd_imm_s(count, -1);
            self.set(place, kinds::INTEGER, Held::Half(after));
            self.set(place + 1, kinds::INTEGER, Held::Half(index_after));
            self.set(place + 2, kinds::INTEGER, Held::Half(left));
            if key != NO_REGISTER {
                self.set(key, kinds::INTEGER, Held::Half(index));
            }
            self.set(value, kinds::INTEGER, Held::Half(next));
            self.go_to(to.0, to.1);
        } else if slot.kinds == kinds::LIST && (stride == 1 || stride == 2) {
            self.narrow(place + 1, kinds::INTEGER, at, Why::Wrong);
            let (list, index) = (self.hold(place), self.hold(place + 1));
            let (list, index) = (self.half(list), self.half(index));
            let len = self.load(In::Heap, list, self.places.list_len);
            let holds = self.builder.ins().icmp(IntCC::UnsignedLessThan, index, len);
            self.builder.ins().brif(holds, takes, &[], goes_on, &[]);
            let after = {
                self.builder.switch_to_block(takes);
                let from = self.item(list, index);
                if stride == 2 {
                    // Nothing can go wrong after the key is set.
                    self.read_into(value, In::Heap, from, 16, at);
                    if key != NO_REGISTER {
                        let held = self.load_as(In::Heap, kinds::ALL, from, 0);
                        self.set(key, kinds::ALL, held);
                    }
                } else {
                    self.read_into(value, In::Heap, from, 0, at);
                    if key != NO_REGISTER {
                        self.set(key, kinds::INTEGER, Held::Half(index));
                    }
                }
                self.builder.ins().iadd_imm_s(index, stride as i64)
            };
            let before = self.slots.clone();
            self.set(place + 1, kinds::INTEGER, Held::Half(after));
            self.go_to(to.0, to.1);
            // Nobody asks how far a loop got that has ended.
            self.slots = before;
            self.forget(value);
            if key != NO_REGISTER {
                self.forget(key);
            }
            self.go_from(goes_on, on, false);
        } else {
            let holds = self.test(at, &[place, place + 1, place + 2]);
            for register in [place, place + 1, place + 2] {
                let kinds = self.slots[register as usize].kinds;
                self.slots[register as usize] = Slot { kinds, ..GONE };
            }
            self.builder.ins().brif(holds, takes, &[], goes_on, &[]);
            self.go_from(goes_on, on, false);
            self.forget(value);
            if key != NO_REGISTER {
                self.forget(key);
            }
            self.go_from(takes, to.0, to.1);
        }
        Some(Then::Ended)
    }

    // Calls

    fn call(&mut self, at: u32, first: Reg, count: u16) {
        let callee = match self.only_met(at) {
            Some(Met { what: Value::Function(callee), .. }) => callee,
            _ => return self.slow_call(at, first, 1),
        };
        if callee.chunk.is_method || !can_take(&callee.chunk, count) {
            return self.slow_call(at, first, 1);
        }
        let (_, half) = halves(Value::Function(callee));
        if self.slots[first as usize].exact != Exact::Same(half) {
            if !self.narrow(first, kinds::FUNCTION, at, Why::Wrong) {
                return self.slow_call(at, first, 1);
            }
            let function = self.hold(first);
            let function = self.half(function);
            let found = self.load(In::Heap, function, self.places.chunk);
            let wanted = self.chunk_word(&callee.chunk);
            let is_it = self.builder.ins().icmp(IntCC::Equal, found, wanted);
            self.check(is_it, at, Why::Wrong);
        }
        let function = self.hold(first);
        let function = self.half(function);
        self.begin_calls(at, first, count, false);
        let answer = self.run_calls(at, &[(function, callee.chunk.clone(), first as usize, count)]);
        self.take_answer(at, first, at + 1, answer);
    }

    /// What a pointer to a chunk is, as a function has it.
    fn chunk_word(&mut self, chunk: &Rc<Chunk>) -> ir::Value {
        self.knows_chunk(chunk);
        // SAFETY: it is one pointer, and only compared.
        let word = unsafe { std::ptr::from_ref(chunk).cast::<usize>().read() };
        self.number(word as i64)
    }

    fn call_method(&mut self, at: u32, first: Reg, count: u16) {
        let on = self.seen.on[at as usize];
        if matches!(on, kinds::INTEGER | kinds::DECIMAL | kinds::NUMBER) {
            if !self.number_method(at, first, count, on) {
                self.slow_call(at, first, 2);
            }
            return;
        }
        if matches!(on, kinds::LIST | kinds::STRING | kinds::SET) {
            if !self.quick_method(at, first, count, on) {
                self.slow_call(at, first, 2);
            }
            return;
        }
        let met = self.seen.met(at);
        if let [Met { what: Value::Module(module), .. }] = met[..]
            && on == kinds::MODULE
            && self.slots[first as usize].can_be(kinds::MODULE)
            && self.quick_function(at, first, count, module)
        {
            return;
        }
        if let [Met { what: Value::Maker(class), .. }] = met[..]
            && on == kinds::OBJECT
            && self.host_method(at, first, count, class)
        {
            return;
        }
        let mut methods = Vec::new();
        for met in &met {
            if let (Value::Class(class), Some(method)) = (met.what, met.method)
                && can_take(&method.chunk, count)
            {
                methods.push((class, met.is_instance, method));
            }
        }
        let is_known = !methods.is_empty()
            && methods.len() == met.len()
            && on.count_ones() == 1
            && self.slots[first as usize].can_be(on)
            && (methods.len() == 1 || on == kinds::INSTANCE);
        if !is_known {
            return self.slow_call(at, first, 2);
        }
        if let Exact::Of(known) = self.slots[first as usize].exact
            && methods.iter().any(|method| address(method.0) == known)
        {
            methods.retain(|method| address(method.0) == known);
        }
        if let [(class, is_instance, method)] = methods[..] {
            if is_instance {
                self.expect_class(at, first, class);
            } else {
                self.expect_same(first, Value::Class(class), at);
            }
            self.knows(Value::Function(method));
            self.begin_calls(at, first, count, true);
            let function = self.number(method.address() as i64);
            let answer =
                self.run_calls(at, &[(function, method.chunk.clone(), first as usize, count)]);
            return self.take_answer(at, first, at + 2, answer);
        }

        // One after the other, until there is one that it is.
        self.narrow(first, kinds::INSTANCE, at, Why::Wrong);
        self.hold(first);
        let object = self.slots[first as usize];
        self.begin_calls(at, first, count, true);
        let on = self.builder.create_block();
        let [base, kind, half] = [(); 3].map(|()| self.builder.append_block_param(on, I64));
        let before = (self.slots.clone(), self.base);
        for (class, _, method) in methods {
            self.slots[first as usize] = object;
            let is_it = self.is_of(first, class);
            let [calls, other] = [(); 2].map(|()| self.builder.create_block());
            self.builder.ins().brif(is_it, calls, &[], other, &[]);
            self.builder.switch_to_block(calls);
            self.knows(Value::Function(method));
            let function = self.number(method.address() as i64);
            let answer =
                self.run_calls(at, &[(function, method.chunk.clone(), first as usize, count)]);
            self.builder.ins().jump(on, &[self.base.into(), answer.0.into(), answer.1.into()]);
            self.builder.switch_to_block(other);
            (self.slots, self.base) = (before.0.clone(), before.1);
        }
        self.slow_written(at);
        let place = i32::from(first) * 16;
        let answer = (
            self.load(In::Registers, self.base, place),
            self.load(In::Registers, self.base, place + 8),
        );
        self.builder.ins().jump(on, &[self.base.into(), answer.0.into(), answer.1.into()]);
        self.builder.switch_to_block(on);
        self.base = base;
        self.forget_from(first);
        self.set(first, kinds::ALL, Held::Both(kind, half));
        self.expect_answer(at, first, at + 2);
    }

    /// Writes all that others need to know during a call: the arguments, and what is still
    /// used after it, whether it fails or not.
    fn begin_calls(&mut self, at: u32, first: Reg, count: u16, is_method: bool) {
        for register in 0..self.slots.len() as Reg {
            let is_given = if is_method { register >= first } else { register > first };
            let is_needed = match register < first {
                true => self.live.is_live(at, register),
                false => is_given && register <= first + count,
            };
            if is_needed {
                self.write_one(register);
            }
        }
    }

    /// Makes calls whose arguments are written, the last first, each with the function, its
    /// code, its first register and how many arguments there are. Those before the last have
    /// begun, and wait for it. Answers what the first gives.
    fn run_calls(
        &mut self,
        at: u32,
        calls: &[(ir::Value, Rc<Chunk>, usize, u16)],
    ) -> (ir::Value, ir::Value) {
        const FRAME: i32 = size_of::<super::super::Frame>() as i32;
        let flags = MemFlagsData::trusted();
        let count = calls.len() as i32;

        // Whether there is room for all of them, in the registers, the frames, and on the
        // stack of the machine itself.
        let last = calls.iter().map(|call| call.2 + call.1.registers).max().unwrap_or(0);
        let end = self.builder.ins().iadd_imm_s(self.base, last as i64 * 16);
        let limit = self.builder.ins().load(I64, flags, self.engine, self.places.stack_end);
        let is_full = self.builder.ins().icmp(IntCC::UnsignedGreaterThan, end, limit);
        self.check_not(is_full, at, Why::Pause);
        let lowest = self.builder.ins().load(I64, flags, self.engine, self.places.lowest);
        let here = self.builder.ins().get_stack_pointer(I64);
        let is_deep = self.builder.ins().icmp(IntCC::UnsignedLessThan, here, lowest);
        self.check_not(is_deep, at, Why::Pause);
        let top = self.builder.ins().iadd_imm_s(self.frame, i64::from(FRAME * count));
        let limit = self.number(self.places.limit as i64);
        let is_deep = self.builder.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, top, limit);
        self.check_not(is_deep, at, Why::Pause);

        let has_site = matches!(self.chunk.code[at as usize + 1], Op::Site(_));
        let next = self.place_of(at + 1 + u32::from(has_site));
        self.store(In::Registers, next, self.frame, offset_of!(super::super::Frame, pc) as i32);
        let start =
            self.load(In::Registers, self.frame, offset_of!(super::super::Frame, base) as i32);
        for (place, (function, chunk, first, given)) in calls.iter().enumerate() {
            let frame = FRAME * (place as i32 + 1);
            let part = In::Registers;
            let function_at = offset_of!(super::super::Frame, function) as i32;
            self.store(part, *function, self.frame, frame + function_at);
            let base = self.builder.ins().iadd_imm_s(start, *first as i64);
            let base_at = offset_of!(super::super::Frame, base) as i32;
            self.store(part, base, self.frame, frame + base_at);
            // Those that it was not given, and for one that waits, all that it has.
            let clears_to = match place + 1 == calls.len() {
                true => 1 + chunk.parameters,
                false => {
                    let code = chunk.code.as_ptr().addr() as i64;
                    let code = self.number(code);
                    let pc_at = offset_of!(super::super::Frame, pc) as i32;
                    self.store(part, code, self.frame, frame + pc_at);
                    chunk.registers
                }
            };
            let nothing = self.number(0);
            for register in 1 + usize::from(*given)..clears_to {
                let far = (first + register) as i32 * 16;
                self.store(part, nothing, self.base, far);
            }
            self.knows_chunk(chunk);
        }

        let entry = self.signature(entry_signature());
        let mut answer = (self.base, self.base);
        for (place, (_, chunk, first, _)) in calls.iter().enumerate().rev() {
            let frame = FRAME * (place as i32 + 1);
            let end = self.builder.ins().iadd_imm_s(self.frame, i64::from(frame + FRAME));
            self.builder.ins().store(flags, end, self.engine, self.places.frames_end);
            let its_frame = self.builder.ins().iadd_imm_s(self.frame, i64::from(frame));
            let base = self.builder.ins().iadd_imm_s(self.base, *first as i64 * 16);
            let code = self.number((&raw const chunk.own_code.entry).addr() as i64);
            let code = self.builder.ins().load(I64, flags, code, 0);
            let given = [self.engine, base, its_frame];
            let call = self.builder.ins().call_indirect(entry, code, &given);
            let results = self.builder.inst_results(call);
            answer = (results[0], results[1]);

            let [stops, on] = [(); 2].map(|()| self.builder.create_block());
            self.builder.set_cold_block(stops);
            let is_over =
                self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, answer.0, GAVE_UP);
            self.builder.ins().brif(is_over, stops, &[], on, &[]);
            self.builder.switch_to_block(stops);
            self.builder.ins().return_(&[answer.0, answer.1]);
            self.builder.switch_to_block(on);
            self.rebase();
        }
        let end = self.builder.ins().iadd_imm_s(self.frame, i64::from(FRAME));
        self.builder.ins().store(flags, end, self.engine, self.places.frames_end);
        answer
    }

    /// Puts what a call gave in its first register. All after that are gone.
    fn take_answer(
        &mut self,
        at: u32,
        first: Reg,
        next: u32,
        (kind, half): (ir::Value, ir::Value),
    ) {
        self.forget_from(first);
        self.set(first, kinds::ALL, Held::Both(kind, half));
        self.expect_answer(at, first, next);
    }

    fn make_new(&mut self, at: u32, to: Reg, first: Reg, count: u16) {
        let class = match self.only_met(at) {
            Some(Met { what: Value::Class(class), is_instance: false, .. }) => class,
            _ => return self.slow_new(at, to, first),
        };
        let mut callees = Vec::new();
        if let Some(constructor) = class.constructor {
            callees.push((constructor, first as usize, count));
        }
        let mut above = self.chunk.registers;
        if let Some(constructor) = class.constructor {
            above = first as usize + constructor.chunk.registers;
        }
        for initializer in class.initializers.iter().rev() {
            let base = above.max(first as usize);
            callees.push((*initializer, base, 0));
            above = base + initializer.chunk.registers;
        }
        let is_fine = !class.is_guarded
            && self.slots[first as usize].can_be(kinds::CLASS)
            && callees.iter().all(|call| {
                can_take(&call.0.chunk, call.2) && call.0.chunk.registers < MOST_CLEARED
            });
        if !is_fine {
            return self.slow_new(at, to, first);
        }
        self.expect_same(first, Value::Class(class), at);
        if !callees.is_empty() {
            self.check_room(at, above, callees.len());
        }
        let class_at = self.number(address(class) as i64);
        let made =
            self.help(help::instance as *const () as usize, &[self.engine, class_at], &[I64])[0];
        let mut slot = Slot::new(kinds::INSTANCE, Held::Half(made));
        slot.exact = Exact::Of(address(class));
        self.slots[to as usize] = slot;
        self.slots[first as usize] = slot;
        if callees.is_empty() {
            return self.forget_from_but(first, to);
        }
        self.begin_calls(at, first, count, true);
        // Reports ask what was being made.
        self.write_one(to);
        let instance = Slot { ..slot };
        let calls: Vec<_> = callees
            .into_iter()
            .map(|(callee, base, count)| {
                if base != first as usize {
                    self.put(
                        In::Registers,
                        self.base,
                        base as i32 * 16,
                        instance.kinds,
                        instance.held,
                    );
                }
                self.knows(Value::Function(callee));
                let function = self.number(callee.address() as i64);
                (function, callee.chunk.clone(), base, count)
            })
            .collect();
        self.run_calls(at, &calls);
        self.forget_from_but(first, to);
    }

    /// Forgets the registers that a call has used, but for one that got something else.
    fn forget_from_but(&mut self, first: Reg, kept: Reg) {
        let slot = self.slots[kept as usize];
        self.forget_from(first);
        self.slots[kept as usize] = slot;
    }

    /// Sees that calls can't fail for want of room once something is done for them.
    fn check_room(&mut self, at: u32, registers: usize, count: usize) {
        let flags = MemFlagsData::trusted();
        let end = self.builder.ins().iadd_imm_s(self.base, registers as i64 * 16);
        let limit = self.builder.ins().load(I64, flags, self.engine, self.places.stack_end);
        let is_full = self.builder.ins().icmp(IntCC::UnsignedGreaterThan, end, limit);
        self.check_not(is_full, at, Why::Pause);
        let lowest = self.builder.ins().load(I64, flags, self.engine, self.places.lowest);
        let here = self.builder.ins().get_stack_pointer(I64);
        let is_deep = self.builder.ins().icmp(IntCC::UnsignedLessThan, here, lowest);
        self.check_not(is_deep, at, Why::Pause);
        let size = size_of::<super::super::Frame>() * count;
        let top = self.builder.ins().iadd_imm_s(self.frame, size as i64);
        let limit = self.number(self.places.limit as i64);
        let is_deep = self.builder.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, top, limit);
        self.check_not(is_deep, at, Why::Pause);
    }

    fn slow_new(&mut self, at: u32, to: Reg, first: Reg) {
        self.slow(at);
        self.forget_from(first);
        self.forget(to);
        self.expect(to, kinds::INSTANCE, at + 1, Why::WrongAnswer);
    }

    // What the library has that is worth doing here

    /// Calls a method of a number, or does without a call. Answers false if it can't.
    fn number_method(&mut self, at: u32, first: Reg, count: u16, on: u32) -> bool {
        let Op::Site(site) = self.chunk.code[at as usize + 1] else { return false };
        let name = self.chunk.sites[site as usize].name;
        if !self.narrow(first, on, at, Why::Wrong) {
            return false;
        }
        let gives_whole = self.gave(at) == kinds::INTEGER;
        let answer = match (self.machine.names.text(name), count) {
            ("floor", 0) if gives_whole => Some(self.whole(at, first, Whole::Floor)),
            ("ceil", 0) if gives_whole => Some(self.whole(at, first, Whole::Ceil)),
            ("round", 0) if gives_whole => Some(self.whole(at, first, Whole::Round)),
            ("abs", 0) => Some(self.absolute(at, first)),
            ("clamp", 2) => self.clamp(at, first),
            ("toString", 0) if self.slots[first as usize].is(kinds::INTEGER) => {
                let number = self.hold(first);
                let given = [self.engine, self.half(number)];
                let made = self.help(help::digits as *const () as usize, &given, &[I64])[0];
                Some(Slot::new(kinds::STRING, Held::Half(made)))
            }
            _ => None,
        };
        if let Some(answer) = answer {
            self.forget_from(first);
            self.slots[first as usize] = answer;
            self.expect_answer(at, first, at + 2);
            return true;
        }
        let method = self.machine.methods.number.find(name);
        let Some(method) = method.filter(|method| takes(method.arity, count)) else {
            return false;
        };
        let method = (&raw const *method).addr() as i64;
        self.begin_calls(at, first, count, true);
        let given = [method, first.into(), count.into()].map(|it| self.number(it));
        let place = self.place_of(at);
        let given = [self.engine, given[0], place, given[1], given[2]];
        self.rust(at, first, help::number_method as *const () as usize, &given);
        true
    }

    /// Makes a number whole. What is too large for that is left to the interpreter.
    fn whole(&mut self, at: u32, register: Reg, way: Whole) -> Slot {
        let slot = self.hold(register);
        if slot.kinds == kinds::INTEGER {
            return Slot { is_new: true, ..slot };
        }
        // Something whole stays what it is on the way there and back, if it is small enough.
        let x = self.as_decimal(slot);
        let x = match way {
            Whole::Floor => self.builder.ins().floor(x),
            Whole::Ceil => self.builder.ins().ceil(x),
            Whole::Truncate => self.builder.ins().trunc(x),
            Whole::Round => {
                // Halves go away from nought. What is behind the point is exact, so nothing
                // just below a half is taken for one.
                let near = self.builder.ins().trunc(x);
                let rest = self.builder.ins().fsub(x, near);
                let rest = self.builder.ins().fabs(rest);
                let [half, one] = [0.5, 1.0].map(|it| self.builder.ins().f64const(it));
                let step = self.builder.ins().fcopysign(one, x);
                let far = self.builder.ins().fadd(near, step);
                let is_far = self.builder.ins().fcmp(FloatCC::GreaterThanOrEqual, rest, half);
                self.builder.ins().select(is_far, far, near)
            }
        };
        let size = self.builder.ins().fabs(x);
        let most = self.builder.ins().f64const(9.0e15);
        let is_fine = self.builder.ins().fcmp(FloatCC::LessThan, size, most);
        self.check(is_fine, at, Why::Pause);
        let answer = self.builder.ins().fcvt_to_sint_sat(I64, x);
        Slot::new(kinds::INTEGER, Held::Half(answer))
    }

    /// A number without its sign. The lowest whole number has none that is.
    fn absolute(&mut self, at: u32, register: Reg) -> Slot {
        let slot = self.hold(register);
        if slot.kinds == kinds::DECIMAL {
            let x = self.decimal(slot);
            let answer = self.builder.ins().fabs(x);
            return Slot::new(kinds::DECIMAL, Held::Decimal(answer));
        }
        let (kind, bits) = (self.kind(slot), self.bits(slot));
        let is_lowest = self.builder.ins().icmp_imm_s(IntCC::Equal, bits, i64::MIN);
        let is_whole = self.builder.ins().icmp_imm_s(IntCC::Equal, kind, 3);
        let is_too_large = self.builder.ins().band(is_lowest, is_whole);
        self.check_not(is_too_large, at, Why::Pause);
        let whole = self.builder.ins().iabs(bits);
        if slot.kinds == kinds::INTEGER {
            return Slot::new(kinds::INTEGER, Held::Half(whole));
        }
        let decimal = self.builder.ins().band_imm_s(bits, i64::MAX);
        let answer = self.builder.ins().select(is_whole, whole, decimal);
        Slot::new(kinds::NUMBER, Held::Both(kind, answer))
    }

    /// `number.clamp(low, high)`, if all of them can be numbers. It answers one of the three as it
    /// is, so of whole numbers and decimals either can come out.
    fn clamp(&mut self, at: u32, first: Reg) -> Option<Slot> {
        let registers = [first, first + 1, first + 2];
        if !registers.iter().all(|it| self.slots[*it as usize].can_be(kinds::NUMBER)) {
            return None;
        }
        let slots = registers.map(|register| {
            self.narrow(register, kinds::NUMBER, at, Why::Pause);
            self.hold(register)
        });
        let [number, low, high] = slots;
        if slots.iter().any(|slot| slot.kinds == kinds::NUMBER) {
            let mut given = Vec::new();
            for slot in slots {
                given.extend([self.kind(slot), self.bits(slot)]);
            }
            let answer = self.help(help::clamp as *const () as usize, &given, &[I64, I64]);
            let is_fine =
                self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThan, answer[0], GAVE_UP);
            self.check(is_fine, at, Why::Pause);
            return Some(Slot::new(kinds::NUMBER, Held::Both(answer[0], answer[1])));
        }
        let is_wrong = self.is_less(high, low);
        self.check_not(is_wrong, at, Why::Pause);
        let (is_below, is_above) = (self.is_less(number, low), self.is_less(high, number));
        let all = slots.iter().fold(0, |all, slot| all | slot.kinds);
        Some(match all {
            kinds::INTEGER => {
                let halves = slots.map(|slot| self.bits(slot));
                Slot::new(all, Held::Half(self.pick(is_below, is_above, halves)))
            }
            kinds::DECIMAL => {
                let halves = slots.map(|slot| self.decimal(slot));
                Slot::new(all, Held::Decimal(self.pick(is_below, is_above, halves)))
            }
            _ => {
                let kinds = slots.map(|slot| self.kind(slot));
                let halves = slots.map(|slot| self.bits(slot));
                let kind = self.pick(is_below, is_above, kinds);
                Slot::new(all, Held::Both(kind, self.pick(is_below, is_above, halves)))
            }
        })
    }

    /// The second of three if something is below, the last if it is above, or else the first.
    fn pick(
        &mut self,
        is_below: ir::Value,
        is_above: ir::Value,
        [number, low, high]: [ir::Value; 3],
    ) -> ir::Value {
        let rest = self.builder.ins().select(is_above, high, number);
        self.builder.ins().select(is_below, low, rest)
    }

    /// Whether one number is less than another, where the kind of both is known. Two whole ones are
    /// compared as they are, as large ones would be the same as decimals.
    fn is_less(&mut self, a: Slot, b: Slot) -> ir::Value {
        if a.kinds == kinds::INTEGER && b.kinds == kinds::INTEGER {
            let (a, b) = (self.bits(a), self.bits(b));
            return self.builder.ins().icmp(IntCC::SignedLessThan, a, b);
        }
        let (a, b) = (self.as_decimal(a), self.as_decimal(b));
        self.builder.ins().fcmp(FloatCC::LessThan, a, b)
    }

    /// A method of a list or a string. Answers false if it is none of these.
    fn quick_method(&mut self, at: u32, first: Reg, count: u16, on: u32) -> bool {
        let Op::Site(site) = self.chunk.code[at as usize + 1] else { return false };
        let name = self.machine.names.text(self.chunk.sites[site as usize].name);
        if !self.narrow(first, on, at, Why::Wrong) {
            return false;
        }
        match (on, name, count) {
            (kinds::LIST, "length", 0) => {
                let list = self.hold(first);
                let list = self.half(list);
                let len = self.load(In::Heap, list, self.places.list_len);
                self.forget_from(first);
                self.set(first, kinds::INTEGER, Held::Half(len));
                return true;
            }
            (kinds::STRING, "length", 0) => {
                let text = self.hold(first);
                let text = self.half(text);
                let length = self.help(help::length as *const () as usize, &[text], &[I64])[0];
                self.forget_from(first);
                self.set(first, kinds::INTEGER, Held::Half(length));
                return true;
            }
            (kinds::LIST, "push", 1) => {
                self.push(at, first);
                return true;
            }
            _ => {}
        }
        // All of these are called in the same way.
        let methods = &self.machine.methods;
        let name = self.chunk.sites[site as usize].name;
        let found = match on {
            kinds::LIST => methods.list.find(name).map(|it| ((&raw const *it).addr(), it.arity)),
            kinds::STRING => {
                methods.string.find(name).map(|it| ((&raw const *it).addr(), it.arity))
            }
            _ => methods.set.find(name).map(|it| ((&raw const *it).addr(), it.arity)),
        };
        let Some((method, _)) = found.filter(|found| takes(found.1, count)) else {
            return false;
        };
        let object = self.hold(first);
        let object = self.half(object);
        self.begin_calls(at, first, count, true);
        let given = [method as i64, first.into(), count.into()].map(|it| self.number(it));
        let place = self.place_of(at);
        let given = [self.engine, given[0], object, place, given[1], given[2]];
        self.rust(at, first, help::method as *const () as usize, &given);
        true
    }

    /// A method of an instance of the host's. Answers false if it has no such.
    fn host_method(&mut self, at: u32, first: Reg, count: u16, class: Gc<HostClass>) -> bool {
        let Op::Site(site) = self.chunk.code[at as usize + 1] else { return false };
        // The classes of the host stay for as long as the interpreter.
        let Some(method) = class.method(self.chunk.sites[site as usize].name) else { return false };
        if !takes(method.arity, count) || !self.narrow(first, kinds::OBJECT, at, Why::Wrong) {
            return false;
        }
        let object = self.hold(first);
        let object = self.half(object);
        let found = self.load_fixed(object, self.places.host_class);
        let wanted = self.number(class.address() as i64);
        let is_it = self.builder.ins().icmp(IntCC::Equal, found, wanted);
        self.check(is_it, at, Why::Wrong);
        self.begin_calls(at, first, count, true);
        let method = self.number((&raw const *method).addr() as i64);
        let place = self.place_of(at);
        let (first_at, count) = (self.number(first.into()), self.number(count.into()));
        let given = [self.engine, method, object, place, first_at, count];
        self.rust(at, first, help::host_method as *const () as usize, &given);
        true
    }

    /// Calls one of the functions that call something written in Rust, and takes its answer.
    fn rust(&mut self, at: u32, first: Reg, function: usize, given: &[ir::Value]) {
        let answer = self.answer_of(function, given);
        self.take_answer(at, first, at + 2, answer);
    }

    /// The same, before the answer is anywhere.
    fn answer_of(&mut self, function: usize, given: &[ir::Value]) -> (ir::Value, ir::Value) {
        let answer = self.help(function, given, &[I64, I64]);
        let is_over =
            self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, answer[0], GAVE_UP);
        let [stops, on] = [(); 2].map(|()| self.builder.create_block());
        self.builder.set_cold_block(stops);
        self.builder.ins().brif(is_over, stops, &[], on, &[]);
        self.builder.switch_to_block(stops);
        self.builder.ins().return_(&[answer[0], answer[1]]);
        self.builder.switch_to_block(on);
        self.rebase();
        (answer[0], answer[1])
    }

    /// `list.push(item)`
    fn push(&mut self, at: u32, first: Reg) {
        let (list, item) = (self.hold(first), self.hold(first + 1));
        let list = self.half(list);
        let len = self.load(In::Heap, list, self.places.list_len);
        let room = self.load(In::Heap, list, self.places.list_room);
        let most = self.number(MAX_ITEMS as i64);
        let room = self.builder.ins().umin(room, most);
        let has_room = self.builder.ins().icmp(IntCC::UnsignedLessThan, len, room);
        let [writes, grows, asks, on] = [(); 4].map(|()| self.builder.create_block());
        let base = self.builder.append_block_param(on, I64);
        let answer = self.builder.append_block_param(on, I64);
        self.builder.set_cold_block(grows);
        self.builder.set_cold_block(asks);
        self.builder.ins().brif(has_room, writes, &[], grows, &[]);

        self.builder.switch_to_block(grows);
        let before = (self.slots.clone(), self.base);
        self.slow(at);
        let grown = self.load(In::Registers, self.base, i32::from(first) * 16 + 8);
        self.builder.ins().jump(on, &[self.base.into(), grown.into()]);
        (self.slots, self.base) = before;

        self.builder.switch_to_block(writes);
        let place = self.item(list, len);
        self.put(In::Heap, place, 0, item.kinds, item.held);
        let more = self.builder.ins().iadd_imm_s(len, 1);
        self.store(In::Heap, more, list, self.places.list_len);
        // The heap counts what it is asked for.
        let flags = MemFlagsData::trusted();
        let left = self.builder.ins().load(I64, flags, self.engine, self.places.allowance);
        let left = self.builder.ins().iadd_imm_s(left, -(size_of::<Value>() as i64));
        self.builder.ins().store(flags, left, self.engine, self.places.allowance);
        let is_enough = self.builder.ins().icmp_imm_s(IntCC::SignedLessThan, left, 0);
        let given = [self.base.into(), more.into()];
        self.builder.ins().brif(is_enough, asks, &[], on, &given);
        self.builder.switch_to_block(asks);
        self.help(help::ask as *const () as usize, &[self.engine], &[]);
        self.builder.ins().jump(on, &given);

        self.builder.switch_to_block(on);
        self.base = base;
        self.forget_from(first);
        self.set(first, kinds::INTEGER, Held::Half(answer));
    }

    /// A function of a module. Answers false if it is none of these.
    fn quick_function(&mut self, at: u32, first: Reg, count: u16, module: Gc<Module>) -> bool {
        let Op::Site(site) = self.chunk.code[at as usize + 1] else { return false };
        let name = self.chunk.sites[site as usize].name;
        let Some(native) = module.methods.get(&name) else { return false };
        let seen = self.gave(at);
        let one = |name: &str| native.name.strip_prefix("math.") == Some(name) && count == 1;
        let argument = first + 1;
        let number = |making: &mut Self, register: Reg| {
            let slot = making.slots[register as usize];
            if slot.is(kinds::NUMBER) {
                return true;
            }
            slot.can_be(kinds::NUMBER)
                && seen & !(kinds::NUMBER | kinds::BOOL) == 0
                && making.narrow(register, kinds::NUMBER, at, Why::Wrong)
        };
        if !takes(native.arity, count) {
            return false;
        }
        if one("sqrt()") || one("sin()") || one("cos()") {
            self.expect_same(first, Value::Module(module), at);
            if !number(self, argument) {
                return false;
            }
            let slot = self.hold(argument);
            let x = self.as_decimal(slot);
            let answer = match native.name {
                "math.sqrt()" => self.builder.ins().sqrt(x),
                "math.sin()" => self.help(help::sin as *const () as usize, &[x], &[F64])[0],
                _ => self.help(help::cos as *const () as usize, &[x], &[F64])[0],
            };
            self.forget_from(first);
            self.set(first, kinds::DECIMAL, Held::Decimal(answer));
            return true;
        }
        let way =
            [("floor()", Whole::Floor), ("ceil()", Whole::Ceil), ("truncate()", Whole::Truncate)];
        let way = way.into_iter().find(|(name, _)| one(name)).map(|(_, way)| way);
        if let Some(way) = way.filter(|_| seen == kinds::INTEGER) {
            self.expect_same(first, Value::Module(module), at);
            if !number(self, argument) {
                return false;
            }
            let answer = self.whole(at, argument, way);
            self.forget_from(first);
            self.slots[first as usize] = answer;
            return true;
        }
        if one("abs()") {
            self.expect_same(first, Value::Module(module), at);
            if !number(self, argument) {
                return false;
            }
            let answer = self.absolute(at, argument);
            self.forget_from(first);
            self.slots[first as usize] = answer;
            self.expect_answer(at, first, at + 2);
            return true;
        }
        self.expect_same(first, Value::Module(module), at);
        self.begin_calls(at, first, count, true);
        let native = self.number((&raw const **native).addr() as i64);
        let place = self.place_of(at);
        let (first_at, count) = (self.number(first.into()), self.number(count.into()));
        let given = [self.engine, native, place, first_at, count];
        self.rust(at, first, help::native as *const () as usize, &given);
        true
    }
}

/// Whether a function can be called with so many arguments just as they are.
fn can_take(chunk: &Chunk, count: u16) -> bool {
    chunk.required <= count.into() && !chunk.rest
}

/// Whether something written in Rust can be.
fn takes(Arity(low, high): Arity, count: u16) -> bool {
    (low.into()..=high.into()).contains(&count)
}
