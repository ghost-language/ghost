//! `ghost:process`: other programs.
//!
//! What programs see is written in Ghost, in `process/process.gs`. Here is what that calls, and
//! `process/running.rs` has the threads that listen to a program.

mod running;

use super::options::Options;
use super::{Args, part, written};
use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::machine::import::reason;
use crate::ops::fault;
use crate::suggest::nearest;
use crate::value::{Arity, Gc, Map, Outcome, Value};
use running::{End, Running};
use std::collections::HashMap;
use std::env;
use std::io;
use std::path::{Path, is_separator};
use std::process::Command;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// What is written in Ghost.
const CODE: &str = include_str!("process/process.gs");

pub(super) const PARTS: super::Properties = &[
    ("run", |machine| machine.process_part("run")),
    ("shell", |machine| machine.process_part("shell")),
    ("start", |machine| machine.process_part("start")),
    ("Process", |machine| machine.process_part("Process")),
    ("Result", |machine| machine.process_part("Result")),
];

/// What only the code of `process.gs` can call.
const FUNCTIONS: super::Functions = &[
    ("textOf", "output", Arity(1, 1), |machine, args| {
        let bytes = bytes_in(machine.argument(args, 0));
        machine.text(text(bytes))
    }),
    ("runProgram", "run()", Arity(3, 3), |machine, args| {
        let program = machine.string(args, 0)?.to_string();
        let given = arguments(machine, args)?;
        let mut asked = Asked::read(machine, args, 2, &["input", "timeout"])?;
        let folder = asked.command_folder(machine);
        asked.command = Some(command(machine, args, &program, &given, &folder)?);
        asked.run(machine, args, &program)
    }),
    ("runCommand", "shell()", Arity(2, 2), |machine, args| {
        let line = machine.string(args, 0)?;
        let mut asked = Asked::read(machine, args, 1, &["input", "timeout"])?;
        asked.command = Some(shell(&line));
        // The first word says enough about which it was.
        let name = line.split_whitespace().next().unwrap_or_default().to_owned();
        asked.run(machine, args, &name)
    }),
    ("startProgram", "start()", Arity(3, 3), |machine, args| {
        let program = machine.string(args, 0)?.to_string();
        let given = arguments(machine, args)?;
        let mut asked = Asked::read(machine, args, 2, &[])?;
        let folder = asked.command_folder(machine);
        asked.command = Some(command(machine, args, &program, &given, &folder)?);
        let running = asked.start(machine, args, &program)?;
        let id = Value::Integer(running.id.into());
        let number = machine.programs.keep(running);
        Ok(machine.heap.list(vec![Value::Integer(number), id]))
    }),
    ("isRunning", "isRunning", Arity(1, 1), |machine, args| {
        let running = machine.program(args);
        Ok(Value::Bool(running.is_some_and(|running| running.is_running())))
    }),
    ("write", "write()", Arity(2, 2), |machine, args| {
        let bytes = bytes_in(machine.argument(args, 1));
        if let Some(running) = machine.program(args) {
            running.write(bytes);
        }
        Ok(Value::Null)
    }),
    ("readLine", "readLine()", Arity(1, 1), read_line),
    ("finish", "finish()", Arity(1, 1), |machine, args| {
        let Some(running) = machine.program(args) else {
            unreachable!("a program is only forgotten once it is finished")
        };
        let number = machine.integer(args, 0)?;
        running.close();
        let (name, shown) = (args.name, String::new());
        Ok(machine.work(
            move || Box::new(running.finish(None)),
            move |machine, found| {
                machine.programs.running.remove(&number);
                answer(machine, name, &shown, found)
            },
        ))
    }),
    ("stop", "stop()", Arity(1, 1), |machine, args| {
        if let Some(running) = machine.program(args) {
            running.stop(End::Stopped);
        }
        Ok(Value::Null)
    }),
];

/// The programs that this one has started.
#[derive(Default)]
pub(crate) struct Programs {
    /// What is written in Ghost, once a program has asked for any of it.
    pub parts: Option<Gc<Map>>,
    running: HashMap<i64, Arc<Running>>,
    count: i64,
    /// Those that `run()` waits for.
    runs: Vec<Weak<Running>>,
}

