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

/// How many colours a destination can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    /// The sixteen that the reader has chosen for their terminal.
    Basic,
    /// Those and 240 more.
    Many,
    /// All there are.
    Full,
}

impl Palette {
    /// What a terminal says it can show. It is of no use without a [`Profile`], which
    /// says whether there is any colour at all.
    pub fn detect() -> Palette {
        decide_palette(|name| env::var_os(name).map(|v| v.to_string_lossy().into_owned()))
    }
}

fn decide_palette(variable: impl Fn(&str) -> Option<String>) -> Palette {
    // Other tools take a number here for how much to force.
    match variable("FORCE_COLOR").as_deref() {
        Some("1") => return Palette::Basic,
        Some("2") => return Palette::Many,
        Some("3") => return Palette::Full,
        _ => {}
    }
    let says = |name, words: &[&str]| {
        variable(name).is_some_and(|value| {
            let value = value.to_lowercase();
            words.iter().any(|word| value.contains(word))
        })
    };
    // Every Windows console that understands escapes at all can show everything.
    let is_full = cfg!(windows)
        || says("COLORTERM", &["truecolor", "24bit"])
        || says("TERM", &["direct", "kitty", "ghostty", "alacritty", "wezterm"])
        || says("TERM_PROGRAM", &["iterm", "wezterm", "vscode", "ghostty"]);
    if is_full {
        Palette::Full
    } else if says("TERM", &["256"]) {
        Palette::Many
    } else {
        Palette::Basic
    }
}

/// A colour that a program asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// One of the 256 that have a number. The first sixteen are the reader's own.
    Numbered(u8),
    /// How much red, green and blue.
    Mixed(u8, u8, u8),
}

/// The names of colours. Those with a number are the reader's own.
pub(crate) const COLORS: [(&str, Color); 20] = [
    ("black", Color::Numbered(0)),
    ("red", Color::Numbered(1)),
    ("green", Color::Numbered(2)),
    ("yellow", Color::Numbered(3)),
    ("blue", Color::Numbered(4)),
    ("magenta", Color::Numbered(5)),
    ("cyan", Color::Numbered(6)),
    ("white", Color::Numbered(7)),
    ("gray", Color::Numbered(8)),
    ("brightRed", Color::Numbered(9)),
    ("brightGreen", Color::Numbered(10)),
    ("brightYellow", Color::Numbered(11)),
    ("brightBlue", Color::Numbered(12)),
    ("brightMagenta", Color::Numbered(13)),
    ("brightCyan", Color::Numbered(14)),
    ("brightWhite", Color::Numbered(15)),
    ("orange", Color::Mixed(0xff, 0x9f, 0x43)),
    ("pink", Color::Mixed(0xff, 0x7e, 0xb6)),
    ("purple", Color::Mixed(0xa7, 0x8b, 0xfa)),
    ("teal", Color::Mixed(0x2d, 0xd4, 0xbf)),
];

/// What the first sixteen usually look like.
const USUAL: [(u8, u8, u8); 16] = [
    (0x00, 0x00, 0x00),
    (0xcd, 0x31, 0x31),
    (0x0d, 0xbc, 0x79),
    (0xe5, 0xc0, 0x10),
    (0x24, 0x72, 0xc8),
    (0xbc, 0x3f, 0xbc),
    (0x11, 0xa8, 0xcd),
    (0xcc, 0xcc, 0xcc),
    (0x66, 0x66, 0x66),
    (0xf1, 0x4c, 0x4c),
    (0x23, 0xd1, 0x8b),
    (0xf5, 0xf5, 0x43),
    (0x3b, 0x8e, 0xea),
    (0xd6, 0x70, 0xd6),
    (0x29, 0xb8, 0xdb),
    (0xff, 0xff, 0xff),
];

impl Color {
    /// The colour with a name, or one written as `#ff8800` or `#f80`.
    pub fn named(text: &str) -> Option<Color> {
        if let Some((_, color)) = COLORS.iter().find(|(name, _)| *name == text) {
            return Some(*color);
        }
        let digits = text.strip_prefix('#')?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(digits, 16).ok()?;
        let part = |shift: u32| (number >> shift) as u8;
        match digits.len() {
            3 => {
                let part = |shift| (part(shift) & 0xf) * 0x11;
                Some(Color::Mixed(part(8), part(4), part(0)))
            }
            6 => Some(Color::Mixed(part(16), part(8), part(0))),
            _ => None,
        }
    }

    /// How much red, green and blue there is in it, at least roughly.
    pub fn parts(self) -> (u8, u8, u8) {
        let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
        match self {
            Color::Mixed(red, green, blue) => (red, green, blue),
            Color::Numbered(number @ 0..=15) => USUAL[number as usize],
            Color::Numbered(number @ 16..=231) => {
                let number = number - 16;
                (level(number / 36), level(number / 6 % 6), level(number % 6))
            }
            Color::Numbered(number) => {
                let gray = 8 + (number - 232) * 10;
                (gray, gray, gray)
            }
        }
    }

