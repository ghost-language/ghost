//! The Ghost scripting language.
//!
//! An [`Interpreter`] runs programs, and a program in Rust gives it modules and classes
//! of its own: see `docs/embedding.md` in the repository.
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
mod bytes;
mod class;
pub mod color;
pub mod commands;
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
mod html;
mod interpreter;
mod items;
mod keyboard;
mod library;
mod machine;
mod map;
mod matrix;
pub mod names;
mod ops;
pub mod parser;
pub mod render;
pub mod scanner;
mod screen;
pub mod source;
mod styled;
mod suggest;
mod text;
pub mod token;
pub mod tree;
mod tty;
mod value;
mod zone;

pub use interpreter::{Interpreter, Reloaded, Stopper, Test, Tested, Variable, Written};
pub use machine::check::Checker;
pub use machine::check::asking::{Entry, Meaning, Sort};

/// The pages about what comes with Ghost, for an editor that shows them. [`Checker::for_editing`]
/// knows them, and [`Checker::add_page`] adds those about something else.
pub mod reference {
    pub use crate::machine::check::reference::{Example, PAGES, Page, Part};
}

/// Runs the examples in the page about embedding.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/embedding.md")]
struct Guide;
