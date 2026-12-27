//! The syntax tree.
//!
//! Expressions live in one list and refer to each other by [`ExprId`]. A tree
//! as deep as a program can make it is then freed without recursion. How deep
//! that is matters to anything that walks one: the parser limits nesting, but
//! `1 + 1 + 1 + …` leans to the left by one level for every operator.
//!
//! A `span` is what a report about the node underlines, which is not always the
//! whole of it: for an operator it is the operator.

use crate::display;
use crate::names::{Names, Symbol};
use crate::ops;
use crate::source::{SourceId, Span};
use crate::value::{Kinds, Value};
use std::ops::Index;

/// A program that was read without a fault.
#[derive(Debug)]
pub struct Tree {
    /// Where it was read from.
    pub source: SourceId,
    /// The program.
    pub body: Block,
    /// What it marks with `export`: what each name is outside, and here.
    pub exports: Vec<(Name, Name)>,
    /// The paths it imports everything from.
    pub(crate) stars: Vec<Symbol>,
    pub(crate) expressions: Vec<Expr>,
}

/// An expression in a [`Tree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExprId(pub(crate) u32);

impl Index<ExprId> for Tree {
    type Output = Expr;

    fn index(&self, id: ExprId) -> &Expr {
        &self.expressions[id.0 as usize]
    }
}

impl Tree {
    /// The part of an expression that is worked out first and written first, for
    /// the kinds that chain: `a + b + c`, `a.b().c[d]++`. Whoever walks a tree has
    /// to follow it in a loop, since a chain has no limit to its length.
    pub(crate) fn first_part(&self, id: ExprId) -> Option<ExprId> {
        match self[id].kind {
            // An element is not a call of anything.
            ExprKind::Call { callee, .. } if matches!(self[callee].kind, ExprKind::Element(_)) => {
                None
            }
            ExprKind::Binary(_, first, _)
            | ExprKind::Call { callee: first, .. }
            | ExprKind::Method { object: first, .. }
            | ExprKind::Property { object: first, .. }
            | ExprKind::Index { object: first, .. }
            | ExprKind::Maybe(first)
            | ExprKind::Step {
                target: Place::Property { object: first, .. } | Place::Index { object: first, .. },
                ..
            } => Some(first),
            _ => None,
        }
    }
}

/// A name and where it was written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Name {
    /// The name.
    pub symbol: Symbol,
    /// Where it is.
    pub span: Span,
}

/// Statements between braces, or a whole program.
#[derive(Clone, Debug, Default)]
pub struct Block {
    /// The statements, in order.
    pub statements: Vec<Stmt>,
    /// All of it.
    pub span: Span,
}

/// A statement.
#[derive(Clone, Debug)]
pub enum Stmt {
    /// An expression on its own. The last one in a block is the block's value.
    Expression(ExprId),
    /// `let target = value` or `const target = value`
    Declare {
        /// The names it makes. A place here is always a name.
        target: Target,
        /// Their value, which only a `let` may leave out.
        value: Option<ExprId>,
        /// Whether they can never be assigned to again.
        constant: bool,
        /// What the value has to be, now and later.
        wanted: Option<Type>,
    },
    /// `target = value`
    Assign {
        /// What is assigned to.
        target: Target,
        /// The value.
        value: ExprId,
        /// The `=`.
        span: Span,
    },
    /// `target += value`
    Compound {
        /// What is read and then assigned to.
        target: Place,
        /// The operator applied.
        operator: BinaryOp,
        /// The right side.
        value: ExprId,
        /// The operator, `=` included.
        span: Span,
    },
    /// `return value`
    Return {
        /// The value, if one was given.
        value: Option<ExprId>,
        /// The word `return`.
        span: Span,
    },
    /// `yield value`
    Yield {
        /// The value, if one was given.
        value: Option<ExprId>,
        /// The word `yield`.
        span: Span,
    },
    /// `assert condition`
    Assert(ExprId),
}

/// The left side of `=`.
#[derive(Clone, Debug)]
pub enum Target {
    /// A single place.
    Place(Place),
    /// `[a, b] = list`
    List {
        /// What the elements are bound to, by position.
        items: Vec<Item>,
        /// What the elements after those are bound to, as in `[first, ...rest]`.
        rest: Option<Name>,
        /// The `[`.
        span: Span,
    },
    /// `{a, b: c} = map`
    Map {
        /// The key read and what its value is bound to.
        items: Vec<(Name, Item)>,
        /// What a map with the other keys is bound to, as in `{a, ...rest}`.
        rest: Option<Name>,
        /// The `{`.
        span: Span,
    },
}

