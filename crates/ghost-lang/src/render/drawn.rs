//! A report drawn for a terminal.

use super::{Look, TAB, cleaned, visible};
use crate::color::{Profile, Role};
use crate::fault::{Fault, Frame, Label};
use crate::highlight;
use crate::source::{Position, SourceId, Sources, Span};

/// How far everything under the heading is moved in.
const INDENT: usize = 2;

/// How many columns there should be for what a value was.
const FOR_VALUES: usize = 24;

/// The narrowest a report gets, however narrow the terminal is.
const NARROWEST: usize = 30;

/// Characters, each with its part. Wide ones are followed by [`BESIDE`], so that
/// counting what is here counts columns.
type Cells = Vec<(char, Role)>;

/// The second half of a character that takes up two columns.
const BESIDE: char = '\0';

/// A piece of a line of code that something is said about.
struct Mark<'a> {
    line: usize,
    /// Where it starts and ends, in columns.
    from: usize,
    to: usize,
    role: Role,
    /// What it held, or `None` if it is only pointed at.
    label: Option<&'a Label>,
}

impl Mark<'_> {
    /// Where what it held is tied to it.
    fn hook(&self) -> usize {
        self.from + (self.to - self.from - 1) / 2
    }
}

/// The type of a value and the value.
fn said(label: &Label) -> String {
    match &*label.value {
        "" => label.what.clone(),
        value => format!("{}  {}", label.what, cleaned(value)),
    }
}

struct Artist<'a> {
    sources: &'a Sources,
    profile: Profile,
    width: usize,
    rows: Vec<String>,
}

pub fn report(fault: &Fault, sources: &Sources, look: Look) -> String {
    let mut artist = Artist::new(sources, look);
    artist.heading(&badge(fault), &sentence(&fault.message), Role::Strong);

    // Of calls that never end the list of them says it all.
    let is_endless = fault.trace.iter().any(|frame| frame.repeats.is_some());
    if let (Some(position), false) = (fault.position, is_endless)
        && sources.locate(position).is_some()
    {
        artist.gap();
        artist.location(position);
        artist.code(position.source, &artist.marks(fault, position), true);
    }
    if let Some(origin) = &fault.origin
        && sources.locate(origin.label.position).is_some()
    {
        let position = origin.label.position;
        artist.gap();
        let heading = format!("`{}` {} here", origin.name, origin.what);
        artist.text(INDENT, "", &sentence(&heading), Role::Second);
        if fault.position.map(|position| position.source) != Some(position.source) {
            artist.location(position);
        }
        let label = Some(&origin.label).filter(|label| !label.what.is_empty());
        let mark = artist.mark(position, Role::Second, label);
        artist.code(position.source, mark.as_slice(), false);
    }
    artist.advice(fault);
    artist.calls(fault);
    artist.causes(fault);
    artist.finish()
}

/// Every mistake in a program that has not run, on a row each.
pub fn list(faults: &[Fault], sources: &Sources, look: Look) -> String {
    let mut artist = Artist::new(sources, look);
    artist.heading(&format!("{} PROBLEMS", faults.len()), "nothing has run yet", Role::Dim);
    let place = |fault: &Fault| {
        let place = fault.position.and_then(|position| sources.locate(position));
        place.map_or((String::new(), String::new()), |place| {
            (place.name.to_string(), format!("{}:{}", place.line, place.column))
        })
    };
    let longest = faults.iter().map(|fault| place(fault).1.len()).max().unwrap_or(0);
    let mut file = None;
    for fault in faults {
        let (name, at) = place(fault);
        if file.as_ref() != Some(&name) {
            artist.gap();
            if !name.is_empty() {
                artist.push(INDENT, &[(&name, Role::Dim)]);
            }
            file = Some(name);
        }
        let dot = artist.profile.paint(Role::Culprit, "●");
        let at = artist.profile.paint(Role::Dim, &format!("{at:>longest$}"));
        let start = INDENT + 1 + longest + 2 + 2;
        artist.flow(&format!("   {dot} {at}  "), start, &sentence(&fault.message), Role::Normal);
        if let Some(help) = &fault.help {
            artist.flow(&" ".repeat(start), start, help, Role::Dim);
        }
    }
    artist.finish()
}