    /// The one most like it that a destination can show.
    fn shown_with(self, palette: Palette) -> Color {
        let candidates = match (self, palette) {
            (_, Palette::Full) | (Color::Numbered(0..=15), _) => return self,
            (Color::Numbered(_), Palette::Many) => return self,
            // The first sixteen may be anything, so nothing is mixed with them if there
            // are others.
            (_, Palette::Many) => 16..=255,
            (_, Palette::Basic) => 0..=15,
        };
        let wanted = self.parts();
        let nearest = candidates.min_by_key(|number| {
            let there = Color::Numbered(*number).parts();
            let apart = |a: u8, b: u8| i32::from(a.abs_diff(b)).pow(2);
            // Eyes tell greens apart best and blues worst.
            3 * apart(wanted.0, there.0)
                + 6 * apart(wanted.1, there.1)
                + 2 * apart(wanted.2, there.2)
        });
        Color::Numbered(nearest.unwrap_or(7))
    }

    fn write(self, codes: &mut String, palette: Palette, is_background: bool) {
        let more = if is_background { 10 } else { 0 };
        let code = match self.shown_with(palette) {
            Color::Numbered(number @ 0..=7) => format!("{}", 30 + more + number),
            Color::Numbered(number @ 8..=15) => format!("{}", 82 + more + number),
            Color::Numbered(number) => format!("{};5;{number}", 38 + more),
            Color::Mixed(red, green, blue) => format!("{};2;{red};{green};{blue}", 38 + more),
        };
        push_code(codes, &code);
    }
}

fn push_code(codes: &mut String, code: &str) {
    if !codes.is_empty() {
        codes.push(';');
    }
    codes.push_str(code);
}

/// How some text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// The colour of the letters, or whatever they would have.
    pub color: Option<Color>,
    /// The colour behind them.
    pub background: Option<Color>,
    /// Which of [`Style::BOLD`] and the others it has.
    pub marks: u8,
    /// Which cursor the terminal has here while an app runs: one more than its number in
    /// `DECSCUSR`, or nothing if there is none.
    pub cursor: u8,
}

impl Style {
    /// Heavier.
    pub const BOLD: u8 = 1;
    /// Fainter.
    pub const DIM: u8 = 1 << 1;
    /// Slanted.
    pub const ITALIC: u8 = 1 << 2;
    /// With a line under it.
    pub const UNDERLINE: u8 = 1 << 3;
    /// With both colours swapped.
    pub const REVERSE: u8 = 1 << 4;
    /// With a line through it.
    pub const STRIKE: u8 = 1 << 5;

    /// What says where the cursor is, which no terminal knows, and none has to.
    const CURSOR: u8 = 180;

    /// The code of each mark in an escape sequence.
    const CODES: [(u8, u8); 6] = [
        (Style::BOLD, 1),
        (Style::DIM, 2),
        (Style::ITALIC, 3),
        (Style::UNDERLINE, 4),
        (Style::REVERSE, 7),
        (Style::STRIKE, 9),
    ];

    /// One with only some marks.
    pub const fn marked(marks: u8) -> Style {
        Style { color: None, background: None, marks, cursor: 0 }
    }

    /// This one where it says something, and the other everywhere else.
    pub fn over(self, other: Style) -> Style {
        Style {
            color: self.color.or(other.color),
            background: self.background.or(other.background),
            marks: self.marks | other.marks,
            cursor: if self.cursor > 0 { self.cursor } else { other.cursor },
        }
    }

    /// Writes what makes a terminal go from one style to another.
    pub(crate) fn change(self, to: Style, out: &mut String, palette: Palette) {
        if self == to {
            return;
        }
        let mut codes = String::new();
        if self != Style::default() {
            codes.push('0');
        }
        for (mark, code) in Style::CODES {
            if to.marks & mark != 0 {
                push_code(&mut codes, &code.to_string());
            }
        }
        if let Some(color) = to.color {
            color.write(&mut codes, palette, false);
        }
        if let Some(color) = to.background {
            color.write(&mut codes, palette, true);
        }
        if to.cursor > 0 {
            push_code(&mut codes, &(Style::CURSOR + to.cursor).to_string());
        }
        out.push_str("\x1b[");
        out.push_str(&codes);
        out.push('m');
    }

