//! `ghost`: the interpreter, as a program sees it.

use super::Args;
use crate::display;
use crate::fault::Kind;
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Outcome, Value};

pub(super) const METHODS: super::Functions = &[
    ("abort", "ghost.abort()", Arity(1, 1), abort),
    ("execute", "ghost.execute()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        machine.execute_text(args, &text)
    }),
    ("identifiers", "ghost.identifiers()", Arity(0, 0), |machine, _| {
        let names = machine.identifiers();
        Ok(machine.heap.list(names))
    }),
];

pub(super) const PROPERTIES: super::Properties =
    &[("version", |machine| Ok(machine.heap.string(env!("CARGO_PKG_VERSION"))))];

/// `ghost.abort(reason)`: ends the program with a fault of its own, unless the
/// reason is null.
fn abort(machine: &mut Machine, args: Args) -> Outcome {
    match machine.argument(args, 0) {
        Value::Null => Ok(Value::Null),
        reason @ Value::String(_) => Err(fault(Kind::Value, display::text(reason))),
        other => {
            let (name, got) = (args.name, other.type_name());
            let message = format!("`{name}` expects argument 1 to be a string or null, got {got}");
            Err(fault(Kind::Argument, message))
        }
    }
}
