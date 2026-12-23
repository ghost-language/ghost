//! Whether output should be styled, and a name for each part of a message
//! instead of an escape code.
//!
//! Nothing else writes an escape sequence. A caller asks for the role a piece
//! of text plays, so a message written to a file is the same as the one on a
//! terminal, minus the paint.

use std::env;
use std::io::IsTerminal;

/// Whether a destination can show ANSI styling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// No escape sequences at all.
    Plain,
    /// Text wrapped in ANSI escape sequences.
    Colored,
}

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const CYAN: &str = "\x1b[36m";
const BOLD_RED: &str = "\x1b[1;31m";
const BOLD_BLUE: &str = "\x1b[1;34m";
const BOLD_CYAN: &str = "\x1b[1;36m";

/// Something that may be a terminal: standard output, standard error, a file.
#[cfg(not(windows))]
pub trait Stream: IsTerminal {}
#[cfg(not(windows))]
impl<T: IsTerminal> Stream for T {}

/// Something that may be a terminal: standard output, standard error, a file.
#[cfg(windows)]
pub trait Stream: IsTerminal + std::os::windows::io::AsHandle {}
#[cfg(windows)]
impl<T: IsTerminal + std::os::windows::io::AsHandle> Stream for T {}

impl Profile {
    /// The right profile for a stream.
    ///
    /// Escapes printed somewhere that cannot show them are worse than no colour,
    /// so this answers [`Profile::Colored`] only on positive evidence. In order:
    ///
    /// - `NO_COLOR`, set to anything, turns styling off. So does `TERM=dumb`.
    ///   Nothing overrides either.
    /// - `FORCE_COLOR` and `CLICOLOR_FORCE` turn it on, terminal or not, unless
    ///   they are `0` or `false`.
    /// - `CLICOLOR=0` turns it off.
    /// - Otherwise the stream has to be a terminal that understands ANSI.
    pub fn detect(stream: &impl Stream) -> Profile {
        let variable = |name: &str| env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        decide(variable, || stream.is_terminal() && shows_escapes(stream))
    }

    fn paint(self, code: &str, text: &str) -> String {
        // An empty run of escapes is invisible clutter that still confuses
        // anything measuring the output.
        if self == Profile::Plain || text.is_empty() {
            return text.to_string();
        }
        format!("{code}{text}{RESET}")
    }

    /// The heading of a failure, where the eye should land first.
    pub fn error(self, text: &str) -> String {
        self.paint(BOLD_RED, text)
    }

    /// The heading of something that did not stop the program.
    pub fn warning(self, text: &str) -> String {
        self.paint(YELLOW, text)
    }

    /// A confirmation.
    pub fn success(self, text: &str) -> String {
        self.paint(GREEN, text)
    }

    /// Output for whoever is working on Ghost itself.
    pub fn debug(self, text: &str) -> String {
        self.paint(BLUE, text)
    }

    /// A file, line and column.
    pub fn location(self, text: &str) -> String {
        self.paint(BOLD_BLUE, text)
    }

    /// The line numbers and rules around a quoted line.
    pub fn gutter(self, text: &str) -> String {
        self.paint(CYAN, text)
    }

    /// The marker under the offending text.
    pub fn caret(self, text: &str) -> String {
        self.paint(BOLD_RED, text)
    }

    /// A suggested fix.
    pub fn help(self, text: &str) -> String {
        self.paint(BOLD_CYAN, text)
    }

    /// A secondary remark, such as a call that was in progress.
    pub fn note(self, text: &str) -> String {
        self.paint(DIM, text)
    }

    /// A name or value inside a sentence.
    pub fn emphasis(self, text: &str) -> String {
        self.paint(BOLD, text)
    }
}

fn decide(variable: impl Fn(&str) -> Option<String>, capable: impl Fn() -> bool) -> Profile {
    let forced = |name| {
        // Set but empty means yes, so only an explicit no counts as one.
        variable(name).is_some_and(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
    };
    if variable("NO_COLOR").is_some() || variable("TERM").as_deref() == Some("dumb") {
        return Profile::Plain;
    }
    if forced("FORCE_COLOR") || forced("CLICOLOR_FORCE") {
        return Profile::Colored;
    }
    if variable("CLICOLOR").as_deref() == Some("0") || !capable() {
        return Profile::Plain;
    }
    Profile::Colored
}

/// `TERM` is how a Unix terminal says what it can do. One that says nothing has
/// not promised anything.
#[cfg(not(windows))]
fn shows_escapes(_: &impl Stream) -> bool {
    env::var_os("TERM").is_some_and(|term| !term.is_empty() && term != "dumb")
}

/// A Windows console interprets escapes only if a program asks it to, and one
/// too old to be asked prints them. The only way to know is to ask.
#[cfg(windows)]
#[allow(unsafe_code)]
fn shows_escapes(stream: &impl Stream) -> bool {
    use std::os::windows::io::{AsRawHandle, RawHandle};

    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(console: RawHandle, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: RawHandle, mode: u32) -> i32;
    }

    let handle = stream.as_handle().as_raw_handle();
    let mut mode = 0;
    // SAFETY: the handle is borrowed from an open stream for the whole call, and
    // `mode` outlives the pointer to it. Both functions fail on a handle that is
    // not a console rather than misbehave.
    unsafe {
        GetConsoleMode(handle, &raw mut mode) != 0
            && (mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0
                || SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decided(set: &[(&str, &str)], terminal: bool) -> Profile {
        let variable =
            |name: &str| set.iter().find(|(key, _)| *key == name).map(|(_, v)| v.to_string());
        decide(variable, || terminal)
    }

    #[test]
    fn the_reader_has_the_last_word() {
        use Profile::{Colored, Plain};
        for (set, terminal, expected) in [
            (&[][..], true, Colored),
            (&[], false, Plain),
            (&[("NO_COLOR", "")], true, Plain),
            (&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")], true, Plain),
            (&[("TERM", "dumb"), ("FORCE_COLOR", "1")], true, Plain),
            (&[("FORCE_COLOR", "1")], false, Colored),
            (&[("FORCE_COLOR", "")], false, Colored),
            (&[("FORCE_COLOR", "0")], false, Plain),
            (&[("FORCE_COLOR", "FALSE")], false, Plain),
            (&[("CLICOLOR_FORCE", "1"), ("CLICOLOR", "0")], false, Colored),
            (&[("CLICOLOR", "0")], true, Plain),
            (&[("CLICOLOR", "1")], false, Plain),
        ] {
            assert_eq!(decided(set, terminal), expected, "{set:?}, terminal: {terminal}");
        }
    }

    #[test]
    fn plain_text_is_left_alone_and_nothing_is_never_painted() {
        assert_eq!(Profile::Plain.error("x"), "x");
        assert_eq!(Profile::Colored.error("x"), "\x1b[1;31mx\x1b[0m");
        assert_eq!(Profile::Colored.error(""), "");
    }
}
