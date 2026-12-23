//! The Ghost scripting language.
//!
//! This is the Rust implementation, under construction: see `RUST.md` in the
//! repository. So far it runs programs that need no imports, which leaves out
//! the library's modules.
//!
//! ```
//! let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
//! if let Err(faults) = ghost.run("main.gs", "console.log(1 + 1)") {
//!     for fault in &faults {
//!         eprintln!("{}", ghost.render(fault, ghost_lang::color::Profile::Plain));
//!     }
//! }
//! ```

mod broadcast;
mod bytecode;
mod class;
pub mod color;
mod compiler;
mod display;
pub mod fault;
mod interpreter;
mod library;
mod machine;
mod map;
pub mod names;
mod ops;
pub mod parser;
mod render;
pub mod scanner;
pub mod source;
mod suggest;
pub mod token;
pub mod tree;
mod value;

pub use interpreter::{Interpreter, Stopper};
