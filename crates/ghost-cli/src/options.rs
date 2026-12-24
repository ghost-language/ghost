//! What the command was asked to do.

/// What `-h` prints.
pub const HELP: &str = "\
Usage:

    ghost [flags] {file}
    ghost check [--json] {files or folders}
    ghost fmt [--check] {files or folders}
    ghost convert {files or folders}
    ghost test [--only words] [--json] {files or folders}

Flags:

    -h  show help
    -i  enter interactive mode after executing file
    -t  display how long the program ran for
    -v  show version

Examples:

    ghost

            Start Ghost REPL

    ghost example.gs

            Execute source file (example.gs)

    ghost -i example.gs

            Execute source file (example.gs)
            and enter interactive mode (REPL)
            with the scripts environment intact

    ghost check src

            Look for mistakes in every program in src
            without running them

    ghost fmt src

            Format every program in src. With --check,
            only name those that are not formatted

    ghost convert src

            Rewrite every program in src that is older
            than Ghost 1.0, with let and semicolons

    ghost test

            Run the tests in every .test.gs file here.
            With --only and some words, run those
            that have them in their name

";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub help: bool,
    pub version: bool,
    pub time: bool,
    pub interactive: bool,
    /// The program's file and what is meant for the program. Nothing after the
    /// file is an option of Ghost.
    pub rest: Vec<String>,
}

impl Options {
    /// Reads the arguments. The error is the option that there is not.
    pub fn read(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
        let mut options = Options::default();
        let mut arguments = arguments.into_iter().peekable();
        while let Some(option) = arguments.next_if(|next| next.len() > 1 && next.starts_with('-')) {
            // One dash or two, as it always was.
            match option.strip_prefix("--").unwrap_or(&option[1..]) {
                // What follows is a file, whatever it is called.
                "" => break,
                "h" | "help" => options.help = true,
                "v" => options.version = true,
                "t" => options.time = true,
                "i" => options.interactive = true,
                _ => return Err(option),
            }
        }
        options.rest = arguments.collect();
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_end_where_the_program_begins() {
        let read = |line: &str| Options::read(line.split_whitespace().map(str::to_owned));
        let rest = |rest: &[&str]| rest.iter().map(|part| (*part).to_owned()).collect();
        let want = Options { time: true, rest: rest(&["a.gs", "-i", "--x"]), ..Options::default() };
        assert_eq!(read("-t a.gs -i --x"), Ok(want));
        let want = Options { interactive: true, rest: rest(&["-t"]), ..Options::default() };
        assert_eq!(read("--i -- -t"), Ok(want));
        assert_eq!(read("-"), Ok(Options { rest: rest(&["-"]), ..Options::default() }));
        assert_eq!(read(""), Ok(Options::default()));
        assert_eq!(read("-t -it a.gs"), Err("-it".to_owned()));
        assert_eq!(read("--nope"), Err("--nope".to_owned()));
    }
}