/// A name in a pattern.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// The name.
    pub name: Name,
    /// What it is instead of null, as in `{a = 1}`.
    pub default: Option<ExprId>,
}

impl Target {
    /// The names in a pattern, in order.
    pub fn items(&self) -> Vec<Item> {
        match self {
            Target::Place(_) => Vec::new(),
            Target::List { items, .. } => items.clone(),
            Target::Map { items, .. } => items.iter().map(|item| item.1).collect(),
        }
    }

    /// Every name it is, or has in it.
    pub fn names(&self) -> Vec<Name> {
        match self {
            Target::Place(Place::Name(name)) => vec![*name],
            Target::Place(_) => Vec::new(),
            Target::List { rest, .. } | Target::Map { rest, .. } => {
                self.items().iter().map(|item| item.name).chain(*rest).collect()
            }
        }
    }
}

/// Something that can be assigned to.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// `name`
    Name(Name),
    /// `object.name`
    Property {
        /// What holds the property.
        object: ExprId,
        /// The property.
        name: Name,
        /// The dot.
        span: Span,
    },
    /// `object[index]`
    Index {
        /// The list or map.
        object: ExprId,
        /// The index or key.
        index: ExprId,
        /// The `[`.
        span: Span,
    },
}

/// An expression.
#[derive(Clone, Debug)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// What a report about it underlines.
    pub span: Span,
    /// All of it, and the brackets around it if it has any.
    pub whole: Span,
}

/// The kinds of expression.
#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Something that could not be read. A finished [`Tree`] has none.
    Missing,
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A whole number.
    Integer(i64),
    /// A number with a fraction or an exponent.
    Decimal(f64),
    /// A string, escapes already read.
    String(Symbol),
    /// A template literal.
    Template {
        /// The text around the values, always one more than there are values.
        chunks: Vec<Symbol>,
        /// The interpolated expressions.
        values: Vec<ExprId>,
    },
    /// A name.
    Name(Symbol),
    /// `this`
    This,
    /// `super`
    Super,
    /// `[a, b]`
    List(Vec<ExprId>),
    /// `{a: b}`. The value of a [`MapKey::Spread`] is an [`ExprKind::Spread`].
    Map(Vec<(MapKey, ExprId)>),
    /// `...list`, only ever inside a list, a map or a call's arguments.
    Spread(ExprId),
    /// What is in a tag, which becomes a list. The tag itself is a [`ExprKind::Call`].
    Children {
        /// Texts, tags and other values.
        parts: Vec<ExprId>,
        /// How many of them touch each other, again and again, no line ending in between.
        lines: Vec<u32>,
    },
    /// The name of an element of HTML, which is only found as what a tag calls: `<p>`.
    Element(Symbol),
    /// `-a` or `!a`
    Unary(UnaryOp, ExprId),
    /// `a + b`
    Binary(BinaryOp, ExprId, ExprId),
    /// `a and b` or `a or b`, which may leave the right side alone.
    Logical(LogicalOp, ExprId, ExprId),
    /// `a ?? b`: the right side if the left is null.
    Fallback(ExprId, ExprId),
    /// What stands before a `?.`. If it is null, the rest of the [`ExprKind::Chain`]
    /// around it is left out.
    Maybe(ExprId),
    /// A whole chain with a `?.` in it, such as `a?.b.c()`.
    Chain(ExprId),
    /// `a ? b : c`
    Ternary {
        /// What decides.
        condition: ExprId,
        /// The value if it holds.
        then: ExprId,
        /// The value if it does not.
        otherwise: ExprId,
    },
    /// `a++` or `a--`
    Step {
        /// What is read and then changed.
        target: Place,
        /// Whether it goes up.
        increase: bool,
    },
    /// `callee(arguments)`
    Call {
        /// Whether it is written as a tag, `<Row gap={2}>`, whose only argument is a map.
        is_tag: bool,
        /// What is called.
        callee: ExprId,
        /// The arguments.
        arguments: Vec<ExprId>,
    },
    /// `object.name(arguments)`
    Method {
        /// What the method is called on.
        object: ExprId,
        /// The method.
        name: Name,
        /// The arguments.
        arguments: Vec<ExprId>,
    },
    /// `object.name`
    Property {
        /// What holds the property.
        object: ExprId,
        /// The property.
        name: Name,
    },
    /// `object[index]`
    Index {
        /// The list, map or string.
        object: ExprId,
        /// The index or key.
        index: ExprId,
    },
    /// `new Class(arguments)`
    New {
        /// The class.
        class: ExprId,
        /// The constructor's arguments.
        arguments: Vec<ExprId>,
    },
    /// `if (…) {…} else if (…) {…} else {…}`
    If {
        /// Each condition and what runs when it is the first to hold.
        branches: Vec<(ExprId, Block)>,
        /// What runs when none holds.
        otherwise: Option<Block>,
    },
    /// `while (…) {…}`
    While {
        /// Checked before each turn.
        condition: ExprId,
        /// What repeats.
        body: Block,
    },
    /// `for (let i = 0; i < 3; i++) {…}`
    For(Box<For>),
    /// `for (let key, value in items) {…}`
    ForIn(Box<ForIn>),
    /// `switch (…) {…}`
    Switch {
        /// What the cases are compared with.
        subject: ExprId,
        /// The cases in order, `default` among them.
        cases: Vec<Case>,
    },
    /// `try {…} catch (error) {…}`
    Try(Box<Try>),
    /// `throw error`
    Throw(ExprId),
    /// `await promise`
    Await(ExprId),
    /// `break`
    Break,
    /// `continue`
    Continue,
    /// A function, with or without a name. One written `x => x + 1` returns its
    /// expression.
    Function(Box<Function>),
    /// A class.
    Class(Box<Class>),
    /// A trait.
    Trait(Box<Trait>),
    /// An interface.
    Interface(Box<Interface>),
    /// An enum.
    Enum(Box<Enum>),
    /// `type Name = …`
    Type(Box<TypeDeclaration>),
    /// An import of any form.
    Import(Box<Import>),
}

