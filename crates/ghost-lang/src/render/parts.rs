//! What a report says, before anything is drawn: which lines it shows, what in them
//! it points at, and the sentences around them.
//!
//! The report in a terminal is drawn from this. So is any that a host draws in a
//! window of its own, which way both say the same.

use super::{BESIDE, Cells, cleaned, expanded, runs, width_of};
use crate::color::Role;
use crate::fault::{Fault, Frame, Label};
use crate::highlight;
use crate::source::{Position, SourceId, Sources, Span};

/// How many columns there should be for what a value was.
const FOR_VALUES: usize = 24;

/// The parts of a report, from top to bottom. One with nothing to say is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    /// What kind of failure it is, as in `TYPE ERROR`.
    pub badge: String,
    /// What happened, as a sentence without a full stop. Code in it is in backticks.
    pub message: String,
    /// The code at fault.
    pub code: Option<Excerpt>,
    /// What differs between two values that should be equal, a sentence for each thing.
    pub differences: Vec<String>,
    /// Where a value in it came from.
    pub origin: Option<Origin>,
    /// What would help.
    pub advice: Option<Advice>,
    /// The calls it passed through, innermost first.
    pub calls: Vec<Call>,
    /// What led to it, and what led to that.
    pub causes: Vec<Cause>,
}

/// Some lines of a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Excerpt {
    /// The name of the file.
    pub file: String,
    /// The line it is about.
    pub line: usize,
    /// The lines, without the blanks that all of them begin with.
    pub lines: Vec<Line>,
    /// What to point at, from left to right.
    pub marks: Vec<Mark>,
}

/// A line of code.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Its number, from 1.
    pub number: usize,
    /// Whether there are others between it and the one before.
    pub is_apart: bool,
    pub(super) cells: Cells,
}

/// A piece of a line of code that something is said about.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The number of the line it is in.
    pub line: usize,
    /// Where it starts, in columns from 0.
    pub from: usize,
    /// Where it ends, which is at least one further.
    pub to: usize,
    /// Its colour.
    pub role: Role,
    /// What it held, or `None` if it is only pointed at.
    pub label: Option<Label>,
}

/// Where a value came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// What happened there, as a sentence.
    pub heading: String,
    /// The code.
    pub code: Excerpt,
    /// Whether that is in another file than the code at fault.
    pub is_elsewhere: bool,
}

/// What would help.
#[derive(Clone, Debug, PartialEq)]
pub struct Advice {
    /// The word before it: `Try` if there is a fix, or `Help`. A question, such as
    /// "Did you mean `x`?", has none.
    pub word: Option<&'static str>,
    /// The advice itself.
    pub text: String,
    /// Where what it suggests was made, as in `made on line 3`.
    pub made: Option<String>,
    /// The line at fault as it could be written instead.
    pub fix: Option<String>,
}

/// A row in the list of calls.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// A call of a function.
    Made {
        /// The function.
        name: String,
        /// The file and the line, or nothing if it was not called from a program.
        place: String,
        /// The code that called it.
        code: Option<Excerpt>,
    },
    /// The ones before it came again and again, as this says.
    Repeated(String),
    /// Some were left out, as this says.
    Hidden(String),
}

/// What led to a failure.
#[derive(Clone, Debug, PartialEq)]
pub struct Cause {
    /// What it was, as a sentence.
    pub heading: String,
    /// Where it happened.
    pub code: Option<Excerpt>,
}

impl Line {
    /// The code, in pieces of one colour, each with the column it starts in.
    pub fn pieces(&self) -> Vec<(usize, String, Role)> {
        let mut at = 0;
        let pieces = runs(&self.cells).map(|run| {
            let start = at;
            at += run.len();
            let text = run.iter().map(|cell| cell.0).filter(|c| *c != BESIDE).collect();
            (start, text, run[0].1)
        });
        pieces.collect()
    }

