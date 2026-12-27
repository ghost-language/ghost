//! Names and strings, each stored once and compared as a number.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

/// A name or string held by [`Names`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Symbol(u32);

/// Names that every table has from the start, so that they can be told by number.
macro_rules! known {
    ($($name:ident $text:literal $number:literal)*) => {
        impl Symbol {
            $(pub(crate) const $name: Symbol = Symbol($number);)*
        }

        const KNOWN: &[(Symbol, &str)] = &[$((Symbol::$name, $text)),*];
    };
}

known! {
    THIS "this" 0
    // What a program calls to run text, and to ask which names it can use.
    EXECUTE "execute" 1
    IDENTIFIERS "identifiers" 2
    CONSTRUCTOR "constructor" 3
    TO_STRING "toString" 4
    // Words that only mean something where they can, and are names elsewhere.
    ABSTRACT "abstract" 5
    GET "get" 6
    IMPLEMENTS "implements" 7
    INSTANCEOF "instanceof" 8
    INTERFACE "interface" 9
    IS "is" 10
    PRIVATE "private" 11
    PROTECTED "protected" 12
    PUBLIC "public" 13
    READONLY "readonly" 14
    SET "set" 15
    STATIC "static" 16
    ENUM "enum" 17
    // What every case of an enum has, and what the enum itself does.
    NAME "name" 18
    VALUE "value" 19
    CASES "cases" 20
    FROM "from" 21
    // An argument that is taken apart. No program can have a name like it.
    ARGUMENT "(argument)" 22
    // The types that are no classes.
    NULL "null" 23
    BOOLEAN "boolean" 24
    NUMBER "number" 25
    STRING "string" 26
    LIST "list" 27
    MAP "map" 28
    FUNCTION "function" 29
    DATE "date" 30
    DURATION "duration" 31
    // What is in a tag, among its attributes.
    CHILDREN "children" 32
    // A word as those above are, and what a type calls a set.
    TYPE "type" 33
    SETS "Set" 34
}

impl Symbol {
    /// Its number, counting from nought, for a table kept beside the names.
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// Something for each of a number of names.
pub(crate) type Symbols<T> = HashMap<Symbol, T, BuildHasherDefault<SymbolHasher>>;

/// Hashes the number of a symbol, which nobody outside can choose.
#[derive(Default)]
pub(crate) struct SymbolHasher(u64);

impl Hasher for SymbolHasher {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|byte| self.write_u32((*byte).into()));
    }

    fn write_u32(&mut self, number: u32) {
        let mixed = (self.0 ^ u64::from(number)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        // The table looks at both ends of a hash.
        self.0 = mixed ^ (mixed >> 32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The table behind every [`Symbol`].
#[derive(Debug)]
pub struct Names {
    all: Vec<Rc<str>>,
    known: HashMap<Rc<str>, Symbol>,
}

impl Default for Names {
    fn default() -> Names {
        let mut names = Names { all: Vec::new(), known: HashMap::new() };
        for (symbol, text) in KNOWN {
            let made = names.intern(text);
            debug_assert_eq!(made, *symbol, "{text} is out of order");
        }
        names
    }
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

    /// The symbol for a piece of text, if there is one already.
    pub(crate) fn find(&self, text: &str) -> Option<Symbol> {
        self.known.get(text).copied()
    }

    /// The text behind a symbol.
    pub fn text(&self, symbol: Symbol) -> &str {
        &self.all[symbol.0 as usize]
    }

    /// The same, to be kept.
    pub(crate) fn shared(&self, symbol: Symbol) -> Rc<str> {
        self.all[symbol.0 as usize].clone()
    }
}