/// The key of an entry in a map literal.
#[derive(Clone, Copy, Debug)]
pub enum MapKey {
    /// A bare name, which stands for the string it spells.
    Name(Name),
    /// Anything else, and what is in brackets, as in `{ [kind]: 1 }`.
    Value(ExprId),
    /// There is none: `...map` puts in all that the map has.
    Spread,
}

/// The operators with one operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    /// `-`
    Negate,
    /// `!`
    Not,
}

/// The operators with two operands that always read both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    /// `..`
    Range,
    /// `..<`, which leaves out its end.
    RangeBelow,
    /// `value is Type`
    Is,
}

/// The operators that may leave their right side alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum LogicalOp {
    And,
    Or,
}

/// What to do, and what to do instead if that fails.
#[derive(Clone, Debug)]
pub struct Try {
    /// What may fail.
    pub body: Block,
    /// What the error is called, if that matters.
    pub error: Option<Name>,
    /// What runs if it does.
    pub handler: Block,
}

/// A counting loop. Any clause may be left out.
#[derive(Clone, Debug)]
pub struct For {
    /// The variable and its first value.
    pub start: Option<(Name, ExprId)>,
    /// What the variable has to be.
    pub wanted: Option<Type>,
    /// Whether the variable was made with `const`.
    pub constant: bool,
    /// Checked before each turn. Without one the loop runs until `break`.
    pub condition: Option<ExprId>,
    /// Runs after each turn.
    pub step: Option<Stmt>,
    /// What repeats.
    pub body: Block,
}

/// A loop over a list or a map.
#[derive(Clone, Debug)]
pub struct ForIn {
    /// The index or key, if it was asked for.
    pub key: Option<Name>,
    /// The element or value.
    pub value: Name,
    /// What it is taken apart into. Then `value` is not a name of the program.
    pub pattern: Option<Target>,
    /// What the key and the value have to be.
    pub wanted: [Option<Type>; 2],
    /// Whether the variables were made with `const`.
    pub constant: bool,
    /// What is walked.
    pub items: ExprId,
    /// What repeats.
    pub body: Block,
}

/// One `case` or `default`.
#[derive(Clone, Debug)]
pub struct Case {
    /// What selects it, or `None` for `default`.
    pub tests: Option<Vec<Test>>,
    /// What runs.
    pub body: Block,
}

/// What selects a `case`.
#[derive(Clone, Copy, Debug)]
pub enum Test {
    /// `case value`
    Same(ExprId),
    /// `case is Type`, with the word `is`.
    Is(ExprId, Span),
}

impl Test {
    /// The value or the type.
    pub fn id(&self) -> ExprId {
        match *self {
            Test::Same(id) | Test::Is(id, _) => id,
        }
    }
}

