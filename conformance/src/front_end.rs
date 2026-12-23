//! Holds the Rust scanner and parser to the suite before there is a machine to
//! run the programs: every syntax error has to be reported exactly, and every
//! other program has to be read without one.

use crate::case::{Case, Report};
use crate::{load, run, stem};
use ghost_lang::color::Profile;
use ghost_lang::names::Names;
use ghost_lang::parser;
use ghost_lang::source::Sources;
use std::path::Path;

/// Syntax errors that depend on what a class inherits, which is only known once
/// the program runs.
const FOUND_LATER: &str = "inherited-member-collision-is-rejected";

fn faults(text: &str) -> String {
    let mut sources = Sources::default();
    let source = sources.add("main.gs", text);
    match parser::parse(&sources, source, &mut Names::default()) {
        Ok(_) => String::new(),
        Err(faults) => faults
            .iter()
            .map(|fault| fault.render(&sources, Profile::Plain) + "\n")
            .collect::<String>(),
    }
}

fn problem(case: &Case) -> Option<String> {
    let program = run::expand(&case.program).replace("{{port}}", "1").replace("{{busy-port}}", "1");
    let got = faults(&program);
    let differs = match &case.expected.report {
        Some(Report::Exact(want)) if want.0.starts_with("syntax error") => {
            got != want.0 && !(got.is_empty() && case.name.starts_with(FOUND_LATER))
        }
        Some(Report::Fault(want)) if want.starts_with("syntax error") => {
            !run::headline(&got).starts_with(want)
        }
        _ => !got.is_empty(),
    };
    differs.then(|| format!("{}\n{got}", case.name))
}

fn cases() -> Vec<(String, Case)> {
    load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("cases"))
        .unwrap()
        .into_iter()
        .flat_map(|(path, file)| {
            let file_name = stem(&path).to_string();
            file.cases.into_iter().map(move |case| (file_name.clone(), case))
        })
        // What is typed at the prompt is not a file.
        .filter(|(_, case)| !case.program.is_empty())
        .collect()
}

#[test]
fn every_case_is_read_as_expected() {
    let problems: Vec<String> = cases()
        .iter()
        .filter_map(|(file, case)| Some(format!("{file}/{}", problem(case)?)))
        .collect();
    assert!(problems.is_empty(), "{} cases differ:\n\n{}", problems.len(), problems.join("\n"));
}

/// Pieces that open, close or join things, which is where a parser goes wrong.
const PIECES: [&str; 48] = [
    "(", ")", "{", "}", "[", "]", ",", ";", ".", "..", "...", ":", "?", "=", "+=", "++", "-", "%",
    "`", "${", "\"", "'", "\\", "/*", "*/", "//", "\n", "\0", "é", "1e", "if", "else", "for", "in",
    "while", "switch", "case", "default", "function", "class", "trait", "extends", "use", "import",
    "from", "new", "return", "break",
];

/// Damages every program in the suite in a few places, over and over. Whatever
/// comes of it, the parser has to finish, and to report in a way that can be
/// shown. The damage is the same on every run.
#[test]
fn damaged_programs_are_read_without_a_panic() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |below: usize| {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let programs: Vec<String> = cases()
        .into_iter()
        .map(|(_, case)| case.program)
        .filter(|program| program.len() < 2000 && !program.contains("{{repeat"))
        .collect();

    let test = move || {
        let mut damaged_count = 0;
        for _ in 0..10 {
            for program in &programs {
                let mut text: Vec<char> = program.chars().collect();
                for _ in 0..=random(4) {
                    let at = random(text.len() + 1);
                    let end = (at + random(8)).min(text.len());
                    let piece = PIECES[random(PIECES.len())];
                    match random(4) {
                        0 => drop(text.drain(at..end)),
                        1 => drop(text.splice(at..end, piece.chars())),
                        2 => text.truncate(at),
                        _ => drop(text.splice(at..at, piece.chars())),
                    }
                }
                let text: String = text.into_iter().collect();
                damaged_count += usize::from(!faults(&text).is_empty());
            }
        }
        assert!(damaged_count > 5000, "only {damaged_count} programs were damaged at all");
    };
    // As little stack as a host may give it.
    std::thread::Builder::new().stack_size(1 << 20).spawn(test).unwrap().join().unwrap();
}
