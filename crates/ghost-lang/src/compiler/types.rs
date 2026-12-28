//! The types of variables, parameters and fields, and of what functions give back.

use super::Compiler;
use crate::bytecode::{
    Check, Field, Met, Nature, Op, Reg, Shape, Subject, TypePlan, Wanted, WrittenType,
};
use crate::display;
use crate::fault::{Fault, Kind};
use crate::names::Symbol;
use crate::ops;
use crate::source::Span;
use crate::suggest::nearest;
use crate::tree::{BinaryOp, Exact, ExprId, ExprKind, MapKey, Name, Type, TypePart, UnaryOp};
use crate::value::{Kinds, Value};
use std::rc::Rc;

/// What a type is called in Ghost that other languages have another name for.
fn meant(name: &str) -> Option<&'static str> {
    Some(match name {
        "int" | "float" | "double" | "integer" | "num" | "Number" | "decimal" => "number",
        "str" | "String" | "text" | "char" => "string",
        "bool" | "Boolean" => "boolean",
        "array" | "Array" | "List" | "vector" | "tuple" => "list",
        "object" | "Object" | "dict" | "Map" | "record" | "table" => "map",
        "Function" | "func" | "fn" | "callable" | "closure" => "function",
        "void" | "undefined" | "nil" | "None" | "none" => "null",
        "Date" | "datetime" => "date",
        "set" => "Set",
        "byte" | "bytes" | "buffer" | "Buffer" => "Bytes",
        "html" | "HTML" => "Html",
        "matrix" | "ndarray" => "Matrix",
        "pattern" | "regex" | "RegExp" | "Regex" => "Pattern",
        _ => return None,
    })
}

/// What a type needs to know from where it is written.
pub(crate) trait Around {
    /// The string object of something spelled out.
    fn text(&mut self, text: Symbol) -> Value;
    /// Where a name in the type is found, if anything declares it.
    fn find(&mut self, name: Name) -> Option<Wanted>;
}

/// Works out what a type stands for.
pub(crate) fn plan_of(written: &Type, around: &mut dyn Around) -> TypePlan {
    let mut plan = TypePlan {
        kinds: if written.or_null { Kinds::NULL } else { Kinds::NONE },
        written: written.clone(),
        classes: Vec::new(),
        shapes: Vec::new(),
        is_here: false,
        elsewhere: None,
        met: Met::default(),
    };
    for part in &written.parts {
        let shape = match part {
            TypePart::Name(name) => {
                if let Some(kind) = Kinds::named(name.symbol) {
                    plan.kinds = plan.kinds.and(kind);
                } else if let Some(wanted) = around.find(*name) {
                    if let Wanted::Known(Value::Maker(class)) = wanted
                        && let Some(own) = class.own
                    {
                        plan.kinds = plan.kinds.and(own.kinds());
                        continue;
                    }
                    plan.is_here |= matches!(wanted, Wanted::Cell(_));
                    plan.classes.push((name.symbol, wanted));
                } else {
                    // Nothing more is said about it.
                    plan.kinds = Kinds::ALL;
                }
                continue;
            }
            TypePart::Exact(exact, _) => Shape::Exact(match *exact {
                Exact::String(text) => around.text(text),
                Exact::Integer(value) => Value::Integer(value),
                Exact::Decimal(value) => Value::Decimal(value),
                Exact::Bool(value) => Value::Bool(value),
            }),
            TypePart::Filled(name, inner) => {
                let mut inner = inner.iter().map(|inner| plan_of(inner, around));
                let mut next = || inner.next().expect("the parser counted them");
                match name.symbol {
                    Symbol::MAP => Shape::Map(Box::new([next(), next()])),
                    Symbol::SETS => Shape::Set(next()),
                    _ => Shape::List(next()),
                }
            }
            TypePart::Fields(fields, _) => {
                let fields = fields.iter().map(|(name, wanted)| Field {
                    name: name.symbol,
                    key: around.text(name.symbol),
                    wanted: plan_of(wanted, around),
                });
                Shape::Fields(fields.collect())
            }
        };
        plan.is_here |= shape.parts().iter().any(|part| part.is_here);
        plan.shapes.push(shape);
    }
    plan
}

/// Where the names in the type of a variable are looked for: in this many blocks of a
/// function, by its number, and in what is around it.
#[derive(Clone, Copy)]
pub(super) struct At {
    pub level: usize,
    pub scopes: usize,
}

