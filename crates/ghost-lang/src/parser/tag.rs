//! Tags, such as `<Row gap={2}>…</Row>`.
//!
//! A tag is a call, and is read as one: what is given to it is a map with its attributes,
//! and what is between its two ends is in there as `children`. Only those need a kind of
//! their own in the tree, [`ExprKind::Children`].

use super::Parser;
use super::expression::Level;
use crate::names::Symbol;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{Expr, ExprId, ExprKind, MapKey, Name};

impl Parser<'_> {
    /// Reads a tag, from its `<` to the end of it.
    #[inline(never)]
    pub(super) fn tag(&mut self) -> ExprId {
        let start = self.current.span;
        let before_colon = std::mem::take(&mut self.before_colon);
        let read = self.rest_of_tag(start);
        self.before_colon = before_colon;
        let Some(tag) = read else { return self.missing() };
        self.expressions[tag.0 as usize].whole =
            Span { start: start.start, end: self.current.span.end };
        tag
    }

    fn rest_of_tag(&mut self, start: Span) -> Option<ExprId> {
        self.advance();
        if self.at(TokenKind::TagEnd) {
            return self.children(start, "");
        }
        let callee = self.tag_name()?;
        let name = self.expressions[callee.0 as usize].whole;
        let mut given = Vec::new();
        while !matches!(self.next.kind, TokenKind::TagEnd | TokenKind::TagDone) {
            self.advance();
            // Once something is reported, the rest only matters to an editor, which wants to
            // know what tag this is.
            let Some(attribute) = self.attribute(name) else {
                return Some(self.call(name, callee, given, start));
            };
            given.push(attribute);
        }
        self.advance();
        if self.at(TokenKind::TagEnd)
            && let Some(children) = self.children(start, name.of(self.scanner.text()))
            && !matches!(self.kind(children), ExprKind::Children { parts, .. } if parts.is_empty())
        {
            let key = Name { symbol: Symbol::CHILDREN, span: name };
            given.push((MapKey::Name(key), children));
        }
        Some(self.call(name, callee, given, start))
    }

    fn call(
        &mut self,
        name: Span,
        callee: ExprId,
        given: Vec<(MapKey, ExprId)>,
        start: Span,
    ) -> ExprId {
        let map = self.add(ExprKind::Map(given), start);
        self.add(ExprKind::Call { callee, arguments: vec![map], is_tag: true }, name)
    }

    /// The function that a tag calls, which may be one of a module, as in `<ui.Row>`.
    fn tag_name(&mut self) -> Option<ExprId> {
        let name = self.name();
        let mut callee = self.add(ExprKind::Name(name.symbol), name.span);
        while self.next_is(TokenKind::Dot) {
            self.advance();
            let dot = self.current.span;
            if !self.expect(TokenKind::Name) {
                return None;
            }
            let name = self.name();
            callee = self.add(ExprKind::Property { object: callee, name }, dot);
        }
        Some(callee)
    }

    /// `gap={2}`, `title="Kills"`, `isOpen` or `{...look}`.
    fn attribute(&mut self, tag: Span) -> Option<(MapKey, ExprId)> {
        use TokenKind::{Ellipsis, EndOfFile, Equal, LeftBrace, Name, RightBrace, String};
        if self.at(LeftBrace) {
            self.advance();
            if !self.at(Ellipsis) {
                let help = "write `{...map}` for all that a map has, or `name={value}` for one";
                self.report(self.current.span, "an attribute needs a name").help =
                    Some(help.into());
                return None;
            }
            let map = self.spread();
            return self.expect(RightBrace).then_some((MapKey::Spread, map));
        }
        if self.at(EndOfFile) {
            let written = tag.of(self.scanner.text()).to_owned();
            self.report(tag, format!("`<{written}` has no `>`"));
            return None;
        }
        if !self.at(Name) {
            self.expected("an attribute or `>`", self.current);
            return None;
        }
        let name = self.name();
        let key = MapKey::Name(name);
        if !self.next_is(Equal) {
            return Some((key, self.add(ExprKind::Bool(true), name.span)));
        }
        self.advance();
        if self.next_is(String) {
            self.advance();
            return Some((key, self.add(ExprKind::String(self.current.text), self.current.span)));
        }
        if !self.next_is(LeftBrace) {
            let written = name.span.of(self.scanner.text()).to_owned();
            self.expected("a string or `{`", self.next).help =
                Some(format!("put any other value in braces: `{written}={{value}}`"));
            return None;
        }
        self.advance();
        if self.next_is(RightBrace) {
            let braces = Span { start: self.current.span.start, end: self.next.span.end };
            self.report(braces, "there is no value in these braces");
            return None;
        }
        self.advance();
        let value = self.expression(Level::Lowest);
        self.expect(RightBrace).then_some((key, value))
    }

    /// Reads what is in a tag, from the `>` it begins with to that of its end.
    fn children(&mut self, start: Span, tag: &str) -> Option<ExprId> {
        use TokenKind::{EndOfFile, LeftBrace, Name, RightBrace, TagClose, TagEnd, TagText};
        let opened = self.current.span;
        let (mut parts, mut runs) = (Vec::new(), Vec::new());
        // Where the last one ends, whether any of its run is text, and how many are in it.
        let (mut end, mut has_text, mut run) = (opened.end, false, Vec::new());
        while !self.next_is(TagClose) {
            self.advance();
            let begins = self.current.span.start;
            let part = match self.current.kind {
                EndOfFile => {
                    let whole = Span { start: start.start, end: opened.end };
                    let message = format!("`<{tag}>` is never closed");
                    self.report(whole, message).help =
                        Some(format!("write `</{tag}>` where it ends"));
                    return None;
                }
                TagText => Some(self.add(ExprKind::String(self.current.text), self.current.span)),
                LeftBrace if self.next_is(RightBrace) => {
                    self.advance();
                    None
                }
                LeftBrace => {
                    self.advance();
                    let part = self.child()?;
                    if !self.expect(RightBrace) {
                        return None;
                    }
                    Some(part)
                }
                _ => Some(self.expression(Level::Lowest)),
            };
            // What a line ends between does not touch.
            let between = &self.scanner.text()[end as usize..begins as usize];
            if between.contains('\n') {
                end_run(&mut parts, &mut runs, &mut run, has_text);
                has_text = false;
            }
            end = self.current.span.end;
            // One in braces is text as well: `{" "}{name}`.
            let is_text = |part: ExprId| {
                matches!(self.kind(part), ExprKind::String(_) | ExprKind::Template { .. })
            };
            has_text |= part.is_some_and(is_text);
            run.extend(part);
        }
        end_run(&mut parts, &mut runs, &mut run, has_text);
        self.advance();
        let close = self.current.span.start;
        while self.next_is(Name) || self.next_is(TokenKind::Dot) {
            self.advance();
        }
        let ends = self.current.span.end;
        if !self.expect(TagEnd) {
            return None;
        }
        let written = &self.scanner.text()[close as usize + 2..ends as usize];
        if written.trim() != tag {
            let message = format!("`</{}>` can't close `<{tag}>`", written.trim());
            let whole = Span { start: close, end: self.current.span.end };
            self.report(whole, message).help = Some(format!("write `</{tag}>`"));
            return None;
        }
        Some(self.add(ExprKind::Children { parts, runs }, opened))
    }

    /// Reads the value between two braces.
    fn child(&mut self) -> Option<ExprId> {
        if self.at(TokenKind::Ellipsis) {
            let help = "put the list in as it is: `{items}`";
            self.report(self.current.span, "`...` is not needed in a tag").help = Some(help.into());
            return None;
        }
        let part = self.expression(Level::Lowest);
        let Expr { kind, span, .. } = &self.expressions[part.0 as usize];
        if matches!(kind, ExprKind::For(..) | ExprKind::ForIn(_) | ExprKind::While { .. }) {
            let help = "a list of what to show does: `{items.map(item => …)}`";
            self.report(*span, "a loop gives nothing that a tag could show").help =
                Some(help.into());
        }
        Some(part)
    }

    /// Reports a tag that is given back without brackets around it, in which one can't see
    /// where it ends.
    pub(super) fn check_brackets(&mut self, id: ExprId, before: &str) {
        let whole = self.expressions[id.0 as usize].whole;
        if self.is_missing(id) || !whole.of(self.scanner.text()).starts_with('<') {
            return;
        }
        let first = whole.of(self.scanner.text()).lines().next().unwrap_or_default().len();
        let shown = Span { start: whole.start, end: whole.start + first as u32 };
        self.report(shown, "a tag that is given back needs brackets around it").help =
            Some(format!("write `{before}` before it and `)` after it, on lines of their own"));
    }
}

/// Files the parts that touch each other. They only belong together if any of them is text:
/// two tags beside each other are two things, wherever a line ends.
fn end_run(parts: &mut Vec<ExprId>, runs: &mut Vec<u32>, run: &mut Vec<ExprId>, has_text: bool) {
    if has_text && !run.is_empty() {
        runs.push(run.len() as u32);
    } else {
        runs.extend(run.iter().map(|_| 1));
    }
    parts.append(run);
}
