//! Names and strings, each stored once and compared as a number.

use std::collections::HashMap;
use std::rc::Rc;

/// A name or string held by [`Names`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Symbol(u32);

impl Symbol {
    /// Its number, counting from nought, for a table kept beside the names.
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// The table behind every [`Symbol`].
#[derive(Debug, Default)]
pub struct Names {
    all: Vec<Rc<str>>,
    known: HashMap<Rc<str>, Symbol>,
}

impl Names {
    /// The symbol for a piece of text, the same one every time.
    pub fn intern(&mut self, text: &str) -> Symbol {
        if let Some(&symbol) = self.known.get(text) {
            return symbol;
        }
        let symbol = Symbol(self.all.len() as u32);
        let text: Rc<str> = text.into();
        self.all.push(text.clone());
        self.known.insert(text, symbol);
        symbol
    }

    /// The text behind a symbol.
    pub fn text(&self, symbol: Symbol) -> &str {
        &self.all[symbol.0 as usize]
    }
}
