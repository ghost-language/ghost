//! Lays a fault out as the report a reader sees.
//!
//! In a terminal it is drawn:
//!
//! ```text
//!  TYPE ERROR   Can't add a number and a string
//!
//!   shop.gs:4
//!   3 │   let subtotal = price * count;
//!   4 │   return subtotal + label;
//!     │          ───┬────   ──┬──
//!     │             │         ╰ string  "each"
//!     │             ╰ number  24
//!
//!   Try  put it in a template
//!        return `${subtotal}${label}`;
//!
//!   called from  total()  shop.gs:9
//! ```
//!
//! In a file, or anywhere else a program may be reading, it is plain:
//!
//! ```text
//! type error: can't add a number and a string
//!  --> shop.gs:4:21
//!   |
//! 4 |     return subtotal + label;
//!   |                     ^
//!   |
//!   = `subtotal` is the number 24
//!   = `label` is the string "each"
//!   = in total(), called at shop.gs:9:13
//!   = help: put it in a template
//!   = write: return `${subtotal}${label}`;
//! ```
//!
//! A part with nothing to say is left out.

mod drawn;
mod json;
mod parts;
mod plain;

pub(crate) use json::{json, tests_to_json};
pub use parts::{Advice, Call, Cause, Excerpt, Line, Mark, Origin, Parts};

use crate::color::{self, Profile, Role, Stream};
use crate::fault::Fault;
use crate::source::Sources;

/// How reports are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The whole picture, for a terminal.
    Drawn,
    /// Half as tall, for a prompt, where whoever reads it has just typed the line.
    Quiet,
    /// Without drawing, for a file or another program.
    Plain,
}

/// How reports look to one reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// How they are laid out.
    pub layout: Layout,
    /// Whether they are coloured. A plain one never is.
    pub profile: Profile,
    /// How many characters fit beside each other.
    pub width: usize,
}

/// The width of a terminal that does not say.
const WIDTH: usize = 80;

impl Look {
    /// The right look for a stream: drawn as wide as the terminal it is, and plain if it
    /// is anything else.
    pub fn detect(stream: &impl Stream) -> Look {
        let profile = Profile::detect(stream);
        let is_dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
        let can_draw = profile == Profile::Colored || stream.is_terminal() && !is_dumb;
        let layout = if can_draw { Layout::Drawn } else { Layout::Plain };
        Look { layout, profile, width: color::width(stream).unwrap_or(WIDTH) }
    }

    /// What to print before and after reports, so that a drawing has some room
    /// around it.
    pub fn room(self) -> &'static str {
        if self.layout == Layout::Drawn { "\n" } else { "" }
    }
}

impl From<Profile> for Look {
    /// Whatever can show colour can show a drawing.
    fn from(profile: Profile) -> Look {
        let layout = if profile == Profile::Colored { Layout::Drawn } else { Layout::Plain };
        Look { layout, profile, width: WIDTH }
    }
}

/// The caret has to line up under the right character, and the only way to be
/// sure of that is to print tabs as a known number of spaces.
const TAB: usize = 4;

/// One fault, on its own.
pub(crate) fn report(fault: &Fault, sources: &Sources, look: Look) -> String {
    match look.layout {
        Layout::Drawn => drawn::report(fault, sources, look),
        Layout::Quiet => drawn::quiet(fault, sources, look),
        Layout::Plain => plain::report(fault, sources),
    }
}

/// Everything wrong with a program.
pub(crate) fn reports(faults: &[Fault], sources: &Sources, look: Look) -> String {
    if look.layout == Layout::Drawn && faults.len() > 1 {
        return drawn::list(faults, sources, look);
    }
    let between = if look.layout == Layout::Plain { "\n" } else { "\n\n" };
    let all: Vec<_> = faults.iter().map(|fault| report(fault, sources, look)).collect();
    all.join(between)
}

/// Swaps a control character for the symbol that stands for it. Printed as it
/// is, it would take up no room under the caret, or tell the terminal to do
/// something.
fn visible(character: char) -> char {
    match character {
        '\0'..='\x1f' => char::from_u32(0x2400 + character as u32).unwrap_or('�'),
        '\x7f' => '␡',
        _ if character.is_control() => '�',
        _ => character,
    }
}

/// The same for some text that is not a line of code.
fn cleaned(text: &str) -> String {
    text.chars().map(|c| if c == '\n' { c } else { visible(c) }).collect()
}

// Text in columns

/// Characters, each with its part. Wide ones are followed by [`BESIDE`], so that
/// counting what is here counts columns.
type Cells = Vec<(char, Role)>;

/// The second half of a character that takes up two columns.
const BESIDE: char = '\0';

/// How many columns a character takes up: two for most of what is written in
/// Chinese, Japanese and Korean, and for pictures.
pub(crate) fn columns(character: char) -> usize {
    match character as u32 {
        0x1100..=0x115f
        | 0x2e80..=0x303e
        | 0x3041..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        // Marks that go on the character before them.
        0x0300..=0x036f | 0x200b..=0x200f | 0xfe00..=0xfe0f => 0,
        _ => 1,
    }
}

/// How many columns a text takes up in letters that are all as wide.
pub fn width_of(text: &str) -> usize {
    text.chars().map(columns).sum()
}

/// A line of code as it is shown, with the part each character plays.
fn expanded(text: &str, start: usize, role: impl Fn(usize) -> Role) -> Cells {
    let mut cells = Cells::new();
    for (at, character) in text.char_indices() {
        if character == '\t' {
            let stop = cells.len() + TAB - cells.len() % TAB;
            cells.resize(stop, (' ', Role::Normal));
            continue;
        }
        let role = role(start + at);
        cells.push((visible(character), role));
        match columns(character) {
            // Nothing can be drawn under it by itself, so it is left out.
            0 => drop(cells.pop()),
            2 => cells.push((BESIDE, role)),
            _ => {}
        }
    }
    cells
}

/// The parts of a line that have one colour each.
fn runs(cells: &[(char, Role)]) -> impl Iterator<Item = &[(char, Role)]> {
    cells.chunk_by(|a, b| a.1 == b.1)
}
