//! `Html`: what a page is made of. Tags make it, and so does `new Html()`.

use super::Functions;
use super::arguments::Args;
use crate::machine::Machine;
use crate::value::{Arity, Outcome, Value};

pub(super) const MAKE: Functions = &[("Html", "new Html()", Arity(1, 1), make)];

/// Text that a program vouches for: nothing in it is escaped.
fn make(machine: &mut Machine, args: Args) -> Outcome {
    if let made @ Value::Html(_) = machine.argument(args, 0) {
        return Ok(made);
    }
    let text = machine.string(args, 0)?;
    machine.html(text.to_string())
}