/// A function or method.
#[derive(Clone, Debug)]
pub struct Function {
    /// Its name, if it has one.
    pub name: Option<Name>,
    /// The parameters.
    pub parameters: Vec<Parameter>,
    /// Whether the last parameter is `...rest`.
    pub rest: bool,
    /// Whether it is `async`, so that a call answers a promise.
    pub is_async: bool,
    /// Whether there is a `yield` in it, so that a call answers a generator.
    pub yields: bool,
    /// What it gives back, if that is written. For one that is `async` this is what its
    /// promise comes to, and for one with a `yield` each of the values it gives.
    pub gives: Option<Type>,
    /// What it runs.
    pub body: Block,
}

/// A parameter of a function.
#[derive(Clone, Debug)]
pub struct Parameter {
    /// Its name.
    pub name: Name,
    /// What it is taken apart into. Then `name` is not a name of the program.
    pub pattern: Option<Target>,
    /// What an argument has to be, if that is written. For `...rest` it is about each
    /// of them.
    pub wanted: Option<Type>,
    /// What it is when no argument is given.
    pub default: Option<ExprId>,
    /// Whether it is also a field, as in `constructor(public x)`. The class has a
    /// [`Member`] for that.
    pub is_field: bool,
}

impl Parameter {
    /// One that is only a name.
    pub(crate) fn plain(name: Name) -> Parameter {
        Parameter { name, pattern: None, wanted: None, default: None, is_field: false }
    }

    /// The names it gives the function.
    pub fn names(&self) -> Vec<Name> {
        self.pattern.as_ref().map_or_else(|| vec![self.name], Target::names)
    }
}

/// What a value has to be, as in `target: Enemy?` or `label: number | string`.
#[derive(Clone, Debug)]
pub struct Type {
    /// Everything it can be. `null` is only there by itself.
    pub parts: Vec<TypePart>,
    /// Whether it can be null as well, which is written with a `?`.
    pub or_null: bool,
    /// All of it.
    pub span: Span,
}

/// One of the things that a value can be.
#[derive(Clone, Debug)]
pub enum TypePart {
    /// `number` or `Enemy`
    Name(Name),
    /// `"easy"`, `3` or `true`: that value and no other.
    Exact(Exact, Span),
    /// `list<number>`, `Set<string>` or `map<string, number>`
    Filled(Name, Vec<Type>),
    /// `{ x: number, y: number }`: a map with at least those.
    Fields(Vec<(Name, Type)>, Span),
}

/// A value that is written out in a type.
#[derive(Clone, Copy, Debug)]
pub enum Exact {
    /// A string.
    String(Symbol),
    /// A whole number.
    Integer(i64),
    /// Any other number.
    Decimal(f64),
    /// `true` or `false`
    Bool(bool),
}

impl Exact {
    /// Whether it is worth the same as another.
    pub(crate) fn is_same(self, other: Exact) -> bool {
        match (self, other) {
            (Exact::String(text), Exact::String(other)) => text == other,
            (Exact::Bool(value), Exact::Bool(other)) => value == other,
            (Exact::Integer(value), Exact::Integer(other)) => value == other,
            (Exact::Decimal(value), Exact::Decimal(other)) => value == other,
            (Exact::Integer(whole), Exact::Decimal(value))
            | (Exact::Decimal(value), Exact::Integer(whole)) => {
                ops::same(Value::Integer(whole), Value::Decimal(value))
            }
            _ => false,
        }
    }

    /// It as it is written.
    pub(crate) fn written(self, names: &Names) -> String {
        match self {
            Exact::String(text) => display::quoted(names.text(text)),
            Exact::Integer(value) => value.to_string(),
            Exact::Decimal(value) => display::brief(Value::Decimal(value)),
            Exact::Bool(value) => value.to_string(),
        }
    }
}

impl Type {
    /// Whether null is one of the things it can be.
    pub(crate) fn takes_null(&self) -> bool {
        self.or_null || self.names().any(|name| name.symbol == Symbol::NULL)
    }

    /// Those of its parts that are only a name.
    pub(crate) fn names(&self) -> impl Iterator<Item = Name> {
        self.parts.iter().filter_map(|part| match part {
            TypePart::Name(name) => Some(*name),
            _ => None,
        })
    }

    /// The name that is all there is to it, apart from a `?`.
    pub(crate) fn only_name(&self) -> Option<Name> {
        match self.parts[..] {
            [TypePart::Name(name)] => Some(name),
            _ => None,
        }
    }

