//! Classes, traits and interfaces, and what only their methods can say.

use super::{Building, Compiler, Job};
use crate::bytecode::{ClassPlan, MemberPlan, Op, Planned, Reg};
use crate::names::Symbol;
use crate::source::Span;
use crate::tree::{ExprId, ExprKind, Function, Member, MemberKind, Name, Sort, Type};
use crate::value::Value;

/// The functions a body declares, in order, those without a body among them.
pub(super) fn functions(members: &[Member]) -> impl Iterator<Item = &Function> {
    members.iter().filter_map(|member| match &member.kind {
        MemberKind::Required(function) => Some(function),
        _ => member.function(),
    })
}

/// The traits a body uses, in order.
pub(super) fn traits(members: &[Member]) -> impl Iterator<Item = &Name> {
    let used = members.iter().filter_map(|member| match &member.kind {
        MemberKind::Use(names) => Some(names),
        _ => None,
    });
    used.flatten()
}

/// The fields that get a value before the constructor runs, or the static ones. One
/// declared twice keeps its place and has the later value.
pub(super) fn fields(members: &[Member], is_static: bool) -> Vec<(Name, Option<ExprId>)> {
    let mut fields: Vec<(Name, Option<ExprId>)> = Vec::new();
    for member in members.iter().filter(|member| member.is_static == is_static) {
        let MemberKind::Field { name, value } = member.kind else { continue };
        match fields.iter_mut().find(|field| field.0.symbol == name.symbol) {
            Some(earlier) => *earlier = (name, value),
            None => fields.push((name, value)),
        }
    }
    fields
}

/// A declaration of any of the kinds that have members.
pub(crate) struct Declaration<'a> {
    pub sort: Sort,
    pub name: Name,
    pub parent: Option<Name>,
    pub interfaces: &'a [Name],
    pub members: &'a [Member],
    /// What a name for a type stands for.
    pub wanted: Option<&'a Type>,
}

impl<'a> Declaration<'a> {
    pub fn of(kind: &'a ExprKind) -> Option<Declaration<'a>> {
        Some(match kind {
            ExprKind::Class(class) => Declaration {
                sort: if class.is_abstract { Sort::Abstract } else { Sort::Class },
                name: class.name,
                parent: class.parent,
                interfaces: &class.interfaces,
                members: &class.members,
                wanted: None,
            },
            ExprKind::Trait(found) => Declaration {
                sort: Sort::Trait,
                name: found.name,
                parent: None,
                interfaces: &found.interfaces,
                members: &found.members,
                wanted: None,
            },
            ExprKind::Interface(found) => Declaration {
                sort: Sort::Interface,
                name: found.name,
                parent: None,
                interfaces: &found.interfaces,
                members: &found.members,
                wanted: None,
            },
            ExprKind::Enum(found) => Declaration {
                sort: Sort::Enum,
                name: found.name,
                parent: None,
                interfaces: &found.interfaces,
                members: &found.members,
                wanted: None,
            },
            ExprKind::Type(found) => Declaration {
                sort: Sort::Type,
                name: found.name,
                parent: None,
                interfaces: &[],
                members: &[],
                wanted: Some(&found.wanted),
            },
            _ => return None,
        })
    }

    /// Every name it is built on, in the order they are read.
    pub fn uses(&self) -> impl Iterator<Item = &Name> {
        self.parent.iter().chain(traits(self.members)).chain(self.interfaces)
    }
}

impl Compiler<'_> {
    /// Compiles a class, a trait, an interface or an enum, with its name as a variable of
    /// this block.
    pub(super) fn class(&mut self, declared: &Declaration<'_>, whole: Span, span: Span) -> Reg {
        let Declaration { sort, name, parent, interfaces, members, wanted } = *declared;
        let used: Vec<Name> = traits(members).copied().collect();
        let first = self.reserve(2 + used.len() + interfaces.len());
        if let Some(parent) = parent {
            self.read_if_set(parent.symbol, parent.span, first + 1);
        }
        for (index, name) in used.iter().chain(interfaces).enumerate() {
            self.read_if_set(name.symbol, name.span, first + 2 + index as Reg);
        }

        let mut compiled = Vec::new();
        for member in members {
            let Some(name) = member.name() else { continue };
            let what = match &member.kind {
                MemberKind::Method(function) if name.symbol == Symbol::CONSTRUCTOR => {
                    Planned::Method(self.function_in(function, Job::Constructor))
                }
                MemberKind::Method(function) => {
                    Planned::Method(self.function_in(function, Job::Method))
                }
                MemberKind::Get(function) => {
                    Planned::Get(self.function_in(function, Job::Accessor))
                }
                MemberKind::Set(function) => {
                    Planned::Set(self.function_in(function, Job::Accessor))
                }
                MemberKind::Required(function) => {
                    Planned::Required(self.function_in(function, Job::Method))
                }
                // An outline has nothing where values were, which says nothing about them.
                MemberKind::Field { value: Some(value), .. }
                    if self.tree[*value].whole == Span::default() =>
                {
                    Planned::Field(None)
                }
                MemberKind::Field { value: Some(value), .. } => Planned::Field(self.known(*value)),
                MemberKind::Field { value: None, .. } | MemberKind::Given(_) => {
                    Planned::Field(Some(Value::Null))
                }
                MemberKind::Case { value, .. } => {
                    let value = value.and_then(|value| self.known(value));
                    Planned::Case(value.unwrap_or_else(|| self.string(name.symbol)))
                }
                MemberKind::Assigned(_) => Planned::Assigned,
                MemberKind::Use(_) => continue,
            };
            let Member { private, is_static, readonly, .. } = *member;
            compiled.push(MemberPlan { name, what, private, is_static, readonly, wanted: None });
        }
        let types = match wanted {
            Some(wanted) => Some(self.named_type(wanted)),
            None => self.field_types(members, &mut compiled),
        };
        let initializer = self.initializer(members, false);
        let statics = self.initializer(members, true);
        let plan = ClassPlan {
            sort,
            name,
            whole,
            parent,
            traits: used,
            interfaces: interfaces.to_vec(),
            members: compiled,
            initializer,
            statics,
            types,
        };
        let classes = &mut self.building().chunk.classes;
        classes.push(plan);
        let index = classes.len() as u32 - 1;
        self.emit(Op::Class(first, index), span);
        self.declare(name.symbol, first, span);
        // Their values can use the class.
        if statics.is_some() {
            self.emit(Op::SetUp(first), span);
        }
        first
    }

