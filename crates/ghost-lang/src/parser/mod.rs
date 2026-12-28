//! Tokens to a syntax tree.
//!
//! The parser reports every mistake it finds rather than only the first. A
//! function that could not read what it was asked for reports why and answers
//! [`ExprKind::Missing`], and its caller carries on. A tree is only handed back
//! when nothing was reported, so no `Missing` ever leaves this module but by
//! `parse_what_there_is`.

mod control;
mod declaration;
mod expression;
mod import;
mod tag;
mod types;

use crate::fault::{Fault, Kind};
use crate::names::{Names, Symbol};
use crate::scanner::Scanner;
use crate::source::{Position, SourceId, Sources, Span};
use crate::token::{Token, TokenKind};
use crate::tree::{
    BinaryOp, Block, Expr, ExprId, ExprKind, Item, MapKey, Name, Place, Sort, Stmt, Target, Tree,
};
pub(crate) use declaration::clash_help;
use expression::Level;
pub(crate) use import::{is_package, scheme};

/// How deeply expressions and blocks may nest. Each level uses the native
/// stack, and a host may run Ghost on a thread with as little as 1 MB.
pub const MAX_NESTING: usize = 200;

/// Reads a source, answering its tree or everything wrong with it in the order
/// a reader would come across it.
pub fn parse(sources: &Sources, source: SourceId, names: &mut Names) -> Result<Tree, Vec<Fault>> {
    read(Parser::new(Scanner::new(sources, source, names))).map(|read| read.0)
}

/// Reads as much of a source as makes sense. What does not is [`ExprKind::Missing`] or left
/// out, and nobody hears of it.
pub(crate) fn parse_what_there_is(sources: &Sources, source: SourceId, names: &mut Names) -> Tree {
    let mut parser = Parser::new(Scanner::new(sources, source, names));
    let body = parser.program();
    let Parser { expressions, exports, stars, .. } = parser;
    Tree { source, body, exports, stars, expressions }
}

/// How a program is written, where the tree does not say. The first of these are for
/// `ghost convert`, the last for `ghost fmt`.
#[derive(Default)]
pub(crate) struct Notes {
    /// Where each `;` that was left out belongs.
    pub semicolons: Vec<u32>,
    /// Where a loop names a variable without a `let`.
    pub loops: Vec<u32>,
    /// Where a method has a `function` in front of it.
    pub functions: Vec<Span>,
    /// The names of an import that have no braces around them.
    pub imported: Vec<Span>,
    /// Where each statement of the file itself begins.
    pub starts: Vec<u32>,
    /// Where a `;` was left out after the answer of a block, as in `{ x * 2 }`.
    pub answers: Vec<u32>,
    /// Where each `;` is that ends nothing, as in `if (a) { };`.
    pub idle: Vec<u32>,
    /// Where each `}` is that comes right after the last case of an enum.
    pub cases: Vec<u32>,
    /// Where each case of an enum begins.
    pub case_names: Vec<u32>,
    /// Where each statement and each member begins, and each case on a line of its own, in no
    /// order.
    pub statements: Vec<u32>,
    /// Where each statement begins that is a body without braces, as in `if (a) b();`.
    pub bodies: Vec<u32>,
    /// Where each `{` is that such things stand in.
    pub blocks: Vec<u32>,
    /// All of each function that gets a name, class, trait, interface, enum and method.
    pub declared: Vec<Span>,
    /// Where each `?` is that belongs to a type.
    pub nullable: Vec<u32>,
    /// Where each `<` and `>` is that belongs to a type.
    pub angles: Vec<u32>,
    /// Where a text of a program from before 1.0 has a `\u` that begins no escape.
    pub escapes: Vec<u32>,
}

/// Reads a source, and notes how it is written.
pub(crate) fn parse_noting(
    sources: &Sources,
    source: SourceId,
    names: &mut Names,
) -> Result<(Tree, Notes), Vec<Fault>> {
    read(Parser::new(Scanner::new(sources, source, names)))
}

