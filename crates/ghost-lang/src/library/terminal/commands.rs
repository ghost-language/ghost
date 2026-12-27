//! `Command`: what a program can be told to do, where it is started. [`crate::commands`] has
//! how that is written and read.

use super::super::{Args, Functions};
use crate::commands::{Command, Given, Mistake, Program, Wanted};
use crate::fault::{Fault, Kind, Part};
use crate::library::options::Options;
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Key, Map, Outcome, Value};
use std::path::Path;

/// What only the code of `commands.gs` can call.
pub(super) const FUNCTIONS: Functions = &[
    ("add", "Command.add()", Arity(2, 2), |machine, args| {
        let (signature, about) = (machine.string(args, 0)?, machine.string(args, 1)?);
        let refuse = |machine: &Machine, mistake: Mistake| {
            let message = format!("`{}` can't read this: {}", args.name, mistake.message);
            let mut fault = Fault::new(Kind::Value, message);
            fault.help = mistake.help;
            Err(Box::new(fault.about(Part::Argument(0), machine.argument(args, 0))))
        };
        let command = match Command::read(&signature, &about) {
            Ok(command) => command,
            Err(mistake) => return refuse(machine, mistake),
        };
        let name = command.name();
        if machine.terminal.commands.iter().any(|other| other.name() == name) {
            let message = match name.as_str() {
                "" => "there is one already that has no name".to_owned(),
                name => format!("there is a command `{name}` already"),
            };
            return refuse(machine, Mistake { message, help: None });
        }
        machine.terminal.commands.push(command);
        Ok(Value::Null)
    }),
    ("find", "Command.run()", Arity(1, 1), find),
    ("fail", "Command.fail()", Arity(1, 1), |machine, args| {
        let message = machine.string(args, 0)?.to_string();
        end_with(machine, &Mistake { message, help: None }, 1)
    }),
];

/// `Command.run(options)`: which command is wanted, with what it takes. A page of help and a
/// mistake end the program.
fn find(machine: &mut Machine, args: Args) -> Outcome {
    let known = ["name", "version", "about", "arguments"];
    let options = Options::new(machine, args, 0, &known)?;
    let text = |machine: &mut Machine, name| match options.get(machine, name) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.to_string())),
        Some(other) => Err(options.refuse(name, "a string", other, false)),
    };
    let (name, version, about) =
        (text(machine, "name")?, text(machine, "version")?, text(machine, "about")?);
    let given = match options.get(machine, "arguments") {
        None => machine.arguments.iter().skip(1).cloned().collect(),
        Some(Value::List(list)) => {
            let given = list.snapshot().into_iter().map(|part| match part {
                Value::String(part) => Ok(part.to_string()),
                Value::Integer(_) | Value::Decimal(_) => Ok(crate::display::text(part)),
                other => {
                    let wanted = "a list of strings and numbers";
                    Err(options.refuse("arguments", wanted, other, false))
                }
            });
            given.collect::<Outcome<Vec<_>>>()?
        }
        Some(other) => return Err(options.refuse("arguments", "a list", other, false)),
    };
    // Without a name it is called what its file is.
    let name = name.unwrap_or_else(|| {
        let file = machine.arguments.first().map_or("program", String::as_str);
        let name = Path::new(file).file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    });
    if machine.terminal.commands.is_empty() {
        let help = "`Command.add()` adds one";
        let fault = Fault::new(Kind::Value, "there is no command that could be run");
        return Err(Box::new(fault.with_help(help)));
    }
    let program = Program {
        name: &name,
        version: version.as_deref(),
        about: about.as_deref().unwrap_or_default(),
        commands: &machine.terminal.commands,
    };
    match program.find(&given, machine.profile, machine.screen().0) {
        Ok(Wanted::Command(place, given)) => {
            let map = machine.heap.add(Map::default());
            for (name, value) in given {
                let name = Key::new(machine.heap.string(name)).expect("a string is a key");
                let value = written(machine, value);
                map.set(&mut machine.heap, name, value);
            }
            Ok(machine.heap.list(vec![Value::Integer(place as i64), Value::Map(map)]))
        }
        Ok(Wanted::Text(text)) => {
            machine.print(&text)?;
            end(machine, 0)
        }
        Err(mistake) => end_with(machine, &mistake, 2),
    }
}

fn written(machine: &mut Machine, value: Given) -> Value {
    match value {
        Given::Nothing => Value::Null,
        Given::Flag(value) => Value::Bool(value),
        Given::Text(text) => machine.heap.string(text),
        Given::Integer(number) => Value::Integer(number),
        Given::Decimal(number) => Value::Decimal(number),
        Given::Many(all) => {
            let all = all.into_iter().map(|text| machine.heap.string(text)).collect();
            machine.heap.list(all)
        }
    }
}

/// Tells whoever has started the program what is wrong, and ends it.
fn end_with(machine: &mut Machine, mistake: &Mistake, status: i32) -> Outcome {
    let text = mistake.render(machine.problem_profile());
    machine.complain(&text)?;
    end(machine, status)
}

fn end(machine: &mut Machine, status: i32) -> Outcome {
    machine.exit = Some(status);
    Err(fault(Kind::System, "the program ended itself").finally())
}
