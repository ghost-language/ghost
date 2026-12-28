//! Writes a program in one style, for `ghost fmt`.
//!
//! Where a line ends is up to whoever wrote it, as it often says something. The rest
//! is not: how far a line is indented, where a space goes, what quotes a string has.
//! Everything stays in its order, so this works on the tokens, with what the parser
//! noted about them.

mod imports;

use crate::fault::{Fault, Kind};
use crate::names::Names;
use crate::parser::{self, Notes};
use crate::render::{Look, reports};
use crate::scanner::Scanner;
use crate::source::{SourceId, Sources, Span};
use crate::token::{Token, TokenKind};
use std::borrow::Cow;
use std::collections::HashSet;
use std::mem;
use std::path::Path;

const INDENT: usize = 4;

/// Answers a program in Ghost's style. The error is a report, ready to print.
///
/// Imports of files stay in their order, as nobody can say here what those do. With
/// [`format_file`] they are looked at.
pub fn format(name: &str, text: &str, look: impl Into<Look>) -> Result<String, String> {
    in_style(name, text, None, look.into())
}

/// Answers the program in a file in Ghost's style. The error is a report, ready to print.
pub fn format_file(
    path: impl AsRef<Path>,
    text: &str,
    look: impl Into<Look>,
) -> Result<String, String> {
    let path = path.as_ref();
    in_style(&path.to_string_lossy(), text, Some(path), look.into())
}

fn in_style(name: &str, text: &str, path: Option<&Path>, look: Look) -> Result<String, String> {
    let (mut sources, mut names) = (Sources::default(), Names::default());
    let source = sources.add(name, text);
    let formatted = rewritten(&mut sources, source, &mut names, look)?;

    let result = sources.add(name, formatted.as_str());
    let (tree, notes) = parser::parse_noting(&sources, result, &mut names)
        .map_err(|faults| reports(&faults, &sources, look))?;
    match imports::in_order(&sources, result, &tree, &mut names, path) {
        None => Ok(formatted),
        Some(ordered) => {
            // Comments beside them may stand below one another now.
            let ordered = sources.add(name, ordered);
            let formatted = rewritten(&mut sources, ordered, &mut names, look)?;
            let (_, after) = parser::parse_noting(&sources, ordered, &mut names)
                .map_err(|faults| reports(&faults, &sources, look))?;
            let (mut had, mut has) = (
                gist(&sources, result, &notes, &mut names),
                gist(&sources, ordered, &after, &mut names),
            );
            for said in [&mut had, &mut has] {
                said.0.sort_unstable();
                said.1.sort_unstable();
            }
            if had == has { Ok(formatted) } else { Err(changed(&sources, look)) }
        }
    }
}

/// Writes a program again, with everything in the order it has.
fn rewritten(
    sources: &mut Sources,
    source: SourceId,
    names: &mut Names,
    look: Look,
) -> Result<String, String> {
    let (_, notes) = parser::parse_noting(sources, source, names)
        .map_err(|faults| reports(&faults, sources, look))?;

    let text = sources.text(source);
    let pieces = pieces(text, &tokens(sources, source, names), &notes);
    let formatted = Printer::new(&pieces, &notes).print();

    // Whoever runs this trusts it with their files.
    let name = sources.name(source).to_owned();
    let result = sources.add(&name, formatted.as_str());
    let is_sound = parser::parse_noting(sources, result, names).is_ok_and(|(_, after)| {
        gist(sources, source, &notes, names) == gist(sources, result, &after, names)
    });
    if !is_sound {
        return Err(changed(sources, look));
    }
    Ok(formatted)
}

fn changed(sources: &Sources, look: Look) -> String {
    let fault = Fault::new(Kind::Internal, "this can't be formatted without changing it");
    reports(&[fault], sources, look)
}

fn tokens(sources: &Sources, source: SourceId, names: &mut Names) -> Vec<Token> {
    let mut scanner = Scanner::new(sources, source, names);
    let mut tokens = vec![scanner.token()];
    while tokens.last().is_some_and(|last| last.kind != TokenKind::EndOfFile) {
        tokens.push(scanner.token());
    }
    tokens
}