    /// The names of classes and the like in it and in all of its parts.
    pub(crate) fn classes(&self) -> Vec<Name> {
        let mut found = self.every_name();
        found.retain(|name| Kinds::named(name.symbol).is_none());
        found
    }

    /// Every name in it that stands for a type.
    pub(crate) fn every_name(&self) -> Vec<Name> {
        let mut found = Vec::new();
        let mut waiting = vec![self];
        while let Some(wanted) = waiting.pop() {
            for part in &wanted.parts {
                match part {
                    TypePart::Name(name) => found.push(*name),
                    TypePart::Exact(..) => {}
                    TypePart::Filled(_, inner) => waiting.extend(inner),
                    TypePart::Fields(fields, _) => waiting.extend(fields.iter().map(|f| &f.1)),
                }
            }
        }
        found
    }

    /// What it is, as a sentence says it: `a number or a string`.
    pub(crate) fn said(&self, names: &Names) -> String {
        let mut parts: Vec<String> = Vec::new();
        for part in &self.parts {
            let TypePart::Name(name) = part else {
                let text = part.written(names);
                parts.push(match part {
                    TypePart::Exact(..) => text,
                    _ => format!("a `{text}`"),
                });
                continue;
            };
            let text = names.text(name.symbol);
            let article = if text.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
            parts.push(match Kinds::named(name.symbol) {
                Some(Kinds::NULL) => text.into(),
                Some(_) => format!("a {text}"),
                None if matches!(text, "Bytes" | "Html") => format!("`{text}`"),
                None => format!("{article} `{text}`"),
            });
        }
        if self.or_null {
            parts.push("null".into());
        }
        let last = parts.pop().unwrap_or_default();
        if parts.is_empty() { last } else { format!("{} or {last}", parts.join(", ")) }
    }

    /// It as a program writes it: `number | string?`.
    pub(crate) fn written(&self, names: &Names) -> String {
        let parts: Vec<_> = self.parts.iter().map(|part| part.written(names)).collect();
        format!("{}{}", parts.join(" | "), if self.or_null { "?" } else { "" })
    }
}

impl TypePart {
    /// Where it is, or where it begins.
    pub(crate) fn span(&self) -> Span {
        match self {
            TypePart::Name(name) | TypePart::Filled(name, _) => name.span,
            TypePart::Exact(_, span) | TypePart::Fields(_, span) => *span,
        }
    }

    pub(crate) fn written(&self, names: &Names) -> String {
        match self {
            TypePart::Name(name) => names.text(name.symbol).into(),
            TypePart::Exact(exact, _) => exact.written(names),
            TypePart::Filled(name, inner) => {
                let inner: Vec<_> = inner.iter().map(|inner| inner.written(names)).collect();
                format!("{}<{}>", names.text(name.symbol), inner.join(", "))
            }
            TypePart::Fields(fields, _) => {
                let field = |(name, wanted): &(Name, Type)| {
                    format!("{}: {}", names.text(name.symbol), wanted.written(names))
                };
                let fields: Vec<_> = fields.iter().map(field).collect();
                format!("{{ {} }}", fields.join(", "))
            }
        }
    }
}

impl Tree {
    /// The names in all the types that a program names, as far as they are no kinds.
    pub(crate) fn type_names(&self) -> Vec<Symbol> {
        let mut types = self.types_of_variables();
        for (function, _) in self.functions() {
            types.extend(function.parameters.iter().filter_map(|given| given.wanted.as_ref()));
            types.extend(&function.gives);
        }
        for expression in &self.expressions {
            let members = match &expression.kind {
                ExprKind::Class(class) => &class.members,
                ExprKind::Trait(declared) => &declared.members,
                ExprKind::Interface(declared) => &declared.members,
                ExprKind::Enum(declared) => &declared.members,
                _ => continue,
            };
            types.extend(members.iter().filter_map(|member| member.wanted.as_ref()));
            for member in members {
                if let MemberKind::Required(function) = &member.kind {
                    types.extend(function.parameters.iter().filter_map(|p| p.wanted.as_ref()));
                    types.extend(&function.gives);
                }
            }
        }
        types.into_iter().flat_map(Type::classes).map(|name| name.symbol).collect()
    }
}

/// What declares a class or something like it. All but the last have members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Class,
    Abstract,
    Trait,
    Interface,
    Enum,
    /// A name for a type.
    Type,
}

/// A type that a program gives a name.
#[derive(Clone, Debug)]
pub struct TypeDeclaration {
    /// Its name.
    pub name: Name,
    /// What it stands for.
    pub wanted: Type,
}

