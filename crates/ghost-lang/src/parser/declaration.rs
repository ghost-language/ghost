//! Functions, classes and traits.

use super::{Level, Parser};
use crate::token::TokenKind;
use crate::tree::{Block, Class, ExprId, ExprKind, Function, Member, Name, Parameter, Trait};

const CONSTRUCTOR: &str = "constructor";

/// What to do about a field and a method of one name.
pub(crate) fn clash_help(name: &str) -> String {
    format!(
        "rename one of them; otherwise `{name}` reads the field and `{name}()` calls the method, \
         which is not a difference a reader will predict"
    )
}

impl Parser<'_> {
    pub(super) fn function_expression(&mut self) -> ExprId {
        let span = self.current.span;
        match self.function() {
            Some(function) => self.add(ExprKind::Function(Box::new(function)), span),
            None => self.missing(),
        }
    }

    /// Steps onto the name being declared. A reserved word cannot be one, but is
    /// read as though it were, so that what it names is read properly.
    pub(super) fn new_name(&mut self) -> Option<Name> {
        if self.next.kind.is_keyword() {
            self.advance();
            self.report_reserved("a name");
            return Some(self.name());
        }
        self.expect(TokenKind::Name).then(|| self.name())
    }

    fn report_reserved(&mut self, wanted: &str) {
        let word = self.current.kind.spelling();
        self.expected(wanted, self.current).help =
            Some(format!("`{word}` is a reserved word, so nothing can be declared with that name"));
    }

    /// Reads a function, starting on the word `function`.
    fn function(&mut self) -> Option<Function> {
        let mut name = None;
        if !self.next_is(TokenKind::LeftParen) {
            name = Some(self.new_name()?);
        }
        self.function_from(name)
    }

    /// Reads parameters and a body, starting just before the `(`.
    fn function_from(&mut self, name: Option<Name>) -> Option<Function> {
        if !self.expect(TokenKind::LeftParen) {
            return None;
        }
        let (parameters, rest) = self.parameters()?;
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        Some(Function { name, parameters, rest, body: self.function_body() })
    }

    /// Reads a block that no loop outside it reaches into.
    fn function_body(&mut self) -> Block {
        let loops = std::mem::take(&mut self.loops);
        let body = self.block();
        self.loops = loops;
        body
    }

    /// Reads the parameters and whether the last is `...rest`, from the `(` to
    /// the `)`.
    fn parameters(&mut self) -> Option<(Vec<Parameter>, bool)> {
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut rest = false;
        self.advance();

        while !self.at(TokenKind::RightParen) {
            if self.at(TokenKind::EndOfFile) {
                self.expected("`)` to close the parameter list", self.current);
                break;
            }
            if rest {
                self.report(self.current.span, "a rest parameter has to be the last one");
                break;
            }
            if self.at(TokenKind::Ellipsis) {
                rest = true;
                self.advance();
            }
            if !self.at(TokenKind::Name) {
                self.expected("a parameter name", self.current);
                break;
            }
            let name = self.name();
            if parameters.iter().any(|parameter| parameter.name.symbol == name.symbol) {
                let text = self.text(name.symbol);
                self.report(name.span, format!("there are two parameters called `{text}`"));
            }
            self.advance();

            let mut default = None;
            if self.at(TokenKind::Equal) {
                if rest {
                    self.report(self.current.span, "a rest parameter cannot have a default value");
                    break;
                }
                self.advance();
                default = Some(self.expression(Level::Lowest));
                self.advance();
            }
            parameters.push(Parameter { name, default });

            match self.current.kind {
                TokenKind::Comma => self.advance(),
                TokenKind::RightParen | TokenKind::EndOfFile => {}
                _ => {
                    self.expected("`,` or `)` after a parameter", self.current);
                    // Only the comma was forgotten.
                    if !matches!(self.current.kind, TokenKind::Name | TokenKind::Ellipsis) {
                        return None;
                    }
                }
            }
        }
        Some((parameters, rest))
    }

    pub(super) fn class(&mut self) -> ExprId {
        let span = self.current.span;
        match self.class_declaration() {
            Some(class) => self.add(ExprKind::Class(Box::new(class)), span),
            None => self.missing(),
        }
    }

    fn class_declaration(&mut self) -> Option<Class> {
        let name = self.new_name()?;
        let mut parent = None;
        if self.next_is(TokenKind::Extends) {
            self.advance();
            if !self.expect(TokenKind::Name) {
                return None;
            }
            parent = Some(self.name());
        }
        Some(Class { name, parent, members: self.members(true)? })
    }

    pub(super) fn trait_declaration(&mut self) -> ExprId {
        let span = self.current.span;
        let Some(name) = self.new_name() else { return self.missing() };
        match self.members(false) {
            Some(members) => self.add(ExprKind::Trait(Box::new(Trait { name, members })), span),
            None => self.missing(),
        }
    }

    /// Reads the body of a class or trait, starting before its `{`.
    fn members(&mut self, in_class: bool) -> Option<Vec<Member>> {
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        let open = self.current.span;
        let mut members = Vec::new();
        self.advance();
        while !self.at(TokenKind::RightBrace) {
            if self.at(TokenKind::EndOfFile) {
                self.report_unclosed(open);
                return None;
            }
            self.bodies += 1;
            let member = self.member_declaration(in_class);
            self.bodies -= 1;
            let member = member?;
            self.check_collision(&member, &members);
            if matches!(member, Member::Method(_)) && self.next_is(TokenKind::Semicolon) {
                self.advance();
            }
            members.push(member);
            self.advance();
        }
        Some(members)
    }

    fn member_declaration(&mut self, in_class: bool) -> Option<Member> {
        const MEMBER: &str = "a field, a method or `use`";
        let token = self.current;
        let reserved = token.kind.is_keyword();
        let named = reserved || token.kind == TokenKind::Name;
        match self.next.kind {
            next @ (TokenKind::LeftParen | TokenKind::Equal) if named => {
                if reserved {
                    self.report_reserved(MEMBER);
                }
                let name = self.name();
                if next == TokenKind::LeftParen {
                    return Some(Member::Method(self.function_from(Some(name))?));
                }
                self.advance();
                Some(self.field(name))
            }
            _ if token.kind == TokenKind::Use => {
                let traits = self.trait_names()?;
                if !in_class {
                    self.report(token.span, "`use` can only appear inside a class");
                }
                self.end_member();
                Some(Member::Use(traits))
            }
            // The older spelling, `function name() {…}`, still works.
            _ if token.kind == TokenKind::Function => Some(Member::Method(self.function()?)),
            _ => {
                self.expected(MEMBER, token);
                None
            }
        }
    }

    /// Reads the value of a field, starting on the `=`.
    fn field(&mut self, name: Name) -> Member {
        if self.text(name.symbol) == CONSTRUCTOR {
            self.report(
                self.current.span,
                "`constructor` has to be declared as a method, not a field",
            )
            .help = Some("write `constructor(...) { ... }` rather than `constructor = ...`".into());
        }
        self.advance();
        let value = self.expression(Level::Lowest);
        self.end_member();
        Member::Field { name, value }
    }

    /// Takes the `;` after a member that is not a method, or reports that there is
    /// none.
    fn end_member(&mut self) {
        if self.next_is(TokenKind::Semicolon) {
            self.advance();
        } else if self.older {
            self.unsaid.semicolons.push(self.current.span.end);
        } else {
            self.need_semicolon();
        }
    }

    /// Reads `use A, B`, starting on `use`.
    fn trait_names(&mut self) -> Option<Vec<Name>> {
        let mut names = Vec::new();
        loop {
            if !self.expect(TokenKind::Name) {
                return None;
            }
            names.push(self.name());
            if !self.next_is(TokenKind::Comma) {
                return Some(names);
            }
            self.advance();
        }
    }

    pub(super) fn misplaced_use(&mut self) -> ExprId {
        let span = self.current.span;
        if self.trait_names().is_some() {
            self.report(span, "`use` can only appear inside a class");
        }
        self.missing()
    }

    /// Reports a field and a method of one name. Two fields, or two methods, are
    /// one replacing the other.
    fn check_collision(&mut self, member: &Member, earlier: &[Member]) {
        let declared = |member: &Member| match member {
            Member::Field { name, .. } => Some((*name, "field")),
            Member::Method(Function { name, .. }) => name.map(|name| (name, "method")),
            Member::Use(_) => None,
        };
        let Some((name, sort)) = declared(member) else { return };
        let other = earlier
            .iter()
            .filter_map(declared)
            .find(|(other, other_sort)| other.symbol == name.symbol && *other_sort != sort);
        if let Some((_, other_sort)) = other {
            let text = self.text(name.symbol);
            self.report(
                name.span,
                format!("`{text}` is already declared as a {other_sort} in this body"),
            )
            .help = Some(clash_help(&text));
        }
    }
}
