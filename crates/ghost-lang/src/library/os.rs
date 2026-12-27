//! `os`: the process a program runs in.

use super::Args;
use crate::fault::Kind;
use crate::machine::{Machine, stopped};
use crate::ops::fault;
use crate::value::{Arity, Key, Map, Outcome, Value};
use std::env::{self, consts::OS};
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

pub(super) const PROPERTIES: super::Properties = &[
    ("name", |machine| {
        // The name programs have always seen.
        Ok(machine.heap.string(if OS == "macos" { "darwin" } else { OS }))
    }),
    ("env", |machine| {
        let map = machine.heap.add(Map::default());
        let mut all: Vec<_> = env::vars_os().collect();
        all.sort_unstable();
        for (name, value) in all {
            let name = machine.heap.string(name.to_string_lossy());
            let name = Key::new(name).expect("a string is a key");
            let value = machine.heap.string(value.to_string_lossy());
            map.set(&mut machine.heap, name, value);
        }
        Ok(Value::Map(map))
    }),
    ("folder", |machine| {
        let folder = env::current_dir().unwrap_or_default();
        Ok(machine.heap.string(folder.to_string_lossy()))
    }),
    ("home", |machine| {
        let home = env::home_dir().filter(|home| !home.as_os_str().is_empty());
        Ok(home.map_or(Value::Null, |home| machine.heap.string(home.to_string_lossy())))
    }),
    ("temp", |machine| {
        let folder = env::temp_dir();
        let folder = folder.to_string_lossy();
        // macOS and Windows have a separator at its end.
        Ok(machine.heap.string(super::path::clean(&folder)))
    }),
];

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

/// `os.sleep(milliseconds)`, during which nothing else runs.
fn sleep(machine: &mut Machine, args: Args) -> Outcome {
    let time = super::timer::milliseconds(machine, args)?;
    // What has been printed should be seen by now.
    machine.flush();
    let start = Instant::now();
    while let Some(left) = time.checked_sub(start.elapsed()).filter(|left| !left.is_zero()) {
        if machine.is_stopped() {
            return Err(stopped());
        }
        thread::sleep(left.min(NAP));
    }
    Ok(Value::Null)
}
