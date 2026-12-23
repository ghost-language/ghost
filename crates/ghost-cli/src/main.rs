//! The `ghost` command. It runs a file and nothing else yet: the options, the
//! REPL and the rest are a later part of the plan.

mod interrupt;

use ghost_lang::Interpreter;
use ghost_lang::color::Profile;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs, io, panic, process};

fn main() -> ExitCode {
    let args = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned());
    let args: Vec<String> = args.collect();
    let Some(path) = args.first().filter(|path| !path.starts_with('-')).cloned() else {
        eprintln!("usage: ghost <file> [arguments]");
        return ExitCode::from(2);
    };
    let text = match fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(why) => {
            let why = match why.kind() {
                io::ErrorKind::NotFound => format!("open {path}: no such file or directory"),
                io::ErrorKind::IsADirectory => format!("read {path}: is a directory"),
                _ => why.to_string(),
            };
            eprintln!("error: could not read {path}: {why}");
            return ExitCode::FAILURE;
        }
    };

    // A bug in Ghost is reported like any other fault. The details are for
    // whoever is looking for it.
    if env::var_os("GHOST_DEBUG").is_none() {
        panic::set_hook(Box::new(|_| {}));
    }

    let mut ghost = Interpreter::new(io::stdout());
    ghost.set_profile(Profile::detect(&io::stdout()));
    ghost.set_reports(io::stderr(), Profile::detect(&io::stderr()));
    ghost.stop_serving_when(interrupt::is_asked);
    ghost.set_arguments(args);
    ghost.set_terminal(io::stdout().is_terminal());
    // Reports name a file from the program's own folder.
    let (folder, name) = (Path::new(&path).parent(), Path::new(&path).file_name());
    ghost.set_directory(folder.filter(|folder| *folder != Path::new("")).unwrap_or(Path::new(".")));
    match ghost.run(&name.unwrap_or_default().to_string_lossy(), &text) {
        Ok(()) => match ghost.exit_status() {
            Some(status) => process::exit(status),
            None => ExitCode::SUCCESS,
        },
        Err(faults) => {
            let profile = Profile::detect(&io::stderr());
            for fault in &faults {
                eprintln!("{}", ghost.render(fault, profile));
            }
            ExitCode::FAILURE
        }
    }
}
