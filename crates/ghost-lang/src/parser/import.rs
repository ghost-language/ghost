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

use super::Parser;
use crate::source::Span;
use crate::token::TokenKind;
use crate::tree::{ExprId, ExprKind, Import, ModuleName, Name};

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
        if import.everything && self.blocks > 0 {
            self.report(span, "`import *` can only appear at the top level of a file").help =
                Some("name what is needed instead: `import { a, b } from \"module\"`".into());
        }
        self.add(ExprKind::Import(Box::new(import)), span)
    }

    /// Reads the rest of `import "path"`, starting on the path.
    fn whole_module(&mut self) -> Option<Import> {
        let path = self.current;
        let mut module = ModuleName::FromPath;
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
}
