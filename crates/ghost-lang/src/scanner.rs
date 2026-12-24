//! Source text to tokens.

use crate::fault::{Fault, Kind};
use crate::names::{Names, Symbol};
use crate::source::{Position, SourceId, Sources, Span};
use crate::token::{Token, TokenKind};

/// Reads tokens one at a time.
///
/// It never stops early. What it cannot read is recorded and stepped over, so
/// one stray character does not hide the rest of the file.
pub struct Scanner<'a> {
    text: &'a str,
    source: SourceId,
    names: &'a mut Names,
    at: usize,
    start: usize,
    faults: Vec<Fault>,
    /// One entry for each `${` still open, innermost last, counting the braces
    /// opened inside it. Only a `}` seen at zero ends the interpolation, however
    /// many maps and blocks it holds.
    interpolations: Vec<usize>,
}

impl<'a> Scanner<'a> {
    /// Starts at the beginning of a source.
    pub fn new(sources: &'a Sources, source: SourceId, names: &'a mut Names) -> Self {
        Scanner {
            text: sources.text(source),
            source,
            names,
            at: 0,
            start: 0,
            faults: Vec::new(),
            interpolations: Vec::new(),
        }
    }

    /// What could not be read so far.
    pub fn faults(&self) -> &[Fault] {
        &self.faults
    }

    /// The text being read.
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// The source being read.
    pub fn source(&self) -> SourceId {
        self.source
    }

    /// The table names and strings are filed in.
    pub fn names(&mut self) -> &mut Names {
        self.names
    }

    /// Looks at what comes next and goes back to where it was.
    pub(crate) fn ahead<T>(&mut self, look: impl FnOnce(&mut Self) -> T) -> T {
        let (at, start, reported) = (self.at, self.start, self.faults.len());
        let interpolations = self.interpolations.clone();
        let found = look(self);
        (self.at, self.start, self.interpolations) = (at, start, interpolations);
        self.faults.truncate(reported);
        found
    }

    /// The next token. At the end of the file it is `EndOfFile` every time.
    pub fn token(&mut self) -> Token {
        use TokenKind::*;

        loop {
            self.skip_blanks();
            self.start = self.at;

            let Some(character) = self.peek() else { return self.finish(EndOfFile) };
            self.at += character.len_utf8();

            let kind = match character {
                '(' => LeftParen,
                ')' => RightParen,
                '[' => LeftBracket,
                ']' => RightBracket,
                '{' => {
                    if let Some(open) = self.interpolations.last_mut() {
                        *open += 1;
                    }
                    LeftBrace
                }
                '}' => match self.interpolations.last_mut() {
                    Some(0) => {
                        self.interpolations.pop();
                        return self.template();
                    }
                    Some(open) => {
                        *open -= 1;
                        RightBrace
                    }
                    None => RightBrace,
                },
                ',' => Comma,
                ';' => Semicolon,
                ':' => Colon,
                '?' if self.take(".") => QuestionDot,
                '?' if self.take("?") => QuestionQuestion,
                '?' => Question,
                '.' if self.take("..") => Ellipsis,
                '.' if self.take(".<") => DotDotLess,
                '.' if self.take(".") => DotDot,
                '.' => Dot,
                '-' if self.take("=") => MinusEqual,
                '-' if self.take("-") => MinusMinus,
                '-' => Minus,
                '+' if self.take("=") => PlusEqual,
                '+' if self.take("+") => PlusPlus,
                '+' => Plus,
                '*' if self.take("=") => StarEqual,
                '*' => Star,
                '/' if self.take("=") => SlashEqual,
                '/' => Slash,
                '%' if self.take("=") => PercentEqual,
                '%' => Percent,
                '!' if self.take("=") => BangEqual,
                '!' => Bang,
                '=' if self.take("=") => EqualEqual,
                '=' if self.take(">") => Arrow,
                '=' => Equal,
                '<' if self.take("=") => LessEqual,
                '<' => Less,
                '>' if self.take("=") => GreaterEqual,
                '>' => Greater,
                '&' if self.take("&") => self.borrowed_operator("&&", And),
                '|' if self.take("|") => self.borrowed_operator("||", Or),
                '|' => Bar,
                '"' | '\'' => return self.string(character),
                '`' => return self.template(),
                '0'..='9' => return self.number(),
                '_' => return self.name(),
                _ if character.is_alphabetic() => return self.name(),
                _ => {
                    // Escaped if need be, so that one nobody can see is still named.
                    let shown = match character {
                        '\\' => character.to_string(),
                        _ => character.escape_debug().to_string(),
                    };
                    self.report(format!("unexpected character `{shown}`"));
                    continue;
                }
            };
            return self.finish(kind);
        }
    }

