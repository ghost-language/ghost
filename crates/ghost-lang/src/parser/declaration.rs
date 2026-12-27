//! Functions, classes and traits.

use super::{Code, Level, Parser};
use crate::names::Symbol;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{
    Block, Class, Enum, ExprId, ExprKind, Function, Interface, Member, MemberKind, Name, Parameter,
    Sort, Stmt, Trait, Type, UnaryOp,
};

/// What to do about two kinds of member with one name.
pub(crate) fn clash_help(name: &str, one: &str, other: &str) -> String {
    if ![one, other].contains(&"field") || ![one, other].contains(&"method") {
        return "rename one of them: a name means one thing in a class".into();
    }
    format!(
        "rename one of them; otherwise `{name}` reads the field and `{name}()` calls the method, \
         which is not a difference a reader will predict"
    )
}

impl Parser<'_> {
    pub(super) fn function_expression(&mut self, span: Span, is_async: bool) -> ExprId {
        match self.function(is_async) {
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

    pub(super) fn report_reserved(&mut self, wanted: &str) {
        let word = self.current.kind.spelling();
        self.expected(wanted, self.current).help =
            Some(format!("`{word}` is a reserved word, so nothing can be declared with that name"));
    }

    /// Reads a function, starting on the word `function`.
    fn function(&mut self, is_async: bool) -> Option<Function> {
        let mut name = None;
        if !self.next_is(TokenKind::LeftParen) {
            name = Some(self.new_name()?);
        }
        if !self.expect(TokenKind::LeftParen) {
            return None;
        }
        let (parameters, rest) = self.parameters(None)?;
        let gives = self.result_type();
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        let code = if is_async { Code::Async } else { Code::Function };
        let (body, yields) = self.function_body(code);
        Some(Function { name, parameters, rest, is_async, yields, gives, body })
    }

    /// `x => …`, starting on the `x`.
    pub(super) fn arrow_of_one(&mut self, start: u32, is_async: bool) -> ExprId {
        let name = self.name();
        self.arrow(start, vec![Parameter::plain(name)], false, None, is_async)
    }

    /// Reads the rest of a short function, whose `=>` comes next. What follows is an
    /// expression to return, an assignment, or a block like that of any function.
    pub(super) fn arrow(
        &mut self,
        start: u32,
        parameters: Vec<Parameter>,
        rest: bool,
        gives: Option<Type>,
        is_async: bool,
    ) -> ExprId {
        self.advance();
        let span = self.current.span;
        self.advance();
        let code = if is_async { Code::Async } else { Code::Function };
        let (body, yields) = if self.at(TokenKind::LeftBrace) {
            let (reported, open) = (self.faults.len(), self.current.span);
            let body = self.function_body(code);
            if self.faults.len() > reported && self.looks_like_a_map(open) {
                self.faults.truncate(reported);
                self.recovered = self.recovered.min(reported);
                self.report(open, "this `{` begins the block of a function, not a map").help =
                    Some("put brackets around the map: `() => ({ … })`".into());
            }
            body
        } else {
            let (loops, assigned) = (std::mem::take(&mut self.loops), self.assigned.take());
            self.blocks += 1;
            let start = self.current.span.start;
            let (read, _) = self.code(code, Self::assignment_or_expression);
            let statement = match read {
                Stmt::Expression(value) => {
                    if self.expressions[value.0 as usize]
                        .whole
                        .of(self.scanner.text())
                        .contains('\n')
                    {
                        self.check_brackets(value, "=> (");
                    }
                    Stmt::Return { value: Some(value), span }
                }
                assignment => assignment,
            };
            self.blocks -= 1;
            (self.loops, self.assigned) = (loops, assigned);
            let span = Span { start, end: self.current.span.end };
            (Block { statements: vec![statement], span }, false)
        };
        let function = Function { name: None, parameters, rest, is_async, yields, gives, body };
        let arrow = self.add(ExprKind::Function(Box::new(function)), span);
        self.expressions[arrow.0 as usize].whole.start = start;
        self.after_arrow = Some(arrow);
        arrow
    }

    /// Whether what follows a `{` reads like the first entry of a map.
    fn looks_like_a_map(&self, open: Span) -> bool {
        let inside = self.scanner.text()[open.end as usize..].trim_start();
        let after = match inside.chars().next() {
            Some(quote @ ('"' | '\'')) => inside[1..].split_once(quote).map(|parts| parts.1),
            _ => Some(inside.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')),
        };
        inside.starts_with("...")
            || after.is_some_and(|after| {
                after.len() < inside.len() && after.trim_start().starts_with([':', ','])
            })
    }

    /// Reads a block that no loop outside it reaches into, and whose assignments
    /// to `this` are not those of a constructor around it. Answers whether there is a
    /// `yield` in it as well.
    fn function_body(&mut self, code: Code) -> (Block, bool) {
        let (loops, assigned) = (std::mem::take(&mut self.loops), self.assigned.take());
        let around = std::mem::take(&mut self.gives_value);
        let (body, found) = self.code(code, Self::block);
        self.gives_value = around;
        (self.loops, self.assigned) = (loops, assigned);
        if let Some(span) = found.returns.filter(|_| found.yields) {
            self.report(span, "a function with `yield` can't give anything back with `return`")
                .help = Some("`yield` the last value too; `return;` only ends the function".into());
        }
        (body, found.yields)
    }

    /// Reads the parameters and whether the last is `...rest`, from the `(` to
    /// the `)`. Those of a constructor can be `fields` as well.
    fn parameters(&mut self, fields: Option<&mut Vec<Member>>) -> Option<(Vec<Parameter>, bool)> {
        self.advance();
        self.parameter_list(fields)
    }

    /// The same from what follows the `(`.
    pub(super) fn parameter_list(
        &mut self,
        mut fields: Option<&mut Vec<Member>>,
    ) -> Option<(Vec<Parameter>, bool)> {
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut rest = false;

        while !self.at(TokenKind::RightParen) {
            if self.at(TokenKind::EndOfFile) {
                self.expected("`)` to close the parameter list", self.current);
                break;
            }
            if rest {
                self.report(self.current.span, "a rest parameter has to be the last one");
                break;
            }
            let words = self.modifiers();
            if words.is_any() {
                self.check_parameter_words(&words, fields.is_some());
            }
            if self.at(TokenKind::Ellipsis) {
                rest = true;
                self.advance();
            }
            let mut name = self.name();
            let mut pattern = None;
            if matches!(self.current.kind, TokenKind::LeftBrace | TokenKind::LeftBracket) {
                if rest {
                    self.report(self.current.span, "a rest parameter has to have a name");
                    return None;
                }
                name.symbol = Symbol::ARGUMENT;
                pattern = Some(self.code(Code::Value("a default"), Self::pattern).0?);
            } else if !self.at(TokenKind::Name) {
                self.expected("a parameter name", self.current);
                break;
            }
            let mut parameter = Parameter { pattern, ..Parameter::plain(name) };
            let mut known: Vec<_> = parameters.iter().flat_map(Parameter::names).collect();
            for name in parameter.names() {
                if known.iter().any(|known| known.symbol == name.symbol) {
                    let text = self.text(name.symbol);
                    self.report(name.span, format!("there are two parameters called `{text}`"));
                }
                known.push(name);
            }
            self.advance();

            if self.at(TokenKind::Question) && self.next_is(TokenKind::Colon) {
                self.question_before_type(name)?;
            }
            if self.at(TokenKind::Colon) && !self.older {
                self.advance();
                parameter.wanted = Some(self.type_here()?);
                self.advance();
            }
            if self.at(TokenKind::Equal) {
                if rest {
                    self.report(self.current.span, "a rest parameter can't have a default value");
                    break;
                }
                self.advance();
                let read = |parser: &mut Self| parser.expression(Level::Lowest);
                parameter.default = Some(self.code(Code::Value("a default"), read).0);
                self.advance();
            }
            parameter.is_field = words.is_any() && fields.is_some();
            if let Some(fields) = fields.as_mut().filter(|_| parameter.is_field) {
                let wanted = parameter.wanted.clone();
                fields.push(Member { wanted, ..words.member(MemberKind::Given(name)) });
            }
            parameters.push(parameter);

            let is_type = !self.older && self.is_type_name(name);
            match self.current.kind {
                TokenKind::Comma => self.advance(),
                TokenKind::RightParen | TokenKind::EndOfFile => {}
                TokenKind::Name if is_type => {
                    self.type_before_name(name);
                    return None;
                }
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

    /// The kind of declaration that begins here, if one does. `interface` and
    /// `abstract` are names anywhere else.
    pub(super) fn sort_here(&self) -> Option<Sort> {
        use TokenKind::{Class, LeftBrace, Name, Trait};
        match (self.current.kind, self.current.text) {
            (Class, _) => Some(Sort::Class),
            (Trait, _) => Some(Sort::Trait),
            _ if self.older => None,
            (Name, Symbol::ABSTRACT) if self.next_is(Class) => Some(Sort::Abstract),
            (Name, Symbol::ENUM) if self.next_is(Name) => Some(Sort::Enum),
            (Name, Symbol::TYPE) if self.next_is(Name) => Some(Sort::Type),
            (Name, Symbol::INTERFACE) if matches!(self.next.kind, Name | LeftBrace) => {
                Some(Sort::Interface)
            }
            _ => None,
        }
    }

    /// Reads a class, a trait, an interface or an enum.
    pub(super) fn declared_type(&mut self, sort: Sort) -> ExprId {
        let span = self.current.span;
        if sort == Sort::Type {
            return match self.named_type() {
                Some(kind) => self.add(kind, span),
                None => self.missing(),
            };
        }
        match self.type_declaration(sort) {
            Some(kind) => {
                // It was read to its `}`, whatever was wrong in it.
                self.recovered = self.faults.len();
                self.add(kind, span)
            }
            None => self.missing(),
        }
    }

    // Classes nest, and each level keeps the frames of these functions on the native
    // stack. What does not lead to another level is therefore apart from what does.
    fn type_declaration(&mut self, sort: Sort) -> Option<ExprKind> {
        let (name, parent, interfaces) = self.type_heading(sort)?;
        // The braces are a level too, as those of a block are.
        let (around, gives) = (self.assigned.take(), std::mem::take(&mut self.gives_value));
        let members = if self.enter() { self.members(sort, name) } else { None };
        self.leave();
        (self.assigned, self.gives_value) = (around, gives);
        let members = members?;
        Some(match sort {
            Sort::Class | Sort::Abstract => {
                let is_abstract = sort == Sort::Abstract;
                ExprKind::Class(Box::new(Class { name, is_abstract, parent, interfaces, members }))
            }
            Sort::Trait => ExprKind::Trait(Box::new(Trait { name, interfaces, members })),
            Sort::Interface => {
                ExprKind::Interface(Box::new(Interface { name, interfaces, members }))
            }
            Sort::Enum => ExprKind::Enum(Box::new(Enum { name, interfaces, members })),
            Sort::Type => unreachable!("it has no members"),
        })
    }

    /// Reads what comes before the `{`: the name, the parent and the interfaces.
    #[inline(never)]
    fn type_heading(&mut self, sort: Sort) -> Option<(Name, Option<Name>, Vec<Name>)> {
        if sort == Sort::Abstract {
            self.advance();
        }
        let name = self.new_name()?;
        let mut parent = None;
        let mut interfaces = Vec::new();
        if self.next_is(TokenKind::Extends) && sort != Sort::Trait {
            self.advance();
            let word = self.current.span;
            let mut names = self.names_after()?;
            if sort == Sort::Interface {
                interfaces = names;
            } else if sort == Sort::Enum {
                self.report(word, "an enum can't extend anything").help =
                    Some("it can have methods of its own, and implement an interface".into());
            } else {
                if let Some(second) = names.get(1) {
                    let text = self.text(second.symbol);
                    self.report(second.span, "a class can extend only one other").help =
                        Some(format!("a trait shares code as well: `use {text};` in the class"));
                }
                parent = Some(names.swap_remove(0));
            }
        }
        if self.next_is(TokenKind::Name) && self.next.text == Symbol::IMPLEMENTS {
            self.advance();
            if sort == Sort::Interface {
                self.report(self.current.span, "an interface can't implement another").help =
                    Some("write `extends`, which takes several".into());
            }
            interfaces = self.names_after()?;
            if self.next_is(TokenKind::Extends) {
                self.report(self.next.span, "`extends` has to come before `implements`");
                return None;
            }
        }
        Some((name, parent, interfaces))
    }

    /// Reads the members between the braces, starting before the `{`.
    fn members(&mut self, sort: Sort, name: Name) -> Option<Vec<Member>> {
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        let open = self.current.span;
        self.notes.blocks.push(open.start);
        let mut members: Vec<Member> = Vec::new();
        // What only the constructor declares comes after the rest.
        let (mut given, mut assigned) = (Vec::new(), Vec::new());
        self.advance();
        let reported = self.faults.len();
        if sort == Sort::Enum && self.cases(name, &mut members).is_none() {
            self.skip_body();
            return None;
        }
        // What was meant for a case is not reported again as a member.
        let is_sound = self.faults.len() == reported;
        while !self.at(TokenKind::RightBrace) {
            if self.at(TokenKind::EndOfFile) {
                self.report_unclosed(open);
                return None;
            }
            self.bodies += 1;
            let start = self.current.span.start;
            self.notes.statements.push(start);
            let member = self.member_declaration(sort, name, &mut given, &mut assigned);
            self.bodies -= 1;
            let Some(member) = member else {
                self.skip_body();
                return None;
            };
            self.check_collision(&member, &members);
            if sort == Sort::Enum && is_sound {
                self.check_enum_member(&member);
            }
            if member.function().is_some() {
                self.notes.declared.push(Span { start, end: self.current.span.end });
            }
            if member.function().is_some() && self.next_is(TokenKind::Semicolon) {
                self.advance();
                self.notes.idle.push(self.current.span.start);
            }
            members.push(member);
            self.advance();
        }
        self.add_from_constructor(&mut members, given, assigned);
        self.check_first_values(sort, &members);
        Some(members)
    }

    /// Reads the cases of an enum and the `;` after them, stopping on what follows.
    #[inline(never)]
    fn cases(&mut self, of: Name, members: &mut Vec<Member>) -> Option<()> {
        use TokenKind::{Comma, EndOfFile, Equal, LeftParen, Name, RightBrace, Semicolon};
        // Any of these begins a member, unless it is a case itself.
        const WORDS: [Symbol; 7] = [
            Symbol::GET,
            Symbol::SET,
            Symbol::STATIC,
            Symbol::PRIVATE,
            Symbol::PUBLIC,
            Symbol::READONLY,
            Symbol::ABSTRACT,
        ];
        // The names and values so far, and whether the value is written.
        let mut known: Vec<(Symbol, String, bool)> = Vec::new();
        let mut starts_a_line = false;
        while !self.at(RightBrace) && !self.at(EndOfFile) {
            if self.at(Semicolon) {
                let end = self.current.span.start;
                self.advance();
                if self.at(RightBrace) {
                    self.notes.idle.push(end);
                }
                break;
            }
            self.notes.case_names.push(self.current.span.start);
            if starts_a_line || known.is_empty() {
                self.notes.statements.push(self.current.span.start);
            }
            let is_word = self.at(Name)
                && self.next_is(Name)
                && !self.next_starts_a_line()
                && WORDS.contains(&self.current.text);
            if is_word || self.next_is(LeftParen) {
                self.report(self.current.span, "the cases of an enum have to end with `;`").help =
                    Some("methods can come after that".into());
                break;
            }
            if self.current.kind.is_keyword() {
                self.report_reserved("the name of a case");
            } else if !self.at(Name) {
                self.expected("the name of a case", self.current);
                return None;
            }
            let name = self.name();
            let text = self.text(name.symbol);
            let mut value = None;
            let mut key = format!("{text:?}");
            if self.next_is(Equal) {
                self.advance();
                self.advance();
                let id = self.expression(Level::Lowest);
                match self.written_out(id) {
                    Some(written) => key = written,
                    None if self.is_missing(id) => {}
                    None => {
                        let whole = self.expressions[id.0 as usize].whole;
                        self.report(whole, "the value of a case has to be a string or a number")
                            .help = Some("write it out: it is known before anything runs".into());
                    }
                }
                value = Some(id);
            }
            if matches!(name.symbol, Symbol::CASES | Symbol::FROM) {
                let problem = format!("a case can't be called `{}`", self.text(name.symbol));
                self.report(name.span, problem).help =
                    Some("every enum has a method with that name".into());
            } else if known.iter().any(|case| case.0 == name.symbol) {
                self.report(name.span, format!("there are two cases called `{text}`"));
            } else if let Some(other) = known.iter().find(|case| case.1 == key) {
                let (other, is_written) = (self.text(other.0), other.2);
                let message = format!("`{other}` and `{text}` have the same value");
                self.report(name.span, message).help = (value.is_none() || !is_written)
                    .then(|| "a case without a value has its name for one".into());
            }
            known.push((name.symbol, key, value.is_some()));
            let kind = MemberKind::Case { name, value };
            members.push(Member {
                kind,
                private: false,
                is_static: true,
                readonly: true,
                wanted: None,
            });
            self.advance();
            if self.at(Comma) {
                starts_a_line = self.next_starts_a_line();
                self.advance();
            } else if self.at(Name) {
                if !self.next_is(LeftParen) {
                    self.expected("`,` after a case", self.current);
                }
            } else if !matches!(self.current.kind, Semicolon | RightBrace | EndOfFile) {
                self.expected("`,` or `}` after a case", self.current);
                return None;
            }
        }
        if self.at(RightBrace) {
            self.notes.cases.push(self.current.span.start);
        }
        if known.is_empty() && !self.at(EndOfFile) {
            let of = self.text(of.symbol);
            self.report(self.current.span, format!("the enum `{of}` has no cases"));
        }
        Some(())
    }

    /// A string or a number that is written out, such that equal ones give the same.
    fn written_out(&mut self, id: ExprId) -> Option<String> {
        Some(match *self.kind(id) {
            ExprKind::String(text) => format!("{:?}", self.text(text)),
            ExprKind::Integer(value) => value.to_string(),
            ExprKind::Decimal(value) => value.to_string(),
            ExprKind::Unary(UnaryOp::Negate, inner)
                if matches!(self.kind(inner), ExprKind::Integer(_) | ExprKind::Decimal(_)) =>
            {
                format!("-{}", self.written_out(inner)?)
            }
            _ => return None,
        })
    }

    /// Reports what an enum can't have after its cases.
    fn check_enum_member(&mut self, member: &Member) {
        let Some(name) = member.name() else { return };
        let text = self.text(name.symbol);
        let (problem, help) = match (&member.kind, name.symbol) {
            (MemberKind::Field { .. }, _) => (
                "an enum can't have fields".into(),
                "a case can have a value, as in `Name = 1`".into(),
            ),
            (_, Symbol::CONSTRUCTOR) => (
                "an enum can't have a constructor".into(),
                "its cases are all there will ever be of it".into(),
            ),
            (_, Symbol::NAME | Symbol::VALUE) if !member.is_static => (
                format!("every case has a `{text}` already"),
                format!("give this one another name, or use `this.{text}` as it is"),
            ),
            (_, Symbol::CASES | Symbol::FROM) if member.is_static => (
                format!("every enum has a method `{text}` already"),
                "give this one another name".into(),
            ),
            _ => return,
        };
        self.report(name.span, problem).help = Some(help);
    }

    /// Adds the fields that only the constructor declares.
    #[inline(never)]
    fn add_from_constructor(
        &mut self,
        members: &mut Vec<Member>,
        given: Vec<Member>,
        assigned: Vec<Name>,
    ) {
        for member in given {
            self.check_collision(&member, members);
            members.push(member);
        }
        for name in assigned {
            let known = members.iter().find(|member| {
                !member.is_static && member.name().is_some_and(|known| known.symbol == name.symbol)
            });
            match known.map(|member| &member.kind) {
                None => members.push(Words::default().member(MemberKind::Assigned(name))),
                Some(MemberKind::Method(_) | MemberKind::Required(_)) if !self.older => {
                    let text = self.text(name.symbol);
                    let message = format!("`{text}` is a method, so it can't be assigned to");
                    self.report(name.span, message).help =
                        Some("give one of them another name".into());
                }
                Some(_) => {}
            }
        }
    }

    /// Goes on to the `}` of a body that something is wrong in, so that what comes
    /// after it is not taken for something else.
    fn skip_body(&mut self) {
        let mut open = 1;
        loop {
            match self.current.kind {
                TokenKind::LeftBrace => open += 1,
                TokenKind::RightBrace => open -= 1,
                _ => {}
            }
            if open == 0 || self.next_is(TokenKind::EndOfFile) {
                return;
            }
            self.advance();
        }
    }

    /// Reads one member. A constructor adds the fields it declares to the lists:
    /// those `given` as parameters, and those only `assigned`.
    fn member_declaration(
        &mut self,
        sort: Sort,
        of: Name,
        given: &mut Vec<Member>,
        assigned: &mut Vec<Name>,
    ) -> Option<Member> {
        use TokenKind::{Colon, Equal, Function, LeftParen, Question, RightBrace, Semicolon, Use};
        const MEMBER: &str = "a field, a method or `use`";
        let words = self.modifiers();
        self.check_words_before(sort, &words);
        if self.at(Function) && (self.next_is(TokenKind::Name) || self.next.kind.is_keyword()) {
            let word = self.current.span;
            self.advance();
            if self.older {
                self.notes.functions.push(word);
            } else {
                let name = self.current.span.of(self.scanner.text());
                let help = format!("leave it out: `{name}(…) {{…}}`");
                self.report(word, "a method has no `function` in front of it").help = Some(help);
            }
        }
        let token = self.current;
        let reserved = token.kind.is_keyword();
        let named = reserved || token.kind == TokenKind::Name;
        // A field without a value may have lost its `;`.
        let ends = matches!(self.next.kind, Semicolon | RightBrace)
            || self.next_starts_a_line() && !matches!(token.kind, Use | Function);
        match self.next.kind {
            _ if words.accessor.is_some() && !self.next_is(LeftParen) && named => {
                self.report_no_parenthesis(words.accessor?)
            }
            LeftParen if named => {
                if reserved {
                    self.report_reserved(MEMBER);
                }
                let name = self.name();
                self.method(sort, of, name, &words, given, assigned)
            }
            _ if named && !self.older && (ends || matches!(self.next.kind, Colon | Question))
                || named && self.next_is(Equal) =>
            {
                if reserved {
                    self.report_reserved(MEMBER);
                }
                let name = self.name();
                self.field(sort, name, &words)
            }
            _ if token.kind == Use => {
                let traits = self.names_after()?;
                if !matches!(sort, Sort::Class | Sort::Abstract) {
                    let problem = match sort {
                        Sort::Enum => "an enum can't use a trait",
                        _ => "`use` can only appear inside a class",
                    };
                    self.report(token.span, problem);
                }
                self.end_member();
                Some(words.member(MemberKind::Use(traits)))
            }
            _ => {
                self.expected(MEMBER, token);
                None
            }
        }
    }

    /// Reports a word that can't stand before a member, and goes past it.
    #[inline(never)]
    fn check_words_before(&mut self, sort: Sort, words: &Words) {
        if let Some(word) = words.is_static.filter(|_| sort == Sort::Trait) {
            self.report(word.span, "a trait can't have static members").help =
                Some("a class can, and `export` works for a function or a value by itself".into());
        }
        if self.at(TokenKind::Name)
            && self.next_is(TokenKind::Name)
            && !self.older
            && !self.next_starts_a_line()
        {
            let text = self.text(self.current.text);
            self.report(self.current.span, format!("`{text}` can't be written before a member"))
                .help = Some("`private`, `static`, `readonly`, `get` and `set` can".into());
            self.advance();
        }
    }

    /// Reports a getter or a setter whose name has no `(` after it.
    #[inline(never)]
    fn report_no_parenthesis(&mut self, word: Name) -> Option<Member> {
        let text = self.name();
        let text = self.text(text.symbol);
        let example = if word.symbol == Symbol::GET { "() {…}" } else { "(value) {…}" };
        let word = self.text(word.symbol);
        self.expected("`(`", self.next).help = Some(format!("write `{word} {text}{example}`"));
        self.advance();
        None
    }

    /// Reads a method, a getter or a setter, starting on its name.
    fn method(
        &mut self,
        sort: Sort,
        of: Name,
        name: Name,
        words: &Words,
        given: &mut Vec<Member>,
        assigned: &mut Vec<Name>,
    ) -> Option<Member> {
        let is_constructor = name.symbol == Symbol::CONSTRUCTOR;
        let (parameters, rest) = self.method_heading(name, words, given)?;
        let gives = self.method_result(is_constructor, words);
        let is_async = words.is_async.is_some();
        if self.next_is(TokenKind::Semicolon) && !self.older {
            let body = Block::default();
            let name = Some(name);
            let function =
                Function { name, parameters, rest, is_async, yields: false, gives, body };
            return Some(self.method_without_body(sort, of, function.name?, words, function));
        }
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        let (body, yields) = if is_constructor {
            let (loops, around) = (std::mem::take(&mut self.loops), self.assigned.take());
            self.assigned = Some(Vec::new());
            let (body, _) = self.code(Code::Constructor, Self::block);
            assigned.append(self.assigned.as_mut().expect("nothing takes it for good"));
            (self.loops, self.assigned) = (loops, around);
            (body, false)
        } else {
            self.function_body(match words.accessor {
                Some(_) => Code::Accessor,
                None if is_async => Code::Async,
                None => Code::Function,
            })
        };
        if sort == Sort::Interface {
            let text = self.text(name.symbol);
            self.report(name.span, format!("an interface can't give `{text}` a body")).help =
                Some("end it with `;`, or write a trait to share code".into());
        }
        let name = Some(name);
        let function = Function { name, parameters, rest, is_async, yields, gives, body };
        Some(words.member(match words.accessor {
            Some(Name { symbol: Symbol::GET, .. }) => MemberKind::Get(function),
            Some(_) => MemberKind::Set(function),
            None => MemberKind::Method(function),
        }))
    }

    /// Reads the parameters of a method, starting on its name, and checks the words
    /// before it.
    #[inline(never)]
    fn method_heading(
        &mut self,
        name: Name,
        words: &Words,
        given: &mut Vec<Member>,
    ) -> Option<(Vec<Parameter>, bool)> {
        let is_constructor = name.symbol == Symbol::CONSTRUCTOR;
        if let Some(word) = words.readonly {
            self.report(word.span, "only a field can be `readonly`");
        }
        if is_constructor && let Some(word) = words.is_static.or(words.accessor) {
            let word_text = self.text(word.symbol);
            self.report(word.span, format!("the constructor can't be `{word_text}`"));
        }
        if let Some(word) = words.is_async {
            let problem = if is_constructor {
                Some(("a constructor", "write a `static async` method that makes the instance"))
            } else {
                words.accessor.map(|_| ("a getter or a setter", "write an `async` method instead"))
            };
            if let Some((what, help)) = problem {
                self.report(word.span, format!("{what} can't be `async`")).help = Some(help.into());
            }
        }
        self.advance();
        let (parameters, rest) = self.parameters(is_constructor.then_some(given))?;
        if let Some(word) = words.accessor {
            if word.symbol == Symbol::GET && !parameters.is_empty() {
                self.report(name.span, "a getter takes no parameters");
            } else if word.symbol == Symbol::SET && (parameters.len() != 1 || rest) {
                self.report(name.span, "a setter takes one parameter, which is the new value");
            }
        }
        Some((parameters, rest))
    }

    /// Reads a method that ends with `;`, which some classes can't have.
    #[inline(never)]
    fn method_without_body(
        &mut self,
        sort: Sort,
        of: Name,
        name: Name,
        words: &Words,
        mut function: Function,
    ) -> Member {
        let end = self.next.span.start as usize;
        function.body.span = Span::new(end, end);
        self.advance();
        let (of, text) = (self.text(of.symbol), self.text(name.symbol));
        let (problem, help) = if name.symbol == Symbol::CONSTRUCTOR {
            ("a constructor needs a body".into(), None)
        } else if words.accessor.is_some() {
            ("a getter or a setter needs a body".into(), None)
        } else if words.is_static.is_some() {
            ("a static method needs a body".into(), None)
        } else if words.private.is_some() {
            let why = "a method without a body can't be private: another class has to provide it";
            (why.into(), None)
        } else if sort == Sort::Enum {
            (format!("`{text}` needs a body"), None)
        } else if sort == Sort::Class {
            let help = format!("give it one, or write `abstract class {of}`");
            (format!("`{text}` has no body, and `{of}` is not abstract"), Some(help))
        } else {
            return words.member(MemberKind::Required(function));
        };
        self.report(name.span, problem).help = help;
        words.member(MemberKind::Required(function))
    }

    /// Reads the rest of a field, starting on its name.
    fn field(&mut self, sort: Sort, name: Name, words: &Words) -> Option<Member> {
        if sort == Sort::Interface {
            self.report(name.span, "an interface can only have methods").help =
                Some("a trait or an abstract class can have fields".into());
        }
        let mut value = None;
        let mut wanted = None;
        if self.next_is(TokenKind::Question) {
            self.advance();
            self.question_before_type(name)?;
        }
        if self.next_is(TokenKind::Colon) {
            self.advance();
            self.advance();
            wanted = Some(self.type_here()?);
        }
        let has_value = self.next_is(TokenKind::Equal);
        if has_value {
            self.advance();
        }
        if let Some(word) = words.is_async {
            self.report(word.span, "only a method can be `async`");
        }
        if name.symbol == Symbol::CONSTRUCTOR {
            self.report(
                self.current.span,
                "`constructor` has to be declared as a method, not a field",
            )
            .help = Some("write `constructor(...) { ... }` rather than `constructor = ...`".into());
        }
        if has_value {
            self.advance();
            let code = Code::Value("the first value of a field");
            value = Some(self.code(code, |parser| parser.expression(Level::Lowest)).0);
        }
        self.end_member();
        Some(Member { wanted, ..words.member(MemberKind::Field { name, value }) })
    }

    /// Takes the `;` after a member that is not a method, or reports that there is
    /// none.
    fn end_member(&mut self) {
        if self.next_is(TokenKind::Semicolon) {
            self.advance();
        } else if self.older
            || matches!(self.next.kind, TokenKind::RightBrace | TokenKind::EndOfFile)
        {
            self.notes.semicolons.push(self.current.span.end);
        } else {
            self.need_semicolon();
        }
    }

    /// Reads the words before a member's name, such as `private static`, stopping
    /// on the name.
    fn modifiers(&mut self) -> Words {
        let mut words = Words::default();
        while matches!(self.current.kind, TokenKind::Name | TokenKind::Async)
            && !self.older
            && (matches!(self.next.kind, TokenKind::Name | TokenKind::Ellipsis)
                || self.next.kind.is_keyword())
        {
            let word = self.name();
            let place = match word.symbol {
                _ if self.at(TokenKind::Async) => &mut words.is_async,
                Symbol::PUBLIC => &mut words.public,
                Symbol::PRIVATE => &mut words.private,
                Symbol::STATIC => &mut words.is_static,
                Symbol::READONLY => &mut words.readonly,
                Symbol::GET | Symbol::SET => &mut words.accessor,
                Symbol::PROTECTED => {
                    self.report(word.span, "there is no `protected`").help = Some(
                        "a member is `private` to the class, or subclasses and everyone can use it"
                            .into(),
                    );
                    self.advance();
                    continue;
                }
                Symbol::ABSTRACT => {
                    self.report(word.span, "a method doesn't need the word `abstract`").help =
                        Some("one that ends with `;` and has no body is left to subclasses".into());
                    self.advance();
                    continue;
                }
                _ => break,
            };
            let earlier = place.replace(word);
            if earlier.is_some() {
                let text = self.text(word.symbol);
                self.report(word.span, format!("`{text}` can't be written here again"));
            } else if words.public.is_some() && words.private.is_some() {
                self.report(word.span, "a member can't be both `public` and `private`");
            }
            self.advance();
        }
        words
    }

    /// Reports the words before a parameter that cannot be there.
    fn check_parameter_words(&mut self, words: &Words, in_constructor: bool) {
        if let Some(word) = words.is_static.or(words.accessor).or(words.is_async) {
            let text = self.text(word.symbol);
            self.report(word.span, format!("a parameter can't be `{text}`"));
        } else if !in_constructor && let Some(word) = words.any() {
            let text = self.text(word.symbol);
            let message = format!("only a parameter of a constructor can be `{text}`");
            self.report(word.span, message).help =
                Some("there it declares a field as well, and sets it".into());
        }
    }

    /// Reads `A, B` after a word such as `use`, starting on the word.
    fn names_after(&mut self) -> Option<Vec<Name>> {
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
        if self.names_after().is_some() {
            self.report(span, "`use` can only appear inside a class");
        }
        self.missing()
    }

    /// Reports a word that belongs to a member before something else, and steps
    /// past it.
    pub(super) fn check_misplaced_word(&mut self) {
        use TokenKind::{Class, Const, Function, Let, Name, Trait};
        let word = self.current;
        let known = matches!(
            word.text,
            Symbol::PRIVATE
                | Symbol::PUBLIC
                | Symbol::PROTECTED
                | Symbol::STATIC
                | Symbol::READONLY
        );
        let declares = matches!(self.next.kind, Class | Const | Function | Let | Trait);
        let member = self.next_is(Name) && !self.next_starts_a_line();
        if self.older || word.kind != Name || !known || !(declares || member) {
            return;
        }
        let text = self.text(word.text);
        let help = match word.text {
            _ if !declares => None,
            Symbol::PRIVATE => Some("other files only see what this one marks with `export`"),
            Symbol::PUBLIC => Some("write `export` to let other files import it"),
            Symbol::READONLY => Some("write `const` for a variable that never changes"),
            _ => None,
        };
        self.report(word.span, format!("`{text}` can only be used inside a class")).help =
            help.map(str::to_string);
        self.advance();
    }

    /// Reports two members of one name, unless they are a getter and its setter. Before 1.0
    /// the second of two fields or two methods replaced the first.
    fn check_collision(&mut self, member: &Member, earlier: &[Member]) {
        let Some(name) = member.name() else { return };
        let sort = sort_of(&member.kind);
        let is_same = |other: &&Member| {
            other.is_static == member.is_static
                && other.name().is_some_and(|other| other.symbol == name.symbol)
        };
        let is_accessor = |sort| matches!(sort, "getter" | "setter");
        let is_given = matches!(member.kind, MemberKind::Given(_));
        let goes_with = |other| {
            if other == sort {
                self.older && !is_given
            } else {
                is_accessor(other) && is_accessor(sort)
            }
        };
        let mut sorts = earlier.iter().filter(is_same).map(|other| sort_of(&other.kind));
        let clash = sorts.find(|other| !goes_with(other));
        let Some(other) = clash else { return };
        let text = self.text(name.symbol);
        let help = if is_given && other == sort {
            format!("leave one out: `{text}` in the constructor declares the field too")
        } else if other == sort {
            "leave one of them out; the second would replace the first".into()
        } else {
            clash_help(&text, sort, other)
        };
        self.report(name.span, format!("`{text}` is already declared as a {other} in this body"))
            .help = Some(help);
    }
}

/// What a kind of member is called.
fn sort_of(kind: &MemberKind) -> &'static str {
    match kind {
        MemberKind::Field { .. } | MemberKind::Given(_) | MemberKind::Assigned(_) => "field",
        MemberKind::Case { .. } => "case",
        MemberKind::Method(_) | MemberKind::Required(_) => "method",
        MemberKind::Get(_) => "getter",
        MemberKind::Set(_) => "setter",
        MemberKind::Use(_) => "trait",
    }
}

/// The words written before a member.
#[derive(Default)]
pub(super) struct Words {
    public: Option<Name>,
    private: Option<Name>,
    is_static: Option<Name>,
    readonly: Option<Name>,
    is_async: Option<Name>,
    /// `get` or `set`.
    pub accessor: Option<Name>,
}

impl Words {
    fn any(&self) -> Option<Name> {
        let first = self.public.or(self.private).or(self.is_static).or(self.readonly);
        first.or(self.is_async).or(self.accessor)
    }

    fn is_any(&self) -> bool {
        self.any().is_some()
    }

    fn member(&self, kind: MemberKind) -> Member {
        Member {
            kind,
            private: self.private.is_some(),
            is_static: self.is_static.is_some(),
            readonly: self.readonly.is_some(),
            wanted: None,
        }
    }
}
