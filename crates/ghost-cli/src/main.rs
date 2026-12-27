//! The `ghost` command: it runs a file, or what is typed at a prompt.

mod check;
mod convert;
mod editor;
mod files;
mod format;
mod history;
mod interrupt;
mod memory;
mod options;
mod terminal;
mod test;

use ghost_lang::Interpreter;
use ghost_lang::color::{Profile, Role};
use ghost_lang::commands::Mistake;
use ghost_lang::fault::Fault;
use ghost_lang::render::{Layout, Look};
use history::History;
use options::Task;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use std::{env, fs, io, panic, process};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let given = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned());
    let given: Vec<_> = given.collect();
    let task = match options::read(&given, |name| Path::new(name).is_file()) {
        Ok(task) => task,
        Err(mistake) => {
            eprint!("{}", mistake.render(Profile::detect(&io::stderr())));
            return ExitCode::from(2);
        }
    };

    // A bug in Ghost is reported like any other fault. The details are for
    // whoever is looking for it.
    if env::var_os("GHOST_DEBUG").is_none() {
        panic::set_hook(Box::new(|_| {}));
    }

    let (time, interactive, given) = match task {
        Task::Print(text) => {
            print!("{text}");
            return ExitCode::SUCCESS;
        }
        Task::Check { paths, json } => return check::check(&paths, json),
        Task::Format { paths, only_check } => return format::format(&paths, only_check),
        Task::Test { paths, only, json } => return test::test(&paths, only.as_deref(), json),
        Task::Convert { paths } => return convert::convert(&paths),
        Task::Run { time, interactive, given } => (time, interactive, given),
    };

    let mut ghost = Interpreter::new(io::stdout());
    ghost.set_profile(Profile::detect(&io::stdout()));
    ghost.set_reports(io::stderr(), look(Layout::Drawn));
    ghost.stop_serving_when(interrupt::is_asked);
    ghost.set_arguments(given.iter().cloned());
    ghost.set_terminal(io::stdout().is_terminal());

    let Some(path) = given.first() else {
        println!("Ghost ({VERSION})\nPress Ctrl + C to exit\n");
        return prompt(&mut ghost, "repl.gs");
    };
    let start = Instant::now();
    let text = match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(why) => {
            // What Windows says of a folder is that it can't be opened.
            let message = if Path::new(path).is_dir() {
                format!("`{path}` is a folder, and a program is a file")
            } else if why.kind() == io::ErrorKind::NotFound {
                format!("there is no file `{path}`")
            } else {
                format!("can't read `{path}`: {why}")
            };
            let help =
                options::meant(path).map(|command| format!("did you mean `ghost {command}`?"));
            let mistake = Mistake { message, help };
            eprint!("{}", mistake.render(Profile::detect(&io::stderr())));
            return ExitCode::FAILURE;
        }
    };
    // Reports name a file from the program's own folder.
    let (folder, name) = (Path::new(path).parent(), Path::new(path).file_name());
    ghost.set_directory(folder.filter(|folder| *folder != Path::new("")).unwrap_or(Path::new(".")));
    let name = name.unwrap_or_default().to_string_lossy();
    let outcome = ghost.run(&name, &text);
    end_if_asked(&ghost);
    if let Err(faults) = &outcome {
        report(&ghost, faults, Layout::Drawn);
    }
    if time {
        let time = format!("(executed in: {:?})", start.elapsed());
        println!("{}", Profile::detect(&io::stdout()).paint(Role::Success, &time));
    }
    if interactive {
        return prompt(&mut ghost, &name);
    }
    if outcome.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Runs what is typed, a line at a time, until there is no more. A failure is a
/// normal part of trying things, so it ends nothing.
fn prompt(ghost: &mut Interpreter, name: &str) -> ExitCode {
    // What a script is given is not what somebody typed.
    let mut history = if io::stdin().is_terminal() { History::load() } else { History::default() };
    let mut last = Instant::now();
    loop {
        let line = match editor::read(">> ", &history) {
            Ok(Some(line)) => line,
            Ok(None) => return ExitCode::SUCCESS,
            Err(why) => {
                complain(&format!("can't read from the terminal: {why}"));
                return ExitCode::FAILURE;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        history.add(&line);
        // What was waiting has had time to go on while somebody was typing.
        let mut time = last.elapsed();
        while let Err(faults) = ghost.turn(time) {
            report(ghost, &faults, Layout::Quiet);
            time = Duration::ZERO;
        }
        end_if_asked(ghost);
        let outcome = ghost.evaluate(name, &line);
        last = Instant::now();
        end_if_asked(ghost);
        match outcome {
            Ok(Some(answer)) => println!("{answer}"),
            Ok(None) => {}
            Err(faults) => report(ghost, &faults, Layout::Quiet),
        }
    }
}

/// Ends the process if the program has called `os.exit()`.
fn end_if_asked(ghost: &Interpreter) {
    if let Some(status) = ghost.exit_status() {
        process::exit(status);
    }
}

/// How reports look on standard error, with a drawing if it can show one.
fn look(drawing: Layout) -> Look {
    let look = Look::detect(&io::stderr());
    let layout = if look.layout == Layout::Plain { Layout::Plain } else { drawing };
    Look { layout, ..look }
}

fn report(ghost: &Interpreter, faults: &[Fault], drawing: Layout) {
    let look = look(drawing);
    let text = ghost.render_all(faults, look);
    let room = look.room();
    eprintln!("{room}{text}{room}");
}

/// Reports something that is wrong, but not with a program.
fn complain(what: &str) {
    let mistake = Mistake { message: what.into(), help: None };
    eprint!("{}", mistake.render(Profile::detect(&io::stderr())));
}
