//! What something probably is, for whoever is writing a program. `ghost check` never asks.

use super::{Body, Code, Declared, Known};
use crate::bindings::{Binding, From, contains};
use crate::class::Class;
use crate::machine::Machine;
use crate::names::Symbol;
use crate::source::{Position, Span};
use crate::tree::{
    ExprId, ExprKind, Function, MapKey, Member, MemberKind, Name, Place, Stmt, Target, UnaryOp,
};
use crate::value::{Gc, Member as ModuleMember, Value};
use std::ptr;

/// How many things are tried in all for one question.
pub(super) const FUEL: u32 = 4000;
/// How many calls of a function are looked at, and how many of its answers.
const MOST_TRIED: usize = 4;

/// The methods that put their last argument in a list.
const ADDING: &[&str] = &["push", "unshift", "insertAt"];
/// Those that answer one of its elements.
const TAKING: &[&str] = &["first", "last", "pop", "shift", "find", "removeAt"];

/// A value that is put somewhere.
pub(super) struct Put {
    /// What it is put in, if it is not a variable.
    pub object: Option<ExprId>,
    pub name: Name,
    pub value: ExprId,
}

impl<'a> Declared<'a> {
    /// Notes what is only of use for guessing.
    pub(super) fn note_values(&mut self) {
        for statement in self.tree.statements() {
            match statement {
                Stmt::Assign { target: Target::Place(place), value, .. } => {
                    let (object, name) = match place {
                        Place::Name(name) => (None, *name),
                        Place::Property { object, name, .. } => (Some(*object), *name),
                        Place::Index { .. } => continue,
                    };
                    self.puts.push(Put { object, name, value: *value });
                }
                Stmt::Return { value: Some(value), span } => self.returns.push((*span, *value)),
                Stmt::Declare { target, constant: true, .. } => {
                    self.constants.extend(target.names().iter().map(|name| name.span.start));
                }
                _ => {}
            }
        }
    }

    /// What an expression probably is, if nothing is sure about it.
    pub(super) fn guess(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        let steps = steps.checked_sub(1).filter(|_| code.burn())?;
        let next = |id: ExprId| self.resolve(code, machine, id, steps);
        let expression = &self.tree[id];
        match &expression.kind {
            ExprKind::Map(_) => Some(Known::Written(id, code.index_of(self)?)),
            ExprKind::Chain(inner) => next(*inner),
            ExprKind::Fallback(first, second) => next(*first).or_else(|| next(*second)),
            ExprKind::Ternary { then, otherwise, .. } => next(*then).or_else(|| next(*otherwise)),
            ExprKind::Binary(operator, left, right) => {
                use crate::tree::BinaryOp::{Add, Divide, Multiply, Remainder, Subtract};
                let is_sum = matches!(operator, Add | Subtract | Multiply | Divide | Remainder);
                if !is_sum {
                    return None;
                }
                // An instance of the host's most often makes another one.
                let known = next(*left);
                let is_object =
                    |known: &Known| matches!(known, Known::Object(class) if class.has_arithmetic());
                let object = known.filter(is_object).or_else(|| next(*right).filter(is_object));
                object.or_else(|| known.filter(|known| matches!(known, Known::Like(_))))
            }
            ExprKind::Unary(UnaryOp::Negate, value) => next(*value)
                .filter(|known| matches!(known, Known::Object(class) if class.has_negated())),
            ExprKind::New { class, .. } => match next(*class)? {
                Known::Host(class) => Some(Known::Object(class)),
                _ => None,
            },
            ExprKind::Property { object, name } => match next(*object)? {
                Known::Written(map, file) => {
                    code.files[file].put_in(code, machine, map, file, name.symbol, steps)
                }
                Known::Module(module) => match module.member(name.symbol)? {
                    ModuleMember::Class(class) => Some(Known::Host(class)),
                    _ => None,
                },
                object => {
                    let (class, is_static) = object.class()?;
                    let (file, body, member) = code.declared(class, is_static, name.symbol)?;
                    code.files[file].field(code, machine, body, member, steps)
                }
            },
            ExprKind::Method { object, name, .. } => {
                let known = next(*object)?;
                if let Known::Like(Value::List(_)) = known {
                    let is_one = TAKING.contains(&machine.names.text(name.symbol));
                    return self.element(code, machine, *object, steps).filter(|_| is_one);
                }
                let (class, is_static) = known.class()?;
                let (file, _, member) = code.declared(class, is_static, name.symbol)?;
                code.files[file].answer(code, machine, member.function()?, steps)
            }
            ExprKind::Call { callee, .. } => match next(*callee)? {
                Known::Function(function, source) => {
                    let file = code.files.iter().find(|file| file.source == source)?;
                    file.answer(code, machine, function, steps)
                }
                _ => None,
            },
            ExprKind::Index { object, .. } => self.element(code, machine, *object, steps),
            _ => None,
        }
    }