    /// What is written between two columns.
    pub fn between(&self, from: usize, to: usize) -> String {
        let cells = self.cells.iter().take(to).skip(from);
        cells.map(|cell| cell.0).filter(|c| *c != BESIDE).collect()
    }

    /// How many columns it takes up.
    pub fn width(&self) -> usize {
        self.cells.len()
    }
}

impl Mark {
    /// The column where what it held is tied to it.
    pub fn hook(&self) -> usize {
        self.from + (self.to - self.from - 1) / 2
    }

    /// The type of what it held, and the value.
    pub fn said(&self) -> Option<String> {
        self.label.as_ref().map(said)
    }
}

fn said(label: &Label) -> String {
    match &*label.value {
        "" => label.what.clone(),
        value => format!("{}  {}", label.what, cleaned(value)),
    }
}

impl Excerpt {
    fn new(
        sources: &Sources,
        position: Position,
        marks: Vec<Mark>,
        with_context: bool,
    ) -> Option<Self> {
        let place = sources.locate(position)?;
        let (file, line) = (place.name.to_owned(), place.line);
        let (lines, marks) = excerpt(sources, position.source, marks, with_context);
        Some(Excerpt { file, line, lines, marks })
    }
}

impl Excerpt {
    /// The same in no more than a number of columns. A longer line is shown from where
    /// its marks can still be seen, with a `…` where something is left out.
    pub fn fitted(&self, room: usize) -> Excerpt {
        let mut marks = Vec::new();
        let lines = self.lines.iter().map(|line| {
            let here: Vec<&Mark> = self.marks.iter().filter(|m| m.line == line.number).collect();
            let (cells, here) = fitted(&line.cells, &here, 0, room.max(1));
            marks.extend(here);
            Line { cells, ..*line }
        });
        let lines = lines.collect();
        Excerpt { file: self.file.clone(), line: self.line, lines, marks }
    }
}

impl Parts {
    /// Works out what to say about a fault.
    pub fn new(fault: &Fault, sources: &Sources) -> Parts {
        // Of calls that never end the list of them says it all.
        let is_endless = fault.trace.iter().any(|frame| frame.repeats.is_some());
        let position = fault.position.filter(|_| !is_endless);
        let code = position.and_then(|position| {
            Excerpt::new(sources, position, marks(sources, fault, position), true)
        });
        Parts {
            badge: badge(fault),
            message: sentence(&fault.message),
            code,
            differences: fault.differences.sentences(),
            origin: origin(fault, sources),
            advice: advice(fault, sources),
            calls: calls(fault, sources),
            causes: causes(fault, sources),
        }
    }
}

