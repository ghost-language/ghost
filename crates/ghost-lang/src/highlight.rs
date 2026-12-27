//! Which part of a program is what, for showing it in colour.

use crate::color::Role;
use crate::names::{Names, Symbol};
use crate::scanner::Scanner;
use crate::source::{SourceId, Sources, Span};
use crate::token::TokenKind;

/// The parts of a source that are not plain names, in order.
pub(crate) fn parts(sources: &Sources, source: SourceId) -> Vec<(Span, Role)> {
    let text = sources.text(source);
    let mut names = Names::default();
    let mut scanner = Scanner::new(sources, source, &mut names);
    let mut parts = Vec::new();
    let mut end = 0;
    // Whether the name of a tag comes next.
    let mut names_tag = false;
    // A name that is a word if another follows it, as in `private size`.
    let mut word = None;
    // A `from`, which is one if a path follows it.
    let mut from = None;
    loop {
        let token = scanner.token();
        if matches!(token.kind, TokenKind::Name | TokenKind::Class | TokenKind::Ellipsis) {
            parts.extend(word.map(|span| (span, Role::Keyword)));
        }
        if token.kind == TokenKind::String {
            parts.extend(from.map(|span| (span, Role::Keyword)));
        }
        from = (token.kind == TokenKind::Name && token.text == Symbol::FROM).then_some(token.span);
        word = (token.kind == TokenKind::Name && is_word(token.text)).then_some(token.span);
        // Between tokens there are only blanks and comments.
        let between = Span { start: end, end: token.span.start.max(end) };
        if !between.of(text).trim().is_empty() {
            parts.push((between, Role::Dim));
        }
        if token.kind == TokenKind::EndOfFile {
            return parts;
        }
        end = token.span.end;
        let is_dot = token.kind == TokenKind::Dot;
        let role = if names_tag && token.kind == TokenKind::Name {
            Role::Keyword
        } else {
            role(token.kind)
        };
        names_tag = matches!(token.kind, TokenKind::TagStart | TokenKind::TagClose)
            || names_tag && scanner.is_at_dot()
            || names_tag && is_dot;
        if role != Role::Normal {
            parts.push((token.span, role));
        }
    }
}

/// Whether a name can be a word of the language in the right place.
fn is_word(name: Symbol) -> bool {
    matches!(
        name,
        Symbol::ABSTRACT
            | Symbol::ENUM
            | Symbol::GET
            | Symbol::IMPLEMENTS
            | Symbol::INTERFACE
            | Symbol::IS
            | Symbol::PRIVATE
            | Symbol::PUBLIC
            | Symbol::READONLY
            | Symbol::SET
            | Symbol::STATIC
            | Symbol::TYPE
    )
}

fn role(kind: TokenKind) -> Role {
    use TokenKind::*;
    match kind {
        Name | Dot | QuestionDot | LeftBrace | RightBrace | LeftBracket | RightBracket
        | LeftParen | RightParen | TagText => Role::Normal,
        String | TemplateText | TemplateEnd => Role::Text,
        Number | True | False | Null => Role::Constant,
        Semicolon | Comma | Colon | TagStart | TagEnd | TagDone | TagClose => Role::Dim,
        _ => Role::Keyword,
    }
}

/// The role of the character at an offset.
pub(crate) fn role_at(parts: &[(Span, Role)], at: usize) -> Role {
    let next = parts.partition_point(|(span, _)| span.end as usize <= at);
    match parts.get(next) {
        Some((span, role)) if span.start as usize <= at => *role,
        _ => Role::Normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_one_only_before_a_name() {
        let text = "class A { private /* why */ size; get() { return a is A; } } let private = is;";
        let mut sources = Sources::default();
        let source = sources.add("main.gs", text);
        let parts = parts(&sources, source);
        let words: Vec<_> = parts
            .iter()
            .filter(|part| matches!(part.1, Role::Keyword | Role::Dim))
            .map(|part| part.0.of(text).trim())
            .filter(|word| word.chars().any(char::is_alphabetic))
            .collect();
        assert_eq!(words, ["class", "private", "/* why */", "return", "is", "let"]);
    }
}
