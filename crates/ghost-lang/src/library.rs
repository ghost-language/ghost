//! What a program can use without writing it: `console`, `type()`, and the
//! methods of lists, maps and strings.
//!
//! Only what the machine is tested with is here so far. The rest is listed by
//! name, so that using it says what is missing and not that it does not exist.

use crate::fault::{Fault, Kind};
use crate::machine::{Args, Machine};
use crate::names::{Names, Symbol};
use crate::ops::{self, fault};
use crate::value::{Gc, Heap, List, Module, Native, Outcome, Str, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};

/// The modules a program can import as `ghost:name`.
pub(crate) const MODULES: [&str; 10] =
    ["console", "date", "file", "ghost", "http", "json", "math", "os", "path", "random"];

/// The methods still to be written, for each type that has methods.
const LIST_METHODS: &str = "chunk concat contains each every fill filter find findIndex first \
    flatMap flatten indexOf insertAt isEmpty join last map pop reduce removeAt reverse shift \
    slice some sort tail toString unique unshift";
const MAP_METHODS: &str = "entries get has keys length merge remove set toString values";
const STRING_METHODS: &str = "charAt contains endsWith find findAll format indexOf isEmpty \
    lastIndexOf matches padEnd padStart repeat replace reverse slice split startsWith \
    toLowerCase toUpperCase toString toNumber trim trimEnd trimStart";
const NUMBER_METHODS: &str = "round floor ceil abs pow clamp isNaN isFinite isInfinite isInteger \
    isEven isOdd isNegative isPositive isZero toString";

/// Whether a method exists that is not written yet.
pub(crate) fn is_planned(receiver: Value, name: &str) -> bool {
    let methods = match receiver {
        Value::List(_) => LIST_METHODS,
        Value::Map(_) => MAP_METHODS,
        Value::String(_) => STRING_METHODS,
        Value::Integer(_) | Value::Decimal(_) => NUMBER_METHODS,
        // Everything has this one.
        _ => "toString",
    };
    methods.split_whitespace().any(|method| method == name)
}

pub(crate) type ListMethod = fn(&mut Machine, Gc<List>, Args) -> Outcome;
pub(crate) type StringMethod = fn(&mut Machine, Gc<Str>, Args) -> Outcome;

/// The methods of the built-in types.
pub(crate) struct Methods {
    pub list: HashMap<Symbol, ListMethod>,
    pub string: HashMap<Symbol, StringMethod>,
}

impl Methods {
    pub fn new(names: &mut Names) -> Methods {
        let mut methods = Methods { list: HashMap::new(), string: HashMap::new() };
        methods.list.insert(names.intern("push"), |machine, list, args| {
            exactly("list.push()", args, 1)?;
            if list.len() >= ops::MAX_ITEMS {
                return Err(too_long());
            }
            list.push(machine.argument(args, 0));
            Ok(Value::Integer(list.len() as i64))
        });
        methods.list.insert(names.intern("length"), |_, list, args| {
            exactly("list.length()", args, 0)?;
            Ok(Value::Integer(list.len() as i64))
        });
        methods.string.insert(names.intern("length"), |_, text, args| {
            exactly("string.length()", args, 0)?;
            Ok(Value::Integer(text.chars().count() as i64))
        });
        methods
    }
}

/// The names that need no import.
pub(crate) fn builtins(heap: &mut Heap, names: &mut Names) -> HashMap<Symbol, Value> {
    type Method = fn(&mut Machine, Args) -> Outcome;
    let console: [(&str, Method); 8] = [
        ("log", |machine, args| print_line(machine, args, None)),
        ("info", |machine, args| print_line(machine, args, Some("info"))),
        ("warn", |machine, args| print_line(machine, args, Some("warning"))),
        ("error", |machine, args| print_line(machine, args, Some("error"))),
        ("write", |machine, args| {
            let text = joined(machine, args);
            machine.print(&text)
        }),
        ("newLine", |machine, _| machine.print("\n")),
        ("read", read),
        ("clear", |machine, _| {
            // Anywhere but on a terminal there is nothing to clear.
            machine.print(if machine.on_terminal { "\x1b[H\x1b[2J\x1b[3J" } else { "" })
        }),
    ];
    let methods = console.map(|(name, run)| (names.intern(name), heap.add(Native { run })));
    let console = Module { name: "console", methods: methods.into() };
    let type_of = Native {
        run: |machine, args| {
            exactly("type()", args, 1)?;
            let name = machine.argument(args, 0).type_name();
            Ok(machine.heap.string(name))
        },
    };
    HashMap::from([
        (names.intern("console"), Value::Module(heap.add(console))),
        (names.intern("type"), Value::Native(heap.add(type_of))),
    ])
}

