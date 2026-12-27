//! The types of parameters, of fields and of what functions give back.

use super::Parser;
use super::declaration::Words;
use crate::names::Symbol;
use crate::scanner::Scanner;
use crate::source::Span;
use crate::token::{Token, TokenKind};
use crate::tree::{
    Block, Exact, ExprId, ExprKind, Member, MemberKind, Name, Place, Sort, Stmt, Target, Type,
    TypeDeclaration, TypePart,
};
use crate::value::Kinds;

/// Whether what follows is a type and then `=>`.
pub(super) fn is_type_before_arrow(scanner: &mut Scanner<'_>) -> bool {
    use TokenKind::{
        Arrow, Bar, Colon, Comma, False, Function, Greater, LeftBrace, Less, Minus, Name, Null,
        Number, Question, RightBrace, String, True,
    };
    let mut open = 0;
    loop {
        match scanner.token().kind {
            Less | LeftBrace => open += 1,
            Greater | RightBrace if open > 0 => open -= 1,
            Colon | Comma if open > 0 => {}
            Name | Null | Function | Bar | Question | String | Number | Minus | True | False => {}
            // A key can be any word.
            after if open > 0 && after.is_keyword() => {}
            after => return after == Arrow && open == 0,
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
        use TokenKind::{Bar, Question};
        let start = self.current.span.start;
        let mut parts: Vec<TypePart> = Vec::new();
        let mut or_null = false;
        loop {
            if self.at(Question) && parts.is_empty() {
                let place = self.current.span;
                self.report(place, "the `?` of a type comes after it").help =
                    Some("write `Type?` for something that can be null".into());
                return None;
            }
            // What is in a type can have a type with parts, and so on.
            let part = if self.enter() { self.type_part() } else { None };
            self.leave();
            let part = part?;
            let text = part.written(self.scanner.names());
            if parts.iter().any(|known| known.written(self.scanner.names()) == text) {
                self.report(part.span(), format!("`{text}` is in this type twice"));
            }
            let is_null = matches!(part, TypePart::Name(name) if name.symbol == Symbol::NULL);
            parts.push(part);
            if self.next_is(Question) {
                self.advance();
                self.notes.nullable.push(self.current.span.start);
                or_null = true;
                if is_null {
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
        let mut wanted = Type { parts, or_null, span };
        if wanted.parts.len() > 1 && wanted.names().any(|name| name.symbol == Symbol::NULL) {
            let is_null =
                |part: &TypePart| matches!(part, TypePart::Name(n) if n.symbol == Symbol::NULL);
            wanted.parts.retain(|part| !is_null(part));
            wanted.or_null = true;
            let help = format!("write `{}`", wanted.written(self.scanner.names()));
            self.report(span, "a type that can be null is written with a `?`").help = Some(help);
        }
        Some(wanted)
    }

    /// Reads one of the things that a type allows.
    fn type_part(&mut self) -> Option<TypePart> {
        use TokenKind::{
            Dot, False, Function, LeftBrace, LeftBracket, Less, Minus, Name, Null, Number, String,
            True,
        };
        let span = self.current.span;
        match self.current.kind {
            Name | Null | Function => {}
            String => return Some(TypePart::Exact(Exact::String(self.current.text), span)),
            True | False => {
                return Some(TypePart::Exact(Exact::Bool(self.at(True)), span));
            }
            Number => return self.exact_number(false),
            Minus if self.next_is(Number) => {
                self.advance();
                return self.exact_number(true);
            }
            LeftBrace => return self.type_of_fields(),
            _ => {
                self.not_a_type();
                return None;
            }
        }
        let name = self.name();
        if self.next_is(Dot) {
            self.advance();
            let dot = self.current.span;
            self.advance();
            let name = self.name();
            let text = self.text(name.symbol);
            self.report(dot, "a type has to be a single name").help =
                Some(format!("import it by that: `import {{ {text} }} from …`"));
            return None;
        }
        if self.next_is(LeftBracket) && !self.next_starts_a_line() {
            let text = self.text(name.symbol);
            let help = match name.symbol {
                Symbol::LIST | Symbol::MAP | Symbol::SETS => format!("write `{text}<…>`"),
                _ => format!("write `list<{text}>`"),
            };
            self.report(self.next.span, "what is in a list or a map goes in `<` and `>`").help =
                Some(help);
            return None;
        }
        if self.next_is(Less) && !self.next_starts_a_line() {
            return self.type_with_parts(name);
        }
        Some(TypePart::Name(name))
    }

    /// Reads a number in a type, which is the only one that fits.
    fn exact_number(&mut self, is_negative: bool) -> Option<TypePart> {
        let mut span = self.current.span;
        let read = self.number();
        let exact = match *self.kind(read) {
            ExprKind::Integer(value) if is_negative => Exact::Integer(-value),
            ExprKind::Integer(value) => Exact::Integer(value),
            ExprKind::Decimal(value) if is_negative => Exact::Decimal(-value),
            ExprKind::Decimal(value) => Exact::Decimal(value),
            _ => return None,
        };
        span.start -= u32::from(is_negative);
        Some(TypePart::Exact(exact, span))
    }

    /// Reads `<number>` after `list`, and the same for a set and a map.
    fn type_with_parts(&mut self, name: Name) -> Option<TypePart> {
        use TokenKind::{Comma, Equal, Greater, GreaterEqual};
        let wanted = match name.symbol {
            Symbol::LIST | Symbol::SETS => 1,
            Symbol::MAP => 2,
            _ => {
                let text = self.text(name.symbol);
                let message = format!("`{text}` can't say what is in it");
                self.report(self.next.span, message).help =
                    Some("`list<…>`, `Set<…>` and `map<…, …>` can".into());
                return None;
            }
        };
        self.advance();
        let open = self.current.span;
        self.notes.angles.push(open.start);
        self.advance();
        let mut inner = Vec::new();
        loop {
            inner.push(self.type_here()?);
            if !self.next_is(Comma) {
                break;
            }
            self.advance();
            self.advance();
        }
        // In `let a: list<number>= b` the scanner takes two of them for one.
        if self.next_is(GreaterEqual) {
            let Span { start, end } = self.next.span;
            self.current =
                Token { kind: Greater, span: Span { start, end: start + 1 }, ..self.next };
            self.next = Token { kind: Equal, span: Span { start: start + 1, end }, ..self.next };
        } else if !self.expect(Greater) {
            // An editor asks about types that are not finished.
            inner.resize(wanted, inner[0].clone());
            return Some(TypePart::Filled(name, inner));
        }
        self.notes.angles.push(self.current.span.start);
        if inner.len() != wanted {
            let span = Span { start: open.start, end: self.current.span.end };
            let text = self.text(name.symbol);
            let (message, help) = match name.symbol {
                Symbol::MAP => (
                    "the type of a map says what its keys are, and then its values".into(),
                    "write `map<string, number>`, or `{ x: number }` for keys that are known",
                ),
                _ => (format!("everything in a `{text}` has one type"), "use `|` for several"),
            };
            self.report(span, message).help = Some(help.into());
            inner.resize(wanted, inner[0].clone());
        }
        Some(TypePart::Filled(name, inner))
    }

    /// Reads `{ x: number, y: number }`.
    fn type_of_fields(&mut self) -> Option<TypePart> {
        use TokenKind::{Colon, Comma, Name, Question, RightBrace, String};
        let open = self.current.span;
        let mut fields: Vec<(crate::tree::Name, Type)> = Vec::new();
        self.advance();
        while !self.at(RightBrace) {
            let name = match self.current.kind {
                String => crate::tree::Name { symbol: self.current.text, span: self.current.span },
                kind if kind == Name || kind.is_keyword() => self.name(),
                _ => {
                    self.expected("the name of a key", self.current);
                    return None;
                }
            };
            if fields.iter().any(|known| known.0.symbol == name.symbol) {
                let text = self.text(name.symbol);
                self.report(name.span, format!("`{text}` is in this type twice"));
            }
            self.advance();
            if self.at(Question) && self.next_is(Colon) {
                self.question_before_type(name)?;
            }
            if !self.at(Colon) {
                self.expected("`:` and the type of the key", self.current);
                return None;
            }
            self.advance();
            fields.push((name, self.type_here()?));
            self.advance();
            if self.at(Comma) {
                self.advance();
            } else if !self.at(RightBrace) {
                self.expected("`,` or `}`", self.current);
                break;
            }
        }
        let span = Span { start: open.start, end: self.current.span.end };
        if fields.is_empty() {
            self.report(span, "this type says nothing about its map").help =
                Some("write `map` for any of them".into());
        }
        Some(TypePart::Fields(fields, span))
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
            TokenKind::LeftBracket => Some("a list is a `list`, or `list<number>`"),
            TokenKind::LeftParen => Some("a function is a `function`"),
            TokenKind::TemplateText | TokenKind::TemplateEnd => {
                Some("a type can name a string in quotes, `\"easy\"`")
            }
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

    /// Reads `: Type` after a variable, if it is there.
    #[inline(never)]
    pub(super) fn type_of_variable(&mut self) -> Option<Type> {
        if self.next_is(TokenKind::Question) && !self.older {
            let name = self.name();
            self.advance();
            return self.question_before_type(name).and(None);
        }
        self.result_type()
    }

    /// Reports a variable without a value that can't be null.
    pub(super) fn check_first_value(&mut self, name: Name, wanted: &Type) {
        if wanted.takes_null() {
            return;
        }
        let text = self.text(name.symbol);
        let written = wanted.span.of(self.scanner.text()).to_string();
        let message = format!("`{text}` has no value to begin with, and can't be null");
        self.report(name.span, message).help =
            Some(format!("give it one, or let it be null: `{text}: {written}?`"));
    }

    /// Reads `type Name = …`, starting on the word.
    #[inline(never)]
    pub(super) fn named_type(&mut self) -> Option<ExprKind> {
        let name = self.new_name()?;
        if self.next_is(TokenKind::Less) {
            self.report(self.next.span, "a type of the program can't have parts of its own").help =
                Some("write what is in it: `type Scores = list<number>;`".into());
            while !matches!(self.next.kind, TokenKind::Semicolon | TokenKind::EndOfFile)
                && !self.next_starts_a_line()
            {
                self.advance();
            }
            return None;
        }
        if !self.expect(TokenKind::Equal) {
            return None;
        }
        if Kinds::named(name.symbol).is_some() {
            let text = self.text(name.symbol);
            self.report(name.span, format!("`{text}` always means the type that Ghost has")).help =
                Some("choose another name".into());
        }
        self.advance();
        let wanted = self.type_here()?;
        if wanted.only_name().is_some_and(|other| other.symbol == name.symbol) {
            let text = self.text(name.symbol);
            self.report(wanted.span, format!("`{text}` says nothing but its own name"));
        }
        Some(ExprKind::Type(Box::new(TypeDeclaration { name, wanted })))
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