impl Programs {
    fn keep(&mut self, running: Arc<Running>) -> i64 {
        self.count += 1;
        self.running.insert(self.count, running);
        self.count
    }

    /// Stops all of them, because this program is over. None is left behind.
    pub fn stop(&mut self) {
        let runs = self.runs.drain(..).filter_map(|running| running.upgrade());
        let all: Vec<_> = self.running.drain().map(|(_, running)| running).chain(runs).collect();
        for running in &all {
            running.stop(End::Stopped);
        }
        let late = Instant::now() + Duration::from_secs(1);
        for running in all {
            running.end_by(late);
        }
    }
}

/// Stops a program once nobody waits for it any more.
struct Wanted(Arc<Running>);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.stop(End::Stopped);
    }
}

impl Machine {
    /// One of the parts that are written in Ghost, by its name.
    fn process_part(&mut self, name: &str) -> Outcome {
        let parts = match self.programs.parts {
            Some(parts) => parts,
            None => {
                let parts = written(self, CODE, FUNCTIONS.iter(), &[])?;
                self.programs.parts = Some(parts);
                parts
            }
        };
        Ok(part(self, parts, name))
    }

    /// The program with the number that a `Process` passes along.
    fn program(&self, args: Args) -> Option<Arc<Running>> {
        match self.argument(args, 0) {
            Value::Integer(number) => self.programs.running.get(&number).cloned(),
            _ => None,
        }
    }
}

/// What a program is started with.
struct Asked {
    command: Option<Command>,
    folder: Option<std::path::PathBuf>,
    changes: Vec<(String, Option<String>)>,
    has_terminal: bool,
    input: Option<Vec<u8>>,
    timeout: Option<Duration>,
}

impl Asked {
    /// Reads the options. `more` are those that not every function has.
    fn read(machine: &mut Machine, args: Args, index: usize, more: &[&str]) -> Outcome<Asked> {
        let known = [&["folder", "env", "terminal"], more].concat();
        let options = Options::new(machine, args, index, &known)?;
        let folder = match options.get(machine, "folder") {
            None => None,
            Some(Value::String(path)) => {
                let folder = machine.files.root().join(&**path);
                if !folder.is_dir() {
                    let name = args.name;
                    let message = format!("`{name}` can't start in `{}`", &**path);
                    let help = "there is no such folder";
                    let fault = Fault::new(Kind::System, message).with_help(help);
                    return Err(Box::new(fault));
                }
                Some(folder)
            }
            Some(other) => return Err(options.refuse("folder", "a path", other, false)),
        };
        let has_terminal = options.boolean(machine, "terminal")?;
        let input = match options.get(machine, "input") {
            None => None,
            Some(value @ (Value::String(_) | Value::Bytes(_))) if !has_terminal => {
                Some(bytes_in(value))
            }
            Some(value) => {
                let is_kind = matches!(value, Value::String(_) | Value::Bytes(_));
                let wanted = match is_kind {
                    true => "left out, as it comes from the `terminal`",
                    false => "a string or bytes",
                };
                return Err(options.refuse("input", wanted, value, is_kind));
            }
        };
        let timeout = match options.decimal(machine, "timeout")? {
            None => None,
            Some(time) => match Duration::try_from_secs_f64(time / 1000.0) {
                Ok(time) if !time.is_zero() => Some(time),
                _ => {
                    let value = options.get(machine, "timeout").unwrap_or(Value::Null);
                    let wanted = "milliseconds, more than zero";
                    return Err(options.refuse("timeout", wanted, value, true));
                }
            },
        };
        let changes = changes(machine, &options)?;
        Ok(Asked { command: None, folder, changes, has_terminal, input, timeout })
    }

    fn command_folder(&self, machine: &mut Machine) -> std::path::PathBuf {
        self.folder.clone().unwrap_or_else(|| machine.files.root().to_owned())
    }

