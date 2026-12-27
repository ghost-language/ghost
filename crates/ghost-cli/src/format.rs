//! `ghost fmt`, which writes programs in one style.

use crate::files::{self, count};
use crate::{complain, look};
use ghost_lang::format::{format as rewrite, format_file};
use ghost_lang::render::Layout;
use std::io::Read;
use std::process::ExitCode;
use std::{fs, io};

/// Formats files, and every program in folders. With `--check` it only names those that
/// it would change, and `-` stands for standard input. One that can't be read as a
/// program is reported and left alone.
pub fn format(arguments: &[String]) -> ExitCode {
    let mut paths = arguments.to_vec();
    paths.retain(|path| path != "--check");
    let only_check = paths.len() < arguments.len();
    if let Some(flag) = paths.iter().find(|path| path.len() > 1 && path.starts_with('-')) {
        complain(&format!("unknown flag {flag}"));
        return ExitCode::from(2);
    }
    if paths == ["-"] {
        return from_input(only_check);
    }
    let files = match files::programs(&paths, "format") {
        Ok(files) => files,
        Err(status) => return status,
    };

    let look = look(Layout::Drawn);
    let (mut changed, mut failed) = (0, 0);
    for path in &files {
        let name = path.to_string_lossy();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(why) => {
                complain(&format!("could not read {name}: {why}"));
                failed += 1;
                continue;
            }
        };
        match format_file(path, &text, look) {
            Ok(formatted) if formatted == text => {}
            Ok(_) if only_check => {
                println!("{name}");
                changed += 1;
            }
            Ok(formatted) => match fs::write(path, formatted) {
                Ok(()) => changed += 1,
                Err(why) => {
                    complain(&format!("could not write {name}: {why}"));
                    failed += 1;
                }
            },
            Err(why) => {
                eprintln!("{why}");
                failed += 1;
            }
        }
    }
    if !only_check {
        println!("{}", count(changed, "formatted"));
    } else if changed > 0 {
        println!("{}", count(changed, "to format"));
    }
    if failed > 0 {
        println!("{}", count(failed, "left as before"));
    }
    if failed > 0 || only_check && changed > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Formats what an editor sends, and answers it on standard output.
fn from_input(only_check: bool) -> ExitCode {
    let mut text = String::new();
    if let Err(why) = io::stdin().read_to_string(&mut text) {
        complain(&format!("could not read the program: {why}"));
        return ExitCode::FAILURE;
    }
    match rewrite("stdin", &text, look(Layout::Drawn)) {
        Ok(formatted) if only_check => {
            if formatted == text {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(formatted) => {
            print!("{formatted}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
