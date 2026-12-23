//! Tokens to a syntax tree.
//!
//! The parser reports every mistake it finds rather than only the first. A
//! function that could not read what it was asked for reports why and answers
//! [`ExprKind::Missing`], and its caller carries on. A tree is only handed back
//! when nothing was reported, so no `Missing` ever leaves this module.

mod control;
mod declaration;
mod expression;
mod import;

use crate::fault::{Fault, Kind};
use crate::names::{Names, Symbol};
use crate::scanner::Scanner;
use crate::source::{Position, SourceId, Sources, Span};
use crate::token::{Token, TokenKind};
use crate::tree::{
    BinaryOp, Block, Expr, ExprId, ExprKind, MapKey, Name, Place, Stmt, Target, Tree,
};
pub(crate) use declaration::clash_help;
use expression::Level;
pub(crate) use import::scheme;

/// How deeply expressions and blocks may nest. Each level uses the native
/// stack, and a host may run Ghost on a thread with as little as 1 MB.
pub const MAX_NESTING: usize = 200;

/// Reads a source, answering its tree or everything wrong with it in the order
/// a reader would come across it.
pub fn parse(sources: &Sources, source: SourceId, names: &mut Names) -> Result<Tree, Vec<Fault>> {
    let mut parser = Parser::new(Scanner::new(sources, source, names));
    let body = parser.program();

    let mut faults = parser.scanner.faults().to_vec();
    parser.faults.truncate(parser.gave_up_after.unwrap_or(usize::MAX));
    faults.append(&mut parser.faults);
    faults.sort_by_key(|fault| fault.position.map(|position| position.span.start));
    // Anything else wrong with one place is a consequence of the first.
    faults.dedup_by_key(|fault| fault.position.map(|position| position.span.start));

    if faults.is_empty() {
        debug_assert!(
            !parser.expressions.iter().any(|e| matches!(e.kind, ExprKind::Missing)),
            "something could not be read and nobody said so"
        );
        let Parser { expressions, exports, stars, .. } = parser;
        Ok(Tree { source, body, exports, stars, expressions })
    } else {
        Err(faults)
    }
}

struct Parser<'a> {
    scanner: Scanner<'a>,
    current: Token,
    next: Token,
    expressions: Vec<Expr>,
    faults: Vec<Fault>,
    exports: Vec<(Name, Name)>,
    stars: Vec<Symbol>,
    /// How many expressions and blocks are open.
    depth: usize,
    /// How many blocks are open, function bodies included.
    blocks: usize,
    /// How many loops are open in the function being read.
    loops: usize,
    /// How many class and trait bodies are open.
    bodies: usize,
    /// Set once nesting went too deep, to how many faults there were by then.
    /// Everything after that is a consequence.
    gave_up_after: Option<usize>,
}

impl<'a> Parser<'a> {
    fn new(mut scanner: Scanner<'a>) -> Self {
        let current = scanner.token();
        let next = scanner.token();
        Parser {
            scanner,
            current,
            next,
            expressions: Vec::new(),
            faults: Vec::new(),
            exports: Vec::new(),
            stars: Vec::new(),
            depth: 0,
            blocks: 0,
            loops: 0,
            bodies: 0,
            gave_up_after: None,
        }
    }

    // Moving through the tokens

    fn advance(&mut self) {
        self.current = self.next;
        self.next = if self.gave_up_after.is_some() {
            Token { kind: TokenKind::EndOfFile, ..self.next }
        } else {
            self.scanner.token()
        };
    }

    fn at(&self, kind: TokenKind) -> bool {
        self.current.kind == kind
    }

    fn next_is(&self, kind: TokenKind) -> bool {
        self.next.kind == kind
    }

    /// Steps onto the next token if it is the one wanted, and reports it if not.
    fn expect(&mut self, kind: TokenKind) -> bool {
        if self.next_is(kind) {
            self.advance();
            return true;
        }
        self.expected(&kind.describe(), self.next);
        false
    }

    /// Reports a token that is not what had to come there.
    fn expected(&mut self, what: &str, found: Token) -> &mut Fault {
        let found_text = self.describe(found);
        self.report(found.span, format!("expected {what}, found {found_text}"))
    }

