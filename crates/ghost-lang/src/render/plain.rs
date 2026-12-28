//! A report without drawing, which is easy to search and to read back.

use super::{TAB, cleaned, visible};
use crate::fault::{Fault, Frame, Kind, Label};
use crate::source::{Place, Sources};

/// A longer line is shown as a window around the fault, because a caret that
/// has wrapped off the screen points at nothing.
const WINDOW: usize = 96;

const ELLIPSIS: &str = "...";

pub fn report(fault: &Fault, sources: &Sources) -> String {
    let mut out = fault.to_string();

    let Some(place) = fault.position.and_then(|position| sources.locate(position)) else {
        notes(&mut out, fault, sources, 1, false);
        return out;
    };

    let number = place.line.to_string();
    let margin = " ".repeat(number.len());
    out += &format!("\n{margin}--> {}:{}:{}", place.name, place.line, place.column);
    if let Some((text, indent, width)) = snippet(&place) {
        let (indent, carets) = (" ".repeat(indent), "^".repeat(width));
        out += &format!("\n{margin} |\n{number} | {text}\n{margin} | {indent}{carets}");
    }
    notes(&mut out, fault, sources, number.len(), true);
    out
}

/// What else there is to know, each on a row of its own under the snippet.
fn notes(out: &mut String, fault: &Fault, sources: &Sources, width: usize, located: bool) {
    let margin = " ".repeat(width);
    let mut rows = Vec::new();
    let is_said = |label: &&Label| {
        let code = label.position.span.of(sources.text(label.position.source));
        fault.kind == Kind::Assertion
            && fault.message.starts_with(&format!("`{code}` is "))
            && fault.message.contains(&label.value)
    };
    let labels = fault.labels.iter().filter(|label| !is_said(label));
    rows.extend(labels.filter_map(|label| held(label, sources)));
    // One variable can be on both sides.
    rows.dedup();
    rows.extend(fault.differences.sentences());
    if let Some(origin) = &fault.origin
        && let Some(place) = sources.describe(origin.label.position)
    {
        let why = if matches!(&*origin.label.what, "" | "null") {
            String::new()
        } else {
            format!(", {}", origin.label.what)
        };
        rows.push(format!("`{}` {} at {place}{why}", origin.name, origin.what));
    }
    for (index, frame) in fault.trace.iter().enumerate() {
        if fault.hidden > 0 && index + 1 == fault.trace.len() {
            let plural = if fault.hidden == 1 { "" } else { "s" };
            rows.push(format!("and {} more call{plural}", fault.hidden));
        }
        rows.push(called(frame, sources));
        if let Some(repeats) = frame.repeats {
            let calls = match repeats.calls {
                1 => "the same call".to_string(),
                calls => format!("the same {calls} calls"),
            };
            rows.push(format!("{calls} {} more times", repeats.times));
        }
    }
    let causes = std::iter::successors(fault.cause.as_deref(), |cause| cause.cause.as_deref());
    rows.extend(causes.map(|cause| format!("caused by {}", cause.summary(sources))));
    rows.extend(fault.help.as_ref().map(|help| format!("help: {help}")));
    rows.extend(fault.fix.as_ref().map(|fix| format!("write: {}", cleaned(fix))));

    if located && !rows.is_empty() {
        *out += &format!("\n{margin} |");
    }
    for row in rows {
        *out += &format!("\n{margin} = {row}");
    }
}

/// What a piece of code held, unless the message or the code says it.
fn held(label: &Label, sources: &Sources) -> Option<String> {
    let place = sources.locate(label.position)?;
    let code = label.position.span.of(sources.text(label.position.source));
    if label.what.is_empty() || code == label.value || code == label.what || place.text.is_none() {
        return None;
    }
    let short = |text: &str| text.lines().next().is_some_and(|line| line.len() == text.len());
    if !short(code) || code.chars().count() > WINDOW / 2 {
        return None;
    }
    let (what, value) = (&label.what, cleaned(&label.value));
    Some(match &**what {
        "null" => format!("`{code}` is null"),
        "instance" => format!("`{code}` is an instance of `{value}`"),
        "case" => format!("`{code}` is `{value}`"),
        "html" => format!("`{code}` is {value}"),
        "matrix" => format!("`{code}` is a {value} matrix"),
        _ if value.is_empty() => format!("`{code}` is a {what}"),
        "class" | "trait" | "enum" | "module" => format!("`{code}` is the {what} `{value}`"),
        _ => format!("`{code}` is the {what} {value}"),
    })
}

fn called(frame: &Frame, sources: &Sources) -> String {
    let name = frame.name.as_deref().unwrap_or("an anonymous function");
    match frame.position.and_then(|position| sources.describe(position)) {
        Some(place) if frame.awaited => format!("in {name}, awaited at {place}"),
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
