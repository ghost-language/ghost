//! Expressions, by operator precedence.

use super::types::is_type_before_arrow;
use super::{Code, Parser};
use crate::names::Symbol;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{
    BinaryOp, Expr, ExprId, ExprKind, LogicalOp, MapKey, Name, Parameter, Place, UnaryOp,
};

/// How tightly an operator binds, loosest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Lowest,
    Ternary,
    Or,
    And,
    Range,
    Equality,
    Comparison,
    /// `??`, so that `a ?? 0 > 5` compares what `a ?? 0` gives.
    Fallback,
    Sum,
    Product,
    Prefix,
    /// Between calls and members, so that `new a.B(1)` takes the call as its own.
    Call,
    Member,
}

fn infix_level(kind: TokenKind) -> Level {
    use TokenKind::*;
    match kind {
        Question => Level::Ternary,
        Or => Level::Or,
        And => Level::And,
        DotDot | DotDotLess => Level::Range,
        EqualEqual | BangEqual => Level::Equality,
        Less | LessEqual | Greater | GreaterEqual => Level::Comparison,
        QuestionQuestion => Level::Fallback,
        Plus | Minus => Level::Sum,
        Star | Slash | Percent => Level::Product,
        LeftParen => Level::Call,
        LeftBracket | Dot | QuestionDot | PlusPlus | MinusMinus => Level::Member,
        _ => Level::Lowest,
    }
}

fn binary_operator(kind: TokenKind) -> Option<BinaryOp> {
    Some(match kind {
        TokenKind::Plus => BinaryOp::Add,
        TokenKind::Minus => BinaryOp::Subtract,
        TokenKind::Star => BinaryOp::Multiply,
        TokenKind::Slash => BinaryOp::Divide,
        TokenKind::Percent => BinaryOp::Remainder,
        TokenKind::EqualEqual => BinaryOp::Equal,
        TokenKind::BangEqual => BinaryOp::NotEqual,
        TokenKind::Less => BinaryOp::Less,
        TokenKind::LessEqual => BinaryOp::LessEqual,
        TokenKind::Greater => BinaryOp::Greater,
        TokenKind::GreaterEqual => BinaryOp::GreaterEqual,
        TokenKind::DotDot => BinaryOp::Range,
        TokenKind::DotDotLess => BinaryOp::RangeBelow,
        _ => return None,
    })
}

/// The one whole number whose digits do not fit until the `-` before them is
/// counted.
const SMALLEST: &str = "9223372036854775808";

