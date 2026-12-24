//! What the names of a program were given to, read off its tree.
//!
//! This is for reports and for `ghost check`. The compiler has its own way, which does
//! less and is faster.

use crate::names::Symbol;
use crate::source::Span;
use crate::tree::{Block, ExprId, ExprKind, Function, ModuleName, Name, Place, Stmt, Target, Tree};
use std::cmp::Reverse;

/// What a name was given to.
#[derive(Clone, Copy)]
pub(crate) struct Binding<'a> {
    pub name: Name,
    /// The code it can be used in.
    pub scope: Span,
    pub from: From<'a>,
}

#[derive(Clone, Copy)]
pub(crate) enum From<'a> {
    /// `let` or `const`, with the value if it has one that is a single expression.
    Value(Option<ExprId>),
    /// A parameter of a function, by its place.
    Parameter(&'a Function, usize),
    /// Anything else, about which there is no more to say.
    Other,
}

/// Blocks in the order they begin, each with the one around it. Trying them all for
/// every declaration would take too long in a large file.
struct Nesting(Vec<(Span, Option<usize>)>);

impl Nesting {
    fn of(blocks: &[&Block]) -> Nesting {
        let mut spans: Vec<Span> = blocks.iter().map(|block| block.span).collect();
        spans.sort_by_key(|span| (span.start, Reverse(span.end)));
        let mut nesting = Nesting(Vec::new());
        for span in spans {
            let around = nesting.place(span);
            nesting.0.push((span, around));
        }
        nesting
    }

    /// The smallest block around some code.
    fn around(&self, code: Span) -> Option<Span> {
        self.place(code).map(|place| self.0[place].0)
    }

    fn place(&self, code: Span) -> Option<usize> {
        let mut place = self.0.partition_point(|block| block.0.start <= code.start).checked_sub(1);
        while let Some(at) = place
            && !contains(self.0[at].0, code)
        {
            place = self.0[at].1;
        }
        place
    }
}

impl Tree {
    /// Every block there is.
    pub(crate) fn blocks(&self) -> Vec<&Block> {
        let mut blocks = vec![&self.body];
        for expression in &self.expressions {
            match &expression.kind {
                ExprKind::If { branches, otherwise } => {
                    blocks.extend(branches.iter().map(|branch| &branch.1));
                    blocks.extend(otherwise);
                }
                ExprKind::While { body, .. } => blocks.push(body),
                ExprKind::For(parts) => blocks.push(&parts.body),
                ExprKind::ForIn(parts) => blocks.push(&parts.body),
                ExprKind::Try(parts) => blocks.extend([&parts.body, &parts.handler]),
                ExprKind::Switch { cases, .. } => {
                    blocks.extend(cases.iter().map(|case| &case.body));
                }
                _ => {}
            }
        }
        blocks.extend(self.functions().iter().map(|(function, _)| &function.body));
        blocks
    }

    /// Every statement there is.
    pub(crate) fn statements(&self) -> Vec<&Stmt> {
        let steps = self.expressions.iter().filter_map(|expression| match &expression.kind {
            ExprKind::For(parts) => parts.step.as_ref(),
            _ => None,
        });
        self.blocks().into_iter().flat_map(|block| &block.statements).chain(steps).collect()
    }

    /// Every function and method there is, and where its parameters can be used.
    pub(crate) fn functions(&self) -> Vec<(&Function, Span)> {
        let mut functions = Vec::new();
        for expression in &self.expressions {
            let members = match &expression.kind {
                ExprKind::Function(function) => {
                    functions.push((&**function, expression.whole));
                    continue;
                }
                ExprKind::Class(class) => &class.members,
                ExprKind::Trait(declared) => &declared.members,
                ExprKind::Interface(declared) => &declared.members,
                ExprKind::Enum(declared) => &declared.members,
                _ => continue,
            };
            for member in members {
                if let Some(function) = member.function() {
                    let start = function.name.map_or(function.body.span.start, |n| n.span.start);
                    functions.push((function, Span { start, end: function.body.span.end }));
                }
            }
        }
        functions
    }