    /// The command, with all that was asked for.
    fn prepared(&mut self, machine: &mut Machine) -> Command {
        let folder = self.command_folder(machine);
        let mut command = self.command.take().expect("it was given one");
        command.current_dir(folder);
        for (name, value) in &self.changes {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // What has been printed until now comes first.
        machine.flush();
        command
    }

    fn start(&mut self, machine: &mut Machine, args: Args, shown: &str) -> Outcome<Arc<Running>> {
        let command = self.prepared(machine);
        Running::start(command, self.has_terminal).map_err(|why| unstarted(args, shown, &why))
    }

    /// Runs it, and answers a promise of how it ends.
    fn run(mut self, machine: &mut Machine, args: Args, shown: &str) -> Outcome {
        let timeout = self.timeout;
        if self.has_terminal && machine.has_app() {
            let command = self.prepared(machine);
            let ended = machine.lend_terminal(|| {
                Running::start(command, true).map(|running| running.finish(timeout))
            });
            let ended = ended.expect("there is an app").map_err(|why| unstarted(args, shown, &why));
            let answer = answer(machine, args.name, shown, Box::new(ended?))?;
            let (value, promise) = machine.new_promise(false);
            machine.settle(promise, Ok(answer));
            return Ok(value);
        }
        let running = self.start(machine, args, shown)?;
        if let Some(input) = self.input.take() {
            running.write(input);
        }
        running.close();
        let wanted = Wanted(running.clone());
        machine.programs.runs.retain(|running| running.strong_count() > 0);
        machine.programs.runs.push(Arc::downgrade(&running));
        let (name, shown) = (args.name, shown.to_owned());
        Ok(machine.work(
            move || Box::new(running.finish(timeout)),
            move |machine, found| {
                // It has been wanted until now.
                drop(wanted);
                answer(machine, name, &shown, found)
            },
        ))
    }
}

/// What a program has ended with, for the constructor of `Result`.
fn answer(
    machine: &mut Machine,
    name: &str,
    shown: &str,
    found: Box<dyn std::any::Any + Send>,
) -> Outcome {
    let found = found.downcast::<(End, Vec<u8>, Vec<u8>)>().expect("that is what it answers");
    let (end, output, errors) = *found;
    let code = match end {
        End::Code(code) => code,
        End::Late => {
            let message = format!("`{name}` has stopped `{shown}`, which took too long");
            return Err(fault(Kind::System, message));
        }
        End::TooMuch => {
            let message = format!("`{name}` has stopped `{shown}`, which printed too much");
            let help = "`start()` reads what a program prints line by line";
            return Err(Box::new(Fault::new(Kind::System, message).with_help(help)));
        }
        End::Stopped => unreachable!("that has a code"),
    };
    let output = machine.heap.bytes(output);
    let errors = machine.text(text(errors))?;
    Ok(machine.heap.list(vec![Value::Integer(code.into()), output, errors]))
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|wrong| String::from_utf8_lossy(wrong.as_bytes()).into_owned())
}

fn bytes_in(value: Value) -> Vec<u8> {
    match value {
        Value::String(text) => text.as_bytes().to_vec(),
        Value::Bytes(bytes) => bytes.read().clone(),
        _ => unreachable!("nothing else is let through"),
    }
}

/// The list of what a program is given.
fn arguments(machine: &mut Machine, args: Args) -> Outcome<Vec<String>> {
    let list = machine.list(args, 1)?;
    let given = list.snapshot().into_iter().map(|value| match value {
        Value::String(text) => Ok(text.to_string()),
        Value::Integer(_) | Value::Decimal(_) => Ok(display::text(value)),
        other => {
            let (name, got) = (args.name, other.described());
            let message =
                format!("`{name}` can only give a program strings and numbers, got {got}");
            Err(Box::new(Fault::new(Kind::Argument, message).about(Part::Argument(1), other)))
        }
    });
    given.collect()
}

/// What `env` changes: a value for a name, or that there is none.
fn changes(machine: &mut Machine, options: &Options) -> Outcome<Vec<(String, Option<String>)>> {
    let map = match options.get(machine, "env") {
        None => return Ok(Vec::new()),
        Some(Value::Map(map)) => map,
        Some(other) => return Err(options.refuse("env", "a map", other, false)),
    };
    let changes = map.snapshot().into_iter().map(|(key, value)| {
        let name = display::text(key);
        if name.is_empty() || name.contains(['=', '\0']) {
            let wanted = "a map of names, which have no `=` in them";
            return Err(options.refuse("env", wanted, key, true));
        }
        match value {
            Value::Null => Ok((name, None)),
            Value::String(_) | Value::Integer(_) | Value::Decimal(_) | Value::Bool(_) => {
                Ok((name, Some(display::text(value))))
            }
            other => {
                let wanted = "a map of strings, numbers and booleans";
                Err(options.refuse("env", wanted, other, false))
            }
        }
    });
    changes.collect()
}

