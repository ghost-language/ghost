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
mod plain;

use crate::color::Profile;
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

/// What a report says under the code.
pub(crate) fn notes(fault: &Fault, sources: &Sources) -> Vec<String> {
    plain::notes(fault, sources)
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
