//! The `ghost` command: it runs a file, or what is typed at a prompt.

mod check;
mod convert;
mod editor;
mod files;
mod format;
mod history;
mod interrupt;
mod options;
mod terminal;
mod test;

use ghost_lang::Interpreter;
use ghost_lang::color::{Profile, Role};
use ghost_lang::fault::Fault;
use ghost_lang::render::{Layout, Look};
use history::History;
use options::Options;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use std::{env, fs, io, panic, process};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned());
    let options = match Options::read(arguments) {
        Ok(options) => options,
        Err(option) => {
            let profile = Profile::detect(&io::stderr());
            complain(&format!("unknown flag {option}"));
            let help = profile.paint(Role::Success, "help:");
            eprintln!("  = {help} `ghost -h` lists the flags");
            return ExitCode::from(2);
        }
    };
    if options.version {
        println!("ghost {VERSION}");
        return ExitCode::SUCCESS;
    }
    if options.help {
        print!("{}", options::HELP);
        return ExitCode::SUCCESS;
    }

    // A bug in Ghost is reported like any other fault. The details are for
    // whoever is looking for it.
    if env::var_os("GHOST_DEBUG").is_none() {
        panic::set_hook(Box::new(|_| {}));
    }

    if let Some((command, files)) = options.rest.split_first()
        && !Path::new(command).is_file()
    {
        match command.as_str() {
            "check" => return check::check(files),
            "convert" => return convert::convert(files),
            "fmt" => return format::format(files),
            "test" => return test::test(files),
            _ => {}
        }
    }

    let mut ghost = Interpreter::new(io::stdout());
    ghost.set_profile(Profile::detect(&io::stdout()));
    ghost.set_reports(io::stderr(), look(Layout::Drawn));
    ghost.stop_serving_when(interrupt::is_asked);
    ghost.set_arguments(options.rest.iter().cloned());
    ghost.set_terminal(io::stdout().is_terminal());

    let Some(path) = options.rest.first() else {
        println!("Ghost ({VERSION})\nPress Ctrl + C to exit\n");
        return prompt(&mut ghost, "repl.gs");
    };
    let start = Instant::now();
    let text = match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(why) => {
            let why = match why.kind() {
                io::ErrorKind::NotFound => format!("open {path}: no such file or directory"),
                io::ErrorKind::IsADirectory => format!("read {path}: is a directory"),
                // What Windows says of a folder.
                io::ErrorKind::PermissionDenied if cfg!(windows) && Path::new(path).is_dir() => {
                    format!("read {path}: is a directory")
                }
                _ => why.to_string(),
            };
            complain(&format!("could not read {path}: {why}"));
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
    if options.time {
        let time = format!("(executed in: {:?})", start.elapsed());
        println!("{}", Profile::detect(&io::stdout()).paint(Role::Success, &time));
    }
    if options.interactive {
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
                complain(&format!("could not read from the terminal: {why}"));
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
    eprintln!("{} {what}", Profile::detect(&io::stderr()).paint(Role::Error, "error:"));
}
