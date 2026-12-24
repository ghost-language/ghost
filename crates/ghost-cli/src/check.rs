//! `ghost check`, which finds mistakes in programs without running them.

use crate::files;
use crate::{complain, look};
use ghost_lang::render::Layout;
use ghost_lang::{Checker, fault::Fault};
use std::collections::HashSet;
use std::io::{self, Read};
use std::process::ExitCode;

/// Checks files, every program in folders, and what they import. `-` stands for standard
/// input. With `--json` it answers what is wrong in a form for other programs.
pub fn check(arguments: &[String]) -> ExitCode {
    let mut paths = arguments.to_vec();
    paths.retain(|path| path != "--json");
    let for_programs = paths.len() < arguments.len();
    if let Some(flag) = paths.iter().find(|path| path.len() > 1 && path.starts_with('-')) {
        complain(&format!("unknown flag {flag}"));
        return ExitCode::from(2);
    }

    let mut checker = Checker::new();
    if paths == ["-"] {
        let mut text = String::new();
        if let Err(why) = io::stdin().read_to_string(&mut text) {
            complain(&format!("could not read the program: {why}"));
            return ExitCode::FAILURE;
        }
        checker.add_text("stdin", &text);
    } else {
        let files = match files::programs(&paths, "check") {
            Ok(files) => files,
            Err(status) => return status,
        };
        for path in &files {
            if let Err(why) = checker.add_file(path) {
                complain(&format!("could not read {}: {why}", path.display()));
                return ExitCode::FAILURE;
            }
        }
    }

    let files = counted(checker.count(), "file");
    let faults = checker.finish();
    if for_programs {
        println!("{}", checker.to_json(&faults));
    } else if faults.is_empty() {
        println!("no problems in {files}");
    } else {
        let different = different(&faults);
        let look = look(Layout::Drawn);
        let room = look.room();
        eprintln!("{room}{}{room}", checker.render_all(&different, look));
        let places = if different.len() < faults.len() {
            format!(", {} in all", counted(faults.len(), "place"))
        } else {
            String::new()
        };
        println!("{} in {files}{places}", counted(different.len(), "problem"));
    }
    if faults.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// The first of each mistake in a file. A missing import is one, however often the name
/// is used.
fn different(faults: &[Fault]) -> Vec<Fault> {
    let mut known = HashSet::new();
    let is_new =
        |fault: &&Fault| known.insert((fault.position.map(|at| at.source), fault.message.clone()));
    faults.iter().filter(is_new).cloned().collect()
}

fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}