    /// What the elements of a list probably are: what it is written with, or what the file
    /// puts in a list of that name.
    fn element(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        list: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        let steps = steps.checked_sub(1).filter(|_| code.burn())?;
        let first = |id: ExprId| match &self.tree[id].kind {
            ExprKind::List(elements) => elements.first().copied(),
            _ => None,
        };
        let last_name = |id: ExprId| match self.tree[id].kind {
            ExprKind::Name(name) => Some(name),
            ExprKind::Property { name, .. } => Some(name.symbol),
            _ => None,
        };
        let resolve = |id: ExprId| self.resolve(code, machine, id, steps);
        if let Some(known) = first(list).and_then(resolve) {
            return Some(known);
        }
        let name = last_name(list)?;
        let declared =
            self.bindings.get(&name).into_iter().flatten().filter_map(|binding| {
                if let From::Value(value) = binding.from { value } else { None }
            });
        let fields = self.classes.iter().flat_map(|body| body.members);
        let fields = fields.filter_map(|member| match member.kind {
            MemberKind::Field { name: own, value } if own.symbol == name => value,
            _ => None,
        });
        let puts = self.puts.iter().filter(|put| put.name.symbol == name).map(|put| put.value);
        let written = declared.chain(fields).chain(puts).filter_map(first);
        if let Some(known) = written.take(MOST_TRIED).find_map(resolve) {
            return Some(known);
        }
        let added = self.tree.expressions.iter().filter_map(|expression| match &expression.kind {
            ExprKind::Method { object, name: method, arguments }
                if ADDING.contains(&machine.names.text(method.symbol))
                    && last_name(*object) == Some(name) =>
            {
                arguments.last().copied()
            }
            _ => None,
        });
        added.take(MOST_TRIED).find_map(resolve)
    }