/// All that a program says, which formatting must not change: every token with whether a
/// statement begins there, and every comment.
fn gist(
    sources: &Sources,
    source: SourceId,
    notes: &Notes,
    names: &mut Names,
) -> (Vec<(bool, String)>, Vec<String>) {
    // Whether a case of an enum begins a line says nothing.
    let cases: HashSet<u32> = notes.case_names.iter().copied().collect();
    let statements: HashSet<u32> =
        notes.statements.iter().copied().filter(|at| !cases.contains(at)).collect();
    let text = sources.text(source);
    let tokens = tokens(sources, source, names);
    let (mut said, mut comments) = (Vec::new(), Vec::new());
    let mut end = 0;
    for (index, token) in tokens.iter().enumerate() {
        for comment in Gap::read(&text[end..token.span.start as usize]).comments {
            comments.extend(comment.text.lines().map(|line| line.trim().to_owned()));
        }
        end = token.span.end as usize;
        let next = tokens.get(index + 1).map(|next| next.kind);
        let is_idle = token.kind == TokenKind::Semicolon
            || token.kind == TokenKind::Comma && next.is_some_and(closes);
        if !is_idle {
            use TokenKind::{Name, String, TagText, TemplateEnd, TemplateText};
            let written = match token.kind {
                Name | String | TagText | TemplateEnd | TemplateText => {
                    names.text(token.text).to_owned()
                }
                _ => token.span.of(text).to_owned(),
            };
            said.push((statements.contains(&token.span.start), written));
        }
    }
    (said, comments)
}

/// A comment, and how many lines end between it and what is before it.
struct Comment<'a> {
    text: &'a str,
    lines: usize,
    ends_line: bool,
}

/// What is between two tokens.
#[derive(Default)]
struct Gap<'a> {
    comments: Vec<Comment<'a>>,
    /// How many lines end after the last comment.
    lines: usize,
}

impl<'a> Gap<'a> {
    /// Reads blanks and comments.
    fn read(mut text: &'a str) -> Self {
        let mut gap = Gap::default();
        loop {
            let rest = text.trim_start();
            gap.lines += text[..text.len() - rest.len()].matches('\n').count();
            if rest.is_empty() {
                return gap;
            }
            let ends_line = !rest.starts_with("/*");
            let end = if ends_line {
                rest.find('\n').unwrap_or(rest.len())
            } else {
                rest[2..].find("*/").map_or(rest.len(), |end| end + 4)
            };
            let comment = rest[..end].trim_end();
            gap.comments.push(Comment {
                text: comment,
                lines: mem::take(&mut gap.lines),
                ends_line,
            });
            text = &rest[end..];
        }
    }

    /// Whether anything here ends a line.
    fn breaks(&self) -> bool {
        self.lines > 0
            || self.comments.iter().any(|comment| {
                comment.lines > 0 || comment.ends_line || comment.text.contains('\n')
            })
    }
}

/// A token as it is written now, with what is before it.
struct Piece<'a> {
    kind: TokenKind,
    text: Cow<'a, str>,
    gap: Gap<'a>,
    /// Where it was. One that was not there has none.
    start: Option<u32>,
    end: Option<u32>,
    /// For what opens a block, whether that goes over several lines.
    is_long: bool,
}

