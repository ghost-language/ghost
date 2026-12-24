//! `ghost test`, which runs the tests of programs.

use crate::{complain, files, interrupt};
use ghost_lang::color::Role;
use ghost_lang::fault::Fault;
use ghost_lang::render::{Layout, Look};
use ghost_lang::{Interpreter, Test, Tested};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use std::{env, fs, io};

/// What the name of a file with tests ends in.
const ENDING: &str = ".test.gs";

/// A test that takes longer than this says so.
const SLOW: Duration = Duration::from_millis(100);

struct Options {
    for_programs: bool,
    only: Option<String>,
    paths: Vec<String>,
}

/// Runs the tests in files, and in every `.test.gs` file in folders, or in the folder it
/// is started in. With `--only` it runs those with some words in their name, and with
/// `--json` it answers what came of them in a form for other programs.
pub fn test(arguments: &[String]) -> ExitCode {
    let options = match read(arguments) {
        Ok(options) => options,
        Err(why) => {
            complain(&why);
            return ExitCode::from(2);
        }
    };
    let mut files = match files::gathered(&options.paths, ENDING) {
        Ok(files) => files,
        Err(status) => return status,
    };
    // Two of the folders can be one inside the other.
    let mut known = std::collections::HashSet::new();
    files.retain(|file| known.insert(fs::canonicalize(file).unwrap_or_else(|_| file.clone())));
    if files.is_empty() {
        complain(&format!("there are no tests here: they go in files that end in `{ENDING}`"));
        return ExitCode::FAILURE;
    }

    let started = Instant::now();
    let mut list = List {
        look: Look::detect(&io::stdout()),
        is_long: files.len() == 1,
        reports: Vec::new(),
        passed: 0,
        failed: 0,
    };
    let mut answers = Vec::new();
    for path in &files {
        let (name, folder) = place(path);
        let text = match fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(why) => {
                complain(&format!("could not read {name}: {why}"));
                return ExitCode::FAILURE;
            }
        };
        let mut ghost = Interpreter::new(io::stdout());
        if !options.for_programs {
            ghost.set_profile(list.look.profile);
        }
        ghost.stop_serving_when(interrupt::is_asked);
        ghost.set_directory(folder);
        ghost.set_arguments([name.clone()]);
        let found = ghost.test(&name, &text, options.only.as_deref());
        if options.for_programs {
            list.count(&found);
            answers.push(ghost.tests_to_json(&name, &found));
        } else {
            list.add(&ghost, &name, &found);
        }
    }

    if options.for_programs {
        println!("{{\"files\":[{}]}}", answers.join(","));
    } else {
        list.finish(started.elapsed());
    }
    if list.passed + list.failed == 0 {
        complain(&match &options.only {
            Some(words) => format!("no test has {words:?} in its name"),
            None => "there are no tests in there: `test()` of `ghost:test` makes one".into(),
        });
        return ExitCode::FAILURE;
    }
    if list.failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn read(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options { for_programs: false, only: None, paths: Vec::new() };
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--json" => options.for_programs = true,
            "--only" => match arguments.next() {
                Some(words) => options.only = Some(words.clone()),
                None => return Err("`--only` needs some words of a test's name".into()),
            },
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            path => options.paths.push(path.into()),
        }
    }
    if options.paths.is_empty() {
        options.paths.push(".".into());
    }
    Ok(options)
}

/// What a file is called from the folder that Ghost was started in, and that folder. One
/// that is somewhere else is called by its name.
fn place(path: &Path) -> (String, PathBuf) {
    let full = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let here = env::current_dir().and_then(fs::canonicalize).unwrap_or_default();
    let folder = if full.starts_with(&here) { here } else { full.parent().unwrap_or(&full).into() };
    let name = full.strip_prefix(&folder).unwrap_or(&full).to_string_lossy().replace('\\', "/");
    (name, folder)
}

/// What is shown while tests run, and at the end.
struct List {
    look: Look,
    /// Whether each test has a line, and not only each file.
    is_long: bool,
    /// What went wrong, with the test above it.
    reports: Vec<String>,
    passed: usize,
    failed: usize,
}

impl List {
    fn paint(&self, role: Role, text: &str) -> String {
        self.look.profile.paint(role, text)
    }

    fn count(&mut self, found: &Tested) {
        let failed = found.tests.iter().filter(|test| test.fault.is_some()).count();
        self.passed += found.tests.len() - failed;
        self.failed += failed + found.faults.len().min(1);
    }

    fn add(&mut self, ghost: &Interpreter, file: &str, found: &Tested) {
        self.count(found);
        let has_failed = |test: &Test| test.fault.is_some();
        let is_fine = found.faults.is_empty() && !found.tests.iter().any(has_failed);
        let has_printed = found.tests.iter().any(|test| !test.printed.is_empty());
        if is_fine && !self.is_long && !has_printed {
            if !found.tests.is_empty() {
                let time = found.tests.iter().map(|test| test.time).sum();
                let many =
                    format!("  {}{}", files::counted(found.tests.len(), "test"), self.slow(time));
                println!("{} {file}{}", self.mark(true), self.paint(Role::Dim, &many));
            }
            return;
        }
        if is_fine && found.tests.is_empty() {
            return;
        }
        println!("{}", self.paint(Role::Dim, file));
        for test in &found.tests {
            let (mark, time) = (self.mark(!has_failed(test)), self.slow(test.time));
            println!("  {mark} {}{}", test.name, self.paint(Role::Dim, &time));
            for line in test.printed.lines() {
                println!("      {line}");
            }
            if let Some(fault) = &test.fault {
                self.report(
                    ghost,
                    &format!("{} {}", self.mark(false), test.name),
                    std::slice::from_ref(fault),
                );
            }
        }
        if !found.faults.is_empty() {
            println!("  {} outside of any test", self.mark(false));
            self.report(ghost, &format!("{} {file}", self.mark(false)), &found.faults);
        }
    }

    fn mark(&self, is_fine: bool) -> String {
        if is_fine { self.paint(Role::Success, "✓") } else { self.paint(Role::Error, "✗") }
    }

    fn report(&mut self, ghost: &Interpreter, heading: &str, faults: &[Fault]) {
        self.reports.push(format!("{heading}\n\n{}", ghost.render_all(faults, self.look)));
    }

    fn finish(&self, time: Duration) {
        for report in &self.reports {
            println!("\n{report}");
        }
        if self.passed + self.failed == 0 {
            return;
        }
        let mut parts = Vec::new();
        if self.failed > 0 {
            parts.push(self.paint(Role::Error, &format!("{} failed", self.failed)));
        }
        if self.passed > 0 {
            parts.push(self.paint(Role::Success, &format!("{} passed", self.passed)));
        }
        let time = if self.look.layout == Layout::Plain { "".into() } else { shown(time) };
        println!("\n{}{}", parts.join(", "), self.paint(Role::Dim, &time));
    }

    /// How long something took, if that is worth a word. What goes to a file or a pipe is
    /// the same each time.
    fn slow(&self, time: Duration) -> String {
        let is_said = time >= SLOW && self.look.layout != Layout::Plain;
        if is_said { shown(time) } else { String::new() }
    }
}

fn shown(time: Duration) -> String {
    if time.as_secs() > 0 {
        format!("  {:.1} s", time.as_secs_f64())
    } else {
        format!("  {} ms", time.as_millis().max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        assert_eq!(shown(Duration::from_micros(20)), "  1 ms");
        assert_eq!(shown(Duration::from_millis(340)), "  340 ms");
        assert_eq!(shown(Duration::from_millis(61_250)), "  61.2 s");
    }
}
