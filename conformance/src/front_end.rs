//! Holds the Rust scanner, parser and compiler to the suite without running the
//! programs, which goes for the ones the machine cannot run yet too: every syntax
//! error has to be reported exactly, and every other program has to be read
//! without one.

use crate::case::{Case, Report};
use crate::{load, run, stem};
use ghost_lang::Interpreter;
use ghost_lang::color::Profile;
use ghost_lang::fault::Kind;
use ghost_lang::format::format;
use ghost_lang::names::Names;
use ghost_lang::parser;
use ghost_lang::render::{Layout, Look};
use ghost_lang::source::Sources;
use std::io;
use std::path::Path;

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
        // One in a file it imports is found when the import runs.
        Some(Report::Exact(want))
            if want.0.starts_with("syntax error") && want.0.contains("--> main.gs:") =>
        {
            got != want.0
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

/// `format` itself makes sure that the result says the same.
#[test]
fn every_program_can_be_formatted() {
    for (file, case) in cases() {
        let program = run::expand(&case.program);
        if !faults(&program).is_empty() {
            continue;
        }
        let once = format("main.gs", &program, Profile::Plain);
        let once = once.unwrap_or_else(|why| panic!("{file}/{}\n{why}", case.name));
        let twice = format("main.gs", &once, Profile::Plain).unwrap();
        assert_eq!(once, twice, "{file}/{} is not done after once", case.name);
    }
}

/// Everything that fails while it runs is explained by reading its source again,
/// which has to work out for all of it, in every layout and at any width.
#[test]
fn every_failure_can_be_drawn() {
    // These touch nothing outside the program.
    const FILES: [&str; 9] = [
        "class-rules",
        "errors",
        "language",
        "logical",
        "method-arguments",
        "list-arithmetic",
        "scoping",
        "templates",
        "variables",
    ];
    let mut failed_count = 0;
    for (file, case) in cases() {
        if case.heavy || !FILES.contains(&&*file) {
            continue;
        }
        let mut ghost = Interpreter::new(io::sink());
        let Err(faults) = ghost.run("main.gs", &case.program) else { continue };
        failed_count += 1;
        for width in (0..100).step_by(7) {
            for layout in [Layout::Drawn, Layout::Quiet] {
                let look = Look { layout, profile: Profile::Plain, width };
                let report = ghost.render_all(&faults, look);
                assert!(!report.contains("stopped unexpectedly"), "{file}/{}", case.name);
                // A word that is too long, such as a path, is not cut.
                let rows = report.lines().filter(|line| line.split_whitespace().count() > 2);
                let widest = rows.map(|line| line.chars().count()).max().unwrap_or(0);
                // A corrected line is kept whole, to be copied.
                let is_whole = faults.iter().any(|fault| fault.fix.is_some());
                assert!(is_whole || width < 40 || widest <= width, "{width}:\n{report}");
            }
        }
    }
    assert!(failed_count > 100, "only {failed_count} programs failed");
}

/// Pieces that open, close or join things, which is where a parser goes wrong.
const PIECES: [&str; 61] = [
    "(", ")", "{", "}", "[", "]", ",", ";", ".", "..", "...", ":", "?", "=", "+=", "++", "-", "%",
    "`", "${", "\"", "'", "\\", "/*", "*/", "//", "\n", "\0", "é", "1e", "if", "else", "for", "in",
    "while", "switch", "case", "default", "function", "class", "trait", "extends", "use", "import",
    "from", "new", "return", "break", "let", "const", "export", "try", "catch", "throw", "=>",
    "?.", "??", "..<", "enum", "is", "=> x",
];

/// Damages every program in the suite in a few places, over and over. Whatever
/// comes of it, the parser has to finish, and to report in a way that can be
/// shown. What it lets through has to compile to bytecode that is sound, which a
/// debug build checks. The damage is the same on every run.
#[test]
fn damaged_programs_are_compiled_without_a_panic() {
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
            let mut ghost = Interpreter::new(io::sink());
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
                let Err(faults) = ghost.check("main.gs", &text) else { continue };
                let shown = [Layout::Drawn, Layout::Quiet, Layout::Plain].map(|layout| {
                    let look = Look { layout, profile: Profile::Colored, width: random(100) };
                    ghost.render_all(&faults, look)
                });
                for report in shown {
                    assert!(!report.contains("stopped unexpectedly"), "{text}\n{report}");
                }
                damaged_count += usize::from(faults[0].kind == Kind::Syntax);
            }
        }
        assert!(damaged_count > 5000, "only {damaged_count} programs were damaged at all");
    };
    // As little stack as a host may give it.
    std::thread::Builder::new().stack_size(1 << 20).spawn(test).unwrap().join().unwrap();
}