#[cold]
pub(crate) fn too_long() -> Box<Fault> {
    fault(Kind::Value, format!("a list cannot have more than {} elements", ops::MAX_ITEMS))
}

fn counted(count: usize) -> String {
    format!("{count} argument{}", if count == 1 { "" } else { "s" })
}

/// Checks that a call has as many arguments as it needs.
fn exactly(name: &str, args: Args, want: usize) -> Outcome<()> {
    if args.count == want {
        return Ok(());
    }
    let message = format!("`{name}` expects {}, got {}", counted(want), args.count);
    Err(fault(Kind::Argument, message))
}

/// The same for one that may be given more, which are ignored.
#[cold]
pub(crate) fn too_few(name: &str, count: usize, want: usize) -> Box<Fault> {
    let message = format!("`{name}` expects at least {}, got {count}", counted(want));
    fault(Kind::Argument, message)
}

fn joined(machine: &mut Machine, args: Args) -> String {
    let mut text = String::new();
    for index in 0..args.count {
        if index > 0 {
            text.push(' ');
        }
        crate::display::write(&mut text, machine.argument(args, index));
    }
    text
}

fn print_line(machine: &mut Machine, args: Args, label: Option<&str>) -> Outcome {
    let mut line = joined(machine, args);
    if let Some(label) = label
        && args.count > 0
    {
        let profile = machine.profile;
        let label = match label {
            "error" => profile.error(label),
            "warning" => profile.warning(label),
            _ => profile.debug(label),
        };
        line.insert_str(0, &format!("{label}: "));
    }
    line.push('\n');
    machine.print(&line)
}

/// `console.read(prompt)`: a line without its ending, or null after the last.
fn read(machine: &mut Machine, args: Args) -> Outcome {
    if args.count > 1 {
        let message =
            format!("`console.read()` expects between 0 and 1 arguments, got {}", args.count);
        return Err(fault(Kind::Argument, message));
    }
    if args.count == 1 {
        let Value::String(prompt) = machine.argument(args, 0) else {
            let got = machine.argument(args, 0).type_name();
            let message = format!("`console.read()` expects argument 1 to be a string, got {got}");
            return Err(fault(Kind::Argument, message));
        };
        machine.print(&prompt)?;
    }
    machine.flush();
    let mut line = Vec::new();
    match std::io::stdin().lock().read_until(b'\n', &mut line) {
        Ok(0) => Ok(Value::Null),
        Ok(_) => {
            let line = String::from_utf8_lossy(&line);
            let line = line.strip_suffix('\n').unwrap_or(&line);
            Ok(machine.heap.string(line.strip_suffix('\r').unwrap_or(line)))
        }
        Err(why) => Err(fault(Kind::System, format!("cannot read from the terminal: {why}"))),
    }
}

impl Machine {
    /// Writes to wherever the program's output goes.
    fn print(&mut self, text: &str) -> Outcome {
        match self.out.write_all(text.as_bytes()) {
            Ok(()) => Ok(Value::Null),
            Err(why) => Err(fault(Kind::System, format!("cannot write the output: {why}"))),
        }
    }

    /// Sends on anything printed that is still waiting. There is nobody left to
    /// tell if it fails.
    pub fn flush(&mut self) {
        let _ = self.out.flush();
    }
}