    /// Every name that is declared, and where it can be used.
    pub(crate) fn bindings(&self) -> Vec<Binding<'_>> {
        let blocks = self.blocks();
        let mut bindings = Vec::new();
        for block in &blocks {
            let mut bind =
                |name: Name, from| bindings.push(Binding { name, scope: block.span, from });
            for statement in &block.statements {
                let Stmt::Declare { target, value, .. } = statement else { continue };
                match target {
                    Target::Place(Place::Name(name)) => bind(*name, From::Value(*value)),
                    _ => target.names().into_iter().for_each(|name| bind(name, From::Other)),
                }
            }
        }
        for (function, scope) in self.functions() {
            for (index, parameter) in function.parameters.iter().enumerate() {
                if parameter.pattern.is_some() {
                    let names = parameter.names().into_iter();
                    bindings.extend(names.map(|name| Binding { name, scope, from: From::Other }));
                    continue;
                }
                let from = From::Parameter(function, index);
                bindings.push(Binding { name: parameter.name, scope, from });
            }
        }
        // What the rest declare is known in the block around them.
        let nesting = Nesting::of(&blocks);
        for expression in &self.expressions {
            let around = || nesting.around(expression.whole);
            let mut bind = |name: Name, scope: Option<Span>| {
                let scope = scope.unwrap_or(self.body.span);
                bindings.push(Binding { name, scope, from: From::Other });
            };
            match &expression.kind {
                ExprKind::Function(function) => {
                    if let Some(name) = function.name {
                        bind(name, around());
                    }
                }
                ExprKind::Class(class) => bind(class.name, around()),
                ExprKind::Trait(declared) => bind(declared.name, around()),
                ExprKind::Interface(declared) => bind(declared.name, around()),
                ExprKind::Enum(declared) => bind(declared.name, around()),
                ExprKind::For(parts) => {
                    if let Some((name, _)) = parts.start {
                        bind(name, Some(expression.whole));
                    }
                }
                ExprKind::ForIn(parts) => {
                    let value = parts.pattern.as_ref();
                    let value = value.map_or_else(|| vec![parts.value], Target::names);
                    let names = parts.key.into_iter().chain(value);
                    names.for_each(|name| bind(name, Some(expression.whole)));
                }
                ExprKind::Try(parts) => {
                    if let Some(name) = parts.error {
                        bind(name, Some(parts.handler.span));
                    }
                }
                ExprKind::Import(import) => {
                    let scope = around();
                    import.names.iter().for_each(|(_, name)| bind(*name, scope));
                    match import.module {
                        ModuleName::Given(name) => bind(name, scope),
                        ModuleName::FromPath(symbol) => {
                            bind(Name { symbol, span: import.path_span }, scope);
                        }
                        ModuleName::Unbound => {}
                    }
                }
                _ => {}
            }
        }
        bindings
    }

    /// The names that something after their declaration changes.
    pub(crate) fn changed(&self) -> Vec<Name> {
        let mut changed = Vec::new();
        for statement in self.statements() {
            match statement {
                Stmt::Compound { target: Place::Name(name), .. } => changed.push(*name),
                Stmt::Assign { target, .. } => changed.extend(target.names()),
                _ => {}
            }
        }
        for expression in &self.expressions {
            if let ExprKind::Step { target: Place::Name(name), .. } = expression.kind {
                changed.push(name);
            }
        }
        // Text that is run can change whatever it likes.
        if self.expressions.iter().any(|expression| {
            matches!(expression.kind, ExprKind::Method { name, .. } | ExprKind::Property { name, .. }
                if name.symbol == Symbol::EXECUTE)
        }) {
            changed.extend(self.bindings().iter().map(|binding| binding.name));
        }
        changed
    }
}

/// Whether some code is inside other code.
pub(crate) fn contains(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}