fn pieces<'a>(text: &'a str, tokens: &[Token], notes: &Notes) -> Vec<Piece<'a>> {
    let (idle, missing): (HashSet<_>, HashSet<_>) =
        (notes.idle.iter().collect(), notes.semicolons.iter().collect());
    let mut pieces: Vec<Piece<'a>> = Vec::with_capacity(tokens.len());
    let mut end = 0;
    let mut before = Gap::default();
    for (index, token) in tokens.iter().enumerate() {
        let mut gap = Gap::read(&text[end..token.span.start as usize]);
        end = token.span.end as usize;
        // What was before a token that goes is before the next one now.
        if let Some(first) = gap.comments.first_mut() {
            first.lines += before.lines;
        } else {
            gap.lines += before.lines;
        }
        before.comments.append(&mut gap.comments);
        gap.comments = mem::take(&mut before.comments);
        before.lines = 0;
        let is_idle = token.kind == TokenKind::Semicolon && idle.contains(&token.span.start)
            || token.kind == TokenKind::Comma && closes(tokens[index + 1].kind);
        if is_idle {
            before = gap;
            continue;
        }
        if matches!(token.kind, TokenKind::Comma | TokenKind::Semicolon)
            && gap.comments.iter().any(|comment| comment.ends_line)
        {
            // It belongs to what is before them, and so before them.
            before = mem::take(&mut gap);
        }
        let written = token.span.of(text);
        pieces.push(Piece {
            kind: token.kind,
            text: if token.kind == TokenKind::String { quoted(written) } else { written.into() },
            gap,
            start: Some(token.span.start),
            end: Some(token.span.end),
            is_long: false,
        });
        // The end of the file can be where the last token ends.
        if missing.contains(&token.span.end) && token.kind != TokenKind::EndOfFile {
            pieces.push(Piece {
                kind: TokenKind::Semicolon,
                text: ";".into(),
                gap: Gap::default(),
                start: None,
                end: None,
                is_long: false,
            });
        }
    }

    let mut open = Vec::new();
    for index in 0..pieces.len() {
        match pieces[index].kind {
            TokenKind::LeftBrace => open.push(index),
            TokenKind::RightBrace => {
                let start = open.pop().expect("the braces match");
                pieces[start].is_long =
                    pieces[start + 1..=index].iter().any(|piece| piece.gap.breaks());
            }
            _ => {}
        }
    }
    pieces
}

/// Which declarations take up several lines.
fn tall(pieces: &[Piece<'_>], declared: &[Span]) -> HashSet<u32> {
    // Where a line ends, by what comes after it.
    let ends: Vec<u32> =
        pieces.iter().filter(|piece| piece.gap.breaks()).filter_map(|piece| piece.start).collect();
    let is_tall = |span: &&Span| {
        let next = ends.partition_point(|&end| end <= span.start);
        ends.get(next).is_some_and(|&end| end < span.end)
    };
    declared.iter().filter(is_tall).map(|span| span.start).collect()
}

fn closes(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace)
}

/// A string in double quotes, unless it has some inside.
fn quoted(written: &str) -> Cow<'_, str> {
    let inside = &written[1..written.len() - 1];
    if written.starts_with('"') || inside.contains('"') {
        return written.into();
    }
    let mut quoted = String::from('"');
    let mut characters = inside.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            quoted.push(character);
            continue;
        }
        match characters.next() {
            Some('\'') => quoted.push('\''),
            escaped => {
                quoted.push('\\');
                quoted.extend(escaped);
            }
        }
    }
    quoted.push('"');
    quoted.into()
}

/// A line that has been written.
struct Line<'a> {
    indent: usize,
    text: String,
    /// The comment that ends it.
    comment: Option<&'a str>,
    /// Whether an empty line comes before it.
    is_apart: bool,
}

impl Line<'_> {
    /// How far its text goes. Some of it can be on lines of its own, in a string.
    fn width(&self) -> usize {
        match self.text.rsplit_once('\n') {
            Some((_, last)) => last.chars().count(),
            None => self.indent * INDENT + self.text.chars().count(),
        }
    }

    fn opens(&self) -> bool {
        self.text.ends_with(['{', '(', '['])
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    /// Statements, members or cases, and those of the file itself.
    Block,
    /// Things with a `,` between them.
    List,
    Other,
    Template,
    /// The name of a tag and its attributes, up to its `>`.
    Tag,
    /// What is between a tag and its end.
    Children,
    /// The name in the end of a tag.
    Closing,
    /// A value in a tag, which has no spaces inside its `{` and `}`.
    Held,
}

impl Sort {
    /// Whether what is inside has something between it, a `,` or a `;`.
    fn is_separated(self) -> bool {
        matches!(self, Sort::List | Sort::Other | Sort::Template)
    }

    fn is_tag(self) -> bool {
        matches!(self, Sort::Tag | Sort::Children | Sort::Closing)
    }
}

/// Brackets that are open.
struct Frame {
    sort: Sort,
    /// Whether what is inside begins on a line of its own.
    is_long: bool,
    /// How far the line with the opening bracket is indented, and what is inside.
    outside: usize,
    inside: usize,
    /// How many `?` still wait for their `:`.
    questions: usize,
    /// Where the last statement in it began, and with what.
    statement: Option<(u32, TokenKind)>,
    /// Whether a `,` was among them.
    has_comma: bool,
}

