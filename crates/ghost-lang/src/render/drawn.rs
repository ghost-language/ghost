//! A report drawn for a terminal.

use super::parts::{Advice, Call, Excerpt, Mark, Parts, fitted, marks, sentence};
use super::{BESIDE, Cells, Look, cleaned, columns, expanded, runs, width_of};
use crate::color::{Profile, Role};
use crate::fault::{Fault, Kind};
use crate::highlight;
use crate::source::{SourceId, Sources};

/// How far everything under the heading is moved in.
const INDENT: usize = 2;

/// The narrowest a report gets, however narrow the terminal is.
const NARROWEST: usize = 30;

struct Artist<'a> {
    sources: &'a Sources,
    profile: Profile,
    width: usize,
    rows: Vec<String>,
}

pub fn report(fault: &Fault, sources: &Sources, look: Look) -> String {
    let parts = Parts::new(fault, sources);
    let mut artist = Artist::new(sources, look);
    artist.heading(&parts.badge, &parts.message, Role::Strong);
    if let Some(code) = &parts.code {
        artist.gap();
        artist.location(code);
        artist.code(code, true);
    }
    artist.differences(&parts.differences);
    if let Some(origin) = &parts.origin {
        artist.gap();
        artist.text(INDENT, "", &origin.heading, Role::Second);
        if origin.is_elsewhere {
            artist.location(&origin.code);
        }
        artist.code(&origin.code, false);
    }
    if let Some(advice) = &parts.advice {
        artist.advice(advice);
    }
    artist.calls(&parts.calls);
    artist.causes(&parts);
    artist.finish()
}

/// Every mistake in a program that has not run, on a row each.
pub fn list(faults: &[Fault], sources: &Sources, look: Look) -> String {
    let mut artist = Artist::new(sources, look);
    artist.heading(&format!("{} PROBLEMS", faults.len()), "none of this has run", Role::Dim);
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
        // What is never used does no harm.
        let is_idle = fault.kind == Kind::Unused;
        let role = if is_idle { Role::Warning } else { Role::Culprit };
        let dot = artist.profile.paint(role, "●");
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
        artist.quiet_code(position.source, &marks(sources, fault, position));
    }
    artist.differences(&fault.differences.sentences());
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
    let parts = Parts::new(fault, sources);
    artist.calls(&parts.calls);
    artist.causes(&parts);
    let bar = artist.profile.paint(Role::Culprit, "▌");
    let rows = artist.rows.iter().map(|row| format!("{bar} {row}").trim_end().to_string());
    rows.collect::<Vec<_>>().join("\n")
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

    fn differences(&mut self, differences: &[String]) {
        if !differences.is_empty() {
            self.gap();
        }
        for difference in differences {
            self.text(INDENT, "", difference, Role::Normal);
        }
    }

    /// What led to it, each with the line it happened on.
    fn causes(&mut self, parts: &Parts) {
        for cause in &parts.causes {
            self.gap();
            self.text(INDENT, "", &cause.heading, Role::Second);
            if let Some(code) = &cause.code {
                self.location(code);
                self.code(code, false);
            }
        }
    }

    fn location(&mut self, code: &Excerpt) {
        self.push(INDENT, &[(&format!("{}:{}", code.file, code.line), Role::Dim)]);
    }

    // Code

    /// Some lines of code: the marked ones, with what there is to say about them
    /// underneath, and the ones around them.
    fn code(&mut self, code: &Excerpt, with_context: bool) {
        let digits = code.lines.last().map_or(1, |line| line.number.to_string().len());
        let room = self.width.saturating_sub(INDENT + digits + 5).max(NARROWEST / 2);
        let rule = self.profile.paint(Role::Dim, "│");
        let below = format!("{}{} {rule}", " ".repeat(INDENT), " ".repeat(digits));

        for line in &code.lines {
            if line.is_apart {
                let dots = self.profile.paint(Role::Dim, "⋮");
                self.rows.push(format!("{}{:>digits$} {dots}", " ".repeat(INDENT), ""));
            }
            let here: Vec<&Mark> =
                code.marks.iter().filter(|mark| mark.line == line.number).collect();
            let role = if here.is_empty() || !with_context { Role::Dim } else { Role::Culprit };
            let number = self.profile.paint(role, &format!("{:>digits$}", line.number));
            let (shown, here) = fitted(&line.cells, &here, 0, room);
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
        let labelled: Vec<(&Mark, String)> =
            marks.iter().filter_map(|mark| Some((mark, mark.said()?))).collect();
        for (index, (mark, said)) in labelled.iter().enumerate().rev() {
            let mut row = Cells::new();
            for (other, _) in &labelled[..index] {
                put(&mut row, other.hook(), '│', other.role);
            }
            let at = mark.hook();
            let after = room.saturating_sub(at + 2);
            let taken = labelled[..index].last().map_or(0, |(other, _)| other.hook() + 2);
            let before = at.saturating_sub(taken + 1);
            // At the end of a narrow window there is more room on the other side.
            if width_of(said) > after && before > after {
                let said = shortened(said, before);
                write(&mut row, at - 1 - width_of(&said), &said, mark.role);
                put(&mut row, at, '╯', mark.role);
            } else {
                put(&mut row, at, '╰', mark.role);
                write(&mut row, at + 2, &shortened(said, after), mark.role);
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
            let Some(label) = &mark.label else {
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
        for run in runs(cells) {
            let text: String = run.iter().map(|cell| cell.0).filter(|c| *c != BESIDE).collect();
            out += &self.profile.paint(run[0].1, &text);
        }
        out
    }

    // What to do about it, and how it came to this

    fn advice(&mut self, advice: &Advice) {
        self.gap();
        let Some(word) = advice.word else {
            self.text(INDENT, "", &advice.text, Role::Advice);
            if let (Some(made), Some(row)) = (&advice.made, self.rows.last_mut()) {
                *row += &self.profile.paint(Role::Dim, &format!("  {made}"));
            }
            return;
        };
        let start = INDENT + word.len() + 2;
        let painted = self.profile.paint(Role::Advice, word);
        let first = format!("{}{painted}  ", " ".repeat(INDENT));
        self.flow(&first, start, &advice.text, Role::Normal);
        if let Some(fix) = &advice.fix {
            // Whole, however long it is, so that it can be copied.
            self.push(start, &[(fix, Role::Success)]);
        }
    }

    fn calls(&mut self, calls: &[Call]) {
        if calls.is_empty() {
            return;
        }
        self.gap();
        if let [Call::Made { name, place, .. }] = calls {
            let name = format!("  {name}  ");
            let from = ("called from", Role::Dim);
            return self.push(INDENT, &[from, (&name, Role::Normal), (place, Role::Dim)]);
        }

        let widths = calls.iter().map(|call| match call {
            Call::Made { name, .. } => width_of(name),
            Call::Repeated(_) | Call::Hidden(_) => 0,
        });
        let longest = widths.max().unwrap_or(0).min(self.width / 2);
        self.push(INDENT, &[("called from", Role::Dim)]);
        for call in calls {
            match call {
                Call::Made { name, place, .. } => {
                    let blank = " ".repeat(longest.saturating_sub(width_of(name)) + 3);
                    self.push(
                        2 * INDENT,
                        &[(name, Role::Normal), (&blank, Role::Normal), (place, Role::Dim)],
                    );
                }
                Call::Hidden(more) => {
                    self.push(2 * INDENT, &[(&format!("… {more}"), Role::Dim)]);
                }
                Call::Repeated(again) => {
                    self.push(2 * INDENT, &[(&format!("╰ {again}"), Role::Second)]);
                }
            }
        }
    }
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