/// Reads a program from before 1.0, which made its variables by assigning to them
/// and could leave out every `;`.
pub(crate) fn parse_older(
    sources: &Sources,
    source: SourceId,
    names: &mut Names,
) -> Result<(Tree, Notes), Vec<Fault>> {
    let mut scanner = Scanner::new(sources, source, names);
    scanner.older = Some(Vec::new());
    read(Parser { older: true, ..Parser::new(scanner) })
}

fn read(mut parser: Parser<'_>) -> Result<(Tree, Notes), Vec<Fault>> {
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
        let source = parser.scanner.source();
        let Parser { scanner, expressions, exports, stars, mut notes, .. } = parser;
        notes.escapes = scanner.older.unwrap_or_default();
        notes.escapes.sort_unstable();
        // What was looked at twice.
        notes.escapes.dedup();
        Ok((Tree { source, body, exports, stars, expressions }, notes))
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
    /// The names that the constructor being read assigns to as `this.name = …`.
    assigned: Option<Vec<Name>>,
    /// Set once nesting went too deep, to how many faults there were by then.
    /// Everything after that is a consequence.
    gave_up_after: Option<usize>,
    /// Whether this is a program from before 1.0.
    older: bool,
    notes: Notes,
    /// The short function that was read last.
    after_arrow: Option<ExprId>,
    /// How many faults there were when a statement was last given up.
    recovered: usize,
    /// Whether what is read next is a statement of its own, so that nothing gets its
    /// value.
    is_statement: bool,
    /// Whether the block being read gives something its value.
    gives_value: bool,
    /// Whether the body being read can be one statement without braces.
    may_be_bare: bool,
    /// How many missing `;` were reported.
    unended_count: usize,
    /// Whether a `:` has to come after the expression being read.
    before_colon: bool,
    /// The function being read, or whatever else can't wait.
    around: Around,
}

/// What the code being read belongs to, which decides whether it can use `await` and
/// `yield`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Code {
    #[default]
    File,
    Function,
    Async,
    Constructor,
    /// A getter or a setter.
    Accessor,
    /// A value that is worked out when something is made or called.
    Value(&'static str),
}

/// What is known so far about the function being read.
#[derive(Clone, Copy, Default)]
struct Around {
    code: Code,
    /// Whether it has a `yield`.
    yields: bool,
    /// The first `return` with a value in it.
    returns: Option<Span>,
}