    /// Puts what a name for a type stands for in a function like the one that has the types
    /// of fields, as the first of them.
    fn named_type(&mut self, wanted: &Type) -> u32 {
        self.functions.push(Building::new());
        self.type_plan(wanted);
        self.finish_inner_function()
    }

    /// Gathers the types of the fields in a function that is never called, so that their
    /// names are found as those are that a method names.
    fn field_types(&mut self, members: &[Member], compiled: &mut [MemberPlan]) -> Option<u32> {
        if members.iter().all(|member| member.wanted.is_none()) {
            return None;
        }
        self.functions.push(Building::new());
        let declared = members.iter().filter(|member| member.name().is_some());
        for (member, made) in declared.zip(compiled) {
            let Some(wanted) = &member.wanted else { continue };
            let plan = self.type_plan(wanted);
            made.wanted = Some(plan);
            if let MemberKind::Field { name, value: Some(value) } = member.kind {
                // What only shows once the program runs is looked at when it is put there.
                if self.check_known(value, plan, name, "it begins as").is_none() {
                    made.what = Planned::Field(None);
                }
            }
        }
        Some(self.finish_inner_function())
    }

    /// Compiles the function that sets a new instance's fields, or the static ones
    /// of a class.
    fn initializer(&mut self, members: &[Member], is_static: bool) -> Option<u32> {
        let fields = &fields(members, is_static);
        let is_certain = |member: &&Member| member.wanted.as_ref().is_some_and(|w| !w.takes_null());
        let certain = members.iter().filter(is_certain).filter_map(|member| member.name());
        let certain: Vec<Symbol> = certain.map(|name| name.symbol).collect();
        if fields.is_empty() {
            return None;
        }
        self.functions.push(Building::new());
        let chunk = &mut self.building().chunk;
        (chunk.is_method, chunk.is_initializer) = (true, true);
        self.open_scope(None);
        for (name, value) in fields {
            // The constructor is sure to give this one a value.
            if value.is_none() && certain.contains(&name.symbol) {
                continue;
            }
            let mark = self.mark();
            let value = match value {
                Some(value) => self.value(*value, None),
                None => {
                    let null = self.temporary();
                    self.load(Value::Null, null, name.span);
                    null
                }
            };
            self.emit_named(Op::InitProperty(0, value), name.span, name.symbol, name.span);
            self.release(mark);
        }
        self.close_scope(1);
        Some(self.finish_inner_function())
    }

    /// The value of an expression that is one written out.
    pub(super) fn known(&mut self, id: ExprId) -> Option<Value> {
        match self.tree[id].kind {
            ExprKind::Null => Some(Value::Null),
            ExprKind::Bool(value) => Some(Value::Bool(value)),
            ExprKind::String(text) => Some(self.string(text)),
            _ => self.literal(id),
        }
    }

    /// The instruction that reads a property of an object.
    pub(super) fn read_property(&self, object: ExprId, to: Reg, from: Reg) -> Op {
        match self.tree[object].kind {
            ExprKind::Super => Op::GetSuper(to, from),
            _ => Op::GetProperty(to, from),
        }
    }

    /// The instruction that assigns to a property of an object.
    pub(super) fn assign_property(&self, object: ExprId, to: Reg, value: Reg) -> Op {
        let in_constructor =
            self.functions.last().is_some_and(|function| matches!(function.job, Job::Constructor));
        match self.tree[object].kind {
            ExprKind::Super => Op::SetSuper(to, value),
            ExprKind::This if in_constructor => Op::InitProperty(to, value),
            _ => Op::SetProperty(to, value),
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
