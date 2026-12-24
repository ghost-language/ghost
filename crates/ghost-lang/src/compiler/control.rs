//! Conditions, loops, `switch`, and what happens when something fails.

use super::{Compiler, Loop};
use crate::bytecode::{Handler, NO_REGISTER, Op, Reg};
use crate::source::Span;
use crate::tree::{BinaryOp, Block, Case, ExprId, ExprKind, For, ForIn, Test, Try};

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