/// Half the height: one line of code, with the values right under it.
pub fn quiet(fault: &Fault, sources: &Sources, look: Look) -> String {
    let look = Look { width: look.width.saturating_sub(2), ..look };
    let mut artist = Artist::new(sources, look);
    let kind = artist.profile.paint(Role::Error, &fault.label().to_string());
    // Nobody needs telling where the only line they typed is.
    let place = fault.position.filter(|at| sources.line_count(at.source) > 1);
    let place = place.and_then(|position| sources.describe(position)).unwrap_or_default();
    artist.rows.push(match &*place {
        "" => kind,
        _ => format!("{kind}  {}", artist.profile.paint(Role::Dim, &place)),
    });
    artist.flow("", 0, &sentence(&fault.message), Role::Strong);

    let is_endless = fault.trace.iter().any(|frame| frame.repeats.is_some());
    if let (Some(position), false) = (fault.position, is_endless)
        && sources.locate(position).is_some()
    {
        artist.gap();
        artist.quiet_code(position.source, &artist.marks(fault, position));
    }
    let fix = fault.fix.as_ref().map(|fix| (cleaned(fix), Role::Success));
    let advice = fix.or_else(|| fault.help.as_ref().map(|help| (sentence(help), Role::Normal)));
    if let Some((advice, role)) = advice {
        artist.gap();
        let arrow = format!("{} ", artist.profile.paint(Role::Advice, "→"));
        if role == Role::Success {
            artist.rows.push(format!("{arrow}{}", artist.profile.paint(role, &advice)));
        } else {
            artist.flow(&arrow, 2, &advice, role);
        }
    }
    artist.calls(fault);
    artist.causes(fault);
    let bar = artist.profile.paint(Role::Culprit, "▌");
    let rows = artist.rows.iter().map(|row| format!("{bar} {row}").trim_end().to_string());
    rows.collect::<Vec<_>>().join("\n")
}

