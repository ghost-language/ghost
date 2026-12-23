//! The forms of `import`:
//!
//! ```ghost
//! import "path"
//! import "path" as name
//! import a, b as c from "path"
//! import { a, b as c } from "path"
//! import * from "path"
//! import name, { a, b } from "path"
//! ```
//!
//! and of `export`, which is only a word of its own in front of these:
//!
//! ```ghost
//! export name = value
//! export function name() {}
//! export class Name {}
//! export trait Name {}
//! export { a, b as c }
//! ```

use super::Parser;
use crate::source::Span;
use crate::token::TokenKind;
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

        self.taken_names(import, &mut taken)?;
        if taken.braced {
            self.advance();
            if !self.at(TokenKind::From) {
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
        Some(Import {
            path: path.text,
            path_span: path.span,
            module,
            names: taken.names,
            everything: taken.everything,
        })
    }

    /// Reads `a, b as c` with or without braces, stopping on the `}` or on the
    /// `from`.
    fn taken_names(&mut self, import: Span, taken: &mut Taken) -> Option<()> {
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

        let stop = if taken.braced { TokenKind::RightBrace } else { TokenKind::From };
        while !self.at(stop) {
            if self.at(TokenKind::EndOfFile) {
                if taken.braced {
                    self.report(import, "expected `}` to close the names being imported");
                } else {
                    self.report(import, "expected `from` after the names being imported").help =
                        Some("an import reads `import name from \"module\"`".into());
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

            if self.at(TokenKind::Comma) {
                self.advance();
            } else if self.at(TokenKind::Name) {
                self.expected(&format!("`,` or {}", stop.describe()), self.current);
                return None;
            }
        }
        Some(())
    }

    /// Whether the current token is an `export` that marks something. Anywhere
    /// else it is a name like any other.
    pub(super) fn at_export(&mut self) -> bool {
        use TokenKind::{Class, Function, Import, LeftBrace, Name, Trait};
        let (word, next) = (self.current, self.next);
        word.kind == Name
            && matches!(next.kind, Class | Function | Import | LeftBrace | Name | Trait)
            && self.scanner.names().text(word.text) == "export"
            && !self.scanner.text()[word.span.end as usize..next.span.start as usize].contains('\n')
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
                self.report(export, "an import cannot be exported as it is written").help =
                    Some("import first, and pass on what is needed: `export { name }`".into());
            }
            _ => {}
        }
        let statement = self.assignment_or_expression();
        let declared = match &statement {
            Stmt::Assign { target: Target::Place(Place::Name(name)), .. } => Some(*name),
            Stmt::Expression(id) => match self.kind(*id) {
                ExprKind::Class(class) => Some(class.name),
                ExprKind::Trait(declared) => Some(declared.name),
                ExprKind::Function(function) => function.name,
                _ => None,
            },
            _ => None,
        };
        match declared {
            Some(name) => self.mark_exported(name, name),
            // Whatever went wrong comes after the `export`.
            None if self.faults.iter().all(|fault| {
                fault.position.is_none_or(|position| position.span.start < export.start)
            }) =>
            {
                self.report(export, "`export` needs something that declares a name").help = Some(
                    "write `export name = value`, or `export { name }` for one declared elsewhere"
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
