//! Conditions, loops, `switch`, and what happens when something fails.

use super::{Level, Parser};
use crate::names::Symbol;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{Block, Case, ExprId, ExprKind, For, ForIn, Name, Stmt, Target, Test, Try, Type};

impl Parser<'_> {
    /// Reads `(condition)`, starting before the `(` and stopping on the `)`.
    fn condition(&mut self) -> Option<ExprId> {
        if !self.expect(TokenKind::LeftParen) {
            return None;
        }
        self.advance();
        let condition = self.expression(Level::Lowest);
        self.expect(TokenKind::RightParen).then_some(condition)
    }

    /// Reads the block of an `if`, an `else` or a loop, or the one statement in its place, from
    /// what is before it. Stops on its `}` or `;`.
    fn body(&mut self) -> Option<Block> {
        use TokenKind::{EndOfFile, LeftBrace, RightBrace, RightBracket, RightParen, Semicolon};
        let next = self.next;
        let ends = [EndOfFile, RightBrace, RightBracket, RightParen, Semicolon];
        let begins = !ends.contains(&next.kind);
        if next.kind == LeftBrace || !begins || !self.may_be_bare {
            if self.next_is(LeftBrace) {
                self.advance();
                return Some(self.block());
            }
            let is_value = begins && !self.older;
            let fault = self.expected(&LeftBrace.describe(), next);
            if is_value {
                fault.help = Some("only a statement of its own can go without `{` and `}`".into());
            }
            return None;
        }
        if self.next_starts_a_line() {
            // It would look as if the lines after it belonged to it as well.
            self.report(next.span, "what is on a line of its own here needs `{` and `}`").help =
                Some("put them around it, or write it on the line before".into());
            return None;
        }
        self.advance();
        if self.at_declaration() {
            self.report(self.current.span, "a declaration needs `{` and `}` around it here").help =
                Some("nothing after it could use its name".into());
            return None;
        }
        self.bare_body()
    }

    /// Whether a statement begins here that makes a name.
    fn at_declaration(&self) -> bool {
        use TokenKind::{Async, Const, Export, Function, Let, Name};
        match self.current.kind {
            Let | Const | Export => true,
            Function => self.next_is(Name),
            Async => self.next_is(Function),
            _ => self.sort_here().is_some(),
        }
    }

    /// Reads the one statement that a body without braces is.
    fn bare_body(&mut self) -> Option<Block> {
        let start = self.current.span.start;
        self.notes.bodies.push(start);
        let reported = self.faults.len();
        self.blocks += 1;
        let mut statements = Vec::new();
        if self.enter() {
            let statement = self.statement();
            if self.faults.len() == reported {
                self.end_statement(&statement);
            }
            statements.push(statement);
        }
        self.leave();
        self.blocks -= 1;
        // A `;` that is missing at the end of a line is no reason to stop.
        let is_read = self.faults.len() <= reported.max(self.recovered);
        let span = Span { start, end: self.current.span.end };
        is_read.then_some(Block { statements, span })
    }

    /// Reads a body that `break` and `continue` may be used in.
    fn loop_body(&mut self) -> Option<Block> {
        self.loops += 1;
        let body = self.body();
        self.loops -= 1;
        body
    }

    /// Reads something with blocks that do or do not give a value. Only in a statement of its own
    /// can they be without braces.
    pub(super) fn giving(
        &mut self,
        value: bool,
        is_statement: bool,
        read: fn(&mut Self) -> ExprId,
    ) -> ExprId {
        let around = (self.gives_value, self.may_be_bare);
        (self.gives_value, self.may_be_bare) = (value, is_statement);
        let read = read(self);
        (self.gives_value, self.may_be_bare) = around;
        read
    }

    pub(super) fn if_expression(&mut self) -> ExprId {
        let span = self.current.span;
        let mut branches = Vec::new();
        let mut otherwise = None;
        // A loop rather than recursion, so that a long chain is not deep.
        loop {
            let Some(condition) = self.condition() else { return self.missing() };
            let Some(body) = self.body() else { return self.missing() };
            branches.push((condition, body));
            if !self.next_is(TokenKind::Else) {
                break;
            }
            self.advance();
            if self.next_is(TokenKind::If) {
                self.advance();
                continue;
            }
            otherwise = self.body();
            if otherwise.is_none() {
                return self.missing();
            }
            break;
        }
        self.add(ExprKind::If { branches, otherwise }, span)
    }

    pub(super) fn while_loop(&mut self) -> ExprId {
        let span = self.current.span;
        let Some(condition) = self.condition() else { return self.missing() };
        let Some(body) = self.loop_body() else { return self.missing() };
        self.add(ExprKind::While { condition, body }, span)
    }

    /// Reads `try {…} catch (error) {…}`.
    #[inline(never)]
    pub(super) fn attempt(&mut self) -> ExprId {
        let span = self.current.span;
        if !self.expect(TokenKind::LeftBrace) {
            return self.missing();
        }
        let body = self.block();
        if !self.next_is(TokenKind::Catch) {
            if !self.finally() && !self.at(TokenKind::EndOfFile) {
                self.report(span, "a `try` needs a `catch`").help =
                    Some("write `catch (error) { … }` after its block".into());
            }
            return self.missing();
        }
        self.advance();
        let mut error = None;
        if !self.next_is(TokenKind::LeftBrace) {
            let Some(name) = self.caught() else { return self.missing() };
            error = Some(name);
        }
        if !self.expect(TokenKind::LeftBrace) {
            return self.missing();
        }
        let handler = self.block();
        self.finally();
        self.add(ExprKind::Try(Box::new(Try { body, error, handler })), span)
    }

    /// Reads the `(error)` of a `catch`.
    fn caught(&mut self) -> Option<Name> {
        if !self.next_is(TokenKind::LeftParen) {
            self.report(self.next.span, "what a `catch` gets has to be in parentheses").help =
                Some("write `catch (error) { … }`".into());
            return None;
        }
        self.advance();
        if !self.expect(TokenKind::Name) {
            return None;
        }
        let name = self.name();
        // As other languages choose between errors.
        if matches!(self.next.kind, TokenKind::Name | TokenKind::Colon) {
            let help = "write `catch (error)`, and in the block `if (error is SomeError) { … }`";
            self.report(self.next.span, "a `catch` can't choose which errors it gets").help =
                Some(help.into());
            return None;
        }
        self.expect(TokenKind::RightParen).then_some(name)
    }

    /// Reports a `finally`, and answers whether there was one.
    fn finally(&mut self) -> bool {
        let found =
            self.next_is(TokenKind::Name) && self.next.span.of(self.scanner.text()) == "finally";
        if found {
            self.report(self.next.span, "there is no `finally`").help =
                Some("write what always has to happen after the `catch` block".into());
        }
        found
    }

    /// Reads `throw error`.
    #[inline(never)]
    pub(super) fn throw(&mut self) -> ExprId {
        let word = self.current.span;
        let ends = [TokenKind::Semicolon, TokenKind::RightBrace, TokenKind::EndOfFile];
        if ends.contains(&self.next.kind) {
            self.report(word, "`throw` needs an error").help = Some(
                "write `throw new Error(\"what went wrong\")`, or `throw error` to pass one on"
                    .into(),
            );
            return self.missing();
        }
        self.advance();
        let error = self.expression(Level::Lowest);
        let span = Span { start: word.start, end: self.current.span.end };
        self.add(ExprKind::Throw(error), span)
    }

    pub(super) fn jump(&mut self) -> ExprId {
        let token = self.current;
        if self.loops == 0 {
            let word = token.kind.describe();
            self.report(token.span, format!("{word} can only appear inside a loop"));
        }
        let kind =
            if token.kind == TokenKind::Break { ExprKind::Break } else { ExprKind::Continue };
        self.add(kind, token.span)
    }

    pub(super) fn for_loop(&mut self) -> ExprId {
        let span = self.current.span;
        if !self.expect(TokenKind::LeftParen) {
            return self.missing();
        }
        let constant = self.next_is(TokenKind::Const);
        let made = constant || self.next_is(TokenKind::Let);
        if made {
            self.advance();
        }
        let read = if !made && self.next_is(TokenKind::Semicolon) {
            self.counting_loop(None, None, false)
        } else if made && self.next_is_pattern() {
            self.loop_variable().and_then(|(name, pattern, wanted)| {
                self.loop_over_items(name, pattern, wanted, constant)
            })
        } else if self.expect(TokenKind::Name) {
            let name = self.name();
            if !made && self.older {
                self.notes.loops.push(name.span.start);
            } else if !made {
                let text = self.text(name.symbol);
                self.report(name.span, "the variable of a loop needs `let` or `const`").help =
                    Some(format!("write `for (let {text} …`"));
            }
            let reported = self.faults.len();
            let wanted = self.type_of_variable();
            if self.faults.len() > reported {
                None
            } else if self.next_is(TokenKind::Equal) {
                self.advance();
                self.advance();
                let first = self.expression(Level::Lowest);
                self.counting_loop(Some((name, first)), wanted, constant)
            } else {
                self.loop_over_items(name, None, wanted, constant)
            }
        } else {
            None
        };
        match read {
            Some(kind) => self.add(kind, span),
            None => self.missing(),
        }
    }

    /// Reads the rest of `for (let i = 0; i < 3; i++) {…}`, from the first `;` on.
    fn counting_loop(
        &mut self,
        start: Option<(Name, ExprId)>,
        wanted: Option<Type>,
        constant: bool,
    ) -> Option<ExprKind> {
        if !self.expect(TokenKind::Semicolon) {
            return None;
        }
        let mut condition = None;
        if !self.next_is(TokenKind::Semicolon) {
            self.advance();
            let read = self.expression(Level::Lowest);
            if self.is_missing(read) {
                return None;
            }
            condition = Some(read);
        }
        if self.next_is(TokenKind::RightParen) {
            self.report(self.next.span, "a `for` loop needs a second `;` before its increment").help =
                Some("write `for (let i = 0; i < 10; i++)`, or leave the increment empty: `for (let i = 0; i < 10;)`".into());
            return None;
        }
        if !self.expect(TokenKind::Semicolon) {
            return None;
        }
        let step = if self.next_is(TokenKind::RightParen) {
            None
        } else {
            self.advance();
            let step = self.assignment_or_expression();
            if matches!(step, Stmt::Expression(id) if self.is_missing(id)) {
                return None;
            }
            Some(step)
        };
        if !self.expect(TokenKind::RightParen) {
            return None;
        }
        let body = self.loop_body()?;
        Some(ExprKind::For(Box::new(For { start, wanted, constant, condition, step, body })))
    }

    /// Reads a name, or a pattern in its place, and its type.
    fn loop_variable(&mut self) -> Option<(Name, Option<Target>, Option<Type>)> {
        let (name, pattern) = if self.next_is_pattern() {
            self.advance();
            let name = Name { symbol: Symbol::ARGUMENT, span: self.current.span };
            (name, Some(self.pattern()?))
        } else {
            self.expect(TokenKind::Name).then(|| (self.name(), None))?
        };
        let reported = self.faults.len();
        let wanted = self.type_of_variable();
        (self.faults.len() == reported).then_some((name, pattern, wanted))
    }

    /// Reads the rest of `for (let key, value in items) {…}`, from the first name on.
    fn loop_over_items(
        &mut self,
        first: Name,
        mut pattern: Option<Target>,
        mut wanted: Option<Type>,
        constant: bool,
    ) -> Option<ExprKind> {
        let (mut key, mut value) = (None, first);
        let mut key_wanted = None;
        if self.next_is(TokenKind::Comma) && pattern.is_none() {
            self.advance();
            key = Some(first);
            key_wanted = wanted.take();
            (value, pattern, wanted) = self.loop_variable()?;
        } else if pattern.is_none() && !self.next_is(TokenKind::In) {
            self.expected("`=` or `in` after the loop's variable", self.next);
            return None;
        }
        if !self.expect(TokenKind::In) {
            return None;
        }
        self.advance();
        let items = self.expression(Level::Lowest);
        if !self.expect(TokenKind::RightParen) {
            return None;
        }
        let body = self.loop_body()?;
        let wanted = [key_wanted, wanted];
        Some(ExprKind::ForIn(Box::new(ForIn {
            key,
            value,
            pattern,
            wanted,
            constant,
            items,
            body,
        })))
    }

    pub(super) fn switch(&mut self) -> ExprId {
        let span = self.current.span;
        let Some(subject) = self.condition() else { return self.missing() };
        if !self.expect(TokenKind::LeftBrace) || self.is_missing(subject) {
            return self.missing();
        }
        let open = self.current.span;
        let mut cases = Vec::new();
        self.notes.blocks.push(open.start);
        self.advance();
        while !self.at(TokenKind::RightBrace) {
            self.notes.statements.push(self.current.span.start);
            let Some(case) = self.case(open) else { return self.missing() };
            cases.push(case);
            self.advance();
        }
        if cases.iter().filter(|case: &&Case| case.tests.is_none()).count() > 1 {
            self.report(span, "a switch can only have one `default` case");
            return self.missing();
        }
        self.add(ExprKind::Switch { subject, cases }, span)
    }

    fn case(&mut self, open: Span) -> Option<Case> {
        let tests = match self.current.kind {
            TokenKind::Default => None,
            TokenKind::Case => {
                self.advance();
                // `case default` says the same as `default`.
                if self.at(TokenKind::Default) { None } else { Some(self.case_tests()) }
            }
            TokenKind::EndOfFile => {
                self.report_unclosed(open);
                return None;
            }
            _ => {
                self.expected("`case` or `default`", self.current);
                return None;
            }
        };
        if !self.expect(TokenKind::LeftBrace) {
            return None;
        }
        let body = self.block();
        self.at(TokenKind::RightBrace).then_some(Case { tests, body })
    }

    fn case_tests(&mut self) -> Vec<Test> {
        let mut tests = vec![self.case_test()];
        while self.next_is(TokenKind::Comma) {
            self.advance();
            self.advance();
            tests.push(self.case_test());
        }
        tests
    }

    fn case_test(&mut self) -> Test {
        let word = self.current;
        let is_word = word.kind == TokenKind::Name
            && word.text == Symbol::IS
            && self.next_is(TokenKind::Name);
        if !is_word || self.older {
            return Test::Same(self.expression(Level::Lowest));
        }
        self.advance();
        Test::Is(self.expression(Level::Comparison), word.span)
    }
}
