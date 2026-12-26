//! The types of parameters, of fields and of what functions give back.

use super::Compiler;
use crate::bytecode::{Check, Met, Nature, Op, Reg, Subject, TypePlan, Wanted};
use crate::fault::{Fault, Kind};
use crate::names::Symbol;
use crate::source::Span;
use crate::suggest::nearest;
use crate::tree::{BinaryOp, ExprId, ExprKind, Name, Type, UnaryOp};
use crate::value::{Kinds, Value};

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
        "pattern" | "regex" | "RegExp" | "Regex" => "Pattern",
        _ => return None,
    })
}

impl Compiler<'_> {
    /// Adds a type to those that the function being compiled names.
    pub(super) fn type_plan(&mut self, written: &Type) -> u32 {
        let mut kinds = if written.or_null { Kinds::NULL } else { Kinds::NONE };
        let mut classes = Vec::new();
        for name in &written.names {
            if let Some(kind) = Kinds::named(name.symbol) {
                kinds = kinds.and(kind);
            } else if let Some(wanted) = self.wanted(name.symbol) {
                if let Wanted::Known(Value::Maker(class)) = wanted
                    && let Some(own) = class.own
                {
                    kinds = kinds.and(own.kinds());
                    continue;
                }
                classes.push((name.symbol, wanted));
            } else {
                self.no_such_type(*name);
                // Nothing more is said about it.
                kinds = Kinds::ALL;
            }
        }
        let types = &mut self.building().chunk.types;
        types.push(TypePlan { kinds, written: written.clone(), classes, met: Met::default() });
        types.len() as u32 - 1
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
        let TypePlan { kinds, ref classes, .. } = chunk.types[plan as usize];
        let op = match subject {
            Subject::Rest(_) => Op::ExpectAll(register, plan),
            _ if classes.is_empty() => Op::Expect(register, kinds),
            _ => Op::ExpectType(register, plan),
        };
        let at = self.emit(op, span) as u32;
        self.building().chunk.checks.push((at, Check { subject, name, plan }));
    }

    /// Checks what a function is about to give back, if it says what that is and the
    /// value could be something else. Answers whether that gives it back as well.
    pub(super) fn expect_answer(&mut self, register: Reg, value: ExprId) -> bool {
        let Some(plan) = self.building().gives else { return false };
        let known = self.known_kind(value);
        let place = self.tree[value].whole;
        let chunk = &self.building().chunk;
        let kinds = chunk.types[plan as usize].kinds;
        if known.is_some_and(|known| kinds.has(known.0)) {
            return false;
        }
        let building = self.building();
        if building.job == super::Job::Accessor || building.chunk.nature != Nature::Plain {
            self.expect(register, plan, Subject::Answer, Symbol::THIS, place);
            return false;
        }
        let op = match self.building().chunk.types[plan as usize].classes.is_empty() {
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

    /// Reports a value written out that does not fit a type.
    pub(super) fn check_known(&mut self, value: ExprId, plan: u32, name: Name, how: &str) {
        // An outline has nothing where values were.
        if self.tree[value].whole == Span::default() {
            return;
        }
        let Some((kind, what)) = self.known_kind(value) else { return };
        let plan = &self.functions.last().expect("it has the type").chunk.types[plan as usize];
        if plan.kinds.has(kind) {
            return;
        }
        let names = self.around.names;
        let text = names.text(name.symbol);
        let wanted = plan.written.said(names);
        let mut fault =
            Fault::new(Kind::Type, format!("`{text}` has to be {wanted}, but {how} {what}"));
        if kind == Kinds::NULL {
            let written: Vec<_> =
                plan.written.names.iter().map(|name| names.text(name.symbol)).collect();
            fault = fault.with_help(format!("let it be null: `{text}: {}?`", written.join(" | ")));
        }
        self.report_fault(fault, self.tree[value].whole);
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