    /// Skips blanks and comments.
    fn skip_blanks(&mut self) {
        loop {
            let rest = &self.text.as_bytes()[self.at..];
            match rest {
                [b' ' | b'\t' | b'\n' | b'\r', ..] => self.at += 1,
                [b'#', ..] | [b'/', b'/', ..] => {
                    self.at += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
                }
                [b'/', b'*', ..] => {
                    self.start = self.at;
                    match self.text[self.at + 2..].find("*/") {
                        Some(length) => self.at += length + 4,
                        None => {
                            self.at = self.text.len();
                            self.report("unterminated block comment").help =
                                Some("add a closing `*/` before the end of the file".into());
                        }
                    }
                }
                _ => return,
            }
        }
    }

    /// An operator from another language, reported and then read as Ghost's own
    /// so that nothing after it is misunderstood.
    fn borrowed_operator(&mut self, written: &str, meant: TokenKind) -> TokenKind {
        self.report(format!("`{written}` is not an operator")).help =
            Some(format!("write `{}`", meant.spelling()));
        meant
    }

    fn string(&mut self, quote: char) -> Token {
        let mut value = String::new();
        loop {
            match self.advance() {
                None => {
                    self.report("unterminated string").help =
                        Some(format!("add a closing `{quote}` before the end of the file"));
                    break;
                }
                Some(character) if character == quote => break,
                Some('\\') => self.escape(&mut value, &['"', '\'']),
                Some(character) => value.push(character),
            }
        }
        self.finish_with(TokenKind::String, &value)
    }

    /// Reads template text, from just past the opening backtick or the `}` of
    /// the interpolation before it.
    fn template(&mut self) -> Token {
        let mut value = String::new();
        loop {
            match self.advance() {
                None => {
                    self.report("unterminated template literal").help =
                        Some("add a closing \"`\" before the end of the file".into());
                    break;
                }
                Some('`') => break,
                Some('$') if self.take("{") => {
                    self.interpolations.push(0);
                    return self.finish_with(TokenKind::TemplateText, &value);
                }
                Some('\\') => self.escape(&mut value, &['`', '$']),
                Some(character) => value.push(character),
            }
        }
        self.finish_with(TokenKind::TemplateEnd, &value)
    }

    /// Reads what follows a backslash. One that means nothing is kept as it was
    /// written, backslash included.
    fn escape(&mut self, value: &mut String, itself: &[char]) {
        match self.advance() {
            Some('n') => value.push('\n'),
            Some('t') => value.push('\t'),
            Some('r') => value.push('\r'),
            Some('\\') => value.push('\\'),
            Some(character) if itself.contains(&character) => value.push(character),
            Some(character) => value.extend(['\\', character]),
            None => value.push('\\'),
        }
    }

    fn number(&mut self) -> Token {
        if let [b'0', b'x' | b'X' | b'b' | b'B', ..] = self.text.as_bytes()[self.start..] {
            // Letters that do not belong in it are read too, so that the whole is reported.
            let rest = &self.text.as_bytes()[self.at..];
            let is_part = |byte: &&u8| byte.is_ascii_alphanumeric() || **byte == b'_';
            self.at += rest.iter().take_while(is_part).count();
            return self.finish(TokenKind::Number);
        }
        self.digits();
        if let [b'.', b'0'..=b'9', ..] = self.text.as_bytes()[self.at..] {
            self.at += 1;
            self.digits();
        }
        // An exponent with no digits is still part of the number, so that the
        // whole of it is reported.
        if self.take("e") || self.take("E") {
            let _ = self.take("-") || self.take("+");
            self.digits();
        }
        self.finish(TokenKind::Number)
    }

    fn digits(&mut self) {
        let rest = &self.text.as_bytes()[self.at..];
        self.at += rest.iter().take_while(|b| b.is_ascii_digit() || **b == b'_').count();
    }

    fn name(&mut self) -> Token {
        let rest = &self.text[self.at..];
        self.at += rest.find(|c| !continues_name(c)).unwrap_or(rest.len());
        let name = &self.text[self.start..self.at];
        match TokenKind::keyword(name) {
            Some(keyword) => self.finish(keyword),
            None => self.finish_with(TokenKind::Name, name),
        }
    }

    fn finish(&self, kind: TokenKind) -> Token {
        Token { kind, span: Span::new(self.start, self.at), text: Symbol::default() }
    }

    fn finish_with(&mut self, kind: TokenKind, text: &str) -> Token {
        Token { text: self.names.intern(text), ..self.finish(kind) }
    }

    fn report(&mut self, message: impl Into<String>) -> &mut Fault {
        let position = Position { source: self.source, span: Span::new(self.start, self.at) };
        self.faults.push(Fault::at(Kind::Syntax, position, message));
        self.faults.last_mut().expect("one was just added")
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.at += character.len_utf8();
        Some(character)
    }

    fn take(&mut self, expected: &str) -> bool {
        let found = self.text[self.at..].starts_with(expected);
        if found {
            self.at += expected.len();
        }
        found
    }
}

/// Letters, digits and underscores. Outside ASCII the rule is loose on purpose:
/// many scripts write letters with marks that are not letters themselves.
fn continues_name(character: char) -> bool {
    if character.is_ascii() {
        character.is_ascii_alphanumeric() || character == '_'
    } else {
        !character.is_whitespace() && !character.is_control()
    }
}