/// A message as a sentence of its own.
fn sentence(message: &str) -> String {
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

/// How many columns a character takes up: two for most of what is written in
/// Chinese, Japanese and Korean, and for pictures.
fn columns(character: char) -> usize {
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

fn width_of(text: &str) -> usize {
    text.chars().map(columns).sum()
}

impl<'a> Artist<'a> {
    fn new(sources: &'a Sources, look: Look) -> Artist<'a> {
        let width = look.width.max(NARROWEST);
        Artist { sources, profile: look.profile, width, rows: Vec::new() }
    }

    fn finish(self) -> String {
        self.rows.join("\n")
    }

    fn gap(&mut self) {
        self.rows.push(String::new());
    }

    fn push(&mut self, indent: usize, pieces: &[(&str, Role)]) {
        let painted = pieces.iter().map(|(text, role)| self.profile.paint(*role, text));
        self.rows.push(" ".repeat(indent) + &painted.collect::<String>());
    }

    /// The badge, and what happened beside it.
    fn heading(&mut self, badge: &str, message: &str, role: Role) {
        let badge = format!(" {badge} ");
        let painted = self.profile.paint(Role::Badge, &badge);
        let start = badge.chars().count() + 2;
        // With no room beside the badge it goes below.
        if start + width_of(message).min(self.width / 2) > self.width {
            self.rows.push(painted);
            self.text(INDENT, "", message, role);
        } else {
            self.flow(&format!("{painted}  "), start, message, role);
        }
    }

    fn text(&mut self, indent: usize, first: &str, text: &str, role: Role) {
        self.flow(&format!("{}{first}", " ".repeat(indent)), indent + width_of(first), text, role);
    }

    /// Writes a sentence after something, over as many rows as it needs. Code in it
    /// has a colour instead of the quotes around it.
    fn flow(&mut self, first: &str, indent: usize, text: &str, role: Role) {
        let code = if role == Role::Strong { Role::Culprit } else { Role::Code };
        let text = cleaned(text);
        let mut row = first.to_string();
        let mut at = indent;
        let mut is_code = false;
        for (index, word) in text.split([' ', '\n']).enumerate() {
            let quotes = word.matches('`').count();
            let shown = if self.profile == Profile::Colored { word.len() - quotes } else { 0 };
            let width = if shown > 0 { width_of(word) - quotes } else { width_of(word) };
            if at + 1 + width > self.width && at > indent {
                self.rows.push(std::mem::replace(&mut row, " ".repeat(indent)));
                at = indent;
            } else if index > 0 {
                row.push(' ');
                at += 1;
            }
            at += width;
            if self.profile == Profile::Plain {
                row += word;
                continue;
            }
            for (part, piece) in word.split('`').enumerate() {
                is_code ^= part > 0;
                row += &self.profile.paint(if is_code { code } else { role }, piece);
            }
        }
        self.rows.push(row);
    }

    /// What led to it, each with the line it happened on.
    fn causes(&mut self, fault: &Fault) {
        let mut next = fault.cause.as_deref();
        while let Some(cause) = next {
            self.gap();
            let what = format!("Caused by {} {}: {}", article(cause), cause.label(), cause.message);
            self.text(INDENT, "", &what, Role::Second);
            if let Some(position) = cause.position
                && self.sources.locate(position).is_some()
            {
                self.location(position);
                let mark = self.mark(position, Role::Second, None);
                self.code(position.source, mark.as_slice(), false);
            }
            next = cause.cause.as_deref();
        }
    }

    fn location(&mut self, position: Position) {
        if let Some(place) = self.sources.locate(position) {
            self.push(INDENT, &[(&format!("{}:{}", place.name, place.line), Role::Dim)]);
        }
    }

    // Code

    /// What a report points at: the values that did not fit, or else its place.
    fn marks<'f>(&self, fault: &'f Fault, position: Position) -> Vec<Mark<'f>> {
        let mut labels: Vec<&Label> = fault.labels.iter().collect();
        labels.sort_by_key(|label| label.position.span.start);
        let roles = [Role::First, Role::Second].into_iter().chain(std::iter::repeat(Role::Third));
        let is_only = labels.len() == 1;
        let marks = labels.into_iter().zip(roles).filter_map(|(label, role)| {
            let role = if is_only { Role::Second } else { role };
            let role = if label.what.is_empty() { Role::Culprit } else { role };
            self.mark(label.position, role, Some(label).filter(|label| !label.what.is_empty()))
        });
        let marks: Vec<_> = marks.collect();
        if marks.is_empty() {
            return self.mark(position, Role::Culprit, None).into_iter().collect();
        }
        marks
    }

    fn mark<'f>(
        &self,
        position: Position,
        role: Role,
        label: Option<&'f Label>,
    ) -> Option<Mark<'f>> {
        let line = self.sources.locate(position)?.line;
        let (start, text) = self.sources.line(position.source, line)?;
        // One over several lines is marked on its first.
        let within = |at: u32| (at as usize - start).min(text.len());
        let Span { start: from, end: to } = position.span;
        let from = expanded(&text[..within(from)], 0, |_| Role::Normal).len();
        let to = expanded(&text[..within(to)], 0, |_| Role::Normal).len();
        Some(Mark { line, from, to: to.max(from + 1), role, label })
    }

    /// Some lines of code: the marked ones, with what there is to say about them
    /// underneath, and the ones around them.
    fn code(&mut self, source: SourceId, marks: &[Mark], with_context: bool) {
        let Some(first) = marks.iter().map(|mark| mark.line).min() else { return };
        let last = marks.iter().map(|mark| mark.line).max().unwrap_or(first);
        let mut lines: Vec<usize> = marks.iter().map(|mark| mark.line).collect();
        let is_blank =
            |line| self.sources.line(source, line).is_none_or(|(_, text)| text.trim().is_empty());
        if with_context {
            lines.extend(first.checked_sub(1).filter(|line| !is_blank(*line)));
            // What is said about the values is the end of it.
            if marks.iter().all(|mark| mark.label.is_none()) && !is_blank(last + 1) {
                lines.push(last + 1);
            }
        }
        lines.sort_unstable();
        lines.dedup();

        let parts = highlight::parts(self.sources, source);
        let texts: Vec<_> = lines
            .iter()
            .filter_map(|&line| {
                let (start, text) = self.sources.line(source, line)?;
                Some((line, expanded(text, start, |at| highlight::role_at(&parts, at))))
            })
            .collect();
        let blank = |cells: &Cells| cells.iter().take_while(|cell| cell.0 == ' ').count();
        let filled = texts.iter().filter(|(_, cells)| blank(cells) < cells.len());
        let margin = filled.map(|(_, cells)| blank(cells)).min().unwrap_or(0);
        // A mark can be on the blanks themselves.
        let margin = marks.iter().map(|mark| mark.from).min().unwrap_or(margin).min(margin);

        let digits = lines.last().map_or(1, |line| line.to_string().len());
        let room = self.width.saturating_sub(INDENT + digits + 5).max(NARROWEST / 2);
        let rule = self.profile.paint(Role::Dim, "│");
        let below = format!("{}{} {rule}", " ".repeat(INDENT), " ".repeat(digits));

        let mut before = None;
        for (line, cells) in texts {
            if before.is_some_and(|before| before + 1 < line) {
                let dots = self.profile.paint(Role::Dim, "⋮");
                self.rows.push(format!("{}{:>digits$} {dots}", " ".repeat(INDENT), ""));
            }
            before = Some(line);
            let here: Vec<&Mark> = marks.iter().filter(|mark| mark.line == line).collect();
            let role = if here.is_empty() || !with_context { Role::Dim } else { Role::Culprit };
            let number = self.profile.paint(role, &format!("{line:>digits$}"));
            let (shown, here) = fitted(&cells[margin.min(cells.len())..], &here, margin, room);
            let code = self.painted(&shown);
            self.rows.push(
                format!("{}{number} {rule}   {code}", " ".repeat(INDENT)).trim_end().to_string(),
            );
            for row in self.under(&here, room) {
                self.rows.push(format!("{below}   {}", self.painted(&row)));
            }
        }
    }

    /// What goes under a line: the marks, and then what each of them held.
    fn under(&self, marks: &[Mark], room: usize) -> Vec<Cells> {
        if marks.is_empty() {
            return Vec::new();
        }
        let mut row = Cells::new();
        for mark in marks {
            for at in mark.from..mark.to {
                let drawn = match mark.label {
                    None => '~',
                    Some(_) if at == mark.hook() => '┬',
                    Some(_) => '─',
                };
                put(&mut row, at, drawn, mark.role);
            }
        }
        let mut rows = vec![row];
        let labelled: Vec<(&Mark, &Label)> =
            marks.iter().filter_map(|mark| Some((mark, mark.label?))).collect();
        for (index, (mark, label)) in labelled.iter().enumerate().rev() {
            let mut row = Cells::new();
            for (other, _) in &labelled[..index] {
                put(&mut row, other.hook(), '│', other.role);
            }
            let at = mark.hook();
            let said = said(label);
            let after = room.saturating_sub(at + 2);
            let taken = labelled[..index].last().map_or(0, |(other, _)| other.hook() + 2);
            let before = at.saturating_sub(taken + 1);
            // At the end of a narrow window there is more room on the other side.
            if width_of(&said) > after && before > after {
                let said = shortened(&said, before);
                write(&mut row, at - 1 - width_of(&said), &said, mark.role);
                put(&mut row, at, '╯', mark.role);
            } else {
                put(&mut row, at, '╰', mark.role);
                write(&mut row, at + 2, &shortened(&said, after), mark.role);
            }
            rows.push(row);
        }
        rows
    }

    /// The first marked line, with every value under the code that held it.
    fn quiet_code(&mut self, source: SourceId, marks: &[Mark]) {
        let Some(line) = marks.first().map(|mark| mark.line) else { return };
        let Some((start, text)) = self.sources.line(source, line) else { return };
        let parts = highlight::parts(self.sources, source);
        let cells = expanded(text, start, |at| highlight::role_at(&parts, at));
        let margin = cells.iter().take_while(|cell| cell.0 == ' ').count();
        let here: Vec<&Mark> = marks.iter().filter(|mark| mark.line == line).collect();
        let margin = here.iter().map(|mark| mark.from).min().unwrap_or(margin).min(margin);
        let room = self.width.saturating_sub(INDENT).max(NARROWEST / 2);
        let (mut shown, here) = fitted(&cells[margin..], &here, margin, room);

        let mut rows = vec![Cells::new()];
        for mark in here.iter().rev() {
            let Some(label) = mark.label else {
                (mark.from..mark.to).for_each(|at| put(&mut rows[0], at, '~', mark.role));
                continue;
            };
            shown.iter_mut().take(mark.to).skip(mark.from).for_each(|cell| cell.1 = mark.role);
            let said = if label.value.is_empty() { &label.what } else { &label.value };
            let said = shortened(&cleaned(said), room.saturating_sub(mark.from));
            // Below what is already there if it would run into it.
            let end = mark.from + width_of(&said) + 1;
            let is_free = |row: &Cells| {
                row.iter().take(end).skip(mark.from).all(|cell| matches!(cell.0, ' '))
            };
            if !rows.last().is_some_and(is_free) {
                rows.push(Cells::new());
            }
            if let Some(row) = rows.last_mut() {
                write(row, mark.from, &said, mark.role);
            }
        }
        for row in [shown].iter().chain(&rows) {
            self.rows.push(format!("{}{}", " ".repeat(INDENT), self.painted(row)));
        }
    }

    fn painted(&self, cells: &[(char, Role)]) -> String {
        let mut out = String::new();
        for run in cells.chunk_by(|a, b| a.1 == b.1) {
            let text: String = run.iter().map(|cell| cell.0).filter(|c| *c != BESIDE).collect();
            out += &self.profile.paint(run[0].1, &text);
        }
        out
    }

    // What to do about it, and how it came to this

    fn advice(&mut self, fault: &Fault) {
        let Some(help) = &fault.help else { return };
        self.gap();
        if help.starts_with("did you mean") {
            self.text(INDENT, "", &sentence(help), Role::Advice);
            let place = fault.meant.and_then(|position| self.sources.locate(position));
            if let (Some(place), Some(row)) = (place, self.rows.last_mut()) {
                let here = fault.position.and_then(|position| self.sources.locate(position));
                let made = if here.is_some_and(|here| here.name == place.name) {
                    format!("  made on line {}", place.line)
                } else {
                    format!("  made at {}:{}", place.name, place.line)
                };
                *row += &self.profile.paint(Role::Dim, &made);
            }
            return;
        }
        let word = if fault.fix.is_some() { "Try" } else { "Help" };
        let start = INDENT + word.len() + 2;
        let painted = self.profile.paint(Role::Advice, word);
        self.flow(&format!("{}{painted}  ", " ".repeat(INDENT)), start, help, Role::Normal);
        if let Some(fix) = &fault.fix {
            // Whole, however long it is, so that it can be copied.
            self.push(start, &[(&cleaned(fix), Role::Success)]);
        }
    }

    fn calls(&mut self, fault: &Fault) {
        if fault.trace.is_empty() {
            return;
        }
        self.gap();
        let name =
            |frame: &Frame| cleaned(frame.name.as_deref().unwrap_or("an anonymous function"));
        let place = |frame: &Frame| {
            let place = frame.position.and_then(|position| self.sources.locate(position));
            place.map_or(String::new(), |place| format!("{}:{}", place.name, place.line))
        };
        if let ([frame], 0) = (&fault.trace[..], fault.hidden)
            && frame.repeats.is_none()
        {
            let (name, place) = (format!("  {}  ", name(frame)), place(frame));
            let from = ("called from", Role::Dim);
            return self.push(INDENT, &[from, (&name, Role::Normal), (&place, Role::Dim)]);
        }

        let rows: Vec<_> = fault.trace.iter().map(|frame| (name(frame), place(frame))).collect();
        let longest = rows.iter().map(|(name, _)| width_of(name)).max().unwrap_or(0);
        let longest = longest.min(self.width / 2);
        self.push(INDENT, &[("called from", Role::Dim)]);
        for (index, (frame, (name, place))) in fault.trace.iter().zip(&rows).enumerate() {
            if fault.hidden > 0 && index + 1 == rows.len() {
                let plural = if fault.hidden == 1 { "" } else { "s" };
                let more = format!("… {} more call{plural}", counted(fault.hidden));
                self.push(2 * INDENT, &[(&more, Role::Dim)]);
            }
            let blank = " ".repeat(longest.saturating_sub(width_of(name)) + 3);
            self.push(
                2 * INDENT,
                &[(name, Role::Normal), (&blank, Role::Normal), (place, Role::Dim)],
            );
            if let Some(repeats) = frame.repeats {
                let calls = match repeats.calls {
                    1 => "the same call".to_string(),
                    calls => format!("the same {calls} calls"),
                };
                let more = format!("╰ {calls} {} more times", counted(repeats.times));
                self.push(2 * INDENT, &[(&more, Role::Second)]);
            }
        }
    }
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