impl Parser<'_> {
    /// Reads an expression, taking in only operators that bind tighter than the
    /// level given. It starts on the first token and stops on the last.
    pub(super) fn expression(&mut self, level: Level) -> ExprId {
        let expression = if self.enter() { self.operators(level) } else { self.missing() };
        self.leave();
        expression
    }

    fn operators(&mut self, level: Level) -> ExprId {
        let Some(mut left) = self.prefix() else { return self.missing() };
        // A short function goes on for as long as it can.
        if self.after_arrow == Some(left) {
            return left;
        }
        let mut has_maybe = false;
        while self.next_level() > level && !self.next_begins_something_new() {
            use TokenKind::{Dot, LeftBracket, LeftParen, QuestionDot};
            if has_maybe && !matches!(self.next.kind, Dot | LeftBracket | LeftParen | QuestionDot) {
                left = self.chain(left);
                has_maybe = false;
            }
            self.advance();
            has_maybe |= self.at(QuestionDot);
            left = self.infix(left);
        }
        if has_maybe { self.chain(left) } else { left }
    }

    /// Ends a chain that had a `?.` in it.
    fn chain(&mut self, inner: ExprId) -> ExprId {
        if self.is_missing(inner) {
            return inner;
        }
        let Expr { span, whole, .. } = self.expressions[inner.0 as usize];
        let chain = self.add(ExprKind::Chain(inner), span);
        self.expressions[chain.0 as usize].whole = whole;
        chain
    }

    /// How tightly the next token binds as an operator. `is` is one only between a
    /// value and a type, and a name anywhere else.
    fn next_level(&self) -> Level {
        let is_word = self.next_is(TokenKind::Name)
            && matches!(self.next.text, Symbol::IS | Symbol::INSTANCEOF);
        if is_word && !self.older && !self.next_starts_a_line() {
            return Level::Comparison;
        }
        infix_level(self.next.kind)
    }

    /// Whether the next token is a bracket that would open a call or an index if
    /// it did not start a line. A list or a group is what it is meant to be.
    fn next_begins_something_new(&self) -> bool {
        matches!(self.next.kind, TokenKind::LeftParen | TokenKind::LeftBracket)
            && !self.older
            && self.next_starts_a_line()
    }

    /// Reads `super`, which in a class has to be followed by something, and
    /// `super(…)`, which is short for `super.constructor(…)`.
    #[inline(never)]
    fn super_or_call(&mut self) -> ExprId {
        let span = self.current.span;
        let object = self.add(ExprKind::Super, span);
        if self.next_is(TokenKind::LeftParen) {
            if self.bodies > 0 && self.assigned.is_none() {
                self.report(span, "`super()` can only be called by a constructor itself").help =
                    Some("write `super.name()` for the method that this one replaces".into());
            }
            self.advance();
            let Some(arguments) = self.items(TokenKind::RightParen) else { return self.missing() };
            let name = Name { symbol: Symbol::CONSTRUCTOR, span };
            return self.add(ExprKind::Method { object, name, arguments }, span);
        }
        if self.bodies > 0 && !self.next_is(TokenKind::Dot) {
            self.report(span, "`super` has to be followed by a method or property").help =
                Some("write `super.name()`".into());
        }
        object
    }

    /// Reads what an expression can start with, or reports that it cannot start
    /// like this.
    pub(super) fn prefix(&mut self) -> Option<ExprId> {
        use TokenKind::*;
        let token = self.current;
        let is_statement = std::mem::take(&mut self.is_statement);
        if let Some(sort) = self.sort_here() {
            return Some(self.declared_type(sort));
        }
        let simple = match token.kind {
            Name if self.next_is(Arrow) => {
                return Some(self.arrow_of_one(token.span.start, false));
            }
            Name => ExprKind::Name(token.text),
            String => ExprKind::String(token.text),
            Null => ExprKind::Null,
            True => ExprKind::Bool(true),
            False => ExprKind::Bool(false),
            This => ExprKind::This,
            Super => return Some(self.super_or_call()),
            Number => return Some(self.number()),
            TemplateText | TemplateEnd => return Some(self.template()),
            Bang | Minus => return Some(self.unary()),
            TagStart => return Some(self.tag()),
            Ellipsis => return Some(self.misplaced_spread()),
            LeftParen => return Some(self.group(token.span.start, false)),
            LeftBracket => {
                let Some(items) = self.items(RightBracket) else { return Some(self.missing()) };
                ExprKind::List(items)
            }
            LeftBrace => return Some(self.map()),
            New => return Some(self.new_instance()),
            If => return Some(self.giving(!is_statement, is_statement, Self::if_expression)),
            While => return Some(self.giving(false, is_statement, Self::while_loop)),
            For => return Some(self.giving(false, is_statement, Self::for_loop)),
            Switch => return Some(self.giving(!is_statement, is_statement, Self::switch)),
            Try => return Some(self.giving(!is_statement, is_statement, Self::attempt)),
            Throw => return Some(self.throw()),
            Break | Continue => return Some(self.jump()),
            Function => return Some(self.function_expression(token.span, false)),
            Async => return Some(self.async_function()),
            Await => return Some(self.awaited()),
            Yield => {
                self.report(token.span, "`yield` has no value").help =
                    Some("it is a statement of its own: `yield value;`".into());
                return Some(self.missing());
            }
            Use => return Some(self.misplaced_use()),
            Import => return Some(self.import()),
            _ => {
                self.cannot_start();
                return None;
            }
        };
        Some(self.add(simple, token.span))
    }

    fn cannot_start(&mut self) {
        let token = self.current;
        // It may only be here because what stood before it could not be read. A
        // second report in one place is left out.
        let text = self.scanner.text();
        let unread = self.scanner.faults().iter().rev().filter_map(|fault| fault.position);
        let blank = |from: u32| text.get(from as usize..token.span.start as usize);
        let before = unread
            .map(|position| position.span)
            .find(|span| blank(span.end).is_some_and(|between| between.trim().is_empty()));
        if let Some(span) = before {
            self.report(span, "something here can't be read");
            return;
        }
        let closing = token.kind.spelling();
        // A closing bracket here nearly always means its opener was never there,
        // and saying so is more use than naming the token.
        let opening = match token.kind {
            TokenKind::RightParen => Some("("),
            TokenKind::RightBracket => Some("["),
            TokenKind::RightBrace => Some("{"),
            _ => None,
        };
        let (before, rest) = self.scanner.text().split_at(token.span.start as usize);
        // After a value the `<` was read as an operator.
        let name = rest.strip_prefix("</").or_else(|| rest.strip_prefix('/')?.into());
        if let Some(name) = name.filter(|_| rest.starts_with('<') || before.ends_with('<')) {
            let name = name[..name.find(['>', '\n']).unwrap_or(0)].to_owned();
            self.report(token.span, format!("`</{name}>` ends a tag that never began"));
            return;
        }
        let found = self.describe(token);
        self.report(token.span, format!("{found} can't start an expression")).help =
            opening.map(|opening| {
                format!("check for a missing opening `{opening}` or an extra `{closing}`")
            });
    }

    /// Reads the rest of an operator, starting on it.
    fn infix(&mut self, left: ExprId) -> ExprId {
        let token = self.current;
        let level = infix_level(token.kind);
        match token.kind {
            TokenKind::Question => self.ternary(left),
            TokenKind::LeftParen => {
                let Some(arguments) = self.items(TokenKind::RightParen) else {
                    return self.missing();
                };
                self.add(ExprKind::Call { callee: left, arguments, is_tag: false }, token.span)
            }
            TokenKind::LeftBracket => self.index(left),
            TokenKind::Dot => self.member(left, true),
            TokenKind::QuestionDot => self.maybe(left),
            TokenKind::QuestionQuestion => self.fallback(left),
            TokenKind::Name => self.type_check(left),
            TokenKind::PlusPlus | TokenKind::MinusMinus => {
                let Some(target) = self.place(left) else {
                    if !self.is_missing(left) {
                        self.report_not_a_place(left);
                    }
                    return self.missing();
                };
                let increase = token.kind == TokenKind::PlusPlus;
                self.add(ExprKind::Step { target, increase }, token.span)
            }
            kind => {
                self.advance();
                let right = self.expression(level);
                let expression = match binary_operator(kind) {
                    Some(operator) => ExprKind::Binary(operator, left, right),
                    None => {
                        self.check_sides(kind, left, right);
                        let is_and = kind == TokenKind::And;
                        let operator = if is_and { LogicalOp::And } else { LogicalOp::Or };
                        ExprKind::Logical(operator, left, right)
                    }
                };
                self.add(expression, token.span)
            }
        }
    }

    /// Reports a value written out beside `and` or `or`. It can only be there to be
    /// the answer, as it would be in some languages, and here it never is.
    #[inline(never)]
    fn check_sides(&mut self, operator: TokenKind, left: ExprId, right: ExprId) {
        if self.older {
            return;
        }
        for (side, id) in [("left", left), ("right", right)] {
            let what = match self.kind(id) {
                ExprKind::String(_) | ExprKind::Template { .. } => "the string",
                ExprKind::Integer(_) | ExprKind::Decimal(_) => "the number",
                ExprKind::List(_) => "the list",
                ExprKind::Map(_) => "the map",
                ExprKind::Function(_) => "the function",
                ExprKind::Null => "null",
                ExprKind::Call { is_tag: true, .. } | ExprKind::Children { .. } => "the tag",
                _ => continue,
            };
            let help =
                if side == "right" { self.meant_beside(operator, left, right) } else { None };
            let message = format!(
                "{} answers true or false, never {what} on the {side}",
                operator.describe()
            );
            self.report(self.expressions[id.0 as usize].whole, message).help = help;
            return;
        }
    }

    /// What was probably meant by `left or right`, where the right side is a value.
    fn meant_beside(&self, operator: TokenKind, left: ExprId, right: ExprId) -> Option<String> {
        let written = |id: ExprId| {
            let code = self.expressions[id.0 as usize].whole.of(self.scanner.text());
            (code.chars().count() <= 30 && !code.contains('\n')).then_some(code)
        };
        let (value, is_null) = (written(right)?, matches!(self.kind(right), ExprKind::Null));
        match self.kind(left) {
            // `name == "a" or "b"`
            ExprKind::Binary(same @ (BinaryOp::Equal | BinaryOp::NotEqual), compared, _) => {
                let same = if *same == BinaryOp::Equal { "==" } else { "!=" };
                Some(format!("compare it too: `{} {same} {value}`", written(*compared)?))
            }
            ExprKind::Bool(_)
            | ExprKind::Binary(..)
            | ExprKind::Unary(UnaryOp::Not, _)
            | ExprKind::Logical(..) => None,
            _ if is_null => None,
            _ if operator == TokenKind::Or => {
                Some(format!("to use it instead of null, write `{} ?? {value}`", written(left)?))
            }
            _ => Some(format!("to choose it, write `{} ? {value} : null`", written(left)?)),
        }
    }

    /// `?.name`, `?.name(…)`, `?.[…]` and `?.(…)`, starting on the `?.`.
    fn maybe(&mut self, left: ExprId) -> ExprId {
        let whole = self.expressions[left.0 as usize].whole;
        let left = self.add(ExprKind::Maybe(left), self.current.span);
        self.expressions[left.0 as usize].whole = whole;
        if !matches!(self.next.kind, TokenKind::LeftParen | TokenKind::LeftBracket) {
            return self.member(left, true);
        }
        self.advance();
        self.infix(left)
    }

    /// `?? b`, where `b` may have another one.
    fn fallback(&mut self, left: ExprId) -> ExprId {
        let span = self.current.span;
        self.advance();
        if self.at(TokenKind::Equal) {
            let written = self.expressions[left.0 as usize].whole.of(self.scanner.text());
            let help = format!("write `{written} = {written} ?? …`");
            let whole = Span { start: span.start, end: self.current.span.end };
            self.report(whole, "there is no `??=`").help = Some(help);
            return self.missing();
        }
        let right = self.expression(Level::Comparison);
        self.add(ExprKind::Fallback(left, right), span)
    }

    /// `is Type`, starting on the `is`.
    fn type_check(&mut self, value: ExprId) -> ExprId {
        let span = self.current.span;
        let whole = self.expressions[value.0 as usize].whole;
        if self.current.text == Symbol::INSTANCEOF {
            self.report(span, "there is no `instanceof`").help =
                Some("write `is`, as in `value is Type`".into());
        } else if let ExprKind::Unary(UnaryOp::Not, inner) = *self.kind(value)
            // Between brackets it was meant that way.
            && self.expressions[value.0 as usize].span.start == whole.start
        {
            let inner = self.expressions[inner.0 as usize].whole.of(self.scanner.text());
            let help = format!("put brackets around what it should turn round: `!({inner} is …)`");
            self.report(whole, "`!` turns round the value here, not the answer of `is`").help =
                Some(help);
        }
        self.advance();
        let wanted = self.expression(Level::Comparison);
        self.add(ExprKind::Binary(BinaryOp::Is, value, wanted), span)
    }

    /// `? a : b`, where `b` may be another ternary.
    fn ternary(&mut self, condition: ExprId) -> ExprId {
        let span = self.current.span;
        self.advance();
        let before_colon = std::mem::replace(&mut self.before_colon, true);
        let then = self.expression(Level::Lowest);
        self.before_colon = before_colon;
        if !self.expect(TokenKind::Colon) {
            return self.missing();
        }
        self.advance();
        let otherwise = self.expression(Level::Lowest);
        self.add(ExprKind::Ternary { condition, then, otherwise }, span)
    }

    fn unary(&mut self) -> ExprId {
        let token = self.current;
        self.advance();
        if token.kind == TokenKind::Bang {
            let operand = self.expression(Level::Prefix);
            return self.add(ExprKind::Unary(UnaryOp::Not, operand), token.span);
        }
        if self.at(TokenKind::Number)
            && self.current.span.of(self.scanner.text()).replace('_', "") == SMALLEST
            && infix_level(self.next.kind) <= Level::Prefix
        {
            return self.add(ExprKind::Integer(i64::MIN), self.current.span);
        }
        let operand = self.expression(Level::Prefix);
        self.add(ExprKind::Unary(UnaryOp::Negate, operand), token.span)
    }

    /// Reads a function with `async` before it.
    #[inline(never)]
    fn async_function(&mut self) -> ExprId {
        use TokenKind::{Arrow, Function, LeftParen, Name};
        let span = self.current.span;
        match self.next.kind {
            Function => {
                self.advance();
                return self.function_expression(self.current.span, true);
            }
            Name => {
                self.advance();
                if self.next_is(Arrow) {
                    return self.arrow_of_one(span.start, true);
                }
            }
            LeftParen => {
                self.advance();
                let read = self.group(span.start, true);
                if self.after_arrow == Some(read) || self.is_missing(read) {
                    return read;
                }
            }
            _ => {}
        }
        self.report(span, "`async` has to stand before a function").help =
            Some("write `async function name() {…}` or `async () => …`".into());
        self.missing()
    }

    /// Reads `await promise`.
    #[inline(never)]
    fn awaited(&mut self) -> ExprId {
        let span = self.current.span;
        let problem = match self.around.code {
            Code::File | Code::Async => None,
            Code::Function => Some((
                "only an `async` function can `await`".to_owned(),
                "write `async` before the function that this is in",
            )),
            Code::Constructor => Some((
                "a constructor can't `await`".to_owned(),
                "write a `static async` method that waits, and then makes the instance",
            )),
            Code::Accessor => Some((
                "a getter or a setter can't `await`".to_owned(),
                "write an `async` method instead",
            )),
            Code::Value(what) => Some((
                format!("{what} can't `await`"),
                "wait in an `async` function, and hand over what comes of it",
            )),
        };
        if let Some((problem, help)) = problem {
            self.report(span, problem).help = Some(help.into());
        }
        self.advance();
        let promise = self.expression(Level::Prefix);
        self.add(ExprKind::Await(promise), span)
    }

    pub(super) fn number(&mut self) -> ExprId {
        let span = self.current.span;
        let written = span.of(self.scanner.text());
        if let Err(help) = check_number(written) {
            self.report(span, format!("`{written}` is not a valid number")).help =
                Some(help.into());
            return self.missing();
        }
        let digits = &*written.replace('_', "");
        let (value, out_of_range) = if let Some((_, digits, base)) = with_base(digits) {
            (i64::from_str_radix(digits, base).ok().map(ExprKind::Integer), true)
        } else if digits.contains(['.', 'e', 'E']) {
            match digits.parse::<f64>() {
                Ok(value) if value.is_finite() => (Some(ExprKind::Decimal(value)), false),
                Ok(_) => (None, true),
                Err(_) => (None, false),
            }
        } else {
            (digits.parse().ok().map(ExprKind::Integer), true)
        };
        if let Some(value) = value {
            return self.add(value, span);
        }
        self.report(span, format!("`{written}` is not a valid number")).help =
            out_of_range.then(|| {
                format!(
                    "this is outside the range Ghost can hold; the largest whole number is {}",
                    i64::MAX
                )
            });
        self.missing()
    }

    /// Text and interpolations by turns, ending with text.
    fn template(&mut self) -> ExprId {
        let span = self.current.span;
        let mut chunks = vec![self.current.text];
        let mut values = Vec::new();
        while self.at(TokenKind::TemplateText) {
            self.advance();
            values.push(self.expression(Level::Lowest));
            if !matches!(self.next.kind, TokenKind::TemplateText | TokenKind::TemplateEnd) {
                self.expected("the template literal to continue", self.next);
                return self.missing();
            }
            self.advance();
            chunks.push(self.current.text);
        }
        self.add(ExprKind::Template { chunks, values }, span)
    }

    /// Whether `=>` comes after the `)` that closes the current `(`.
    fn is_arrow_ahead(&mut self) -> bool {
        let before_colon = self.before_colon;
        use TokenKind::{
            Arrow, Colon, EndOfFile, LeftBrace, LeftBracket, LeftParen, RightBrace, RightBracket,
            RightParen,
        };
        self.scanner.ahead(|scanner| {
            // The next token is open as well.
            let mut open = 2;
            while open > 0 {
                match scanner.token().kind {
                    LeftParen | LeftBrace | LeftBracket => open += 1,
                    RightParen | RightBrace | RightBracket => open -= 1,
                    EndOfFile => return false,
                    _ => {}
                }
            }
            match scanner.token().kind {
                Colon => !before_colon && is_type_before_arrow(scanner),
                after => after == Arrow,
            }
        })
    }

    /// An expression in brackets, or the parameters of a short function. Which it is
    /// shows after the first name, or with the `=>`.
    fn group(&mut self, start: u32, is_async: bool) -> ExprId {
        use TokenKind::{Arrow, Colon, Comma, Ellipsis, Equal, Name, RightParen};
        let open = self.current.span;
        let is_empty = self.next_is(RightParen);
        let begins =
            is_empty || self.next_is(Ellipsis) || self.next_is_pattern() && self.is_arrow_ahead();
        self.advance();
        let is_typed = self.at(Name) && self.next_is(Colon) && !self.older;
        if begins || is_typed || self.at(Name) && matches!(self.next.kind, Comma | Equal) {
            let reported = self.faults.len();
            let after = self.next;
            let read = self.parameter_list(None);
            let gives = if self.faults.len() > reported { None } else { self.result_type() };
            if self.next_is(Arrow) || self.faults.len() > reported {
                let Some((parameters, rest)) = read else { return self.missing() };
                if self.faults.len() > reported && !self.next_is(Arrow) {
                    return self.missing();
                }
                return self.arrow(start, parameters, rest, gives, is_async);
            }
            if after.kind == Equal {
                self.report_assignment(after.span);
            } else if after.kind == Comma {
                self.expected("`)`", after);
            } else {
                self.expected("`=>`", self.next).help =
                    Some("a function is written `() => …`, and brackets need a value".into());
            }
            return self.missing();
        }
        let before_colon = std::mem::take(&mut self.before_colon);
        let inside = self.expression(Level::Lowest);
        self.before_colon = before_colon;
        if !self.expect(RightParen) {
            return self.missing();
        }
        let mut gives = None;
        if self.next_is(Colon)
            && !(before_colon || self.older)
            && self.scanner.ahead(is_type_before_arrow)
        {
            gives = self.result_type();
        }
        if self.next_is(Arrow) {
            let name = match self.place(inside) {
                Some(Place::Name(name)) => name,
                _ if self.is_missing(inside) => return self.missing(),
                _ => {
                    let span = self.expressions[inside.0 as usize].whole;
                    self.report(span, "a parameter has to be a name");
                    return self.missing();
                }
            };
            return self.arrow(start, vec![Parameter::plain(name)], false, gives, is_async);
        }
        let whole = Span { start: open.start, end: self.current.span.end };
        self.expressions[inside.0 as usize].whole = whole;
        // The brackets end a short function.
        self.after_arrow = None;
        inside
    }

    /// Expressions separated by commas, up to and including the closing bracket.
    /// It starts on the opening one.
    fn items(&mut self, end: TokenKind) -> Option<Vec<ExprId>> {
        let mut items = Vec::new();
        let before_colon = std::mem::take(&mut self.before_colon);
        while !self.next_is(end) {
            self.advance();
            let item = if self.at(TokenKind::Ellipsis) {
                self.spread()
            } else {
                self.expression(Level::Lowest)
            };
            items.push(item);
            if !self.next_is(TokenKind::Comma) {
                break;
            }
            self.advance();
        }
        self.before_colon = before_colon;
        self.expect(end).then_some(items)
    }

    pub(super) fn spread(&mut self) -> ExprId {
        let span = self.current.span;
        self.advance();
        let list = self.expression(Level::Lowest);
        self.add(ExprKind::Spread(list), span)
    }

    fn misplaced_spread(&mut self) -> ExprId {
        let span = self.current.span;
        self.advance();
        let list = self.expression(Level::Prefix);
        if !self.is_missing(list) {
            let message = "`...` can only be used in a call's arguments, a list or a map";
            self.report(span, message);
        }
        self.missing()
    }

    fn map(&mut self) -> ExprId {
        let span = self.current.span;
        let mut entries = Vec::new();
        while !self.next_is(TokenKind::RightBrace) {
            self.advance();
            if self.at(TokenKind::Ellipsis) {
                let entry = (MapKey::Spread, self.spread());
                entries.push(entry);
                if !self.next_is(TokenKind::RightBrace) && !self.expect(TokenKind::Comma) {
                    return self.missing();
                }
                continue;
            }
            let key = self.map_key();
            let ends = matches!(self.next.kind, TokenKind::Comma | TokenKind::RightBrace);
            match key {
                // `{x}` is short for `{x: x}`.
                MapKey::Name(name) if ends && self.at(TokenKind::Name) => {
                    let value = self.add(ExprKind::Name(name.symbol), name.span);
                    entries.push((key, value));
                }
                _ => {
                    if !self.expect(TokenKind::Colon) {
                        return self.missing();
                    }
                    self.advance();
                    let value = self.expression(Level::Lowest);
                    entries.push((key, value));
                }
            }
            if !self.next_is(TokenKind::RightBrace) && !self.expect(TokenKind::Comma) {
                return self.missing();
            }
        }
        self.advance();
        self.add(ExprKind::Map(entries), span)
    }

    fn map_key(&mut self) -> MapKey {
        use TokenKind::{Colon, False, Null, True};
        // A reserved word is as good a key as any other, except for the three
        // that are values in their own right.
        if self.current.kind.is_keyword()
            && !matches!(self.current.kind, True | False | Null)
            && self.next_is(Colon)
        {
            return MapKey::Name(self.name());
        }
        let key = self.expression(Level::Lowest);
        match self.kind(key) {
            ExprKind::Name(symbol) => {
                let symbol = *symbol;
                MapKey::Name(Name { symbol, span: self.expressions[key.0 as usize].span })
            }
            // `{ [kind]: 1 }` has the value of `kind` for a key. It reads like a list, which
            // can't be one.
            ExprKind::List(items) if let [item] = items[..] => match self.kind(item) {
                ExprKind::Spread(_) => MapKey::Value(key),
                _ => MapKey::Value(item),
            },
            _ => MapKey::Value(key),
        }
    }

    fn index(&mut self, object: ExprId) -> ExprId {
        let span = self.current.span;
        self.advance();
        let index = self.expression(Level::Lowest);
        if !self.expect(TokenKind::RightBracket) {
            return self.missing();
        }
        self.add(ExprKind::Index { object, index }, span)
    }

    /// Reads what follows a `.`: a method if it is called and may be, a property
    /// otherwise.
    fn member(&mut self, object: ExprId, callable: bool) -> ExprId {
        let dot = self.current.span;
        self.advance();

        if self.at(TokenKind::New) {
            let class = match *self.kind(object) {
                ExprKind::Name(symbol) => self.text(symbol),
                _ => "Class".to_string(),
            };
            self.report(self.current.span, "`new` is not a method").help =
                Some(format!("construct instances with `new {class}()`"));
            return self.missing();
        }

        if !self.at(TokenKind::Name) && !self.current.kind.is_keyword() {
            self.unnamed_member(dot);
            return self.missing();
        }

        let name = self.name();
        if callable && self.next_is(TokenKind::LeftParen) {
            self.advance();
            let Some(arguments) = self.items(TokenKind::RightParen) else { return self.missing() };
            return self.add(ExprKind::Method { object, name, arguments }, dot);
        }
        self.add(ExprKind::Property { object, name }, dot)
    }

    /// Reads past something that is no name, so that it is reported once.
    fn unnamed_member(&mut self, dot: Span) {
        let reported = self.faults.len();
        let called = self.next_is(TokenKind::LeftParen);
        self.expression(Level::Member);
        if self.faults.len() == reported {
            let problem = if called {
                "a method call needs a method name"
            } else {
                "a property has to be named"
            };
            self.report(dot, problem);
        }
    }

    /// `new a.b.Class(1)`. The first call belongs to the class, and whatever is
    /// chained after it applies to the instance.
    fn new_instance(&mut self) -> ExprId {
        let span = self.current.span;
        self.advance();
        let Some(mut class) = self.prefix() else { return self.missing() };
        loop {
            match self.next.kind {
                TokenKind::Dot => {
                    self.advance();
                    class = self.member(class, false);
                }
                TokenKind::LeftBracket if !self.next_begins_something_new() => {
                    self.advance();
                    class = self.index(class);
                }
                _ => break,
            }
        }
        let called = self.next_is(TokenKind::LeftParen) && !self.next_begins_something_new();
        let arguments = if called {
            self.advance();
            let Some(arguments) = self.items(TokenKind::RightParen) else { return self.missing() };
            arguments
        } else {
            Vec::new()
        };
        self.add(ExprKind::New { class, arguments }, span)
    }
}