    /// Takes in what is between `\x1b[` and `m`. Codes it does not know change nothing.
    pub(crate) fn read(&mut self, codes: &str) {
        let mut codes = codes.split([';', ':']).map(|code| code.parse().unwrap_or(0_u8));
        while let Some(code) = codes.next() {
            match code {
                0 => *self = Style::default(),
                22 => self.marks &= !(Style::BOLD | Style::DIM),
                23 => self.marks &= !Style::ITALIC,
                24 => self.marks &= !Style::UNDERLINE,
                27 => self.marks &= !Style::REVERSE,
                29 => self.marks &= !Style::STRIKE,
                30..=37 => self.color = Some(Color::Numbered(code - 30)),
                90..=97 => self.color = Some(Color::Numbered(code - 82)),
                39 => self.color = None,
                40..=47 => self.background = Some(Color::Numbered(code - 40)),
                100..=107 => self.background = Some(Color::Numbered(code - 92)),
                49 => self.background = None,
                181..=187 => self.cursor = code - Style::CURSOR,
                38 | 48 => {
                    let color = match codes.next() {
                        Some(5) => codes.next().map(Color::Numbered),
                        Some(2) => {
                            let mut part = || codes.next().unwrap_or(0);
                            Some(Color::Mixed(part(), part(), part()))
                        }
                        _ => None,
                    };
                    if code == 38 {
                        self.color = color;
                    } else {
                        self.background = color;
                    }
                }
                _ => {
                    let known = Style::CODES.iter().find(|(_, known)| *known == code);
                    self.marks |= known.map_or(0, |(mark, _)| *mark);
                }
            }
        }
    }
}

impl From<Role> for Style {
    fn from(role: Role) -> Style {
        let mut style = Style::default();
        style.read(if role == Role::Normal { "0" } else { role.code() });
        style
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
pub fn width(stream: &impl Stream) -> Option<usize> {
    size(stream).map(|(width, _)| width)
}

/// How many characters fit beside each other on a stream and how many below, if it is a
/// terminal that says.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn size(stream: &impl Stream) -> Option<(usize, usize)> {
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
    (answered && size[1] > 0).then(|| (size[1].into(), size[0].into()))
}

/// How many characters fit beside each other on a stream and how many below, if it is a
/// terminal that says.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn size(stream: &impl Stream) -> Option<(usize, usize)> {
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
    let [left, top, right, bottom] = console.window;
    let between = |from: i16, to: i16| usize::try_from(i32::from(to) - i32::from(from) + 1).ok();
    let (width, height) = (between(left, right)?, between(top, bottom)?);
    (answered && width > 1).then_some((width, height))
}

/// How many characters fit beside each other on a stream and how many below, if it is a
/// terminal that says.
#[cfg(not(any(unix, windows)))]
pub fn size(_: &impl Stream) -> Option<(usize, usize)> {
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
    fn a_terminal_says_how_many_colours_it_has() {
        for (set, expected) in [
            (&[("TERM", "xterm")][..], Palette::Basic),
            (&[("TERM", "xterm-256color")], Palette::Many),
            (&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")], Palette::Full),
            (&[("TERM", "xterm-kitty")], Palette::Full),
            (&[("COLORTERM", "truecolor"), ("FORCE_COLOR", "1")], Palette::Basic),
            (&[("FORCE_COLOR", "3")], Palette::Full),
        ] {
            let variable =
                |name: &str| set.iter().find(|(key, _)| *key == name).map(|(_, v)| v.to_string());
            let expected = if cfg!(windows) && set[0].0 != "FORCE_COLOR" && set.len() == 1 {
                Palette::Full
            } else {
                expected
            };
            assert_eq!(decide_palette(variable), expected, "{set:?}");
        }
    }

    #[test]
    fn a_style_is_read_as_it_is_written() {
        let pink = Style { color: Color::named("pink"), ..Style::marked(Style::BOLD) };
        let cases = [
            (Palette::Full, "\x1b[1;38;2;255;126;182m"),
            (Palette::Many, "\x1b[1;38;5;211m"),
            (Palette::Basic, "\x1b[1;95m"),
        ];
        for (palette, expected) in cases {
            let mut out = String::new();
            Style::default().change(pink, &mut out, palette);
            assert_eq!(out, expected);
            let mut read = Style::default();
            read.read(&out[2..out.len() - 1]);
            assert_eq!((read.marks, read.color.is_some()), (Style::BOLD, true));
        }
        let mut style = Style::from(Role::Badge);
        assert_eq!(style.color, Some(Color::Numbered(1)));
        style.read("22;48;5;200;99");
        assert_eq!(style.marks, Style::REVERSE);
        assert_eq!(style.background, Some(Color::Numbered(200)));
        style.read("");
        assert_eq!(style, Style::default());
        assert_eq!(Color::named("#f80"), Some(Color::Mixed(255, 136, 0)));
        assert_eq!([Color::named("#ff"), Color::named("Red"), Color::named("#+1f")], [None; 3]);
    }

    #[test]
    fn plain_text_is_left_alone_and_nothing_is_never_painted() {
        assert_eq!(Profile::Plain.paint(Role::Error, "x"), "x");
        assert_eq!(Profile::Colored.paint(Role::Error, "x"), "\x1b[1;31mx\x1b[0m");
        assert_eq!(Profile::Colored.paint(Role::Error, ""), "");
    }
}