    fn report(&mut self, span: Span, message: impl Into<String>) -> &mut Fault {
        let position = Position { source: self.scanner.source(), span };
        self.faults.push(Fault::at(Kind::Syntax, position, message));
        self.faults.last_mut().expect("one was just added")
    }

    /// Names a token by quoting what was written.
    fn describe(&mut self, token: Token) -> String {
        use TokenKind::{EndOfFile, String, TemplateEnd, TemplateText};
        let written = match token.kind {
            EndOfFile => "",
            String | TemplateText | TemplateEnd => self.scanner.names().text(token.text),
            _ => token.span.of(self.scanner.text()),
        };
        // An empty string has nothing to quote, and one over several lines would
        // break the message up.
        if written.is_empty() || written.contains('\n') {
            token.kind.describe()
        } else {
            format!("`{written}`")
        }
    }

    /// Counts a level of nesting, answering false once there are too many. Every
    /// call has to be matched by one to `leave`.
    fn enter(&mut self) -> bool {
        self.depth += 1;
        if self.depth <= MAX_NESTING {
            return true;
        }
        if self.gave_up_after.is_none() {
            self.report(self.current.span, "this is nested too deeply").help = Some(format!(
                "Ghost reads up to {MAX_NESTING} levels; move some into a function or variable"
            ));
            self.gave_up_after = Some(self.faults.len());
            self.next.kind = TokenKind::EndOfFile;
            self.current.kind = TokenKind::EndOfFile;
        }
        false
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    // Building the tree

    fn add(&mut self, kind: ExprKind, span: Span) -> ExprId {
        self.expressions.push(Expr { kind, span });
        ExprId(self.expressions.len() as u32 - 1)
    }

    fn missing(&mut self) -> ExprId {
        self.add(ExprKind::Missing, self.current.span)
    }

    fn kind(&self, id: ExprId) -> &ExprKind {
        &self.expressions[id.0 as usize].kind
    }

    fn is_missing(&self, id: ExprId) -> bool {
        matches!(self.kind(id), ExprKind::Missing)
    }

    /// The current token as a name. A reserved word works too, where it cannot
    /// mean anything else.
    fn name(&mut self) -> Name {
        let Token { kind, span, text } = self.current;
        let symbol = if kind == TokenKind::Name {
            text
        } else {
            let written = span.of(self.scanner.text());
            self.scanner.names().intern(written)
        };
        Name { symbol, span }
    }

    fn text(&mut self, symbol: Symbol) -> String {
        self.scanner.names().text(symbol).to_string()
    }

    // Statements

    fn program(&mut self) -> Block {
        let mut block = Block::default();
        while !self.at(TokenKind::EndOfFile) {
            let reported = self.faults.len();
            let statement = self.statement();
            block.statements.push(statement);
            if self.faults.len() > reported {
                self.synchronize();
            } else {
                self.advance();
            }
        }
        block
    }

    /// Skips to something that can begin a statement, so that one mistake is
    /// not reported as a dozen.
    fn synchronize(&mut self) {
        use TokenKind::*;
        while !self.at(EndOfFile) {
            let found = self.at(Semicolon)
                || matches!(
                    self.next.kind,
                    Class | Function | For | If | Return | Switch | Trait | While | Import | Use
                );
            self.advance();
            if found {
                return;
            }
        }
    }

    /// Reads the statements between braces, starting on the `{` and stopping on
    /// the `}`.
    fn block(&mut self) -> Block {
        let open = self.current.span;
        let mut block = Block::default();
        self.blocks += 1;
        if self.enter() {
            self.advance();
            while !self.at(TokenKind::RightBrace) && !self.at(TokenKind::EndOfFile) {
                let statement = self.statement();
                block.statements.push(statement);
                self.advance();
            }
            if self.at(TokenKind::EndOfFile) {
                self.report_unclosed(open);
            }
        }
        self.leave();
        self.blocks -= 1;
        block
    }

    /// Reports a `{` that nothing closed, unless something inside it was already
    /// wrong. That is the likelier reason, and may have swallowed the `}`.
    fn report_unclosed(&mut self, open: Span) {
        let inside = |fault: &Fault| fault.position.is_some_and(|at| at.span.start > open.start);
        if !self.faults.iter().chain(self.scanner.faults()).any(inside) {
            self.report(open, "this `{` is never closed").help = Some("add the missing `}`".into());
        }
    }

    /// Reads a statement and the `;` after it, if there is one.
    fn statement(&mut self) -> Stmt {
        let statement = if self.at(TokenKind::Return) {
            self.return_statement()
        } else if self.at_export() {
            self.export()
        } else {
            self.assignment_or_expression()
        };
        if self.next_is(TokenKind::Semicolon) {
            self.advance();
        }
        statement
    }

    fn return_statement(&mut self) -> Stmt {
        use TokenKind::{EndOfFile, RightBrace, Semicolon};
        let span = self.current.span;
        let value = if matches!(self.next.kind, Semicolon | RightBrace | EndOfFile) {
            None
        } else {
            self.advance();
            Some(self.expression(Level::Lowest))
        };
        Stmt::Return { value, span }
    }

    /// Assignment is a statement and not an expression, so `=` and its relatives
    /// are looked for here and nowhere else.
    fn assignment_or_expression(&mut self) -> Stmt {
        let literal = matches!(self.current.kind, TokenKind::LeftBracket | TokenKind::LeftBrace);
        let left = self.expression(Level::Lowest);

        if self.next_is(TokenKind::Equal) {
            let Some(target) = self.target(left, literal) else { return Stmt::Expression(left) };
            self.advance();
            let span = self.current.span;
            self.advance();
            return Stmt::Assign { target, value: self.expression(Level::Lowest), span };
        }

        let operator = match self.next.kind {
            TokenKind::PlusEqual => BinaryOp::Add,
            TokenKind::MinusEqual => BinaryOp::Subtract,
            TokenKind::StarEqual => BinaryOp::Multiply,
            TokenKind::SlashEqual => BinaryOp::Divide,
            TokenKind::PercentEqual => BinaryOp::Remainder,
            _ => return Stmt::Expression(left),
        };
        let Some(target) = self.place(left) else {
            if !self.is_missing(left) {
                self.advance();
                self.report_not_a_place();
            }
            return Stmt::Expression(left);
        };
        self.advance();
        let span = self.current.span;
        self.advance();
        Stmt::Compound { target, operator, value: self.expression(Level::Lowest), span }
    }

    /// Reports the current operator for changing something that cannot change.
    fn report_not_a_place(&mut self) {
        let Token { kind, span, .. } = self.current;
        self.report(span, format!("cannot assign to this expression with {}", kind.describe()))
            .help =
            Some("only a variable, a list or map entry, or a property can be assigned to".into());
    }

    fn place(&self, id: ExprId) -> Option<Place> {
        let Expr { kind, span } = &self.expressions[id.0 as usize];
        Some(match *kind {
            ExprKind::Name(symbol) => Place::Name(Name { symbol, span: *span }),
            ExprKind::Property { object, name } => Place::Property { object, name, span: *span },
            ExprKind::Index { object, index } => Place::Index { object, index, span: *span },
            _ => return None,
        })
    }

    /// What an expression means on the left of `=`. A pattern reads exactly like
    /// a list or map literal, so it has been read as one.
    fn target(&mut self, id: ExprId, literal: bool) -> Option<Target> {
        if let Some(place) = self.place(id) {
            return Some(Target::Place(place));
        }
        if !literal {
            return None;
        }
        let Expr { kind, span } = self.expressions[id.0 as usize].clone();
        let plain = |parser: &Self, id| match parser.place(id) {
            Some(Place::Name(name)) => Some(name),
            _ => None,
        };
        let problem = match kind {
            ExprKind::List(items) => {
                let names: Option<_> = items.into_iter().map(|item| plain(self, item)).collect();
                if let Some(names) = names {
                    return Some(Target::List { names, span });
                }
                "a list pattern can only bind plain names, not a full expression"
            }
            ExprKind::Map(entries) => {
                let mut names = Vec::new();
                let problem = entries.into_iter().find_map(|(key, value)| {
                    let MapKey::Name(key) = key else {
                        return Some(
                            "a map pattern can only bind from a plain name, not a computed key",
                        );
                    };
                    let Some(value) = plain(self, value) else {
                        return Some(
                            "a map pattern can only bind to a plain name, not a full expression",
                        );
                    };
                    names.push((key, value));
                    None
                });
                match problem {
                    None => return Some(Target::Map { names, span }),
                    Some(problem) => problem,
                }
            }
            _ => return None,
        };
        self.report(span, problem);
        None
    }
}