/// The part of a line there is room for, which is the one with the marks, and
/// where they are in it.
fn fitted<'a>(
    cells: &[(char, Role)],
    marks: &[&Mark<'a>],
    margin: usize,
    room: usize,
) -> (Cells, Vec<Mark<'a>>) {
    let first = marks.iter().map(|mark| mark.from).min().unwrap_or(margin) - margin;
    let last = marks.iter().map(|mark| mark.to).max().unwrap_or(margin) - margin;
    // What a value held is written after it, and needs some room too.
    let needed = marks.iter().filter_map(|mark| {
        Some(mark.hook() + 2 + width_of(&said(mark.label?)).min(FOR_VALUES) - margin)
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
        Mark { line: mark.line, from, to, role: mark.role, label: mark.label }
    });
    (shown, marks.collect())
}

fn put(row: &mut Cells, at: usize, character: char, role: Role) {
    if row.len() <= at {
        row.resize(at + 1, (' ', Role::Normal));
    }
    row[at] = (character, role);
}

fn write(row: &mut Cells, at: usize, text: &str, role: Role) {
    let mut at = at;
    for character in text.chars() {
        put(row, at, character, role);
        at += 1;
        if columns(character) == 2 {
            put(row, at, BESIDE, role);
            at += 1;
        }
    }
}

fn shortened(text: &str, room: usize) -> String {
    if width_of(text) <= room {
        return text.to_string();
    }
    let mut out = String::new();
    for character in text.chars() {
        if width_of(&out) + columns(character) >= room {
            break;
        }
        out.push(character);
    }
    out + "…"
}