/// What was written last.
#[derive(Clone, Copy)]
struct Last {
    kind: TokenKind,
    end: Option<u32>,
    opens: bool,
    /// Whether a value can end with it, so that a `-` or `(` after it belongs to that.
    ends_value: bool,
    is_unary: bool,
    /// Whether a line ended before it that has to end after it.
    owes_line: bool,
}

struct Printer<'a> {
    pieces: &'a [Piece<'a>],
    statements: HashSet<u32>,
    blocks: HashSet<u32>,
    bodies: HashSet<u32>,
    answers: HashSet<u32>,
    cases: HashSet<u32>,
    case_names: HashSet<u32>,
    nullable: HashSet<u32>,
    angles: HashSet<u32>,
    /// Where each function, class and method over several lines begins.
    tall: HashSet<u32>,
    lines: Vec<Line<'a>>,
    frames: Vec<Frame>,
    last: Option<Last>,
    /// How far the line is indented that the brackets began on which closed last.
    closed: usize,
}

impl<'a> Printer<'a> {
    fn new(pieces: &'a [Piece<'a>], notes: &Notes) -> Self {
        let set = |places: &[u32]| places.iter().copied().collect();
        let file = Frame {
            sort: Sort::Block,
            is_long: true,
            outside: 0,
            inside: 0,
            questions: 0,
            statement: None,
            has_comma: false,
        };
        Printer {
            pieces,
            statements: set(&notes.statements),
            blocks: set(&notes.blocks),
            bodies: set(&notes.bodies),
            answers: set(&notes.answers),
            cases: set(&notes.cases),
            case_names: set(&notes.case_names),
            nullable: set(&notes.nullable),
            angles: set(&notes.angles),
            tall: tall(pieces, &notes.declared),
            lines: Vec::new(),
            frames: vec![file],
            last: None,
            closed: 0,
        }
    }

    fn print(mut self) -> String {
        for index in 0..self.pieces.len() {
            self.piece(index);
        }
        let mut text = String::new();
        let columns = columns(&self.lines);
        for (line, column) in self.lines.iter().zip(columns) {
            if line.is_apart {
                text.push('\n');
            }
            text.extend(std::iter::repeat_n(' ', line.indent * INDENT));
            text += &line.text;
            if let Some(comment) = line.comment.filter(|comment| !comment.is_empty()) {
                text.extend(std::iter::repeat_n(' ', column - line.width()));
                text += comment;
            }
            text.push('\n');
        }
        text
    }

    fn frame(&self) -> &Frame {
        self.frames.last().expect("the file is always open")
    }

    /// Writes a token and the comments before it.
    fn piece(&mut self, index: usize) {
        use TokenKind::*;
        let pieces = self.pieces;
        let piece = &pieces[index];
        let Piece { kind, gap, .. } = piece;
        let kind = *kind;
        let (sort, is_long, outside, inside) = {
            let frame = self.frame();
            (frame.sort, frame.is_long, frame.outside, frame.inside)
        };
        let is_template = matches!(kind, TemplateText | TemplateEnd);
        // The `<` and the `>` of a type hold what is in between. The `>` can have a `=` on it.
        let is_angle = matches!(kind, Less | Greater | GreaterEqual)
            && piece.start.is_some_and(|at| self.angles.contains(&at));
        let ends_frame = closes(kind)
            || is_angle && kind != Less
            || is_template && piece.text.starts_with('}')
            || matches!(kind, TagEnd | TagDone | TagClose);
        let is_statement =
            sort == Sort::Block && piece.start.is_some_and(|at| self.statements.contains(&at));
        // A body without braces has nothing to do with the `)` before it: `if (a) -b;`.
        let is_body = piece.start.is_some_and(|at| self.bodies.contains(&at));
        let last = self.last.map(|last| Last { ends_value: last.ends_value && !is_body, ..last });
        let after = last.map_or(Semicolon, |last| last.kind);
        let after_opening = last.is_some_and(|last| last.opens);

        if ends_frame && is_long && !after_opening {
            let is_answer =
                last.and_then(|last| last.end).is_some_and(|end| self.answers.contains(&end));
            let has_cases = piece.start.is_some_and(|at| self.cases.contains(&at));
            if is_answer {
                self.push(";");
            } else if (sort == Sort::List || has_cases)
                && after != Star
                && !(matches!(after, TagEnd | TagDone) && !self.frame().has_comma)
            {
                // Nothing can follow the `*` of an import, and a tag by itself needs none.
                self.push(",");
            }
        }

        // Where a line begins with this token, or with a comment before it.
        let begins = is_statement
            || piece.start.is_some_and(|at| self.case_names.contains(&at))
            || after_opening
            || sort.is_separated() && matches!(after, Comma | Semicolon)
            || sort.is_tag()
            || matches!(after, RightBrace | Semicolon) && matches!(kind, Else | Catch)
            || kind == EndOfFile;
        let indent = if begins { inside } else { inside + 1 };

        let belongs = match kind {
            Comma | Semicolon => true,
            // After a body without braces it can stand on a line of its own.
            Else | Catch => after == RightBrace,
            If => after == Else,
            LeftBrace => piece.start.is_some_and(|at| self.blocks.contains(&at)),
            LeftParen => matches!(after, If | While | For | Switch | Catch),
            _ => false,
        };
        let mut breaks = if kind == TagClose {
            // A blank at the end of a text would be lost if a line ended after it.
            !after_opening && (gap.breaks() || is_long && after != TagText)
        } else if ends_frame {
            is_long && !after_opening
        } else if is_statement || after_opening {
            is_long && last.is_some()
        } else if belongs || kind == EndOfFile {
            false
        } else {
            gap.breaks() || last.is_some_and(|last| last.owes_line)
        };
        let has_room = is_statement
            && !after_opening
            && self.frame().statement.is_some_and(|(before, first)| {
                kind == Return
                    || first == Import && kind != Import
                    || self.tall.contains(&before)
                    || piece.start.is_some_and(|at| self.tall.contains(&at))
            });
        if is_statement {
            let first = piece.start.map(|start| (start, kind));
            self.frames.last_mut().expect("the file is always open").statement = first;
        }
        // The empty line goes before the comments that are about it.
        let room = has_room.then(|| {
            let is_apart = |comment: &Comment<'_>| comment.lines > 1;
            let after = gap.comments.iter().rposition(is_apart);
            after.or_else(|| gap.comments.iter().position(|comment| comment.lines > 0))
        });
        let mut owes_line = kind == Comma && sort != Sort::Block && gap.breaks();

        let mut commented = false;
        for (at, comment) in gap.comments.iter().enumerate() {
            let own_line = last.is_none() && self.lines.is_empty()
                || comment.lines > 0
                || self.lines.last().is_some_and(|line| line.comment.is_some());
            let text = reflowed(comment.text, if ends_frame { inside } else { indent });
            if own_line {
                let is_first = after_opening && !commented || self.lines.is_empty();
                let indent = if ends_frame { inside } else { indent };
                self.line(indent, (comment.lines > 1 || room == Some(Some(at))) && !is_first);
                self.push(&text);
                if comment.ends_line {
                    // Nothing can follow it.
                    self.lines.last_mut().expect("it was just added").comment = Some("");
                }
            } else if comment.ends_line {
                self.lines.last_mut().expect("something is before it").comment = Some(comment.text);
            } else {
                if commented || !after_opening || after == LeftBrace {
                    self.push(" ");
                }
                self.push(&text);
            }
            commented = true;
        }
        if commented {
            let ended = self.lines.last().is_some_and(|line| line.comment.is_some());
            breaks = ended || gap.lines > 0 && !(kind == Comma || kind == Semicolon) || {
                breaks && (is_statement || ends_frame)
            };
            owes_line = false;
        }
        if kind == EndOfFile {
            return;
        }

        let is_unary = kind == Bang
            || kind == Minus && !last.is_some_and(|last| last.ends_value && !is_statement);
        let is_choice = kind == Colon && self.frame().questions > 0;
        // The `?` of a type stands right after it.
        let is_nullable =
            kind == Question && piece.start.is_some_and(|at| self.nullable.contains(&at));
        if breaks || self.lines.is_empty() {
            let is_apart = gap.lines > 1 && !ends_frame && (commented || begins && !after_opening);
            let is_apart = (is_apart || room == Some(None)) && !self.lines.is_empty();
            self.line(if ends_frame { outside } else { indent }, is_apart);
        } else if commented {
            if !matches!(kind, Comma | Semicolon | RightParen | RightBracket) && !is_template {
                self.push(" ");
            }
        } else if !is_nullable
            && !is_angle
            && !matches!(sort, Sort::Children | Sort::Closing)
            && !(sort == Sort::Tag
                && (after == Equal || !matches!(kind, Name | LeftBrace | TagDone)))
            && !(sort == Sort::Held && (after_opening || ends_frame))
            && last.is_some_and(|last| needs_space(last, kind, ends_frame, is_choice))
        {
            self.push(" ");
        }
        if kind == TagText {
            self.text(&piece.text, inside);
        } else {
            self.push(&piece.text);
        }

        if let Some(frame) = self.frames.pop_if(|_| ends_frame) {
            self.closed = frame.outside;
        }
        match kind {
            Comma => self.frames.last_mut().expect("the file is open").has_comma = true,
            Question if !is_nullable => {
                self.frames.last_mut().expect("the file is open").questions += 1
            }
            _ if is_choice => self.frames.last_mut().expect("the file is open").questions -= 1,
            _ => {}
        }
        let is_member = matches!(after, Dot | QuestionDot);
        let ends_value = is_member
            || matches!(
                kind,
                Name | String
                    | Number
                    | TemplateEnd
                    | RightParen
                    | RightBracket
                    | RightBrace
                    | PlusPlus
                    | MinusMinus
                    | True
                    | False
                    | Null
                    | This
                    | Super
                    | TagDone
            )
            || is_angle && kind == Greater
            || kind == TagEnd && sort == Sort::Closing;
        let opens = matches!(kind, LeftParen | LeftBracket | LeftBrace | TemplateText)
            || is_angle && kind == Less
            || kind == TagEnd && sort == Sort::Tag;
        if matches!(kind, TagStart | TagClose) {
            let sort = if kind == TagStart { Sort::Tag } else { Sort::Closing };
            // The attributes come after the name, which can be that of something in a module.
            let is_name = |at: usize| pieces[at].kind == Dot || pieces[at - 1].kind == Dot;
            let first = (index + 2..pieces.len()).find(|&at| !is_name(at));
            let is_long = first.is_some_and(|first| {
                pieces[first].gap.breaks() && !matches!(pieces[first].kind, TagEnd | TagDone)
            });
            let is_long = is_long && kind == TagStart && pieces[index + 1].kind != TagEnd;
            let outside = match kind {
                TagStart => self.lines.last().expect("something was written").indent,
                _ => outside,
            };
            self.frames.push(Frame {
                sort,
                is_long,
                outside,
                inside: outside + 1,
                questions: 0,
                statement: None,
                has_comma: false,
            });
        }
        if opens {
            let sort = self.sort(index, last);
            let next = &pieces[index + 1];
            let is_long = match sort {
                Sort::Block => piece.is_long,
                Sort::Template => false,
                Sort::Children => next.gap.breaks() && next.kind != TagClose,
                _ => next.gap.breaks() && !(closes(next.kind) && next.gap.comments.is_empty()),
            };
            // However many lines the parameters or the condition before a block take.
            let is_body = sort == Sort::Block
                && (after == RightParen
                    || after == Arrow && index > 1 && pieces[index - 2].kind == RightParen);
            let line = self.lines.last().expect("something was written").indent;
            let outside = if is_body {
                self.closed
            } else if sort == Sort::Children {
                outside
            } else {
                line
            };
            self.frames.push(Frame {
                sort,
                is_long,
                outside,
                inside: outside + 1,
                questions: 0,
                statement: None,
                has_comma: false,
            });
        }
        let end = piece.end;
        self.last = Some(Last { kind, end, opens, ends_value, is_unary, owes_line });
    }

    /// What the brackets that a token opens hold.
    fn sort(&self, index: usize, last: Option<Last>) -> Sort {
        let piece = &self.pieces[index];
        match piece.kind {
            TokenKind::TemplateText => Sort::Template,
            TokenKind::TagEnd => Sort::Children,
            TokenKind::Less => Sort::Other,
            TokenKind::LeftBrace if self.frame().sort.is_tag() => Sort::Held,
            TokenKind::LeftBrace => {
                let is_block = piece.start.is_some_and(|at| self.blocks.contains(&at));
                if is_block { Sort::Block } else { Sort::List }
            }
            // An index takes no `,`.
            TokenKind::LeftBracket
                if last
                    .is_some_and(|last| last.ends_value || last.kind == TokenKind::QuestionDot) =>
            {
                Sort::Other
            }
            TokenKind::LeftBracket => Sort::List,
            // Those of a call or a function do, and those around a value do not.
            _ if last.is_some_and(|last| {
                last.ends_value || matches!(last.kind, TokenKind::Function | TokenKind::QuestionDot)
            }) =>
            {
                Sort::List
            }
            _ => {
                let mut open = 0;
                let end = self.pieces[index..].iter().position(|piece| {
                    match piece.kind {
                        TokenKind::LeftParen => open += 1,
                        TokenKind::RightParen => open -= 1,
                        _ => {}
                    }
                    open == 0
                });
                let after = end.and_then(|end| self.pieces.get(index + end + 1));
                let is_arrow = after.is_some_and(|after| after.kind == TokenKind::Arrow);
                if is_arrow { Sort::List } else { Sort::Other }
            }
        }
    }

    fn line(&mut self, indent: usize, is_apart: bool) {
        self.lines.push(Line { indent, text: String::new(), comment: None, is_apart });
    }

    /// Writes the text in a tag, whose lines end where they did.
    fn text(&mut self, text: &str, indent: usize) {
        let count = text.lines().count();
        let mut is_apart = false;
        for (index, line) in text.lines().enumerate() {
            let line = if index > 0 { line.trim_start() } else { line };
            let line = if index + 1 < count { line.trim_end() } else { line };
            if index > 0 && line.is_empty() {
                is_apart = true;
                continue;
            }
            if index > 0 {
                self.line(indent, mem::take(&mut is_apart));
            }
            self.push(line);
        }
    }

    fn push(&mut self, text: &str) {
        self.lines.last_mut().expect("a line was begun").text += text;
    }
}

