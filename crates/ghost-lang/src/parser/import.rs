//! The forms of `import`:
//!
//! ```ghost
//! import "path"
//! import "path" as name
//! import { a, b as c } from "path"
//! import * from "path"
//! import name, { a, b } from "path"
//! ```
//!
//! and of `export`:
//!
//! ```ghost
//! export let name = value;
//! export const name = value;
//! export function name() {}
//! export class Name {}
//! export trait Name {}
//! export interface Name {}
//! export { a, b as c };
//! ```

use super::Parser;
use crate::names::Symbol;
use crate::source::Span;
use crate::token::{Token, TokenKind};
use crate::tree::{ExprId, ExprKind, Import, ModuleName, Name, Place, Stmt, Target};

/// The names an import takes, and whether they came in braces.
#[derive(Default)]
struct Taken {
    names: Vec<(Name, Name)>,
    everything: bool,
    braced: bool,
}

impl Parser<'_> {
    pub(super) fn import(&mut self) -> ExprId {
        let span = self.current.span;
        self.advance();
        let read = if self.at(TokenKind::String) {
            self.whole_module()
        } else {
            self.names_from_module(span)
        };
        let Some(import) = read else { return self.missing() };
        if import.everything {
            self.stars.push(import.path);
        }
        if import.everything && self.blocks > 0 {
            self.report(span, "`import *` can only appear at the top level of a file").help =
                Some("name what is needed instead: `import { a, b } from \"module\"`".into());
        }
        self.add(ExprKind::Import(Box::new(import)), span)
    }

    /// Reads the rest of `import "path"`, starting on the path.
    fn whole_module(&mut self) -> Option<Import> {
        let path = self.current;
        let written = self.scanner.names().shared(path.text);
        let name = match scheme(&written) {
            Some((_, name)) => name,
            None => written.trim_end_matches('/').rsplit('/').next().unwrap_or_default(),
        };
        let mut module = ModuleName::FromPath(self.scanner.names().intern(name));
        if self.next_is(TokenKind::As) {
            self.advance();
            if !self.expect(TokenKind::Name) {
                return None;
            }
            module = ModuleName::Given(self.name());
        }
        Some(Import {
            path: path.text,
            path_span: path.span,
            module,
            names: Vec::new(),
            everything: false,
        })
    }

    /// Reads the forms with `from`, starting just after `import`.
    fn names_from_module(&mut self, import: Span) -> Option<Import> {
        let mut taken = Taken::default();
        let mut module = ModuleName::Unbound;

        // `import a, {` starts the form that binds the module as well. Any other
        // `import a,` is the start of an ordinary list.
        if self.at(TokenKind::Name) && self.next_is(TokenKind::Comma) {
            let first = self.name();
            self.advance();
            self.advance();
            if self.at(TokenKind::LeftBrace) {
                module = ModuleName::Given(first);
            } else {
                taken.names.push((first, first));
            }
        }

        // In a list without braces the first name has been read by now.
        let start = taken.names.first().map_or(self.current.span.start, |name| name.0.span.start);
        let end = self.taken_names(import, &mut taken)?;
        if taken.braced {
            self.advance();
            if !self.is_at_from() {
                let example = if module == ModuleName::Unbound {
                    "an import reads `import { name } from \"module\"`"
                } else {
                    "an import reads `import name, { a, b } from \"module\"`"
                };
                self.expected("`from` after the closing `}`", self.current).help =
                    Some(example.into());
                return None;
            }
        }
        if !self.expect(TokenKind::String) {
            return None;
        }
        let path = self.current;
        if !taken.braced && !taken.everything {
            self.report_no_braces(Span { start, end }, &taken.names, path);
        }
        Some(Import {
            path: path.text,
            path_span: path.span,
            module,
            names: taken.names,
            everything: taken.everything,
        })
    }

    /// `import a, b as c from "path"`, as it could be written before 1.0.
    fn report_no_braces(&mut self, span: Span, names: &[(Name, Name)], path: Token) {
        if self.older {
            self.notes.imported.push(span);
            return;
        }
        let text = self.scanner.text();
        let (written, path) = (span.of(text), path.span.of(text));
        let mut help = format!("write `import {{ {written} }} from {path}`");
        if names.len() == 1 && names[0].0 == names[0].1 {
            help += &format!(", or `import {path} as {written}` for the whole module");
        }
        self.report(span, "the names an import takes have to be in braces").help = Some(help);
    }

    /// Reads `a, b as c` with or without braces, stopping on the `}` or on the
    /// `from`. Answers where the last of them ends.
    fn taken_names(&mut self, import: Span, taken: &mut Taken) -> Option<u32> {
        let mut end = taken.names.last().map_or(self.current.span.end, |name| name.1.span.end);
        taken.braced = self.at(TokenKind::LeftBrace);
        if taken.braced {
            self.advance();
        }
        if self.at(TokenKind::Star) {
            taken.everything = true;
            self.advance();
        } else if !self.at(TokenKind::Name) {
            self.expected("a name to import", self.current);
            return None;
        }

        while !(if taken.braced { self.at(TokenKind::RightBrace) } else { self.is_at_from() }) {
            if self.at(TokenKind::EndOfFile) {
                if taken.braced {
                    self.report(import, "expected `}` to close the names being imported");
                } else {
                    self.report(import, "expected `from` after the names being imported").help =
                        Some("an import reads `import { name } from \"module\"`".into());
                }
                return None;
            }
            if !self.at(TokenKind::Name) {
                self.expected("a name to import", self.current);
                return None;
            }
            let name = self.name();
            let mut alias = name;
            self.advance();
            if self.at(TokenKind::As) {
                if !self.expect(TokenKind::Name) {
                    return None;
                }
                alias = self.name();
                self.advance();
            }
            taken.names.push((name, alias));
            end = alias.span.end;

            if self.at(TokenKind::Comma) {
                end = self.current.span.end;
                self.advance();
            } else if self.at(TokenKind::Name) && (taken.braced || !self.is_at_from()) {
                let end = if taken.braced { "`}`" } else { "`from`" };
                self.expected(&format!("`,` or {end}"), self.current);
                return None;
            }
        }
        Some(end)
    }

    /// Whether the path comes next. Everywhere else `from` is a name like any other.
    fn is_at_from(&self) -> bool {
        self.at(TokenKind::Name)
            && self.current.text == Symbol::FROM
            && self.next_is(TokenKind::String)
    }

    pub(super) fn export(&mut self) -> Stmt {
        let export = self.current.span;
        if self.blocks > 0 {
            self.report(export, "`export` can only appear at the top level of a file").help =
                Some("a module offers what the file itself declares".into());
        }
        self.advance();
        match self.current.kind {
            TokenKind::LeftBrace => {
                self.exported_names(export);
                return Stmt::Expression(self.add(ExprKind::Null, export));
            }
            TokenKind::Import => {
                self.report(export, "an import can't be exported as it is written").help =
                    Some("import first, and pass on what is needed: `export { name }`".into());
            }
            _ => {}
        }
        let reported = self.faults.len();
        let statement = self.statement();
        let declared = match &statement {
            Stmt::Declare { target, .. } => {
                target.names().into_iter().for_each(|name| self.mark_exported(name, name));
                return statement;
            }
            Stmt::Assign { target: Target::Place(Place::Name(name)), .. } if self.older => {
                Some(*name)
            }
            Stmt::Expression(id) => match self.kind(*id) {
                ExprKind::Class(class) => Some(class.name),
                ExprKind::Trait(declared) => Some(declared.name),
                ExprKind::Interface(declared) => Some(declared.name),
                ExprKind::Enum(declared) => Some(declared.name),
                ExprKind::Type(declared) => Some(declared.name),
                ExprKind::Function(function) => function.name,
                _ => None,
            },
            _ => None,
        };
        match declared {
            Some(name) => self.mark_exported(name, name),
            // Whatever went wrong comes after the `export`.
            None if self.faults.len() == reported => {
                self.report(export, "`export` needs something that declares a name").help = Some(
                    "write `export let name = value`, or `export { name }` for one declared elsewhere"
                        .into(),
                );
            }
            None => {}
        }
        statement
    }

    /// Reads `{ a, b as c }`, starting on the `{` and stopping on the `}`.
    fn exported_names(&mut self, export: Span) {
        self.advance();
        while !self.at(TokenKind::RightBrace) {
            if self.at(TokenKind::EndOfFile) {
                self.report(export, "expected `}` to close the names being exported");
                return;
            }
            if !self.at(TokenKind::Name) {
                self.expected("a name to export", self.current);
                return;
            }
            let name = self.name();
            let mut outside = name;
            self.advance();
            if self.at(TokenKind::As) {
                if !self.expect(TokenKind::Name) {
                    return;
                }
                outside = self.name();
                self.advance();
            }
            self.mark_exported(outside, name);
            if self.at(TokenKind::Comma) {
                self.advance();
            } else if !matches!(self.current.kind, TokenKind::RightBrace | TokenKind::EndOfFile) {
                self.expected("`,` or `}`", self.current);
                return;
            }
        }
    }

    fn mark_exported(&mut self, outside: Name, name: Name) {
        let known = self.exports.iter().find(|known| known.0.symbol == outside.symbol);
        match known {
            None => self.exports.push((outside, name)),
            // `export x = 1` twice is assigning to it twice.
            Some(known) if known.1.symbol == name.symbol => {}
            Some(_) => {
                let text = self.text(outside.symbol);
                self.report(outside.span, format!("something else is exported as `{text}`"));
            }
        }
    }
}

/// Takes `scheme:name` apart. A scheme has at least two letters, so that the
/// drive of a Windows path is not taken for one.
pub(crate) fn scheme(path: &str) -> Option<(&str, &str)> {
    let (scheme, name) = path.split_once(':')?;
    let fine = |character: char| character.is_ascii_alphanumeric() || "+.-".contains(character);
    let is_scheme = scheme.len() > 1
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme.chars().all(fine);
    is_scheme.then_some((scheme, name))
}

/// Whether a path is the name of a package, `@vendor/package`. Nothing can install one yet, and
/// no file is looked for under such a name, so that it can't come to mean another thing later.
pub(crate) fn is_package(path: &str) -> bool {
    path.starts_with('@')
}
