//! Expressions.
//!
//! [`Compiler::value`] keeps two promises that the rest leans on. A register it
//! was given is written once, last, so `x = [x, 1]` can build straight into `x`.
//! And without one, the answer is either a variable where it stands or the
//! first free register, which is then taken.

use super::class::Declaration;
use super::element::is_element;
use super::{Compiler, attributes};
use crate::bytecode::{Op, Reg, TagPlan};
use crate::fault::Kind;
use crate::map::FEW;
use crate::names::Symbol;
use crate::ops;
use crate::source::Span;
use crate::tree::{BinaryOp, Expr, ExprId, ExprKind, LogicalOp, MapKey, Place, UnaryOp};
use crate::value::Value;
use std::cell::RefCell;

/// How many elements of a list literal are worked out before they are added.
const BATCH: usize = 64;

impl Compiler<'_> {
    /// Compiles an expression, answering the register its value is in.
    pub(super) fn value(&mut self, id: ExprId, to: Option<Reg>) -> Reg {
        let tree = self.tree;
        let floor = self.chain.len();
        let mut first = id;
        while let Some(inner) = tree.first_part(first) {
            self.chain.push(first);
            first = inner;
        }
        if self.chain.len() == floor {
            return self.single(first, to);
        }

        // Every step's answer goes in the first free register, on top of the one
        // before. A call has to find what it calls there as well.
        let mark = self.mark();
        let calls =
            |id: ExprId| matches!(tree[id].kind, ExprKind::Call { .. } | ExprKind::Method { .. });
        // While everything so far is a known number, nothing is written.
        let mut known = self.literal(first);
        let mut left = 0;
        if known.is_none() {
            let base = calls(self.chain[self.chain.len() - 1]).then(|| self.temporary());
            left = self.single(first, base);
        }
        while self.chain.len() > floor {
            let id = self.chain.pop().expect("the loop checked");
            let Expr { kind, span, .. } = &tree[id];
            if let Some(number) = known {
                if let ExprKind::Binary(operator, _, right) = kind
                    && let Some(right) = self.literal(*right)
                    && let Some(Ok(answer)) = ops::arithmetic(*operator, number, right)
                {
                    known = Some(answer);
                    continue;
                }
                known = None;
                left = self.temporary();
                self.load(number, left, tree[first].span);
            }
            let to = if self.chain.len() > floor { None } else { to };
            if let Some((method, shown)) = self.shown
                && method == id
            {
                self.emit(Op::Move(shown, left), Span::default());
            }
            left = self.step_of_chain(kind, *span, left, to, mark);
            if self.chain.len() > floor
                && calls(self.chain[self.chain.len() - 1])
                && left as usize != mark
            {
                left = self.copy(left);
            }
        }
        if let Some(number) = known {
            left = to.unwrap_or_else(|| self.temporary());
            self.load(number, left, tree[id].span);
        }
        left
    }

    /// Compiles one step of a chain, whose first part is in `left`.
    fn step_of_chain(
        &mut self,
        kind: &ExprKind,
        span: Span,
        mut left: Reg,
        to: Option<Reg>,
        mark: usize,
    ) -> Reg {
        // Where the answer goes: the register asked for, or the first free one.
        let answer = |compiler: &mut Self| {
            compiler.release(mark);
            to.unwrap_or_else(|| compiler.temporary())
        };
        match kind {
            ExprKind::Binary(operator, _, right) => {
                left = self.steady(left, mark, &[*right]);
                if Op::compare(*operator, 0, 0, true).is_some() {
                    let holds = self.compare(*operator, left, *right, true, span);
                    let to = answer(self);
                    self.choose(to, vec![holds]);
                    to
                } else {
                    let to = answer(self);
                    // The right side is worked out above what is still needed.
                    let floor = self.mark().max(left as usize + 1);
                    self.release(floor);
                    self.binary(*operator, left, *right, to, span);
                    self.release(mark + usize::from(to as usize == mark));
                    to
                }
            }
            ExprKind::Index { index, .. } => {
                left = self.steady(left, mark, &[*index]);
                let index = self.value(*index, None);
                let to = answer(self);
                self.emit(Op::GetIndex(to, left, index), span);
                to
            }
            ExprKind::Property { object, name } => {
                let to = answer(self);
                let op = self.read_property(*object, to, left);
                self.emit_named(op, span, name.symbol, name.span);
                to
            }
            ExprKind::Call { callee, arguments, is_tag } => {
                let at = match &self.tree[*callee] {
                    Expr { kind: ExprKind::Name(_), span, .. } => *span,
                    Expr { kind: ExprKind::Property { name, .. }, .. } => name.span,
                    _ => span,
                };
                if *is_tag {
                    return self.tag(*callee, arguments[0], at, left, to);
                }
                match self.arguments(arguments) {
                    Some(count) => self.emit(Op::Call(left, count), at),
                    None => self.emit(Op::CallSpread(left), at),
                };
                self.answered(left, to)
            }
            ExprKind::Method { object, name, arguments } => {
                let op = match (self.arguments(arguments), self.is_super(*object)) {
                    (Some(count), false) => Op::CallMethod(left, count),
                    (None, false) => Op::CallMethodSpread(left),
                    (Some(count), true) => Op::CallSuper(left, count),
                    (None, true) => Op::CallSuperSpread(left),
                };
                self.emit_named(op, name.span, name.symbol, name.span);
                self.answered(left, to)
            }
            ExprKind::Maybe(_) => {
                // Null has to be where the answer of the chain will be.
                if left as usize != mark {
                    self.release(mark);
                    left = self.copy(left);
                }
                let skip = self.emit(Op::JumpNull(left, 0), span);
                self.building().skips.push(skip);
                left
            }
            ExprKind::Step { target, increase } => {
                let op = Op::Step(0, *increase);
                match *target {
                    Place::Property { object, name, span: dot } => {
                        let (old, new) = (self.temporary(), self.temporary());
                        let read = self.read_property(object, old, left);
                        self.emit_named(read, dot, name.symbol, name.span);
                        self.emit(Op::Move(new, old), span);
                        self.emit_step(op, new, span);
                        let assign = self.assign_property(object, left, new);
                        self.emit_named(assign, dot, name.symbol, name.span);
                        self.settle(old, to, mark)
                    }
                    Place::Index { index, span: bracket, .. } => {
                        left = self.steady(left, mark, &[index]);
                        let index = self.value(index, None);
                        let (old, new) = (self.temporary(), self.temporary());
                        self.emit(Op::GetIndex(old, left, index), bracket);
                        self.emit(Op::Move(new, old), span);
                        self.emit_step(op, new, span);
                        self.emit(Op::SetIndex(left, index, new), bracket);
                        self.settle(old, to, mark)
                    }
                    Place::Name(_) => unreachable!("a name has no first part"),
                }
            }
            _ => unreachable!("only these have a first part"),
        }
    }

    fn emit_step(&mut self, op: Op, register: Reg, span: Span) {
        let Op::Step(_, increase) = op else { unreachable!("only steps come here") };
        self.emit(Op::Step(register, increase), span);
    }

    /// Moves an answer from a working register to where it belongs.
    fn settle(&mut self, from: Reg, to: Option<Reg>, mark: usize) -> Reg {
        self.release(mark);
        let to = to.unwrap_or_else(|| self.temporary());
        if to != from {
            self.emit(Op::Move(to, from), Span::default());
        }
        to
    }

    /// Takes a call's answer from where the call left it.
    fn answered(&mut self, base: Reg, to: Option<Reg>) -> Reg {
        self.release(base as usize + 1);
        match to {
            Some(to) => {
                self.release(base as usize);
                self.emit(Op::Move(to, base), Span::default());
                to
            }
            None => base,
        }
    }

    /// Copies a variable that something still to be worked out would change.
    fn steady(&mut self, register: Reg, mark: usize, later: &[ExprId]) -> Reg {
        if (register as usize) < mark && later.iter().any(|id| self.survey.assigns(*id)) {
            self.copy(register)
        } else {
            register
        }
    }

    /// Compiles an expression whose value is needed after others are worked out.
    pub(super) fn held(&mut self, id: ExprId, later: &[ExprId]) -> Reg {
        let mark = self.mark();
        let register = self.value(id, None);
        self.steady(register, mark, later)
    }

    /// `to = left operator right`, for arithmetic. The right side is worked out
    /// here, above every register in use.
    pub(super) fn binary(
        &mut self,
        operator: BinaryOp,
        left: Reg,
        right: ExprId,
        to: Reg,
        span: Span,
    ) {
        let mark = self.mark();
        let constant = self.literal(right).map(|number| self.constant(number));
        let op = constant
            .and_then(|index| u16::try_from(index).ok())
            .and_then(|index| Op::arithmetic_constant(operator, to, left, index))
            .or_else(|| Op::arithmetic(operator, to, left, self.value(right, None)))
            .expect("the operator is arithmetic");
        self.emit(op, span);
        self.release(mark);
    }

    /// Emits a comparison and answers the jump it takes when its answer is the
    /// one wanted.
    pub(super) fn compare(
        &mut self,
        operator: BinaryOp,
        left: Reg,
        right: ExprId,
        wanted: bool,
        span: Span,
    ) -> usize {
        let constant = self.literal(right).map(|number| self.constant(number));
        let op = constant
            .and_then(|index| u16::try_from(index).ok())
            .and_then(|index| Op::compare_constant(operator, left, index, wanted))
            .or_else(|| Op::compare(operator, left, self.value(right, None), wanted))
            .expect("the operator compares");
        self.emit(op, span);
        self.emit_jump()
    }

    /// Puts true in a register when one of the jumps was taken, false otherwise.
    fn choose(&mut self, to: Reg, holds: Vec<usize>) {
        self.emit(Op::Bool(to, false), Span::default());
        let end = self.emit_jump();
        self.aim_here(holds);
        self.emit(Op::Bool(to, true), Span::default());
        self.aim_here(vec![end]);
    }

    /// The value of a number written out, a `-` in front included.
    pub(super) fn literal(&self, id: ExprId) -> Option<Value> {
        let plain = |id: ExprId| match self.tree[id].kind {
            ExprKind::Integer(value) => Some(Value::Integer(value)),
            ExprKind::Decimal(value) => Some(Value::Decimal(value)),
            _ => None,
        };
        match self.tree[id].kind {
            ExprKind::Unary(UnaryOp::Negate, inner) => ops::negate(plain(inner)?).ok(),
            _ => plain(id),
        }
    }

    /// Compiles a call's arguments into the registers after the callee's, and
    /// answers how many there are, or `None` if they are in a list because one
    /// is a spread.
    fn arguments(&mut self, arguments: &[ExprId]) -> Option<u16> {
        if arguments.iter().any(|id| matches!(self.tree[*id].kind, ExprKind::Spread(_))) {
            let list = self.temporary();
            self.items(arguments, list, Span::default());
            return None;
        }
        for argument in arguments {
            let register = self.temporary();
            self.value(*argument, Some(register));
        }
        Some(arguments.len() as u16)
    }

    /// Builds a list in a register that nothing else uses meanwhile.
    fn items(&mut self, items: &[ExprId], list: Reg, span: Span) {
        let mark = self.mark();
        self.emit(Op::List(list, list, 0), span);
        let mut waiting = 0;
        let add = |compiler: &mut Self, waiting: &mut u16| {
            if *waiting > 0 {
                compiler.emit(Op::Append(list, mark as Reg, *waiting), span);
            }
            compiler.release(mark);
            *waiting = 0;
        };
        for item in items {
            if let Expr { kind: ExprKind::Spread(inner), span, .. } = &self.tree[*item] {
                add(self, &mut waiting);
                let more = self.value(*inner, None);
                self.emit(Op::Spread(list, more), *span);
                self.release(mark);
                continue;
            }
            let register = self.temporary();
            self.value(*item, Some(register));
            waiting += 1;
            if waiting as usize == BATCH {
                add(self, &mut waiting);
            }
        }
        add(self, &mut waiting);
    }

    /// Compiles an expression that is not a chain.
    fn single(&mut self, id: ExprId, to: Option<Reg>) -> Reg {
        let tree = self.tree;
        let Expr { kind, span, .. } = &tree[id];
        let span = *span;
        if let ExprKind::Name(name) = kind {
            return self.read(*name, span, to);
        }

        let mark = self.mark();
        // Something read into a register it was not asked to fill can go there
        // only when it is written last, which is up to each kind.
        let to_or_new = |compiler: &mut Self| {
            compiler.release(mark);
            to.unwrap_or_else(|| compiler.temporary())
        };
        match kind {
            ExprKind::Null => self.loaded(Value::Null, to, span),
            ExprKind::Bool(value) => self.loaded(Value::Bool(*value), to, span),
            ExprKind::Integer(value) => self.loaded(Value::Integer(*value), to, span),
            ExprKind::Decimal(value) => self.loaded(Value::Decimal(*value), to, span),
            ExprKind::String(text) => {
                let text = self.string(*text);
                self.loaded(text, to, span)
            }
            ExprKind::Template { chunks, values } => {
                let mut count = 0;
                let first = self.mark() as Reg;
                for (index, chunk) in chunks.iter().enumerate() {
                    if !self.around.names.text(*chunk).is_empty() {
                        let text = self.string(*chunk);
                        self.loaded(text, None, span);
                        count += 1;
                    }
                    if let Some(value) = values.get(index) {
                        let register = self.temporary();
                        self.value(*value, Some(register));
                        count += 1;
                    }
                }
                let to = to_or_new(self);
                self.emit(Op::Template(to, first, count), span);
                to
            }
            ExprKind::This => self.this(span, to),
            ExprKind::Super => self.super_object(span, to),
            ExprKind::List(items) => {
                let simple = items.len() <= BATCH
                    && !items.iter().any(|id| matches!(tree[*id].kind, ExprKind::Spread(_)));
                if simple {
                    let first = self.mark() as Reg;
                    for item in items {
                        let register = self.temporary();
                        self.value(*item, Some(register));
                    }
                    let to = to_or_new(self);
                    let first = if items.is_empty() { to } else { first };
                    self.emit(Op::List(to, first, items.len() as u16), span);
                    return to;
                }
                let list = self.temporary();
                self.items(items, list, span);
                self.settle(list, to, mark)
            }
            ExprKind::Children { parts, lines } => {
                let list = self.temporary();
                self.emit(Op::List(list, list, 0), span);
                let mut parts = &parts[..];
                for &count in lines {
                    let (line, rest) = parts.split_at(count as usize);
                    parts = rest;
                    // Two tags beside each other are two things, unless there is text as well.
                    // One in braces is text, too: `{" "}{name}`.
                    let is_text = |part: &ExprId| {
                        matches!(tree[*part].kind, ExprKind::String(_) | ExprKind::Template { .. })
                    };
                    let together = if line.iter().any(is_text) { line.len() } else { 1 };
                    for run in line.chunks(together) {
                        let inner = self.mark();
                        for part in run {
                            let register = self.temporary();
                            self.value(*part, Some(register));
                        }
                        self.emit(Op::Children(list, inner as Reg, run.len() as Reg), span);
                        self.release(inner);
                    }
                }
                self.settle(list, to, mark)
            }
            ExprKind::Call { .. } if is_element(tree, id) => {
                let made = self.element(id);
                self.settle(made, to, mark)
            }
            ExprKind::Map(entries) => {
                let map = self.temporary();
                if let Some(record) = self.record(entries) {
                    for (_, value) in entries {
                        let register = self.temporary();
                        self.value(*value, Some(register));
                    }
                    self.emit(Op::Record(map, entries.len() as u16, record), span);
                    return self.settle(map, to, mark);
                }
                self.emit(Op::Map(map), span);
                for (key, value) in entries {
                    let inner = self.mark();
                    if let Expr { kind: ExprKind::Spread(more), span, .. } = &tree[*value] {
                        let more = self.value(*more, None);
                        self.emit(Op::Spread(map, more), *span);
                        self.release(inner);
                        continue;
                    }
                    let key = match key {
                        MapKey::Spread => unreachable!("its value is a spread"),
                        MapKey::Name(name) => {
                            let text = self.string(name.symbol);
                            self.loaded(text, None, name.span)
                        }
                        MapKey::Value(key) => self.held(*key, &[*value]),
                    };
                    let value = self.value(*value, None);
                    self.emit(Op::SetEntry(map, key, value), span);
                    self.release(inner);
                }
                self.settle(map, to, mark)
            }
            ExprKind::Unary(UnaryOp::Not, _) | ExprKind::Logical(..) => {
                let holds = self.jump_if(id, true);
                let to = to_or_new(self);
                self.choose(to, holds);
                to
            }
            ExprKind::Unary(UnaryOp::Negate, inner) => {
                if let Some(number) = self.literal(id) {
                    return self.loaded(number, to, span);
                }
                let inner = self.value(*inner, None);
                let to = to_or_new(self);
                self.emit(Op::Negate(to, inner), span);
                to
            }
            ExprKind::Chain(inner) => {
                let around = std::mem::take(&mut self.building().skips);
                let made = self.value(*inner, None);
                debug_assert_eq!(made as usize, mark, "where the null is");
                let skips = std::mem::replace(&mut self.building().skips, around);
                self.aim_here(skips);
                self.settle(made, to, mark)
            }
            ExprKind::Fallback(left, right) => {
                // The right side may still read what is in the register asked for.
                let made = self.temporary();
                self.value(*left, Some(made));
                let done = self.emit(Op::JumpNotNull(made, 0), span);
                self.value(*right, Some(made));
                self.aim_here(vec![done]);
                self.settle(made, to, mark)
            }
            ExprKind::Ternary { condition, then, otherwise } => {
                let fails = self.jump_if(*condition, false);
                let to = to_or_new(self);
                self.value(*then, Some(to));
                let end = self.emit_jump();
                self.aim_here(fails);
                self.value(*otherwise, Some(to));
                self.aim_here(vec![end]);
                to
            }
            ExprKind::Step { target: Place::Name(name), increase } => {
                self.check_changeable(name.symbol, name.span);
                let old = self.temporary();
                self.read(name.symbol, name.span, Some(old));
                let new = self.copy(old);
                self.emit(Op::Step(new, *increase), span);
                self.expect_stepped(name.symbol, new, span);
                self.assign_known(name.symbol, new, name.span);
                self.settle(old, to, mark)
            }
            ExprKind::If { .. }
            | ExprKind::While { .. }
            | ExprKind::For(_)
            | ExprKind::ForIn(_)
            | ExprKind::Switch { .. }
            | ExprKind::Try(_) => {
                let to = to_or_new(self);
                self.control(id, Some(to));
                to
            }
            ExprKind::Await(promise) => {
                let promise = self.value(*promise, None);
                self.release(mark);
                let to = to_or_new(self);
                self.emit(Op::Await(to, promise), span);
                to
            }
            ExprKind::Break | ExprKind::Continue | ExprKind::Throw(_) => {
                self.control(id, None);
                to_or_new(self)
            }
            ExprKind::Function(function) => {
                let made = self.temporary();
                self.function(function, made, span);
                if let Some(name) = function.name {
                    self.declare(name.symbol, made, span);
                }
                self.settle(made, to, mark)
            }
            ExprKind::New { class, arguments } => {
                // The constructor's own answer goes where the class was, so the
                // instance needs a register besides.
                let to = to.unwrap_or_else(|| self.temporary());
                let first = self.temporary();
                self.value(*class, Some(first));
                let count = self.arguments(arguments);
                let op = match count {
                    Some(count) => Op::New(to, first, count),
                    None => Op::NewSpread(to, first),
                };
                self.emit(op, span);
                self.release(mark + usize::from(to as usize == mark));
                to
            }
            ExprKind::Class(_)
            | ExprKind::Trait(_)
            | ExprKind::Interface(_)
            | ExprKind::Enum(_)
            | ExprKind::Type(_) => {
                let declared = Declaration::of(kind).expect("it is one of them");
                let made = self.class(&declared, tree[id].whole, span);
                self.settle(made, to, mark)
            }
            ExprKind::Import(import) => {
                self.import(import, span);
                self.release(mark);
                self.loaded(Value::Null, to, span)
            }
            ExprKind::Name(_)
            | ExprKind::Missing
            | ExprKind::Element(_)
            | ExprKind::Spread(_)
            | ExprKind::Maybe(_)
            | ExprKind::Step { .. }
            | ExprKind::Binary(..)
            | ExprKind::Call { .. }
            | ExprKind::Method { .. }
            | ExprKind::Property { .. }
            | ExprKind::Index { .. } => unreachable!("these are dealt with elsewhere"),
        }
    }

    /// Compiles a tag, a call of what is in `callee`.
    fn tag(&mut self, name: ExprId, map: ExprId, at: Span, callee: Reg, to: Option<Reg>) -> Reg {
        self.arguments(&[map]);
        let names = attributes(self.tree, map);
        let plan = TagPlan { span: self.tree[name].whole, names, known: RefCell::default() };
        let tags = &mut self.building().chunk.tags;
        tags.push(plan);
        let index = tags.len() as u32 - 1;
        self.emit(Op::Tag(callee, index), at);
        self.emit(Op::Call(callee, 1), at);
        self.answered(callee, to)
    }

    /// The place of the names in a map that is written out, if they are few and all different.
    fn record(&mut self, entries: &[(MapKey, ExprId)]) -> Option<u16> {
        if entries.is_empty() || entries.len() > FEW {
            return None;
        }
        let mut names: Vec<Symbol> = Vec::with_capacity(entries.len());
        for (key, _) in entries {
            match key {
                MapKey::Name(name) if !names.contains(&name.symbol) => names.push(name.symbol),
                _ => return None,
            }
        }
        let index = u16::try_from(self.building().chunk.records.len()).ok()?;
        let names = names.into_iter().map(|name| self.string(name)).collect();
        self.building().chunk.records.push(names);
        Some(index)
    }

    pub(super) fn loaded(&mut self, value: Value, to: Option<Reg>, span: Span) -> Reg {
        let to = to.unwrap_or_else(|| self.temporary());
        self.load(value, to, span);
        to
    }

    fn is_super(&self, id: ExprId) -> bool {
        matches!(self.tree[id].kind, ExprKind::Super)
    }

    pub(super) fn outside_a_class(
        &mut self,
        problem: &'static str,
        to: Option<Reg>,
        span: Span,
    ) -> Reg {
        // Only a program that gets there fails, but `ghost check` wants to know.
        if self.around.findings.is_some() {
            self.report(Kind::Name, span, problem.to_string(), None);
        }
        let failures = &mut self.building().chunk.failures;
        failures.push(problem);
        let index = failures.len() as u32 - 1;
        self.emit(Op::Fail(index), span);
        to.unwrap_or_else(|| self.temporary())
    }

    /// Compiles an expression for what it does, not for its value.
    pub(super) fn effect(&mut self, id: ExprId) {
        let mark = self.mark();
        let Expr { kind, span, .. } = &self.tree[id];
        match kind {
            ExprKind::If { .. }
            | ExprKind::While { .. }
            | ExprKind::For(_)
            | ExprKind::ForIn(_)
            | ExprKind::Switch { .. }
            | ExprKind::Try(_)
            | ExprKind::Throw(_)
            | ExprKind::Break
            | ExprKind::Continue => self.control(id, None),
            // Nobody looks at the old value, so there is no need to keep it.
            ExprKind::Step { target: Place::Name(name), increase } => {
                self.check_changeable(name.symbol, name.span);
                let mut register = self.read(name.symbol, name.span, None);
                if (register as usize) < mark && self.is_choosy(name.symbol) {
                    register = self.copy(register);
                }
                self.emit(Op::Step(register, *increase), *span);
                self.expect_stepped(name.symbol, register, *span);
                if register as usize >= mark {
                    self.assign_known(name.symbol, register, name.span);
                }
            }
            _ => {
                let start = self.here();
                self.value(id, None);
                // A variable by itself does nothing, and what is before it is not its own.
                let chunk = &mut self.building().chunk;
                let last = chunk.code[start..].last();
                if matches!(last, Some(Op::Call(..) | Op::CallSpread(_) | Op::Site(_))) {
                    chunk.dropped.push(chunk.code.len() as u32 - 1);
                }
            }
        }
        self.release(mark);
    }

    /// `target operator= value`, reading and writing the one place.
    pub(super) fn compound(
        &mut self,
        target: &Place,
        operator: BinaryOp,
        value: ExprId,
        span: Span,
    ) {
        match *target {
            Place::Name(name) => {
                self.compound_name(name.symbol, name.span, operator, value, span);
            }
            Place::Property { object, name, span: dot } => {
                let from = self.held(object, &[value]);
                let held = self.temporary();
                let read = self.read_property(object, held, from);
                self.emit_named(read, dot, name.symbol, name.span);
                self.binary(operator, held, value, held, span);
                let assign = self.assign_property(object, from, held);
                self.emit_named(assign, dot, name.symbol, name.span);
            }
            Place::Index { object, index, span: bracket } => {
                let object = self.held(object, &[index, value]);
                let index = self.held(index, &[value]);
                let held = self.temporary();
                self.emit(Op::GetIndex(held, object, index), bracket);
                self.binary(operator, held, value, held, span);
                self.emit(Op::SetIndex(object, index, held), bracket);
            }
        }
    }

    /// Compiles a condition, answering the jumps taken when it comes out as
    /// wanted. Otherwise the program carries on to the next instruction.
    pub(super) fn jump_if(&mut self, id: ExprId, wanted: bool) -> Vec<usize> {
        let tree = self.tree;
        let mark = self.mark();
        let Expr { kind, span, .. } = &tree[id];
        let jumps = match kind {
            ExprKind::Unary(UnaryOp::Not, inner) => self.jump_if(*inner, !wanted),
            ExprKind::Bool(value) => {
                if *value == wanted {
                    vec![self.emit_jump()]
                } else {
                    Vec::new()
                }
            }
            ExprKind::Binary(operator, left, right)
                if Op::compare(*operator, 0, 0, true).is_some() =>
            {
                let left = self.held(*left, &[*right]);
                vec![self.compare(*operator, left, *right, wanted, *span)]
            }
            ExprKind::Logical(operator, ..) => self.jump_if_all_or_any(id, *operator, wanted),
            _ => {
                let register = self.value(id, None);
                let op =
                    if wanted { Op::JumpTrue(register, 0) } else { Op::JumpFalse(register, 0) };
                vec![self.emit(op, *span)]
            }
        };
        self.release(mark);
        jumps
    }

    /// `a and b and c`, or the same with `or`.
    fn jump_if_all_or_any(&mut self, id: ExprId, operator: LogicalOp, wanted: bool) -> Vec<usize> {
        let tree = self.tree;
        let mut operands = Vec::new();
        let mut first = id;
        while let ExprKind::Logical(found, left, right) = tree[first].kind
            && found == operator
        {
            operands.push(right);
            first = left;
        }
        operands.push(first);
        operands.reverse();

        // What an operand has to be to settle the whole.
        let settles = operator == LogicalOp::Or;
        let last = operands.len() - 1;
        let mut settled = Vec::new();
        for (index, operand) in operands.into_iter().enumerate() {
            let jumps = self.jump_if(operand, if index == last { wanted } else { settles });
            if index == last && settles != wanted {
                // The earlier ones settled it the other way: carry on after this.
                self.aim_here(std::mem::replace(&mut settled, jumps));
            } else {
                settled.extend(jumps);
            }
        }
        settled
    }
}
