//! What `ghost` was asked to do.

use ghost_lang::color::{self, Profile};
use ghost_lang::commands::{Command, Given, Mistake, Program, Wanted};
use std::io;

/// What `ghost` can be told to do, and what is said about it.
const COMMANDS: [(&str, &str); 5] = [
    (
        "{file?: A program. Without one, Ghost runs what you type}
         {...arguments?: What the program is given}
         {--i|interactive: Goes on with what you type once the program has ended}
         {--t|time: Says how long the program has taken}",
        "Runs a program",
    ),
    (
        "check {...paths?: Files and folders, or the current one}
         {--json: Answers in a form for other programs}",
        "Looks for mistakes without running anything",
    ),
    (
        "fmt {...paths?: Files and folders, or the current one}
         {--check: Only names what it would change}",
        "Writes programs in Ghost's own style",
    ),
    (
        "test {...paths?: Files and folders, or the current one}
         {--only=: Runs the tests with these words in their name}
         {--json: Answers in a form for other programs}",
        "Runs the tests in every `.test.gs` file",
    ),
    ("convert {...paths: Files and folders}", "Rewrites programs from before Ghost 1.0"),
];

/// What there is to do.
#[derive(Debug, PartialEq)]
pub enum Task {
    /// Runs a program, or what is typed. The first of what is given is the program's file.
    Run {
        time: bool,
        interactive: bool,
        given: Vec<String>,
    },
    Check {
        paths: Vec<String>,
        json: bool,
    },
    Format {
        paths: Vec<String>,
        only_check: bool,
    },
    Test {
        paths: Vec<String>,
        only: Option<String>,
        json: bool,
    },
    Convert {
        paths: Vec<String>,
    },
    /// Prints something: a page of help or the version.
    Print(String),
}

/// Finds out what to do. `is_file` says whether a word is the name of a program after all.
pub fn read(given: &[String], is_file: impl Fn(&str) -> bool) -> Result<Task, Mistake> {
    let commands: Vec<_> = COMMANDS
        .iter()
        .map(|(signature, about)| Command::read(signature, about).expect("it can be read"))
        .collect();
    // `ghost help fmt` is another way to write `ghost fmt --help`.
    let asked;
    let given = match given.split_first() {
        Some((first, rest)) if first == "help" && !is_file(first) => {
            asked = [rest, &["--help".to_owned()]].concat();
            &asked[..]
        }
        _ => given,
    };
    let is_command = |word: &String| commands.iter().any(|command| command.name() == *word);
    // Nothing after the file of a program is for Ghost.
    let file = given.iter().position(|part| part == "-" || !part.starts_with('-'));
    let (own, others) = match (file, given.iter().position(|part| part == "--")) {
        (Some(at), end) if end.is_none_or(|end| at < end) => {
            if is_command(&given[at]) && !is_file(&given[at]) {
                (given, &[][..])
            } else {
                given.split_at(at)
            }
        }
        (_, Some(end)) => (&given[..end], &given[end + 1..]),
        _ => (given, &[][..]),
    };
    let program = Program {
        name: "ghost",
        version: Some(crate::VERSION),
        about: "A small language for games, servers and tools.",
        commands: &commands,
    };
    let width = color::width(&io::stdout()).unwrap_or(80);
    let (place, taken) = match program.find(own, Profile::detect(&io::stdout()), width)? {
        Wanted::Command(place, taken) => (place, taken),
        Wanted::Text(text) => return Ok(Task::Print(text)),
    };
    let mut taken = taken.into_iter().map(|(_, value)| value);
    let mut next = || taken.next().expect("a command has all that it takes");
    if place == 0 {
        let (_file, _arguments) = (next(), next());
        let (interactive, time) = (is_set(next()), is_set(next()));
        return Ok(Task::Run { time, interactive, given: others.to_vec() });
    }
    let paths = match next() {
        Given::Many(paths) if !paths.is_empty() => paths,
        _ => vec![".".to_owned()],
    };
    Ok(match COMMANDS[place].0.split(' ').next() {
        Some("check") => Task::Check { paths, json: is_set(next()) },
        Some("fmt") => Task::Format { paths, only_check: is_set(next()) },
        Some("test") => {
            let only = match next() {
                Given::Text(words) => Some(words),
                _ => None,
            };
            Task::Test { paths, only, json: is_set(next()) }
        }
        _ => Task::Convert { paths },
    })
}

/// The command that somebody may have meant with a word that is no file.
pub fn meant(word: &str) -> Option<&'static str> {
    let names = COMMANDS.iter().skip(1).filter_map(|(signature, _)| signature.split(' ').next());
    ghost_lang::commands::nearest(word, names)
}

fn is_set(value: Given) -> bool {
    value == Given::Flag(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_end_where_the_program_begins() {
        let words = |line: &str| line.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let read =
            |line: &str| read(&words(line), |name| name == "test").map_err(|why| why.message);
        let run =
            |time, interactive, given| Ok(Task::Run { time, interactive, given: words(given) });
        assert_eq!(read("-t a.gs -i --x"), run(true, false, "a.gs -i --x"));
        assert_eq!(read("--interactive -- -t"), run(false, true, "-t"));
        assert_eq!(read("-ti -- a.gs -- b"), run(true, true, "a.gs -- b"));
        assert_eq!(read("-"), run(false, false, "-"));
        assert_eq!(read(""), run(false, false, ""));
        assert_eq!(read("test --only x"), run(false, false, "test --only x"));
        assert_eq!(read("--nope"), Err("`ghost` has no option `--nope`".into()));
        let paths = words("a b");
        assert_eq!(read("fmt a --check b"), Ok(Task::Format { paths, only_check: true }));
        assert_eq!(read("check"), Ok(Task::Check { paths: words("."), json: false }));
        assert_eq!(read("fmt --chek"), Err("`ghost fmt` has no option `--chek`".into()));
        assert!(matches!(read("check --help"), Ok(Task::Print(page)) if page.contains("--json")));
        assert!(matches!(read("help fmt"), Ok(Task::Print(page)) if page.contains("--check")));
        assert!(matches!(read("-h a.gs"), Ok(Task::Print(page)) if page.contains("convert")));
        assert_eq!(read("-v"), Ok(Task::Print(format!("ghost {}\n", crate::VERSION))));
    }
}
