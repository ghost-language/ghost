//! The Ghost scripting language.
//!
//! This is the Rust implementation, under construction: see `RUST.md` in the
//! repository. So far it reads Ghost source into a [`tree::Tree`] and reports
//! what is wrong with it.
//!
//! ```
//! use ghost_lang::{color::Profile, names::Names, parser, source::Sources};
//!
//! let mut sources = Sources::default();
//! let mut names = Names::default();
//! let main = sources.add("main.gs", "x = )");
//!
//! let faults = parser::parse(&sources, main, &mut names).unwrap_err();
//! assert!(faults[0].render(&sources, Profile::Plain).starts_with("syntax error: `)` cannot"));
//! ```

pub mod color;
pub mod fault;
pub mod names;
pub mod parser;
mod render;
pub mod scanner;
pub mod source;
pub mod token;
pub mod tree;