/// How many missing `;` are reported. A program without any has one mistake, not
/// hundreds.
const UNENDED: usize = 3;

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
            assigned: None,
            gave_up_after: None,
            older: false,
            notes: Notes::default(),
            after_arrow: None,
            recovered: 0,
            is_statement: false,
            gives_value: false,
            may_be_bare: false,
            unended_count: 0,
            before_colon: false,
            around: Around::default(),
        }
    }

    /// Reads something that is code of its own, and answers what was found in it.
    fn code<T>(&mut self, code: Code, read: impl FnOnce(&mut Self) -> T) -> (T, Around) {
        let outside = std::mem::replace(&mut self.around, Around { code, ..Around::default() });
        let read = read(self);
        (read, std::mem::replace(&mut self.around, outside))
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

    /// Whether the next token is the first on its line.
    fn next_starts_a_line(&self) -> bool {
        let between = self.current.span.end as usize..self.next.span.start as usize;
        self.scanner.text().get(between).is_some_and(|between| between.contains('\n'))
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

    /// Files an expression that ends with the current token.
    fn add(&mut self, kind: ExprKind, span: Span) -> ExprId {
        let first = match kind {
            ExprKind::Binary(_, first, _)
            | ExprKind::Logical(_, first, _)
            | ExprKind::Fallback(first, _)
            | ExprKind::Maybe(first)
            | ExprKind::Ternary { condition: first, .. }
            | ExprKind::Call { callee: first, .. }
            | ExprKind::Method { object: first, .. }
            | ExprKind::Property { object: first, .. }
            | ExprKind::Index { object: first, .. }
            | ExprKind::Step {
                target: Place::Property { object: first, .. } | Place::Index { object: first, .. },
                ..
            } => self.expressions[first.0 as usize].whole,
            ExprKind::Step { target: Place::Name(name), .. } => name.span,
            _ => span,
        };
        let whole = Span { start: first.start, end: self.current.span.end.max(span.end) };
        self.expressions.push(Expr { kind, span, whole });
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
            self.notes.starts.push(self.current.span.start);
            self.next_statement(&mut block, false);
        }
        block.span.end = self.current.span.end;
        block
    }

    /// Reads a statement and its `;`, stopping on what follows.
    fn next_statement(&mut self, block: &mut Block, in_block: bool) {
        let reported = self.faults.len();
        let start = self.current.span.start;
        self.notes.statements.push(start);
        let statement = self.statement();
        let declared = match &statement {
            Stmt::Expression(id) => Some(*id),
            Stmt::Declare { value, .. } => {
                value.filter(|value| matches!(self.kind(*value), ExprKind::Function(_)))
            }
            _ => None,
        };
        if declared.is_some_and(|id| {
            matches!(
                self.kind(id),
                ExprKind::Function(_)
                    | ExprKind::Class(_)
                    | ExprKind::Trait(_)
                    | ExprKind::Interface(_)
                    | ExprKind::Enum(_)
                    | ExprKind::Type(_)
            )
        }) {
            self.notes.declared.push(Span { start, end: self.current.span.end });
        }
        if self.faults.len() == reported {
            self.end_statement(&statement);
        }
        block.statements.push(statement);
        // What went wrong inside its block has been dealt with there.
        if self.faults.len() > reported.max(self.recovered) {
            self.synchronize(in_block);
            self.recovered = self.faults.len();
            return;
        }
        if self.faults.len() > reported && self.next_is(TokenKind::Semicolon) {
            self.advance();
        }
        self.advance();
    }

    /// Skips to something that can begin a statement, so that one mistake is
    /// not reported as a dozen. In a block, its `}` is as good.
    fn synchronize(&mut self, in_block: bool) {
        use TokenKind::*;
        let mut open = 0;
        while !self.at(EndOfFile) {
            let found = match self.current.kind {
                LeftBrace => {
                    open += 1;
                    false
                }
                RightBrace if open == 0 && in_block => return,
                RightBrace if open <= 1 => {
                    let was_open = open == 1;
                    open = 0;
                    was_open && self.next_starts_a_line()
                }
                RightBrace => {
                    open -= 1;
                    false
                }
                Semicolon => open == 0,
                _ => false,
            };
            let found = found
                || open == 0
                    && matches!(
                        self.next.kind,
                        Assert
                            | Async
                            | Class
                            | Const
                            | Export
                            | Function
                            | For
                            | If
                            | Import
                            | Let
                            | Return
                            | Switch
                            | Throw
                            | Trait
                            | Try
                            | Use
                            | While
                            | Yield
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
        let mut block = Block { span: open, ..Block::default() };
        let before_colon = std::mem::take(&mut self.before_colon);
        self.notes.blocks.push(open.start);
        self.blocks += 1;
        if self.enter() {
            self.advance();
            while !self.at(TokenKind::RightBrace) && !self.at(TokenKind::EndOfFile) {
                self.next_statement(&mut block, true);
            }
            if self.at(TokenKind::EndOfFile) {
                self.report_unclosed(open);
            }
        }
        block.span.end = self.current.span.end;
        self.leave();
        self.blocks -= 1;
        self.before_colon = before_colon;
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

    /// Reads a statement, stopping before its `;`.
    fn statement(&mut self) -> Stmt {
        self.check_misplaced_word();
        match self.current.kind {
            TokenKind::Return => self.return_statement(),
            TokenKind::Yield => self.yield_statement(),
            TokenKind::Assert => self.assertion(),
            TokenKind::Let | TokenKind::Const => self.declaration(),
            TokenKind::Export => self.export(),
            _ if self.at_block_statement() => {
                self.is_statement = true;
                let read = self.prefix();
                Stmt::Expression(read.unwrap_or_else(|| self.missing()))
            }
            _ => self.assignment_or_expression(),
        }
    }

    /// Whether a statement begins here that ends with its block, so that nothing
    /// after it can belong to it.
    fn at_block_statement(&self) -> bool {
        use TokenKind::{Async, For, Function, If, Name, Switch, Try, While};
        match self.current.kind {
            If | While | For | Switch | Try => !self.older,
            Function => !self.older && self.next_is(Name),
            Async => !self.older && self.next_is(Function),
            _ => !self.older && self.sort_here().is_some_and(|sort| sort != Sort::Type),
        }
    }

    /// Takes the `;` after a statement, or reports that there is none.
    pub(super) fn end_statement(&mut self, statement: &Stmt) {
        if self.at(TokenKind::Semicolon) && self.ends_with_block(statement) {
            // It ended with that of a body without braces.
            return;
        }
        let ends_with_block = self.at(TokenKind::RightBrace) && self.ends_with_block(statement);
        if self.next_is(TokenKind::Semicolon) {
            self.advance();
            if ends_with_block {
                self.notes.idle.push(self.current.span.start);
            }
            return;
        }
        if self.at(TokenKind::Semicolon) || self.ends_with_block(statement) {
            return;
        }
        let closes = self.next_is(TokenKind::RightBrace);
        if self.older || closes || self.next_is(TokenKind::EndOfFile) {
            // `{ x * 2 }` is as good without one.
            let is_answer = matches!(statement, Stmt::Expression(id) if self.gives_value
            || !matches!(
                    self.kind(*id),
                    ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::Await(_)
                ));
            let is_bare = is_answer && closes && !self.next_starts_a_line();
            let notes = &mut self.notes;
            let place = if is_bare { &mut notes.answers } else { &mut notes.semicolons };
            place.push(self.current.span.end);
        } else {
            self.need_semicolon();
        }
    }

    fn ends_with_block(&self, statement: &Stmt) -> bool {
        let Stmt::Expression(id) = statement else { return false };
        match self.kind(*id) {
            ExprKind::If { .. }
            | ExprKind::While { .. }
            | ExprKind::For(_)
            | ExprKind::ForIn(_)
            | ExprKind::Switch { .. }
            | ExprKind::Try(_)
            | ExprKind::Class(_)
            | ExprKind::Trait(_)
            | ExprKind::Interface(_)
            | ExprKind::Enum(_) => true,
            ExprKind::Function(function) => function.name.is_some(),
            _ => false,
        }
    }

    /// Reports that the current token should be followed by a `;`.
    fn need_semicolon(&mut self) {
        let is_assignment = self.next_is(TokenKind::Equal) || self.compound().is_some();
        if is_assignment {
            self.report_assignment(self.next.span);
            return;
        }
        self.unended_count += 1;
        if self.unended_count <= UNENDED {
            let end = self.current.span.end as usize;
            let after = self.scanner.text()[end..].chars().next().map_or(0, char::len_utf8);
            self.report(Span::new(end, end + after), "this statement has to end with `;`");
        }
        if self.next_starts_a_line() {
            // Nothing else is wrong: what follows is read as it stands.
            self.recovered = self.faults.len();
        }
    }

    /// Reports a `=` where only an expression can be.
    fn report_assignment(&mut self, span: Span) {
        let help = "an assignment has no value: give it a statement of its own";
        self.report(span, "an assignment can't be part of an expression").help = Some(help.into());
    }

    /// Reads `let` or `const` and what it makes.
    fn declaration(&mut self) -> Stmt {
        let word = self.current;
        let constant = word.kind == TokenKind::Const;
        let nothing = |parser: &mut Self| Stmt::Expression(parser.missing());
        let target = if matches!(self.next.kind, TokenKind::LeftBracket | TokenKind::LeftBrace) {
            self.advance();
            match self.pattern() {
                Some(target) => target,
                None => return nothing(self),
            }
        } else {
            match self.new_name() {
                Some(name) => Target::Place(Place::Name(name)),
                None => return nothing(self),
            }
        };
        let reported = self.faults.len();
        let wanted = self.type_of_variable();
        if self.faults.len() > reported {
            // What there is of the type, an editor asks about.
            return match wanted {
                Some(_) => Stmt::Declare { target, value: None, constant, wanted },
                None => nothing(self),
            };
        }
        if self.next_is(TokenKind::Equal) {
            self.advance();
            self.advance();
            let value = Some(self.expression(Level::Lowest));
            return Stmt::Declare { target, value, constant, wanted };
        }
        let why = match target {
            Target::Place(ref place) if !constant => {
                if let (Place::Name(name), Some(wanted)) = (place, &wanted) {
                    self.check_first_value(*name, wanted);
                }
                return Stmt::Declare { target, value: None, constant, wanted };
            }
            Target::Place(_) => "a `const` needs its value where it is made",
            _ => "a pattern needs something to take apart",
        };
        self.report(word.span, why).help = Some("write `= value` after it".into());
        nothing(self)
    }

    /// Reads names between brackets to take a value apart into, stopping on the closing
    /// one. Those an assignment has are read as a literal: see [`Parser::target`].
    #[inline(never)]
    fn pattern(&mut self) -> Option<Target> {
        use TokenKind::{Colon, Comma, Ellipsis, Equal, LeftBrace, Name, RightBrace, RightBracket};
        let open = self.current.span;
        let is_map = self.at(LeftBrace);
        let (sort, close) = if is_map { ("map", RightBrace) } else { ("list", RightBracket) };
        let (mut items, mut rest) = (Vec::new(), None);
        self.advance();
        while !self.at(close) {
            if self.at(Ellipsis) {
                rest = Some(self.rest(sort, close)?);
                break;
            }
            let is_key =
                is_map && self.next_is(Colon) && (self.at(Name) || self.current.kind.is_keyword());
            if self.current.kind.is_keyword() && !is_key {
                self.report_reserved("a name");
                return None;
            } else if !self.at(Name) && !is_key {
                self.report_not_a_name(sort);
                return None;
            }
            let key = self.name();
            let mut name = key;
            if is_key {
                self.advance();
                self.advance();
                if !self.at(Name) {
                    self.report_not_a_name(sort);
                    return None;
                }
                name = self.name();
            }
            let mut default = None;
            if self.next_is(Equal) {
                self.advance();
                self.advance();
                default = Some(self.expression(Level::Lowest));
            }
            items.push((key, Item { name, default }));
            self.advance();
            if self.at(Comma) {
                self.advance();
            } else if !self.at(close) {
                let is_more = default.is_none()
                    && matches!(self.current.kind, TokenKind::Dot | TokenKind::LeftBracket);
                if is_more {
                    self.report_not_a_name(sort);
                } else {
                    self.expected(&format!("`,` or {}", close.describe()), self.current);
                }
                return None;
            }
        }
        Some(if is_map {
            Target::Map { items, rest, span: open }
        } else {
            let items = items.into_iter().map(|item| item.1).collect();
            Target::List { items, rest, span: open }
        })
    }

    /// Reads the `...rest` that a pattern ends with, up to what closes it.
    fn rest(&mut self, sort: &str, close: TokenKind) -> Option<Name> {
        let dots = self.current.span;
        self.advance();
        if self.current.kind.is_keyword() {
            self.report_reserved("a name");
            return None;
        } else if !self.at(TokenKind::Name) {
            self.report_not_a_name(sort);
            return None;
        }
        let name = self.name();
        self.advance();
        if self.at(TokenKind::Equal) {
            let help = "what is left over is empty if there is nothing, never null";
            self.report(self.current.span, "`...` can't have a default").help = Some(help.into());
            return None;
        }
        if self.at(TokenKind::Comma) && self.next_is(close) {
            self.advance();
        }
        if !self.at(close) {
            if self.at(TokenKind::Comma) {
                self.report_rest_first(dots, sort);
            } else {
                self.expected(&close.describe(), self.current);
            }
            return None;
        }
        Some(name)
    }

    fn report_rest_first(&mut self, dots: Span, sort: &str) {
        self.report(dots, format!("`...` has to be the last in a {sort} pattern"));
    }

    /// Reports the current token for being no name in a pattern.
    fn report_not_a_name(&mut self, sort: &str) {
        if self.at(TokenKind::EndOfFile) {
            self.expected("a name", self.current);
            return;
        }
        self.report(self.current.span, format!("a {sort} pattern can only have plain names"));
    }

    /// Whether the next token begins a pattern, where a name could be as well.
    fn next_is_pattern(&self) -> bool {
        matches!(self.next.kind, TokenKind::LeftBrace | TokenKind::LeftBracket) && !self.older
    }

    fn return_statement(&mut self) -> Stmt {
        use TokenKind::{EndOfFile, RightBrace, Semicolon};
        let span = self.current.span;
        let value = if matches!(self.next.kind, Semicolon | RightBrace | EndOfFile) {
            None
        } else {
            self.around.returns = self.around.returns.or(Some(span));
            self.advance();
            let value = self.expression(Level::Lowest);
            self.check_brackets(value, "return (");
            Some(value)
        };
        Stmt::Return { value, span }
    }

    fn yield_statement(&mut self) -> Stmt {
        use TokenKind::{EndOfFile, RightBrace, Semicolon};
        let span = self.current.span;
        let problem = match self.around.code {
            Code::Function => {
                self.around.yields = true;
                None
            }
            Code::File => Some(("only a function can `yield`", "a loop then takes its values")),
            Code::Async => Some((
                "an `async` function can't `yield`",
                "give back a list, or call a function with each value",
            )),
            Code::Constructor => Some(("a constructor can't `yield`", "a method can")),
            Code::Accessor => Some(("a getter or a setter can't `yield`", "a method can")),
            // In a loop or an `if`, which can stand where a value does.
            Code::Value(what) => {
                let help = "call a function that does, which gives a generator";
                self.report(span, format!("{what} can't `yield`")).help = Some(help.into());
                None
            }
        };
        if let Some((problem, help)) = problem {
            self.report(span, problem).help = Some(help.into());
        }
        let value = if matches!(self.next.kind, Semicolon | RightBrace | EndOfFile) {
            None
        } else {
            self.advance();
            Some(self.expression(Level::Lowest))
        };
        Stmt::Yield { value, span }
    }

    fn assertion(&mut self) -> Stmt {
        use TokenKind::{EndOfFile, Equal, RightBrace, Semicolon};
        let word = self.current.span;
        if matches!(self.next.kind, Semicolon | RightBrace | EndOfFile) {
            self.report(word, "`assert` needs a condition").help =
                Some("write what has to be true, as in `assert score == 3;`".into());
            return Stmt::Assert(self.missing());
        }
        self.advance();
        let condition = self.expression(Level::Lowest);
        if self.next_is(Equal) {
            self.advance();
            let help = "write `==` to compare, as in `assert score == 3;`";
            self.report(self.current.span, "`=` does not compare").help = Some(help.into());
            self.advance();
            self.expression(Level::Lowest);
        }
        Stmt::Assert(condition)
    }

    /// Assignment is a statement and not an expression, so `=` and its relatives
    /// are looked for here and nowhere else.
    fn assignment_or_expression(&mut self) -> Stmt {
        let literal = matches!(self.current.kind, TokenKind::LeftBracket | TokenKind::LeftBrace);
        let left = self.expression(Level::Lowest);

        if (self.next_is(TokenKind::Equal) || self.compound().is_some())
            && let ExprKind::Chain(_) = self.kind(left)
        {
            self.advance();
            self.report_not_a_place(left);
            return Stmt::Expression(left);
        }
        if self.next_is(TokenKind::Equal) {
            let Some(target) = self.target(left, literal) else { return Stmt::Expression(left) };
            self.note_assigned(&target);
            self.advance();
            let span = self.current.span;
            self.advance();
            return Stmt::Assign { target, value: self.expression(Level::Lowest), span };
        }

        let Some(operator) = self.compound() else { return Stmt::Expression(left) };
        let Some(target) = self.place(left) else {
            if !self.is_missing(left) {
                self.advance();
                self.report_not_a_place(left);
            }
            return Stmt::Expression(left);
        };
        self.advance();
        let span = self.current.span;
        self.advance();
        Stmt::Compound { target, operator, value: self.expression(Level::Lowest), span }
    }

    /// Notes a field that a constructor assigns to.
    fn note_assigned(&mut self, target: &Target) {
        let Target::Place(Place::Property { object, name, .. }) = target else { return };
        let is_this = matches!(self.kind(*object), ExprKind::This);
        if let Some(assigned) = self.assigned.as_mut().filter(|_| is_this)
            && !assigned.iter().any(|known| known.symbol == name.symbol)
        {
            assigned.push(*name);
        }
    }

    /// The operator of the next token, if that is one like `+=`.
    fn compound(&self) -> Option<BinaryOp> {
        Some(match self.next.kind {
            TokenKind::PlusEqual => BinaryOp::Add,
            TokenKind::MinusEqual => BinaryOp::Subtract,
            TokenKind::StarEqual => BinaryOp::Multiply,
            TokenKind::SlashEqual => BinaryOp::Divide,
            TokenKind::PercentEqual => BinaryOp::Remainder,
            _ => return None,
        })
    }

    /// Reports the current operator for changing something that cannot change.
    fn report_not_a_place(&mut self, left: ExprId) {
        let Token { kind, span, .. } = self.current;
        let help = match self.kind(left) {
            ExprKind::Chain(_) => {
                "with `?.` there may be nothing to assign to: check for null first, with `if`"
            }
            _ => "only a variable, a list or map entry, or a property can be assigned to",
        };
        self.report(span, format!("can't assign to this expression with {}", kind.describe()))
            .help = Some(help.into());
    }

    fn place(&self, id: ExprId) -> Option<Place> {
        let Expr { kind, span, .. } = &self.expressions[id.0 as usize];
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
        let Expr { kind, span, .. } = self.expressions[id.0 as usize].clone();
        let plain = |parser: &Self, id| match parser.place(id) {
            Some(Place::Name(name)) => Some(name),
            _ => None,
        };
        let problem = match kind {
            ExprKind::List(items) => {
                let (items, rest) = self.without_rest(items, "list")?;
                let item = |id| plain(self, id).map(|name| Item { name, default: None });
                if let Some(items) = items.into_iter().map(item).collect() {
                    return Some(Target::List { items, rest, span });
                }
                "a list pattern can only have plain names"
            }
            ExprKind::Map(mut entries) => {
                let values = entries.iter().map(|entry| entry.1).collect();
                let (values, rest) = self.without_rest(values, "map")?;
                entries.truncate(values.len());
                let mut items = Vec::new();
                let problem = entries.into_iter().find_map(|(key, value)| {
                    let key = match key {
                        MapKey::Name(key) => key,
                        MapKey::Value(_) => {
                            return Some("a map pattern can only have plain names");
                        }
                        MapKey::Spread => unreachable!("only the last can be one"),
                    };
                    let Some(name) = plain(self, value) else {
                        return Some("a map pattern can only have plain names");
                    };
                    items.push((key, Item { name, default: None }));
                    None
                });
                match problem {
                    None => return Some(Target::Map { items, rest, span }),
                    Some(problem) => problem,
                }
            }
            _ => return None,
        };
        self.report(span, problem);
        None
    }

    /// Takes the `...rest` at the end of a literal off, where it is a pattern.
    fn without_rest(
        &mut self,
        mut items: Vec<ExprId>,
        sort: &str,
    ) -> Option<(Vec<ExprId>, Option<Name>)> {
        let spread = |parser: &Self, id: ExprId| match parser.expressions[id.0 as usize] {
            Expr { kind: ExprKind::Spread(inner), span, .. } => Some((inner, span)),
            _ => None,
        };
        let Some(place) = items.iter().position(|item| spread(self, *item).is_some()) else {
            return Some((items, None));
        };
        let (inner, dots) = spread(self, items[place])?;
        if place + 1 < items.len() {
            self.report_rest_first(dots, sort);
            return None;
        }
        let Some(Place::Name(name)) = self.place(inner) else {
            self.report(dots, format!("a {sort} pattern can only have plain names"));
            return None;
        };
        items.pop();
        Some((items, Some(name)))
    }
}