/// A class.
#[derive(Clone, Debug)]
pub struct Class {
    /// Its name.
    pub name: Name,
    /// Whether it is written `abstract class`.
    pub is_abstract: bool,
    /// The class it extends.
    pub parent: Option<Name>,
    /// The interfaces it implements.
    pub interfaces: Vec<Name>,
    /// Its members, in order.
    pub members: Vec<Member>,
}

/// A trait.
#[derive(Clone, Debug)]
pub struct Trait {
    /// Its name.
    pub name: Name,
    /// The interfaces it implements.
    pub interfaces: Vec<Name>,
    /// Its members, in order.
    pub members: Vec<Member>,
}

/// An interface.
#[derive(Clone, Debug)]
pub struct Interface {
    /// Its name.
    pub name: Name,
    /// The interfaces it extends.
    pub interfaces: Vec<Name>,
    /// Its members, all of them [`MemberKind::Required`].
    pub members: Vec<Member>,
}

/// An enum.
#[derive(Clone, Debug)]
pub struct Enum {
    /// Its name.
    pub name: Name,
    /// The interfaces it implements.
    pub interfaces: Vec<Name>,
    /// Its cases and then its methods.
    pub members: Vec<Member>,
}

/// Something declared in a class, a trait, an interface or an enum.
#[derive(Clone, Debug)]
pub struct Member {
    /// What it is.
    pub kind: MemberKind,
    /// Whether only the code of what declares it can use it.
    pub private: bool,
    /// Whether it belongs to the class and not to each instance.
    pub is_static: bool,
    /// Whether it is a field that keeps its first value.
    pub readonly: bool,
    /// What the values of a field have to be, if that is written.
    pub wanted: Option<Type>,
}

/// The kinds of member.
#[derive(Clone, Debug)]
pub enum MemberKind {
    /// `name = value;` or `name;`. The value is worked out afresh for each instance.
    Field {
        /// The field.
        name: Name,
        /// Its first value.
        value: Option<ExprId>,
    },
    /// `Name` or `Name = value` in an enum. The value is written out.
    Case {
        /// The case.
        name: Name,
        /// Its value, if it is not its name.
        value: Option<ExprId>,
    },
    /// A field that a parameter of the constructor declares, which sets it too.
    Given(Name),
    /// A field that only `this.name = …` in the constructor declares, unless the
    /// class inherits one.
    Assigned(Name),
    /// `name(parameters) {…}`. A function here always has a name.
    Method(Function),
    /// `name(parameters);`, which has no body.
    Required(Function),
    /// `get name() {…}`
    Get(Function),
    /// `set name(value) {…}`
    Set(Function),
    /// `use Trait, Other;`, in a class only.
    Use(Vec<Name>),
}

impl Member {
    /// What it declares.
    pub fn name(&self) -> Option<Name> {
        match &self.kind {
            MemberKind::Field { name, .. }
            | MemberKind::Case { name, .. }
            | MemberKind::Given(name)
            | MemberKind::Assigned(name) => Some(*name),
            MemberKind::Method(function)
            | MemberKind::Required(function)
            | MemberKind::Get(function)
            | MemberKind::Set(function) => function.name,
            MemberKind::Use(_) => None,
        }
    }

    /// The function it runs, if it is one that has a body.
    pub fn function(&self) -> Option<&Function> {
        match &self.kind {
            MemberKind::Method(function)
            | MemberKind::Get(function)
            | MemberKind::Set(function) => Some(function),
            _ => None,
        }
    }
}

/// An import.
#[derive(Clone, Debug)]
pub struct Import {
    /// The path, or `scheme:name`.
    pub path: Symbol,
    /// Where the path is.
    pub path_span: Span,
    /// What the whole module is bound to.
    pub module: ModuleName,
    /// Names taken out of the module: what each is there, and what it is here.
    pub names: Vec<(Name, Name)>,
    /// Whether `*` asked for all of them.
    pub everything: bool,
}

impl Import {
    /// The name the module itself is given.
    pub(crate) fn module_name(&self) -> Option<Symbol> {
        match self.module {
            ModuleName::FromPath(name) => Some(name),
            ModuleName::Given(name) => Some(name.symbol),
            ModuleName::Unbound => None,
        }
    }
}

/// How an import binds the module itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModuleName {
    /// `import "path"`: the name comes from the path.
    FromPath(Symbol),
    /// `import "path" as name`, or `import name, {…} from "path"`.
    Given(Name),
    /// `import { a } from "path"`: it does not.
    Unbound,
}