    /// What a variable probably holds.
    pub(super) fn guess_binding(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        binding: &Binding<'a>,
        steps: usize,
    ) -> Option<Known<'a>> {
        let steps = steps.checked_sub(1).filter(|_| code.burn())?;
        match binding.from {
            From::Value(value) => {
                let first = value.and_then(|value| self.resolve(code, machine, value, steps));
                first.or_else(|| {
                    let is_it = |put: &&Put| {
                        put.object.is_none()
                            && put.name.symbol == binding.name.symbol
                            && contains(binding.scope, put.name.span)
                    };
                    let puts = self.puts.iter().filter(is_it).take(MOST_TRIED);
                    puts.map(|put| put.value).find_map(|id| self.resolve(code, machine, id, steps))
                })
            }
            From::Parameter(function, index) => {
                self.parameter(code, machine, function, index, steps)
            }
            From::Other => {
                for expression in &self.tree.expressions {
                    if let ExprKind::ForIn(parts) = &expression.kind
                        && parts.value.span == binding.name.span
                    {
                        return self.element(code, machine, parts.items, steps);
                    }
                }
                let is_error = self.tree.expressions.iter().any(|expression| {
                    matches!(&expression.kind, ExprKind::Try(parts)
                        if parts.error.is_some_and(|name| name.span == binding.name.span))
                });
                match machine.builtins.get(&machine.names.find("Error")?)? {
                    Value::Class(class) if is_error => Some(Known::Kind(*class)),
                    _ => None,
                }
            }
        }
    }

    /// What is given to a parameter: by default, or by the first calls there are.
    fn parameter(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        function: &'a Function,
        index: usize,
        steps: usize,
    ) -> Option<Known<'a>> {
        let parameter = &function.parameters[index];
        if let Some(value) = parameter.default
            && let Some(known) = self.resolve(code, machine, value, steps)
        {
            return Some(known);
        }
        if function.rest && index + 1 == function.parameters.len() {
            return Some(Known::Like(code.list));
        }
        let name = function.name?.symbol;
        let is_own = |body: &&Body| {
            body.members.iter().any(|m| m.function().is_some_and(|own| ptr::eq(own, function)))
        };
        let class = self.classes.iter().find(is_own).map(|body| body.at.symbol);
        let mut tried = 0;
        for file in &code.files {
            for expression in &file.tree.expressions {
                let arguments = match &expression.kind {
                    ExprKind::Method { name: own, arguments, .. }
                        if class.is_some() && own.symbol == name =>
                    {
                        arguments
                    }
                    ExprKind::Call { callee, arguments, .. }
                        if class.is_none()
                            && matches!(file.tree[*callee].kind, ExprKind::Name(own) if own == name) =>
                    {
                        arguments
                    }
                    ExprKind::New { class: made, arguments }
                        if name == Symbol::CONSTRUCTOR
                            && matches!(file.tree[*made].kind, ExprKind::Name(own) if Some(own) == class) =>
                    {
                        arguments
                    }
                    _ => continue,
                };
                let Some(argument) = arguments.get(index) else { continue };
                tried += 1;
                if tried > MOST_TRIED {
                    return None;
                }
                // One that hands on what it was given would go round in circles.
                let is_inside =
                    file.source == self.source && contains(function.body.span, expression.whole);
                if !is_inside && let Some(known) = file.resolve(code, machine, *argument, steps) {
                    return Some(known);
                }
            }
        }
        None
    }

    /// What a field of a class probably holds, or what a getter answers.
    pub(super) fn field(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        body: &Body<'a>,
        member: &'a Member,
        steps: usize,
    ) -> Option<Known<'a>> {
        let steps = steps.checked_sub(1).filter(|_| code.burn())?;
        if let Some(wanted) = &member.wanted {
            return self.of_type(code, machine, wanted, steps);
        }
        let name = match &member.kind {
            MemberKind::Get(function) => return self.answer(code, machine, function, steps),
            MemberKind::Field { name, value } => {
                let first = value.and_then(|value| self.resolve(code, machine, value, steps));
                if first.is_some() {
                    return first;
                }
                name
            }
            MemberKind::Given(name) => {
                let mut functions = body.members.iter().filter_map(Member::function);
                return functions.find_map(|function| {
                    let mut parameters = function.parameters.iter();
                    let index = parameters.position(|own| own.name.span == name.span)?;
                    match &function.parameters[index].wanted {
                        Some(wanted) => self.of_type(code, machine, wanted, steps),
                        None => self.parameter(code, machine, function, index, steps),
                    }
                });
            }
            MemberKind::Assigned(name) => name,
            _ => return None,
        };
        let is_it = |put: &&Put| {
            put.name.symbol == name.symbol
                && contains(body.whole, put.name.span)
                && put.object.is_some_and(|id| matches!(self.tree[id].kind, ExprKind::This))
        };
        let puts = self.puts.iter().filter(is_it).take(MOST_TRIED);
        puts.map(|put| put.value).find_map(|value| self.resolve(code, machine, value, steps))
    }

    /// What a function probably gives back.
    pub(super) fn answer(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        function: &'a Function,
        steps: usize,
    ) -> Option<Known<'a>> {
        let steps = steps.checked_sub(1).filter(|_| code.burn())?;
        if function.is_async || function.yields {
            return None;
        }
        if let Some(gives) = &function.gives {
            return self.of_type(code, machine, gives, steps);
        }
        let whole = function.body.span;
        let is_inner = |inner: &Span, at: Span| {
            contains(whole, *inner) && *inner != whole && contains(*inner, at)
                // One without a name is a function in itself.
                && inner.start >= whole.start
        };
        let own = self.returns.iter().filter(|(span, value)| {
            let at = self.tree[*value].whole;
            contains(whole, *span) && !self.plain.iter().any(|inner| is_inner(inner, at))
        });
        own.take(MOST_TRIED).find_map(|(_, value)| self.resolve(code, machine, *value, steps))
    }

    /// What is in a map under a name.
    fn put_in(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        map: ExprId,
        file: usize,
        name: Symbol,
        steps: usize,
    ) -> Option<Known<'a>> {
        let ExprKind::Map(entries) = &self.tree[map].kind else { return None };
        let is_it = |key: &MapKey| match key {
            MapKey::Name(own) => own.symbol == name,
            MapKey::Value(key) => {
                matches!(self.tree[*key].kind, ExprKind::String(own) if own == name)
            }
            MapKey::Spread => false,
        };
        let written = entries.iter().find(|entry| is_it(&entry.0));
        let known = written.and_then(|entry| self.resolve(code, machine, entry.1, steps));
        known.or_else(|| {
            let puts = self.puts.iter().filter(|put| put.name.symbol == name);
            puts.take(MOST_TRIED).find_map(|put| {
                let object = self.resolve(code, machine, put.object?, steps)?;
                let is_same = matches!(object, Known::Written(id, of) if (id, of) == (map, file));
                is_same.then(|| self.resolve(code, machine, put.value, steps))?
            })
        })
    }
}

