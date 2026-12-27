//! Elements of HTML, such as `<p>…</p>`.
//!
//! An element is no call. What never changes in it, and in all the elements that it has, is
//! joined to one text now. So a page costs what a template does, and the machine only has to
//! put in the values, escaped as their place needs it: see [`Piece`].

use super::Compiler;
use crate::bytecode::{Op, PagePlan, Piece, Put, Reg};
use crate::fault::{Fault, Kind};
use crate::html::{self, Content};
use crate::names::Symbol;
use crate::source::Span;
use crate::suggest::nearest;
use crate::tree::{Expr, ExprId, ExprKind, MapKey, Name, Tree};

/// How many values are worked out before they are written.
const MOST: usize = 128;

/// Whether an expression is an element.
pub(super) fn is_element(tree: &Tree, id: ExprId) -> bool {
    matches!(tree[id].kind, ExprKind::Call { callee, .. } if name_of(tree, callee).is_some())
}

fn name_of(tree: &Tree, callee: ExprId) -> Option<Symbol> {
    if let ExprKind::Element(name) = tree[callee].kind { Some(name) } else { None }
}

/// The page that is being put together.
struct Page {
    pieces: Vec<Piece>,
    /// What comes after the last of them.
    text: String,
    /// The first of the registers with the values, and how many there are.
    first: Reg,
    count: usize,
    span: Span,
}

impl Page {
    fn put(&mut self, put: Put, register: Reg, of: Symbol, span: Span) {
        let before = std::mem::take(&mut self.text).into_boxed_str();
        self.pieces.push(Piece { before, put, value: register - self.first, of, span });
    }
}

