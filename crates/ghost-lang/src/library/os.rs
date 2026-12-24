//! `os`: the process a program runs in.

use super::Args;
use crate::fault::Kind;
use crate::machine::{Machine, stopped};
use crate::ops::fault;
use crate::value::{Arity, Outcome, Value};
use std::env::consts::OS;
use std::thread;
use std::time::{Duration, Instant};

pub(super) const METHODS: super::Functions = &[
    ("args", "os.args()", Arity(0, 0), |machine, _| {
        let arguments = machine.arguments.iter().map(|text| machine.heap.string(text.as_str()));
        let arguments = arguments.collect();
        Ok(machine.heap.list(arguments))
    }),
    ("exit", "os.exit()", Arity(1, 2), exit),
    ("sleep", "os.sleep()", Arity(1, 1), sleep),
];

pub(super) const PROPERTIES: super::Properties = &[("name", |machine| {
    // The name programs have always seen.
    Ok(machine.heap.string(if OS == "macos" { "darwin" } else { OS }))
})];

/// `os.exit(status, message)`. Whoever runs the program decides what that does
/// to the process, so this only ends the program. The fault is never seen.
fn exit(machine: &mut Machine, args: Args) -> Outcome {
    let status = machine.integer(args, 0)?;
    if args.count == 2 {
        let message = machine.string(args, 1)?;
        machine.print(&format!("{}\n", &**message))?;
    }
    machine.exit = Some(status as i32);
    Err(fault(Kind::System, "the program ended itself").finally())
}

/// How long a sleeping program may take to notice that it has been stopped.
const NAP: Duration = Duration::from_millis(20);

/// `os.sleep(milliseconds)`.
fn sleep(machine: &mut Machine, args: Args) -> Outcome {
    let time = machine.integer(args, 0)?;
    let Ok(time) = u64::try_from(time) else {
        let message = format!("`{}` expects a duration of zero or greater, got {time}", args.name);
        return Err(fault(Kind::Value, message));
    };
    // What has been printed should be seen by now.
    machine.flush();
    let (start, time) = (Instant::now(), Duration::from_millis(time));
    while let Some(left) = time.checked_sub(start.elapsed()).filter(|left| !left.is_zero()) {
        if machine.is_stopped() {
            return Err(stopped());
        }
        thread::sleep(left.min(NAP));
    }
    Ok(Value::Null)
}
