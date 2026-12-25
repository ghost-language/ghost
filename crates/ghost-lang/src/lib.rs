//! The Ghost scripting language.
//!
//! This is the Rust implementation, under construction: see `RUST.md` in the
//! repository.
//!
//! ```
//! let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
//! if let Err(faults) = ghost.run("main.gs", "console.log(1 + 1);") {
//!     for fault in &faults {
//!         eprintln!("{}", ghost.render(fault, ghost_lang::color::Profile::Plain));
//!     }
//! }
//! ```

mod bindings;
mod broadcast;
mod bytecode;
mod class;
pub mod color;
mod compiler;
pub mod convert;
mod date;
mod difference;
mod display;
mod explain;
pub mod fault;
pub mod format;
mod heap;
mod highlight;
pub mod host;
mod interpreter;
mod items;
mod library;
mod machine;
mod map;
pub mod names;
mod ops;
pub mod parser;
pub mod render;
pub mod scanner;
pub mod source;
mod styled;
mod suggest;
pub mod token;
pub mod tree;
mod value;
mod zone;

pub use interpreter::{Interpreter, Reloaded, Stopper, Test, Tested, Variable, Written};
pub use machine::check::Checker;
pub use machine::check::asking::{Entry, Meaning, Sort};

/// Runs the examples in the page about embedding.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/embedding.md")]
struct Guide;