/// A place in what is being compiled.
struct Here<'c, 't> {
    compiler: &'c mut Compiler<'t>,
    at: Option<At>,
}

impl Around for Here<'_, '_> {
    fn text(&mut self, text: Symbol) -> Value {
        self.compiler.string(text)
    }

    fn find(&mut self, name: Name) -> Option<Wanted> {
        let found = self.compiler.wanted(name.symbol, self.at);
        if found.is_none() {
            self.compiler.no_such_type(name);
        }
        found
    }
}

/// The type of a variable.
#[derive(Clone)]
pub(super) enum Holds {
    Written(Rc<WrittenType>),
    /// That of one around some text that a program runs.
    Known(Rc<TypePlan>),
}

impl Holds {
    fn address(&self) -> *const () {
        match self {
            Holds::Written(wanted) => Rc::as_ptr(wanted).cast(),
            Holds::Known(plan) => Rc::as_ptr(plan).cast(),
        }
    }
}

impl Compiler<'_> {
    /// Adds a type to those that the function being compiled names. What stands for its
    /// names is outside of the function, whose own are no part of what others see of it.
    pub(super) fn type_plan(&mut self, written: &Type) -> u32 {
        let around = self.functions.len().checked_sub(2);
        let at = around.map(|level| At { level, scopes: self.functions[level].scopes.len() });
        let plan = plan_of(written, &mut Here { compiler: self, at });
        self.add_type(plan)
    }

    fn add_type(&mut self, plan: TypePlan) -> u32 {
        let types = &mut self.building().chunk.types;
        types.push(plan);
        types.len() as u32 - 1
    }

    /// The type of a variable among those of the function being compiled, wherever the
    /// variable was declared.
    pub(super) fn type_of_variable(&mut self, holds: &Holds, at: Option<At>) -> u32 {
        let known = &self.building().held;
        if let Some((_, plan)) = known.iter().find(|known| known.0.address() == holds.address()) {
            return *plan;
        }
        let plan = match holds {
            Holds::Written(written) => {
                let plan = plan_of(&written.wanted, &mut Here { compiler: self, at });
                let is_own = written.source == self.tree.source;
                TypePlan { elsewhere: (!is_own).then_some(written.source), ..plan }
            }
            Holds::Known(plan) => (**plan).clone(),
        };
        let plan = self.add_type(plan);
        self.building().held.push((holds.clone(), plan));
        plan
    }

    /// The place in the program that has been got to, for the type of a variable there.
    pub(super) fn at_here(&self) -> Option<At> {
        let level = self.functions.len() - 1;
        Some(At { level, scopes: self.functions[level].scopes.len() })
    }

    /// Checks what a variable is about to be given, unless it is sure to fit.
    pub(super) fn expect_held(
        &mut self,
        name: Symbol,
        (holds, at): &(Holds, Option<At>),
        register: Reg,
        value: ExprId,
    ) {
        let plan = self.type_of_variable(holds, *at);
        if !self.is_sure(value, plan) {
            let place = self.tree[value].whole;
            self.expect(register, plan, Subject::Variable, name, place);
        }
    }

    /// Whether a value is certain to be of a type.
    pub(super) fn is_sure(&mut self, value: ExprId, plan: u32) -> bool {
        let sure = self.sure_kinds(value, 8);
        let plan = &self.functions[self.functions.len() - 1].chunk.types[plan as usize];
        if sure.is_some_and(|sure| plan.kinds.has(sure)) {
            return true;
        }
        self.agrees(value, plan) == Some(true)
    }

    /// The kinds that the value of an expression is certain to be among.
    pub(super) fn sure_kinds(&mut self, id: ExprId, steps: usize) -> Option<Kinds> {
        if steps == 0 {
            return None;
        }
        match self.tree[id].kind {
            ExprKind::Name(name) => {
                let (holds, at) = self.held_by(name)?;
                let plan = self.type_of_variable(&holds, at);
                let plan = &self.building().chunk.types[plan as usize];
                plan.is_plain().then_some(plan.kinds)
            }
            ExprKind::Binary(
                BinaryOp::Add
                | BinaryOp::Subtract
                | BinaryOp::Multiply
                | BinaryOp::Divide
                | BinaryOp::Remainder,
                left,
                right,
            ) => {
                let is_number = |kinds: Option<Kinds>| kinds.is_some_and(|k| Kinds::NUMBER.has(k));
                let is_sure = is_number(self.sure_kinds(right, steps - 1))
                    && is_number(self.sure_kinds(left, steps - 1));
                is_sure.then_some(Kinds::NUMBER)
            }
            _ => self.known_kind(id).map(|known| known.0),
        }
    }

    /// Whether an expression that is written out is of a type, if that can be told now.
    fn agrees(&self, id: ExprId, plan: &TypePlan) -> Option<bool> {
        let kind = self.known_kind(id)?.0;
        if plan.kinds.has(kind) {
            return Some(true);
        }
        // Whether something imported is a class shows once the program runs.
        let mut is_open = plan.classes.iter().any(|(name, _)| !self.survey.is_class(*name));
        for shape in plan.shapes.iter().filter(|shape| shape.kinds().has(kind)) {
            let is_it = match shape {
                Shape::Exact(value) => self.is_written(id, *value),
                Shape::List(inner) => match &self.tree[id].kind {
                    ExprKind::List(items) => {
                        let all = items.iter().all(|item| self.agrees(*item, inner) == Some(true));
                        all.then_some(true)
                    }
                    _ => None,
                },
                Shape::Fields(fields) => self.has_fields(id, fields).then_some(true),
                Shape::Set(_) | Shape::Map(_) => None,
            };
            match is_it {
                Some(true) => return Some(true),
                Some(false) => {}
                None => is_open = true,
            }
        }
        if is_open { None } else { Some(false) }
    }

    /// Whether a map that is written out has some keys, with values that fit.
    fn has_fields(&self, id: ExprId, fields: &[Field]) -> bool {
        let ExprKind::Map(entries) = &self.tree[id].kind else { return false };
        fields.iter().all(|field| {
            let mut found = Some(field.wanted.kinds.has(Kinds::NULL));
            for (key, value) in entries {
                found = match key {
                    MapKey::Name(name) if name.symbol != field.name => found,
                    MapKey::Name(_) => self.agrees(*value, &field.wanted),
                    MapKey::Value(_) | MapKey::Spread => None,
                };
            }
            found == Some(true)
        })
    }

    /// Whether an expression is a certain value, if it is written out.
    fn is_written(&self, id: ExprId, value: Value) -> Option<bool> {
        match (&self.tree[id].kind, value) {
            (ExprKind::String(text), Value::String(value)) => {
                Some(*self.around.names.text(*text) == **value)
            }
            (ExprKind::Bool(written), Value::Bool(value)) => Some(*written == value),
            _ => self.literal(id).map(|written| ops::same(written, value)),
        }
    }

    /// Reports a type that nothing declares.
    fn no_such_type(&mut self, name: Name) {
        let names = self.around.names;
        let text = names.text(name.symbol);
        let fault = Fault::new(Kind::Name, format!("there is no type called `{text}`"));
        let fault = if let Some(meant) = meant(text) {
            fault.with_help(format!("write `{meant}`"))
        } else if matches!(text, "any" | "mixed" | "unknown") {
            fault.with_help("leave the type out: what has none takes any value")
        } else {
            const PLAIN: [&str; 8] =
                ["number", "string", "boolean", "list", "map", "function", "date", "duration"];
            let visible = self.visible_names();
            let known = visible.iter().map(|known| names.text(*known));
            match nearest(text, PLAIN.into_iter().chain(known)) {
                Some(meant) => fault.with_help(format!("did you mean `{meant}`?")),
                None => fault,
            }
        };
        self.report_fault(fault, name.span);
    }

    /// Checks that what is in a register is of one of the function's types.
    pub(super) fn expect(
        &mut self,
        register: Reg,
        plan: u32,
        subject: Subject,
        name: Symbol,
        span: Span,
    ) {
        let chunk = &self.building().chunk;
        let made = &chunk.types[plan as usize];
        let op = match subject {
            Subject::Rest(_) => Op::ExpectAll(register, plan),
            _ if made.is_plain() => Op::Expect(register, made.kinds),
            _ if made.is_here => Op::ExpectHere(register, plan),
            _ => Op::ExpectType(register, plan),
        };
        let at = self.emit(op, span) as u32;
        self.building().chunk.checks.push((at, Check { subject, name, plan }));
    }

    /// Checks what a function is about to give back, if it says what that is and the
    /// value could be something else. Answers whether that gives it back as well.
    pub(super) fn expect_answer(&mut self, register: Reg, value: ExprId) -> bool {
        let Some(plan) = self.building().gives else { return false };
        if self.is_sure(value, plan) {
            return false;
        }
        let place = self.tree[value].whole;
        let kinds = self.building().chunk.types[plan as usize].kinds;
        let building = self.building();
        if building.job == super::Job::Accessor || building.chunk.nature != Nature::Plain {
            self.expect(register, plan, Subject::Answer, Symbol::THIS, place);
            return false;
        }
        let op = match self.building().chunk.types[plan as usize].is_plain() {
            true => Op::ReturnKind(register, kinds),
            false => Op::ReturnType(register, plan),
        };
        let at = self.emit(op, place) as u32;
        let check = Check { subject: Subject::Answer, name: Symbol::THIS, plan };
        self.building().chunk.checks.push((at, check));
        true
    }

    /// The same where it gives nothing back.
    pub(super) fn expect_no_answer(&mut self, span: Span) {
        let Some(plan) = self.building().gives else { return };
        if self.building().chunk.types[plan as usize].kinds.has(Kinds::NULL) {
            return;
        }
        let mark = self.mark();
        let null = self.temporary();
        self.emit(Op::Null(null), span);
        self.expect(null, plan, Subject::End, Symbol::THIS, span);
        self.release(mark);
    }

    /// Reports a default that can never be one.
    pub(super) fn check_default(&mut self, value: ExprId, plan: u32, name: Name) {
        self.check_known(value, plan, name, "its default is");
    }

    /// Reports a value written out that does not fit a type. Answers whether it does, if
    /// that shows before the program runs.
    pub(super) fn check_known(
        &mut self,
        value: ExprId,
        plan: u32,
        name: Name,
        how: &str,
    ) -> Option<bool> {
        // An outline has nothing where values were.
        if self.tree[value].whole == Span::default() {
            return None;
        }
        let (kind, what) = self.known_kind(value)?;
        let plan = &self.functions.last().expect("it has the type").chunk.types[plan as usize];
        let agrees = self.agrees(value, plan);
        if agrees != Some(false) {
            return agrees;
        }
        let names = self.around.names;
        let text = names.text(name.symbol);
        let wanted = plan.written.said(names);
        let what = match self.tree[value].kind {
            ExprKind::String(text) if !plan.shapes.is_empty() => display::quoted(names.text(text)),
            _ if !plan.shapes.is_empty() && kind != Kinds::NULL => {
                self.literal(value).map_or(what.into(), display::brief)
            }
            _ => what.into(),
        };
        let mut fault =
            Fault::new(Kind::Type, format!("`{text}` has to be {wanted}, but {how} {what}"));
        if kind == Kinds::NULL {
            let written = plan.written.written(names);
            fault = fault.with_help(format!("let it be null: `{text}: {written}?`"));
        }
        self.report_fault(fault, self.tree[value].whole);
        Some(false)
    }

    /// The kind of an expression that says it itself, and what to call it.
    pub(super) fn known_kind(&self, id: ExprId) -> Option<(Kinds, &'static str)> {
        let (name, what) = match self.tree[id].kind {
            ExprKind::Null => (Symbol::NULL, "null"),
            ExprKind::Bool(_) => (Symbol::BOOLEAN, "a boolean"),
            ExprKind::Integer(_) => return Some((Kinds::of(&Value::Integer(0)), "a number")),
            ExprKind::Decimal(_) => return Some((Kinds::of(&Value::Decimal(0.0)), "a number")),
            ExprKind::Unary(UnaryOp::Negate, inner) => {
                return self.known_kind(inner).filter(|known| known.1 == "a number");
            }
            ExprKind::Unary(UnaryOp::Not, _)
            | ExprKind::Logical(..)
            | ExprKind::Binary(
                BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::LessEqual
                | BinaryOp::Greater
                | BinaryOp::GreaterEqual
                | BinaryOp::Is,
                ..,
            ) => (Symbol::BOOLEAN, "a boolean"),
            ExprKind::String(_) | ExprKind::Template { .. } => (Symbol::STRING, "a string"),
            ExprKind::List(_) => (Symbol::LIST, "a list"),
            ExprKind::Map(_) => (Symbol::MAP, "a map"),
            // A function in the program is never one written in Rust.
            ExprKind::Function(_) => (Symbol::FUNCTION, "a function"),
            _ => return None,
        };
        Some((Kinds::named(name)?, what))
    }
}
