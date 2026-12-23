//! Which part of a program is what, for showing it in colour.

use crate::color::Role;
use crate::names::Names;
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
    loop {
        let token = scanner.token();
        // Between tokens there are only blanks and comments.
        let between = Span { start: end, end: token.span.start.max(end) };
        if !between.of(text).trim().is_empty() {
            parts.push((between, Role::Dim));
        }
        if token.kind == TokenKind::EndOfFile {
            return parts;
        }
        end = token.span.end;
        let role = role(token.kind);
        if role != Role::Normal {
            parts.push((token.span, role));
        }
    }
}

fn role(kind: TokenKind) -> Role {
    use TokenKind::*;
    match kind {
        Name | Dot | LeftBrace | RightBrace | LeftBracket | RightBracket | LeftParen
        | RightParen => Role::Normal,
        String | TemplateText | TemplateEnd => Role::Text,
        Number | True | False | Null => Role::Constant,
        Semicolon | Comma | Colon => Role::Dim,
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
