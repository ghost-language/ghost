//! Classes and traits, and what only their methods can say.

use super::{Building, Compiler};
use crate::bytecode::{ClassPlan, Op, Reg};
use crate::names::Symbol;
use crate::source::Span;
use crate::tree::{ExprId, ExprKind, Function, Member, Name};
use crate::value::Value;

/// The methods a body declares, in order.
pub(super) fn methods(members: &[Member]) -> impl Iterator<Item = &Function> {
    members.iter().filter_map(|member| match member {
        Member::Method(function) => Some(function),
        _ => None,
    })
}

/// The traits a body uses, in order.
pub(super) fn traits(members: &[Member]) -> impl Iterator<Item = &Name> {
    let used = members.iter().filter_map(|member| match member {
        Member::Use(names) => Some(names),
        _ => None,
    });
    used.flatten()
}

/// The fields a body declares and their values. One declared twice keeps its
/// place and has the later value.
pub(super) fn fields(members: &[Member]) -> Vec<(Name, ExprId)> {
    let mut fields: Vec<(Name, ExprId)> = Vec::new();
    for member in members {
        let Member::Field { name, value } = member else { continue };
        match fields.iter_mut().find(|field| field.0.symbol == name.symbol) {
            Some(earlier) => *earlier = (*name, *value),
            None => fields.push((*name, *value)),
        }
    }
    fields
}

impl Compiler<'_> {
    /// Compiles a class or trait, with its name as a variable of this block.
    pub(super) fn class(
        &mut self,
        name: Name,
        parent: Option<Name>,
        members: &[Member],
        is_class: bool,
        span: Span,
    ) -> Reg {
        let used: Vec<Name> = traits(members).copied().collect();
        let count = if is_class { 2 + used.len() } else { 1 };
        let first = self.reserve(count);
        if let Some(parent) = parent {
            self.read_if_set(parent.symbol, parent.span, first + 1);
        }
        for (index, name) in used.iter().enumerate() {
            self.read_if_set(name.symbol, name.span, first + 2 + index as Reg);
        }

        let mut compiled = Vec::new();
        for method in methods(members) {
            let name = method.name.expect("the parser gives every method a name");
            compiled.push((name, self.function_in(method, true)));
        }
        let fields = fields(members);
        let constants = fields.iter().map(|(_, value)| self.known(*value)).collect();
        let initializer = (!fields.is_empty()).then(|| self.initializer(&fields));
        let plan = ClassPlan {
            name: name.symbol,
            parent,
            traits: used,
            methods: compiled,
            fields: fields.iter().map(|field| field.0).collect(),
            constants,
            initializer,
        };
        let classes = &mut self.building().chunk.classes;
        classes.push(plan);
        let index = classes.len() as u32 - 1;
        let op = if is_class { Op::Class(first, index) } else { Op::Trait(first, index) };
        self.emit(op, span);
        self.declare(name.symbol, first, span);
        first
    }

    /// Compiles the function that sets a new instance's fields.
    fn initializer(&mut self, fields: &[(Name, ExprId)]) -> u32 {
        self.functions.push(Building::new());
        let chunk = &mut self.building().chunk;
        (chunk.is_method, chunk.is_initializer) = (true, true);
        self.open_scope(None);
        for (name, value) in fields {
            let mark = self.mark();
            let value = self.value(*value, None);
            self.emit_named(Op::SetProperty(0, value), name.span, name.symbol, name.span);
            self.release(mark);
        }
        self.close_scope(1);
        self.finish_inner_function()
    }

    /// The value of an expression that is one written out.
    fn known(&mut self, id: ExprId) -> Option<Value> {
        match self.tree[id].kind {
            ExprKind::Null => Some(Value::Null),
            ExprKind::Bool(value) => Some(Value::Bool(value)),
            ExprKind::String(text) => Some(self.string(text)),
            _ => self.literal(id),
        }
    }

    /// How many functions out the nearest method is, if there is one.
    fn method_level(&self) -> Option<usize> {
        self.functions.iter().rev().position(|function| function.chunk.is_method)
    }

    /// Reads `this`, which a method has in its first register.
    pub(super) fn this(&mut self, span: Span, to: Option<Reg>) -> Reg {
        match (self.method_level(), to) {
            (None, _) => self.outside_a_class("`this` can only be used inside a class", to, span),
            (Some(0), None) => 0,
            (Some(0), Some(to)) => {
                self.emit(Op::Move(to, 0), span);
                to
            }
            (Some(_), _) => self.read(Symbol::THIS, span, to),
        }
    }

    /// Reads the `super` of `super.name`, which is `this` looked at differently.
    pub(super) fn super_object(&mut self, span: Span, to: Option<Reg>) -> Reg {
        if self.method_level().is_none() {
            return self.outside_a_class("`super` can only be used inside a class", to, span);
        }
        let this = self.this(span, to);
        self.emit(Op::Super(this), span);
        this
    }
}
