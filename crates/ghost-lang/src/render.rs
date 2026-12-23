//! Lays a fault out as the report a reader sees:
//!
//! ```text
//! type error: cannot use `+` between number and boolean
//!  --> example.gs:3:15
//!   |
//! 3 | total = count + true
//!   |               ^
//!   |
//!   = help: both sides of `+` have to be the same type
//! ```
//!
//! A part with nothing to say is left out.

use crate::color::Profile;
use crate::fault::{Fault, Frame};
use crate::source::{Place, Sources};

/// The caret has to line up under the right character, and the only way to be
/// sure of that is to print tabs as a known number of spaces.
const TAB: usize = 4;

/// A longer line is shown as a window around the fault, because a caret that
/// has wrapped off the screen points at nothing.
const WINDOW: usize = 96;

const ELLIPSIS: &str = "...";

pub fn report(fault: &Fault, sources: &Sources, profile: Profile) -> String {
    let heading = profile.error(&format!("{}:", fault.kind));
    let mut out = format!("{heading} {}", fault.message);

    let Some(place) = fault.position.and_then(|position| sources.locate(position)) else {
        notes(&mut out, fault, sources, profile, 1, false);
        return out;
    };

    let number = place.line.to_string();
    let margin = " ".repeat(number.len());
    let location = format!("{}:{}:{}", place.name, place.line, place.column);
    out += &format!("\n{margin}{}{}", profile.gutter("--> "), profile.location(&location));

    if let Some((text, indent, width)) = snippet(&place) {
        let rule = profile.gutter(&format!("{margin} |"));
        let gutter = profile.gutter(&format!("{number} |"));
        let carets = profile.caret(&"^".repeat(width));
        out += &format!("\n{rule}\n{gutter} {text}\n{rule} {}{carets}", " ".repeat(indent));
    }

    notes(&mut out, fault, sources, profile, number.len(), true);
    out
}

/// The calls and the suggestion, each on a row of its own under the snippet.
fn notes(
    out: &mut String,
    fault: &Fault,
    sources: &Sources,
    profile: Profile,
    width: usize,
    located: bool,
) {
    if fault.trace.is_empty() && fault.help.is_none() {
        return;
    }
    let margin = " ".repeat(width);
    let marker = profile.gutter(&format!("{margin} ="));
    if located {
        *out += &format!("\n{}", profile.gutter(&format!("{margin} |")));
    }
    for frame in &fault.trace {
        *out += &format!("\n{marker} {}", profile.note(&called(frame, sources)));
    }
    if fault.hidden > 0 {
        let plural = if fault.hidden == 1 { "" } else { "s" };
        let rest = format!("and {} more call{plural}", fault.hidden);
        *out += &format!("\n{marker} {}", profile.note(&rest));
    }
    if let Some(help) = &fault.help {
        *out += &format!("\n{marker} {} {help}", profile.help("help:"));
    }
}

fn called(frame: &Frame, sources: &Sources) -> String {
    let name = frame.name.as_deref().unwrap_or("an anonymous function");
    match frame.position.and_then(|position| sources.describe(position)) {
        Some(place) => format!("in {name}, called at {place}"),
        None => format!("in {name}"),
    }
}

/// The line to quote, how far in the carets start, and how many there are.
fn snippet(place: &Place) -> Option<(String, usize, usize)> {
    let line: Vec<char> = place.text?.chars().collect();
    let start = (place.column - 1).min(line.len());
    // A span may run on to later lines. Only its first one is shown.
    let end = (start + place.length).min(line.len());

    let mut text = Vec::new();
    expand(&line[..start], &mut text);
    let indent = text.len();
    expand(&line[start..end], &mut text);
    let width = (text.len() - indent).max(1);
    expand(&line[end..], &mut text);

    let (text, indent, width) = window(&text, indent, width);
    Some((text.trim_end_matches(' ').to_string(), indent, width))
}

fn expand(line: &[char], out: &mut Vec<char>) {
    for &character in line {
        if character == '\t' {
            let stop = out.len() + TAB - out.len() % TAB;
            out.resize(stop, ' ');
        } else {
            out.push(visible(character));
        }
    }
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

/// Trims a line too wide to print, keeping the marked part in view.
fn window(text: &[char], indent: usize, width: usize) -> (String, usize, usize) {
    if text.len() <= WINDOW {
        return (text.iter().collect(), indent, width);
    }
    // Centred on the marked part, then pulled back inside the line.
    let start = (indent + width / 2).saturating_sub(WINDOW / 2).min(text.len() - WINDOW);
    let end = start + WINDOW;

    let shown: String = text[start..end].iter().collect();
    let (before, after) =
        (if start > 0 { ELLIPSIS } else { "" }, if end < text.len() { ELLIPSIS } else { "" });
    // A marked part wider than the window starts to the left of it.
    let from = indent.max(start);
    let to = (indent + width).min(end).max(from + 1);
    (format!("{before}{shown}{after}"), from - start + before.len(), to - from)
}
