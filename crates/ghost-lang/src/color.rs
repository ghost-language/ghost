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

/// The part a piece of text plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// What it always was.
    Normal,
    /// The kind of a failure.
    Error,
    /// The kind of something that did not stop the program.
    Warning,
    /// A confirmation, or code that is suggested.
    Success,
    /// What announces a suggestion.
    Advice,
    /// Output for whoever is working on Ghost itself.
    Debug,
    /// The label a report opens with.
    Badge,
    /// What a report is about.
    Strong,
    /// The name in it that is at fault, and the marks under the code.
    Culprit,
    /// Everything that is only there to help find the way.
    Dim,
    /// Code inside a sentence.
    Code,
    /// A reserved word or an operator.
    Keyword,
    /// A string.
    Text,
    /// A number, `true`, `false` or `null`.
    Constant,
    /// The first value a report points out, the second, and any other.
    First,
    /// See [`Role::First`].
    Second,
    /// See [`Role::First`].
    Third,
}

impl Role {
    /// Only the sixteen colours every terminal has, so that a report looks at home
    /// in whichever theme its reader chose.
    fn code(self) -> &'static str {
        match self {
            Role::Normal => "",
            Role::Error | Role::Culprit => "1;31",
            Role::Warning | Role::Second | Role::Text => "33",
            Role::Success => "32",
            Role::Advice => "1;32",
            Role::Debug | Role::First => "34",
            Role::Badge => "1;7;31",
            Role::Strong => "1",
            Role::Dim => "2",
            Role::Code | Role::Constant => "36",
            Role::Keyword | Role::Third => "35",
        }
    }
}

/// Something that may be a terminal: standard output, standard error, a file.
#[cfg(unix)]
pub trait Stream: IsTerminal + std::os::fd::AsFd {}
#[cfg(unix)]
impl<T: IsTerminal + std::os::fd::AsFd> Stream for T {}

/// Something that may be a terminal: standard output, standard error, a file.
#[cfg(windows)]
pub trait Stream: IsTerminal + std::os::windows::io::AsHandle {}
#[cfg(windows)]
impl<T: IsTerminal + std::os::windows::io::AsHandle> Stream for T {}

/// Something that may be a terminal: standard output, standard error, a file.
#[cfg(not(any(unix, windows)))]
pub trait Stream: IsTerminal {}
#[cfg(not(any(unix, windows)))]
impl<T: IsTerminal> Stream for T {}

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

    /// Some text in the colour of its part.
    pub fn paint(self, role: Role, text: &str) -> String {
        // An empty run of escapes is invisible clutter that still confuses
        // anything measuring the output.
        if self == Profile::Plain || role == Role::Normal || text.is_empty() {
            return text.to_string();
        }
        format!("\x1b[{}m{text}\x1b[0m", role.code())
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

/// How many characters fit beside each other on a stream, if it is a terminal that
/// says.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn width(stream: &impl Stream) -> Option<usize> {
    use std::ffi::{c_int, c_ulong};
    use std::os::fd::AsRawFd;

    unsafe extern "C" {
        // This is in the C library, which every Rust program on Unix has.
        fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const TIOCGWINSZ: c_ulong = 0x5413;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const TIOCGWINSZ: c_ulong = 0x4008_7468;

    // Rows and columns, and the same in pixels.
    let mut size = [0_u16; 4];
    // SAFETY: this request writes four numbers of this size, and the file is borrowed
    // from an open stream.
    let answered = unsafe { ioctl(stream.as_fd().as_raw_fd(), TIOCGWINSZ, size.as_mut_ptr()) } == 0;
    (answered && size[1] > 0).then(|| size[1].into())
}

/// How many characters fit beside each other on a stream, if it is a terminal that
/// says.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn width(stream: &impl Stream) -> Option<usize> {
    use std::os::windows::io::{AsRawHandle, RawHandle};

    /// What the console says of itself: pairs of columns and rows, the colours, and
    /// the edges of the window.
    #[derive(Default)]
    #[repr(C)]
    struct Console {
        size: [i16; 2],
        cursor: [i16; 2],
        colours: u16,
        /// Left, top, right and bottom.
        window: [i16; 4],
        largest: [i16; 2],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleScreenBufferInfo(console: RawHandle, info: *mut Console) -> i32;
    }

    let mut console = Console::default();
    // SAFETY: the handle is borrowed from an open stream, and there is room for what
    // this writes. It fails on what is not a console.
    let answered =
        unsafe { GetConsoleScreenBufferInfo(stream.as_handle().as_raw_handle(), &raw mut console) }
            != 0;
    let [left, _, right, _] = console.window;
    let width = usize::try_from(i32::from(right) - i32::from(left) + 1).ok()?;
    (answered && width > 1).then_some(width)
}

/// How many characters fit beside each other on a stream, if it is a terminal that
/// says.
#[cfg(not(any(unix, windows)))]
pub fn width(_: &impl Stream) -> Option<usize> {
    None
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
        assert_eq!(Profile::Plain.paint(Role::Error, "x"), "x");
        assert_eq!(Profile::Colored.paint(Role::Error, "x"), "\x1b[1;31mx\x1b[0m");
        assert_eq!(Profile::Colored.paint(Role::Error, ""), "");
    }
}