impl Compiler<'_> {
    /// Compiles an element with everything in it. Its value is in the first free register.
    pub(super) fn element(&mut self, id: ExprId) -> Reg {
        let first = self.temporary();
        let mark = self.mark();
        // The first value has the place of the answer.
        self.release(first as usize);
        let span = self.tree[id].span;
        let mut page = Page { pieces: Vec::new(), text: String::new(), first, count: 0, span };
        self.write_element(id, &mut page);
        self.write_page(page);
        self.release(mark);
        first
    }

    fn write_page(&mut self, page: Page) {
        let Page { pieces, text, first, span, .. } = page;
        let after = text.into_boxed_str();
        let size = pieces.iter().map(|piece| piece.before.len() + 16).sum::<usize>() + after.len();
        let plans = &mut self.building().chunk.pages;
        plans.push(PagePlan { pieces, after, size });
        let index = plans.len() as u32 - 1;
        self.emit(Op::Page(first, index), span);
    }

    /// Works out the value that comes next.
    fn next_value(&mut self, id: ExprId, page: &mut Page) -> Reg {
        if page.count == MOST {
            // What there is so far becomes the first value of the rest.
            let rest = Page { pieces: Vec::new(), text: String::new(), count: 1, ..*page };
            let so_far = std::mem::replace(page, rest);
            self.write_page(so_far);
            self.release(page.first as usize + 1);
            page.put(Put::Child { is_alone: false }, page.first, Symbol::CHILDREN, page.span);
        }
        page.count += 1;
        let register = self.temporary();
        self.value(id, Some(register));
        self.release(register as usize + 1);
        register
    }

    fn write_element(&mut self, id: ExprId, page: &mut Page) {
        let tree = self.tree;
        let ExprKind::Call { callee, arguments, .. } = &tree[id].kind else {
            unreachable!("an element is written as a call")
        };
        let (symbol, map) = (name_of(tree, *callee).expect("it is one"), arguments[0]);
        let ExprKind::Map(entries) = &tree[map].kind else { unreachable!("it has attributes") };
        let name = self.around.names.text(symbol);
        self.check_element(symbol, tree[*callee].span);
        if name == "html" {
            page.text += "<!DOCTYPE html>\n";
        }
        page.text.push('<');
        page.text += name;

        let mut children = None;
        for (key, value) in entries {
            if let MapKey::Name(name) = key {
                self.check_attribute(*name);
                if name.symbol == Symbol::CHILDREN {
                    children = Some(*value);
                }
            }
        }
        let is_plain = entries.iter().enumerate().all(|(index, (key, _))| match key {
            MapKey::Name(name) => !entries[..index].iter().any(
                |(other, _)| matches!(other, MapKey::Name(other) if other.symbol == name.symbol),
            ),
            _ => false,
        });
        let mut all = None;
        if is_plain {
            for (key, value) in entries {
                if let MapKey::Name(name) = key
                    && name.symbol != Symbol::CHILDREN
                {
                    self.write_attribute(symbol, *name, *value, page);
                }
            }
        } else {
            // Only a map knows which of two with one name counts.
            let register = self.next_value(map, page);
            page.put(Put::Attributes, register, symbol, tree[*callee].span);
            all = Some(register);
        }
        page.text.push('>');

        if html::is_void(name) {
            if children.is_some() {
                let message = format!("`<{name}>` takes nothing between its tags");
                let help = format!("write `<{name} />`");
                self.report(Kind::Argument, tree[*callee].span, message, Some(&help));
            }
            return;
        }
        match all {
            Some(register) => {
                page.put(Put::Children, register, symbol, tree[*callee].span);
            }
            None => {
                if let Some(children) = children {
                    self.write_children(symbol, children, Content::of(name), page);
                }
            }
        }
        page.text += "</";
        page.text += name;
        page.text.push('>');
    }

    /// Reports an element that there is not.
    fn check_element(&mut self, symbol: Symbol, span: Span) {
        let names = self.around.names;
        let name = names.text(symbol);
        if html::is_element(name) {
            return;
        }
        let mut capital = name.to_owned();
        capital[..1].make_ascii_uppercase();
        let visible = self.visible_names();
        let help = if visible.iter().any(|known| *known == symbol || names.text(*known) == capital)
        {
            format!("a tag that calls a function begins with a capital: `<{capital}>`")
        } else if let Some(meant) = nearest(name, html::elements()) {
            format!("did you mean `{meant}`?")
        } else {
            "an element of your own needs a `-` in its name, and a function a capital".into()
        };
        let fault = Fault::new(Kind::Name, format!("HTML has no element `<{name}>`"));
        self.report_fault(fault.with_help(help), span);
    }

    /// Reports an attribute that is called something else.
    fn check_attribute(&mut self, name: Name) {
        let written = self.around.names.text(name.symbol);
        if let Some(meant) = html::meant(written) {
            let message = format!("HTML has no attribute `{written}`");
            let help = format!("write `{meant}`");
            self.report(Kind::Argument, name.span, message, Some(&help));
        }
    }

    fn write_attribute(&mut self, of: Symbol, name: Name, value: ExprId, page: &mut Page) {
        let names = self.around.names;
        let written = names.text(name.symbol);
        let begin = |page: &mut Page| {
            page.text.push(' ');
            page.text += written;
        };
        match &self.tree[value].kind {
            ExprKind::Bool(true) if !html::says_whether(written) => begin(page),
            ExprKind::String(text) => {
                begin(page);
                page.text += "=\"";
                html::escape_quoted(&mut page.text, names.text(*text));
                page.text.push('"');
            }
            // What is put into JavaScript has to be read as a value there.
            ExprKind::Template { chunks, values } if written.starts_with("on") => {
                begin(page);
                page.text += "=\"";
                for (index, chunk) in chunks.iter().enumerate() {
                    html::escape_quoted(&mut page.text, names.text(*chunk));
                    if let Some(value) = values.get(index) {
                        let register = self.next_value(*value, page);
                        page.put(Put::ScriptInAttribute, register, of, self.tree[*value].whole);
                    }
                }
                page.text.push('"');
            }
            _ => {
                let register = self.next_value(value, page);
                page.put(Put::Attribute(name.symbol), register, of, self.tree[value].whole);
            }
        }
    }

    fn write_children(&mut self, of: Symbol, children: ExprId, content: Content, page: &mut Page) {
        let tree = self.tree;
        let ExprKind::Children { parts, lines } = &tree[children].kind else {
            return self.write_child(of, children, true, content, page);
        };
        let mut parts = &parts[..];
        for (index, &count) in lines.iter().enumerate() {
            // As in HTML, a line that ends is a blank.
            if index > 0 {
                page.text.push('\n');
            }
            let (line, rest) = parts.split_at(count as usize);
            parts = rest;
            for part in line {
                self.write_child(of, *part, count == 1, content, page);
            }
        }
    }

    fn write_child(
        &mut self,
        of: Symbol,
        child: ExprId,
        is_alone: bool,
        content: Content,
        page: &mut Page,
    ) {
        let (tree, names) = (self.tree, self.around.names);
        let Expr { kind, whole, .. } = &tree[child];
        match (kind, content) {
            (ExprKind::String(text), Content::Page) => {
                html::escape(&mut page.text, names.text(*text));
            }
            // What the program says itself is code, and what it puts in there a value.
            (ExprKind::String(text), _) => page.text += names.text(*text),
            (ExprKind::Template { chunks, values }, Content::Script | Content::Style) => {
                for (index, chunk) in chunks.iter().enumerate() {
                    page.text += names.text(*chunk);
                    if let Some(value) = values.get(index) {
                        let register = self.next_value(*value, page);
                        page.put(Put::in_code(content), register, of, tree[*value].whole);
                    }
                }
            }
            (_, Content::Page) if is_element(tree, child) => self.write_element(child, page),
            (_, Content::Page) => {
                let register = self.next_value(child, page);
                page.put(Put::Child { is_alone }, register, of, *whole);
            }
            _ => {
                let register = self.next_value(child, page);
                page.put(Put::in_code(content), register, of, *whole);
            }
        }
    }
}

impl Put {
    fn in_code(content: Content) -> Put {
        if content == Content::Style { Put::Style } else { Put::Script }
    }
}