impl<'a> Code<'a> {
    /// Uses some of what there is for guessing, if there is any left.
    fn burn(&self) -> bool {
        let left = self.fuel.get();
        self.fuel.set(left.saturating_sub(1));
        left > 0
    }

    fn index_of(&self, file: &Declared<'a>) -> Option<usize> {
        self.files.iter().position(|own| own.source == file.source)
    }

    /// Where something with members is written.
    pub(super) fn body(&self, at: Option<Position>) -> Option<(usize, &Body<'a>)> {
        let at = at?;
        let file = self.files.iter().position(|file| file.source == at.source)?;
        let body = self.files[file].classes.iter().find(|body| body.whole == at.span)?;
        Some((file, body))
    }

    /// Where a member of a class is written, whoever it comes from.
    pub(super) fn declared(
        &self,
        class: Gc<Class>,
        is_static: bool,
        name: Symbol,
    ) -> Option<(usize, &Body<'a>, &'a Member)> {
        let member = class.table(is_static).get(&name)?;
        let (file, body) = self.body(member.by().body.at)?;
        let is_it = |own: &&Member| {
            own.name().is_some_and(|own| own.symbol == name)
                && (own.is_static || matches!(own.kind, MemberKind::Case { .. })) == is_static
        };
        let mut all = body.members.iter().filter(is_it);
        let first = all.next()?;
        // What a getter gives back says more than what a setter takes.
        let getter = all.find(|own| matches!(own.kind, MemberKind::Get(_)));
        Some((file, body, getter.unwrap_or(first)))
    }
}

impl Known<'_> {
    /// The class whose members it has, and whether those are the static ones.
    fn class(&self) -> Option<(Gc<Class>, bool)> {
        match *self {
            Known::Class(class) => Some((class, true)),
            Known::Instance(class) | Known::Kind(class) => Some((class, false)),
            Known::This(inside) => Some((inside.class, inside.is_static)),
            _ => None,
        }
    }
}
