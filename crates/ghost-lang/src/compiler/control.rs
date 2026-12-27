//! Conditions, loops, `switch`, and what happens when something fails.

use super::{Compiler, Loop};
use crate::bytecode::{Handler, NO_REGISTER, Op, Reg};
use crate::source::Span;
use crate::tree::{
    BinaryOp, Block, Case, Expr, ExprId, ExprKind, For, ForIn, LogicalOp, Test, Try, UnaryOp,
};

impl Compiler<'_> {
    /// Compiles something that decides what runs next. With somewhere to put
    /// it, the value of the block that ran is kept, and is null if none did.
    pub(super) fn control(&mut self, id: ExprId, to: Option<Reg>) {
        let tree = self.tree;
        let span = tree[id].span;
        match &tree[id].kind {
            ExprKind::If { branches, otherwise } => self.branches(branches, otherwise.as_ref(), to),
            ExprKind::While { condition, body } => {
                self.begin_loop();
                let test = self.emit_jump();
                let top = self.here();
                self.scoped_block(body, None);
                self.end_turn();
                self.aim_here(vec![test]);
                let again = self.jump_if(*condition, true);
                self.aim_all(again, top);
                self.end_loop();
                self.nothing(to);
            }
            ExprKind::For(parts) => {
                self.counting_loop(parts);
                self.nothing(to);
            }
            ExprKind::ForIn(parts) => {
                self.loop_over_items(parts, span);
                self.nothing(to);
            }
            ExprKind::Switch { subject, cases } => self.switch(*subject, cases, to),
            ExprKind::Try(parts) => self.attempt(parts, to),
            ExprKind::Throw(error) => {
                let mark = self.mark();
                let error = self.value(*error, None);
                self.emit(Op::Throw(error), span);
                self.release(mark);
            }
            ExprKind::Break | ExprKind::Continue => {
                let jump = self.emit_jump();
                let innermost = self.building().loops.last_mut().expect("the parser checked");
                if matches!(tree[id].kind, ExprKind::Break) {
                    innermost.breaks.push(jump);
                } else {
                    innermost.continues.push(jump);
                }
            }
            _ => unreachable!("only these control anything"),
        }
    }

    /// Compiles `assert condition`, or that the condition does not hold. The parts of
    /// what is joined with `and` are asserted one by one, so that a report is about the
    /// one that matters.
    pub(super) fn assertion(&mut self, id: ExprId, wanted: bool) {
        let tree = self.tree;
        let joined = if wanted { LogicalOp::And } else { LogicalOp::Or };
        let mut parts = Vec::new();
        let mut first = id;
        while let ExprKind::Logical(found, left, right) = tree[first].kind
            && found == joined
        {
            parts.push(right);
            first = left;
        }
        parts.push(first);
        for part in parts.into_iter().rev() {
            let mark = self.mark();
            self.assert_one(part, wanted);
            self.release(mark);
        }
    }

    fn assert_one(&mut self, id: ExprId, wanted: bool) {
        let tree = self.tree;
        let Expr { kind, span, whole } = &tree[id];
        match kind {
            ExprKind::Unary(UnaryOp::Not, inner) => self.assertion(*inner, !wanted),
            ExprKind::Binary(operator, left, right)
                if Op::compare(*operator, 0, 0, true).is_some() =>
            {
                let left = self.held(*left, &[*right]);
                // A number is only put in a register once there is something to say.
                let is_number = self.literal(*right).is_some();
                let value = if is_number { None } else { Some(self.value(*right, None)) };
                let holds = match value {
                    Some(right) => {
                        let op = Op::compare(*operator, left, right, wanted);
                        self.emit(op.expect("the operator compares"), *span);
                        self.emit_jump()
                    }
                    None => self.compare(*operator, left, *right, wanted, *span),
                };
                let right = value.unwrap_or_else(|| self.value(*right, None));
                self.emit(Op::Unmet(left, right, wanted), *span);
                self.aim_here(vec![holds]);
            }
            _ => {
                // What a method is called on says more than its answer does.
                let is_worth_it = |object: ExprId| {
                    let kind = &tree[object].kind;
                    !matches!(kind, ExprKind::This | ExprKind::Super)
                };
                let object = match kind {
                    ExprKind::Method { object, .. } if is_worth_it(*object) => {
                        let object = self.temporary();
                        self.shown = Some((id, object));
                        object
                    }
                    _ => NO_REGISTER,
                };
                let value = self.value(id, None);
                self.shown = None;
                let op = if wanted { Op::JumpTrue(value, 0) } else { Op::JumpFalse(value, 0) };
                let holds = self.emit(op, *span);
                self.emit(Op::Untrue(value, object), *whole);
                self.aim_here(vec![holds]);
            }
        }
    }

    /// Loops have no value.
    fn nothing(&mut self, to: Option<Reg>) {
        if let Some(to) = to {
            self.emit(Op::Null(to), Span::default());
        }
    }

    fn scoped_block(&mut self, block: &Block, to: Option<Reg>) {
        self.open_scope(None);
        self.statements(block, to);
        self.close_scope(0);
    }

    fn begin_loop(&mut self) {
        self.building().loops.push(Loop::default());
    }

    /// Where `continue` goes.
    fn end_turn(&mut self) {
        let innermost = self.building().loops.last_mut().expect("a loop is open");
        let continues = std::mem::take(&mut innermost.continues);
        self.aim_here(continues);
    }

    /// Where `break` goes.
    fn end_loop(&mut self) {
        let finished = self.building().loops.pop().expect("a loop is open");
        self.aim_here(finished.breaks);
    }

    fn branches(
        &mut self,
        branches: &[(ExprId, Block)],
        otherwise: Option<&Block>,
        to: Option<Reg>,
    ) {
        let mut ends = Vec::new();
        for (index, (condition, block)) in branches.iter().enumerate() {
            let fails = self.jump_if(*condition, false);
            self.scoped_block(block, to);
            let is_last = index + 1 == branches.len() && otherwise.is_none() && to.is_none();
            if !is_last {
                ends.push(self.emit_jump());
            }
            self.aim_here(fails);
        }
        match otherwise {
            Some(block) => self.scoped_block(block, to),
            None => self.nothing(to),
        }
        self.aim_here(ends);
    }

    /// Nothing is run for a `try` itself. The machine looks for the handler once
    /// something has failed.
    fn attempt(&mut self, parts: &Try, to: Option<Reg>) {
        let mark = self.mark();
        // Its value may be for a variable, which has to stay as it is if it fails.
        let answer = to.map(|_| self.temporary());
        let start = self.here();
        self.building().attempts += 1;
        self.scoped_block(&parts.body, answer);
        self.building().attempts -= 1;
        let end = self.here();
        if let (Some(to), Some(answer)) = (to, answer) {
            self.emit(Op::Move(to, answer), Span::default());
        }
        let done = self.emit_jump();
        self.release(mark);

        let error = self.temporary();
        let target = self.here();
        let handler =
            Handler { start: start as u32, end: end as u32, target: target as u32, error };
        self.building().chunk.handlers.push(handler);
        self.open_scope(parts.error.map(|_| error));
        self.statements(&parts.handler, to);
        self.close_scope(0);
        self.release(mark);
        self.aim_here(vec![done]);
    }

    /// The test is at the bottom, so that each turn takes a single jump.
    fn counting_loop(&mut self, parts: &For) {
        let mark = self.mark();
        let first = parts.start.map(|(_, value)| {
            let register = self.temporary();
            self.value(value, Some(register));
            register
        });
        self.open_scope(first);
        if let Some((name, value)) = parts.start {
            self.check_turn(name, name.span, Some(value));
        }
        self.begin_loop();
        let test = self.emit_jump();
        let top = self.here();
        self.statements(&parts.body, None);
        self.end_turn();
        self.next_turn(first.is_some());
        if let Some(step) = &parts.step {
            self.statement(step);
        }
        self.aim_here(vec![test]);
        match parts.condition {
            Some(condition) => {
                let again = self.jump_if(condition, true);
                self.aim_all(again, top);
            }
            None => self.emit_jump_to(top),
        }
        self.end_loop();
        self.close_scope(0);
        self.release(mark);
    }

    fn loop_over_items(&mut self, parts: &ForIn, span: Span) {
        let tree = self.tree;
        let mark = self.mark();
        let place = self.reserve(3);
        match tree[parts.items].kind {
            // Counting needs no list of the numbers.
            ExprKind::Binary(op @ (BinaryOp::Range | BinaryOp::RangeBelow), first, last) => {
                let first = self.held(first, &[last]);
                let last = self.value(last, None);
                let op = match op {
                    BinaryOp::Range => Op::WalkRange(place, first, last),
                    _ => Op::WalkRangeBelow(place, first, last),
                };
                self.emit(op, tree[parts.items].span);
            }
            _ => {
                let items = self.value(parts.items, None);
                self.emit(Op::Walk(place, items), span);
            }
        }
        self.release(place as usize + 3);

        self.begin_loop();
        // The variables get their registers with the scope, which begins with
        // each turn, so the first test has to come before it and know them.
        let test = self.emit_jump();
        let top = self.here();
        self.open_scope(None);
        let value = self.register_of(parts.value.symbol);
        let key = parts.key.map_or(NO_REGISTER, |key| self.register_of(key.symbol));
        for name in parts.key.iter().chain([&parts.value]) {
            self.check_turn(*name, tree[parts.items].whole, None);
        }
        if let Some(pattern) = &parts.pattern {
            self.take_argument(usize::from(parts.key.is_some()), pattern);
        }
        self.statements(&parts.body, None);
        self.close_scope(0);
        self.end_turn();
        self.aim_here(vec![test]);
        self.emit(Op::Next(place, value, key), span);
        self.emit_jump_to(top);
        self.end_loop();
        self.release(mark);
    }

    fn switch(&mut self, subject: ExprId, cases: &[Case], to: Option<Reg>) {
        let mark = self.mark();
        let held = self.temporary();
        self.value(subject, Some(held));
        let mut ends = Vec::new();
        for case in cases {
            let Some(tests) = &case.tests else { continue };
            let mut matches = Vec::new();
            for test in tests {
                let inner = self.mark();
                let value = self.value(test.id(), None);
                match *test {
                    Test::Same(id) => self.emit(Op::JumpSame(held, value), self.tree[id].span),
                    Test::Is(_, span) => self.emit(Op::JumpIs(held, value, true), span),
                };
                matches.push(self.emit_jump());
                self.release(inner);
            }
            let next = self.emit_jump();
            self.aim_here(matches);
            self.scoped_block(&case.body, to);
            ends.push(self.emit_jump());
            self.aim_here(vec![next]);
        }
        match cases.iter().find(|case| case.tests.is_none()) {
            Some(case) => self.scoped_block(&case.body, to),
            None => self.nothing(to),
        }
        self.aim_here(ends);
        self.release(mark);
    }
}