/// What a number begins with that is written in another base, its digits, and the base.
fn with_base(number: &str) -> Option<(&str, &str, u32)> {
    let (prefix, digits) = number.split_at_checked(2)?;
    match prefix {
        "0b" | "0B" => Some((prefix, digits, 2)),
        "0x" | "0X" => Some((prefix, digits, 16)),
        _ => None,
    }
}

/// Whether all in a number is where it may be, or what would help if not.
fn check_number(number: &str) -> Result<(), &'static str> {
    let (_, digits, base) = with_base(number).unwrap_or(("", number, 10));
    if base != 10 && !digits.chars().all(|c| c.is_digit(base) || c == '_') || digits.is_empty() {
        return Err(match base {
            2 => "after `0b` come the digits 0 and 1, as in `0b1101`",
            _ => "after `0x` come the digits 0 to 9 and a to f, as in `0xff`",
        });
    }
    let is_digit = |byte: Option<&u8>| byte.is_some_and(|byte| char::from(*byte).is_digit(base));
    let bytes = digits.as_bytes();
    let is_between = |at: usize| {
        is_digit(at.checked_sub(1).and_then(|at| bytes.get(at))) && is_digit(bytes.get(at + 1))
    };
    match digits.match_indices('_').all(|(at, _)| is_between(at)) {
        true => Ok(()),
        false => Err("a `_` can only stand between two digits, as in `1_000`"),
    }
}