/// Whether a space goes between two tokens on one line.
fn needs_space(last: Last, kind: TokenKind, ends_frame: bool, is_choice: bool) -> bool {
    use TokenKind::*;
    if last.opens {
        return last.kind == LeftBrace && !ends_frame;
    }
    if ends_frame {
        return matches!(kind, RightBrace | TagDone);
    }
    if last.is_unary {
        // `--` is something else.
        return last.kind == Minus && kind == Minus;
    }
    match (last.kind, kind) {
        (Dot | QuestionDot | DotDot | DotDotLess | Ellipsis | TagStart, _) => false,
        (_, Comma | Semicolon | Dot | QuestionDot | DotDot | DotDotLess) => false,
        (_, PlusPlus | MinusMinus) => false,
        (_, Colon) => is_choice,
        (Function, LeftParen) => false,
        (_, LeftParen | LeftBracket) => !last.ends_value,
        _ => true,
    }
}

/// A comment over several lines, moved to where it stands now if each of them begins
/// with a `*`. Anything else may have been drawn.
fn reflowed(comment: &str, indent: usize) -> Cow<'_, str> {
    let mut lines = comment.lines();
    let first = lines.next().unwrap_or_default();
    if !comment.contains('\n') || !lines.clone().all(|line| line.trim_start().starts_with('*')) {
        return comment.into();
    }
    let mut text = first.trim_end().to_owned();
    for line in lines {
        text.push('\n');
        text.extend(std::iter::repeat_n(' ', indent * INDENT + 1));
        text += line.trim();
    }
    text.into()
}

/// Where the comment of each line begins: those on lines that follow each other stand
/// below one another.
fn columns(lines: &[Line<'_>]) -> Vec<usize> {
    let mut columns = vec![0; lines.len()];
    let has_comment = |line: &Line<'_>| line.comment.is_some_and(|comment| !comment.is_empty());
    let mut start = 0;
    while start < lines.len() {
        let first = &lines[start];
        let mut end = start + 1;
        if has_comment(first) && !first.opens() {
            end += lines[end..]
                .iter()
                .take_while(|line| {
                    has_comment(line)
                        && !line.opens()
                        && !line.is_apart
                        && line.indent == first.indent
                })
                .count();
        }
        let widest = lines[start..end].iter().map(Line::width).max().unwrap_or(0);
        columns[start..end].fill(widest + 1);
        start = end;
    }
    columns
}
