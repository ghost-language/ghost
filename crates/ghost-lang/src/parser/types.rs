//! The types of parameters, of fields and of what functions give back.

use super::Parser;
use super::declaration::Words;
use crate::names::Symbol;
use crate::scanner::Scanner;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{
    Block, ExprId, ExprKind, Member, MemberKind, Name, Place, Sort, Stmt, Target, Type,
};
use crate::value::Kinds;

/// Whether what follows is a type and then `=>`.
pub(super) fn is_type_before_arrow(scanner: &mut Scanner<'_>) -> bool {
    use TokenKind::{Arrow, Bar, Function, Name, Null, Question};
    loop {
        match scanner.token().kind {
            Name | Null | Function | Bar | Question => {}
            after => return after == Arrow,
        }
    }
}

/// Where a constructor may have got to without having set a field.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Past what was looked at.
    On,
    /// Out of the constructor.
    Out,
    /// Nowhere.
    None,
}

impl Parser<'_> {
    /// Reads a type, starting on it and stopping on its last token.
    #[inline(never)]
    pub(super) fn type_here(&mut self) -> Option<Type> {
        use TokenKind::{Bar, Function, LeftBracket, Less, Name, Null, Question};
        let start = self.current.span.start;
        let mut names: Vec<crate::tree::Name> = Vec::new();
        let mut or_null = false;
        loop {
            if self.at(Question) && names.is_empty() {
                let place = self.current.span;
                self.report(place, "the `?` of a type comes after it").help =
                    Some("write `Type?` for something that can be null".into());
                return None;
            }
            if !matches!(self.current.kind, Name | Null | Function) {
                self.not_a_type();
                return None;
            }
            let name = self.name();
            if names.iter().any(|known| known.symbol == name.symbol) {
                let text = self.text(name.symbol);
                self.report(name.span, format!("`{text}` is in this type twice"));
            }
            names.push(name);
            if matches!(self.next.kind, LeftBracket | Less) && !self.next_starts_a_line() {
                let list = self.text(name.symbol);
                let help = match (self.next.kind, name.symbol) {
                    (_, Symbol::LIST | Symbol::MAP) => format!("write `{list}`"),
                    _ => "write `list`".into(),
                };
                self.report(self.next.span, "a type can't say what is in a list or a map").help =
                    Some(help);
                return None;
            }
            if self.next_is(TokenKind::Dot) {
                self.advance();
                let dot = self.current.span;
                self.advance();
                let name = self.name();
                let text = self.text(name.symbol);
                self.report(dot, "a type has to be a single name").help =
                    Some(format!("import it by that: `import {{ {text} }} from …`"));
                return None;
            }
            if self.next_is(Question) {
                self.advance();
                self.notes.nullable.push(self.current.span.start);
                or_null = true;
                if name.symbol == Symbol::NULL {
                    self.report(self.current.span, "`null` can be null without a `?`");
                }
                if self.next_is(Bar) {
                    self.report(self.current.span, "the `?` of a type comes at its end").help =
                        Some("it goes for all that the type can be: `number | string?`".into());
                    or_null = false;
                }
            }
            if !self.next_is(Bar) {
                break;
            }
            self.advance();
            self.advance();
        }
        let span = Span { start, end: self.current.span.end };
        if names.len() > 1 && names.iter().any(|name| name.symbol == Symbol::NULL) {
            let mut others = Vec::new();
            for name in names.iter().filter(|name| name.symbol != Symbol::NULL) {
                others.push(self.text(name.symbol));
            }
            self.report(span, "a type that can be null is written with a `?`").help =
                Some(format!("write `{}?`", others.join(" | ")));
        }
        Some(Type { names, or_null, span })
    }

    /// Reports `name?: Type`, starting on the `?`.
    pub(super) fn question_before_type(&mut self, name: Name) -> Option<()> {
        let place = self.current.span;
        let text = self.text(name.symbol);
        self.report(place, "the `?` belongs to the type, and comes after it").help =
            Some(format!("write `{text}: Type?` for something that can be null"));
        None
    }

    /// Whether a name looks like that of a type.
    pub(super) fn is_type_name(&mut self, name: Name) -> bool {
        let is_class = self.text(name.symbol).starts_with(char::is_uppercase);
        is_class || Kinds::named(name.symbol).is_some()
    }

    /// Reports `Type name`, on the name.
    pub(super) fn type_before_name(&mut self, wanted: Name) {
        let name = self.name();
        let (wanted, text) = (self.text(wanted.symbol), self.text(name.symbol));
        self.report(name.span, "the type of a parameter comes after its name").help =
            Some(format!("write `{text}: {wanted}`"));
    }

    /// Reports the current token for being no type.
    fn not_a_type(&mut self) {
        let help = match self.current.kind {
            TokenKind::LeftBrace => Some("a map is a `map`, and a class can say what is in it"),
            TokenKind::LeftBracket => Some("a list is a `list`"),
            TokenKind::LeftParen => Some("a function is a `function`"),
            TokenKind::String => Some("an `enum` can say which texts are allowed"),
            TokenKind::Class => Some("leave the type out: a class can't be told from others here"),
            _ => None,
        };
        self.expected("a type", self.current).help = help.map(str::to_string);
    }

    /// Reads `: Type` after the `)` of a function, if it is there.
    pub(super) fn result_type(&mut self) -> Option<Type> {
        if !self.next_is(TokenKind::Colon) || self.older {
            return None;
        }
        self.advance();
        self.advance();
        self.type_here()
    }

    /// The same for a method, some of which give nothing back.
    #[inline(never)]
    pub(super) fn method_result(&mut self, is_constructor: bool, words: &Words) -> Option<Type> {
        let gives = self.result_type()?;
        let is_setter = words.accessor.is_some_and(|word| word.symbol == Symbol::SET);
        if is_constructor || is_setter {
            let what = if is_constructor { "a constructor" } else { "a setter" };
            self.report(gives.span, format!("{what} gives nothing back, so it has no type")).help =
                Some("leave it out".into());
        }
        Some(gives)
    }

    /// Reports a type after a variable that `let` or `const` makes.
    #[inline(never)]
    pub(super) fn check_no_type(&mut self) {
        if !self.next_is(TokenKind::Colon) || self.older {
            return;
        }
        self.advance();
        let colon = self.current.span;
        self.advance();
        if let Some(wanted) = self.type_here() {
            let span = Span { start: colon.start, end: wanted.span.end };
            self.report(span, "a variable has no type of its own").help =
                Some("leave it out: parameters, fields and what a function gives back can".into());
        }
    }

    /// Reports the fields that can't be null and yet would be, because nothing is sure to
    /// give them a value before the constructor is done.
    #[inline(never)]
    pub(super) fn check_first_values(&mut self, sort: Sort, members: &[Member]) {
        let constructor = members.iter().find_map(|member| match &member.kind {
            MemberKind::Method(function)
                if function.name.is_some_and(|name| name.symbol == Symbol::CONSTRUCTOR) =>
            {
                Some(&function.body)
            }
            _ => None,
        });
        for member in members {
            let MemberKind::Field { name, value: None } = member.kind else { continue };
            let Some(wanted) = member.wanted.as_ref().filter(|wanted| !wanted.takes_null()) else {
                continue;
            };
            let is_later = members.iter().any(|other| {
                matches!(other.kind, MemberKind::Field { name: other, value: Some(_) }
                    if other.symbol == name.symbol)
            });
            let is_set = !member.is_static
                && constructor.is_some_and(|body| self.way_past(body, name.symbol) == Way::None);
            if is_set || is_later || sort == Sort::Interface {
                continue;
            }
            let text = self.text(name.symbol);
            let written = wanted.span.of(self.scanner.text()).to_string();
            let or = if member.is_static || sort == Sort::Trait {
                "give it one"
            } else {
                "give it one, set it in the constructor"
            };
            let message = format!("`{text}` has no value to begin with, and can't be null");
            self.report(name.span, message).help =
                Some(format!("{or}, or let it be null: `{text}: {written}?`"));
        }
    }

    /// Where a constructor can get to in a block without having set a field.
    fn way_past(&self, block: &Block, field: Symbol) -> Way {
        for statement in &block.statements {
            let way = match statement {
                Stmt::Assign {
                    target: Target::Place(Place::Property { object, name, .. }),
                    ..
                } if self.is_own(*object, *name, field) => Way::None,
                Stmt::Return { .. } => Way::Out,
                Stmt::Expression(id) => self.way_past_expression(*id, field),
                _ => Way::On,
            };
            if way != Way::On {
                return way;
            }
        }
        Way::On
    }

    fn is_own(&self, object: ExprId, name: Name, field: Symbol) -> bool {
        name.symbol == field && matches!(self.kind(object), ExprKind::This)
    }

    fn way_past_expression(&self, id: ExprId, field: Symbol) -> Way {
        let mut ways = Vec::new();
        // Whether one of the blocks is sure to run.
        let mut is_one_of_them = false;
        match self.kind(id) {
            ExprKind::Throw(_) => return Way::None,
            ExprKind::If { branches, otherwise } => {
                is_one_of_them = otherwise.is_some();
                let blocks = branches.iter().map(|branch| &branch.1).chain(otherwise);
                ways.extend(blocks.map(|block| self.way_past(block, field)));
            }
            ExprKind::Switch { cases, .. } => {
                is_one_of_them = cases.iter().any(|case| case.tests.is_none());
                ways.extend(cases.iter().map(|case| self.way_past(&case.body, field)));
            }
            ExprKind::Try(parts) => {
                is_one_of_them = true;
                ways.push(self.way_past(&parts.body, field));
                ways.push(self.way_past(&parts.handler, field));
            }
            ExprKind::While { body, .. } => ways.push(self.way_past(body, field)),
            ExprKind::For(parts) => ways.push(self.way_past(&parts.body, field)),
            ExprKind::ForIn(parts) => ways.push(self.way_past(&parts.body, field)),
            _ => {}
        }
        if ways.contains(&Way::Out) {
            Way::Out
        } else if is_one_of_them && ways.iter().all(|way| *way == Way::None) {
            Way::None
        } else {
            Way::On
        }
    }
}