/// A message as a sentence of its own.
pub(super) fn sentence(message: &str) -> String {
    let mut characters = message.chars();
    // The names of functions and the like stay as they are.
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// What the badge says. The name of a class stays as it is written.
fn badge(fault: &Fault) -> String {
    fault.class.clone().unwrap_or_else(|| fault.kind.to_string().to_uppercase())
}

/// `a` or `an`, for what an error is called.
fn article(fault: &Fault) -> &'static str {
    let label = fault.label().to_string();
    if label.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

fn origin(fault: &Fault, sources: &Sources) -> Option<Origin> {
    let origin = fault.origin.as_ref()?;
    let position = origin.label.position;
    let label = Some(&origin.label).filter(|label| !label.what.is_empty());
    let mark = mark(sources, position, Role::Second, label);
    Some(Origin {
        heading: sentence(&format!("`{}` {} here", origin.name, origin.what)),
        code: Excerpt::new(sources, position, mark.into_iter().collect(), false)?,
        is_elsewhere: fault.position.map(|position| position.source) != Some(position.source),
    })
}

fn advice(fault: &Fault, sources: &Sources) -> Option<Advice> {
    let help = fault.help.as_ref()?;
    if !help.starts_with("did you mean") {
        let word = if fault.fix.is_some() { "Try" } else { "Help" };
        let fix = fault.fix.as_ref().map(|fix| cleaned(fix));
        return Some(Advice { word: Some(word), text: help.clone(), made: None, fix });
    }
    let place = fault.meant.and_then(|position| sources.locate(position));
    let made = place.map(|place| {
        let here = fault.position.and_then(|position| sources.locate(position));
        if here.is_some_and(|here| here.name == place.name) {
            format!("made on line {}", place.line)
        } else {
            format!("made at {}:{}", place.name, place.line)
        }
    });
    Some(Advice { word: None, text: sentence(help), made, fix: None })
}

fn calls(fault: &Fault, sources: &Sources) -> Vec<Call> {
    let name = |frame: &Frame| cleaned(frame.name.as_deref().unwrap_or("an anonymous function"));
    let place = |frame: &Frame| {
        let place = frame.position.and_then(|position| sources.locate(position));
        let how = if frame.awaited { ", awaited" } else { "" };
        place.map_or(String::new(), |place| format!("{}:{}{how}", place.name, place.line))
    };
    let mut calls = Vec::new();
    for (index, frame) in fault.trace.iter().enumerate() {
        if fault.hidden > 0 && index + 1 == fault.trace.len() {
            let plural = if fault.hidden == 1 { "" } else { "s" };
            calls.push(Call::Hidden(format!("{} more call{plural}", counted(fault.hidden))));
        }
        let code = frame.position.and_then(|position| {
            let mark = mark(sources, position, Role::Second, None);
            Excerpt::new(sources, position, mark.into_iter().collect(), true)
        });
        calls.push(Call::Made { name: name(frame), place: place(frame), code });
        if let Some(repeats) = frame.repeats {
            let again = match repeats.calls {
                1 => "the same call".to_string(),
                calls => format!("the same {calls} calls"),
            };
            calls.push(Call::Repeated(format!("{again} {} more times", counted(repeats.times))));
        }
    }
    calls
}

fn causes(fault: &Fault, sources: &Sources) -> Vec<Cause> {
    std::iter::successors(fault.cause.as_deref(), |cause| cause.cause.as_deref())
        .map(|cause| Cause {
            heading: format!("Caused by {} {}: {}", article(cause), cause.label(), cause.message),
            code: cause.position.and_then(|position| {
                let mark = mark(sources, position, Role::Second, None);
                Excerpt::new(sources, position, mark.into_iter().collect(), false)
            }),
        })
        .collect()
}

/// What a report points at: the values that did not fit, or else its place.
pub(super) fn marks(sources: &Sources, fault: &Fault, position: Position) -> Vec<Mark> {
    let mut labels: Vec<&Label> = fault.labels.iter().collect();
    labels.sort_by_key(|label| label.position.span.start);
    let roles = [Role::First, Role::Second].into_iter().chain(std::iter::repeat(Role::Third));
    let is_only = labels.len() == 1;
    let marks = labels.into_iter().zip(roles).filter_map(|(label, role)| {
        let role = if is_only { Role::Second } else { role };
        let role = if label.what.is_empty() { Role::Culprit } else { role };
        mark(sources, label.position, role, Some(label).filter(|label| !label.what.is_empty()))
    });
    let marks: Vec<_> = marks.collect();
    if marks.is_empty() {
        return mark(sources, position, Role::Culprit, None).into_iter().collect();
    }
    marks
}

fn mark(sources: &Sources, position: Position, role: Role, label: Option<&Label>) -> Option<Mark> {
    let line = sources.locate(position)?.line;
    let (start, text) = sources.line(position.source, line)?;
    // One over several lines is marked on its first.
    let within = |at: u32| (at as usize - start).min(text.len());
    let Span { start: from, end: to } = position.span;
    let from = expanded(&text[..within(from)], 0, |_| Role::Normal).len();
    let to = expanded(&text[..within(to)], 0, |_| Role::Normal).len();
    Some(Mark { line, from, to: to.max(from + 1), role, label: label.cloned() })
}

/// The marked lines and maybe the ones around them, and where the marks are in them.
fn excerpt(
    sources: &Sources,
    source: SourceId,
    mut marks: Vec<Mark>,
    with_context: bool,
) -> (Vec<Line>, Vec<Mark>) {
    let Some(first) = marks.iter().map(|mark| mark.line).min() else {
        return (Vec::new(), marks);
    };
    let last = marks.iter().map(|mark| mark.line).max().unwrap_or(first);
    let mut numbers: Vec<usize> = marks.iter().map(|mark| mark.line).collect();
    let is_blank = |line| sources.line(source, line).is_none_or(|(_, text)| text.trim().is_empty());
    if with_context {
        numbers.extend(first.checked_sub(1).filter(|line| !is_blank(*line)));
        // What is said about the values is the end of it.
        if marks.iter().all(|mark| mark.label.is_none()) && !is_blank(last + 1) {
            numbers.push(last + 1);
        }
    }
    numbers.sort_unstable();
    numbers.dedup();

    let parts = highlight::parts(sources, source);
    let mut before = None;
    let lines = numbers.iter().filter_map(|&number| {
        let (start, text) = sources.line(source, number)?;
        let cells = expanded(text, start, |at| highlight::role_at(&parts, at));
        let is_apart = before.replace(number).is_some_and(|before| before + 1 < number);
        Some(Line { number, is_apart, cells })
    });
    let mut lines: Vec<Line> = lines.collect();

    let blank = |cells: &Cells| cells.iter().take_while(|cell| cell.0 == ' ').count();
    let filled = lines.iter().filter(|line| blank(&line.cells) < line.cells.len());
    let margin = filled.map(|line| blank(&line.cells)).min().unwrap_or(0);
    // A mark can be on the blanks themselves.
    let margin = marks.iter().map(|mark| mark.from).min().unwrap_or(margin).min(margin);
    for line in &mut lines {
        line.cells.drain(..margin.min(line.cells.len()));
    }
    for mark in &mut marks {
        mark.from -= margin;
        mark.to -= margin;
    }
    (lines, marks)
}

/// A number with a comma for every thousand.
fn counted(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The part of a line there is room for, which is the one with the marks, and
/// where they are in it.
pub(super) fn fitted(
    cells: &[(char, Role)],
    marks: &[&Mark],
    margin: usize,
    room: usize,
) -> (Cells, Vec<Mark>) {
    let first = marks.iter().map(|mark| mark.from).min().unwrap_or(margin) - margin;
    let last = marks.iter().map(|mark| mark.to).max().unwrap_or(margin) - margin;
    // What a value held is written after it, and needs some room too.
    let needed = marks.iter().filter_map(|mark| {
        Some(mark.hook() + 2 + width_of(&mark.said()?).min(FOR_VALUES) - margin)
    });
    let needed = needed.max().unwrap_or(0).max(last);
    let start = if needed <= room && (cells.len() <= room || last + 2 <= room) {
        0
    } else {
        needed.max(last + 2).saturating_sub(room).min(first.saturating_sub(2))
    };
    let end = (start + room).min(cells.len());
    let mut shown = cells.get(start..end).unwrap_or_default().to_vec();
    if start > 0
        && let Some(cell) = shown.first_mut()
    {
        *cell = ('…', Role::Dim);
    }
    if end < cells.len()
        && let Some(cell) = shown.last_mut()
    {
        *cell = ('…', Role::Dim);
    }
    let marks = marks.iter().map(|mark| {
        let from = (mark.from - margin).saturating_sub(start).min(room - 1);
        let to = (mark.to - margin).saturating_sub(start).min(room).max(from + 1);
        Mark { line: mark.line, from, to, role: mark.role, label: mark.label.clone() }
    });
    (shown, marks.collect())
}