/// What starts a program.
fn command(
    machine: &mut Machine,
    args: Args,
    program: &str,
    given: &[String],
    folder: &Path,
) -> Outcome<Command> {
    if program.is_empty() {
        let message = format!("`{}` expects the name of a program, got an empty string", args.name);
        let value = machine.argument(args, 0);
        return Err(Box::new(Fault::new(Kind::Value, message).about(Part::Argument(0), value)));
    }
    let mut command = if program.contains(is_separator) {
        // Otherwise it depends on the system from where it is looked for.
        Command::new(folder.join(program))
    } else {
        found(program)
    };
    command.args(given);
    Ok(command)
}

/// What a program's file can end with on Windows.
const ENDINGS: [&str; 3] = ["exe", "cmd", "bat"];

/// The program of a name without a path. Windows only looks for `.exe` by itself, but much of
/// what comes with `npm`, among others, is a `.cmd`.
fn found(program: &str) -> Command {
    if cfg!(windows) && !program.contains('.') {
        for folder in folders() {
            for ending in ENDINGS {
                let path = folder.join(format!("{program}.{ending}"));
                if path.is_file() {
                    return Command::new(path);
                }
            }
        }
    }
    Command::new(program)
}

/// Where programs are looked for.
fn folders() -> Vec<std::path::PathBuf> {
    env::var_os("PATH").map(|path| env::split_paths(&path).collect()).unwrap_or_default()
}

/// What runs a line as somebody would type it.
fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd");
        // It has rules of its own for quotes, so it gets the line as it is.
        command.raw_arg(format!("/D /S /C \"{line}\""));
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.args(["-c", line]);
        command
    }
}

/// The fault of a program that could not be started.
#[cold]
fn unstarted(args: Args, shown: &str, why: &io::Error) -> Box<Fault> {
    let name = args.name;
    if why.kind() != io::ErrorKind::NotFound {
        let why = reason(why);
        return fault(Kind::System, format!("`{name}` can't start `{shown}`: {why}"));
    }
    let message = format!("`{name}` can't find a program `{shown}`");
    let fault = Fault::new(Kind::System, message);
    if let Some((program, first)) = shown.split_once(' ') {
        let call = name.trim_end_matches("()");
        let given = format!("`{call}(\"{program}\", [\"{first}\"])`");
        let help = format!("what it is given goes into a list, as in {given}");
        return Box::new(fault.with_help(help));
    }
    let mut names = Vec::new();
    for folder in folders() {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        names.extend(files.filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            // Nobody writes the ending that Windows gives it.
            let known = |ending: &str| ENDINGS.iter().any(|it| it.eq_ignore_ascii_case(ending));
            Some(match name.rsplit_once('.') {
                Some((name, ending)) if cfg!(windows) && known(ending) => name.to_owned(),
                _ => name,
            })
        }));
    }
    match nearest(shown, names.iter().map(String::as_str)) {
        Some(meant) => Box::new(fault.with_help(format!("did you mean `{meant}`?"))),
        None => Box::new(fault),
    }
}

/// A promise of the next line that a program prints, which is null after the last.
fn read_line(machine: &mut Machine, args: Args) -> Outcome {
    let line = match machine.program(args) {
        None => Some(None),
        Some(running) => match running.line_now() {
            Some(line) => Some(line),
            None => {
                let wanted = Arc::new(());
                let still = Arc::downgrade(&wanted);
                return Ok(machine.work(
                    move || Box::new(running.line(|| still.strong_count() > 0)),
                    move |machine, found| {
                        drop(wanted);
                        let line = found.downcast::<Option<Vec<u8>>>().expect("it is a line");
                        line.map_or(Ok(Value::Null), |line| machine.text(text(line)))
                    },
                ));
            }
        },
    };
    let line = line.flatten().map(|line| machine.text(text(line))).transpose()?;
    let (value, promise) = machine.new_promise(false);
    machine.settle(promise, Ok(line.unwrap_or(Value::Null)));
    Ok(value)
}
