//! `markdown()`: the common part of Markdown, for reading in a terminal.

use super::table::Table;
use super::{Args, LINES, ROUNDED, colored};
use crate::color::{Color, Style};
use crate::library::options::Options;
use crate::machine::Machine;
use crate::styled::{self, Line, Side};
use crate::value::Outcome;

/// Lines longer than this are hard to read.
const WIDTH: usize = 80;

/// How deep quotes and lists can be inside each other. Deeper ones are text.
const DEEPEST: usize = 20;

const HEADING: Color = Color::Numbered(5);
const CODE: Style = Style { color: Some(Color::Numbered(6)), ..Style::marked(0) };

/// `markdown(text, options)`
pub(super) fn markdown(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let options = Options::new(machine, args, 1, &["width"])?;
    let width = options.number(machine, "width", 1)?.unwrap_or(machine.limit().min(WIDTH));
    let text: String = text.chars().filter(|c| !c.is_control() || "\n\t".contains(*c)).collect();
    let text = text.replace('\t', "    ");
    let lines: Vec<_> = text.lines().collect();
    let lines = Reader { args, width, depth: 0 }.blocks(&lines)?;
    machine.draw(&lines)
}

#[derive(Clone, Copy)]
struct Reader {
    args: Args,
    width: usize,
    depth: usize,
}

/// What begins an item of a list: how far in it is, what it is marked with, and where its
/// text begins.
struct Item<'a> {
    margin: usize,
    mark: Option<&'a str>,
    start: usize,
}

fn margin(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn item(line: &str) -> Option<Item<'_>> {
    let margin = margin(line);
    let rest = &line[margin..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (mark, length) = match rest.as_bytes().get(digits)? {
        b'.' | b')' if (1..=9).contains(&digits) => (Some(&rest[..digits]), digits + 1),
        b'-' | b'*' | b'+' if digits == 0 => (None, 1),
        _ => return None,
    };
    let after = &rest[length..];
    if !after.is_empty() && !after.starts_with(' ') || is_rule(line) {
        return None;
    }
    Some(Item { margin, mark, start: margin + length + after.len().min(1) })
}

fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| *c != ' ');
    let Some(first @ ('-' | '*' | '_')) = marks.next() else { return false };
    let rest: Vec<_> = marks.collect();
    rest.len() >= 2 && rest.iter().all(|mark| *mark == first)
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    let text = line.get(level..).filter(|text| text.is_empty() || text.starts_with(' '))?;
    (1..=6).contains(&level).then(|| (level, text.trim().trim_end_matches('#').trim_end()))
}

fn fence(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let mark = line.chars().next().filter(|mark| matches!(mark, '`' | '~'))?;
    let length = line.len() - line.trim_start_matches(mark).len();
    let rest = &line[length..];
    (length >= 3 && !rest.contains(mark)).then(|| (&line[..length], rest.trim()))
}

/// The cells of a row of a table.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut is_escaped = false;
    for character in line.chars() {
        let cell = cells.last_mut().expect("there is one");
        match character {
            '|' if is_escaped => {
                cell.pop();
                cell.push('|');
            }
            '|' => cells.push(String::new()),
            _ => cell.push(character),
        }
        is_escaped = character == '\\' && !is_escaped;
    }
    if cells.last().is_some_and(|cell| cell.trim().is_empty()) && cells.len() > 1 {
        cells.pop();
    }
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}

/// Where the text of each column goes, if this is the line below the names of a table.
fn sides(line: &str) -> Option<Vec<Side>> {
    if !line.contains('-') || !line.contains('|') {
        return None;
    }
    let side = |cell: String| {
        let marks = cell.trim_start_matches(':').trim_end_matches(':');
        let is_one = !marks.is_empty() && marks.bytes().all(|byte| byte == b'-');
        is_one.then(|| match (cell.starts_with(':'), cell.ends_with(':')) {
            (true, true) => Side::Center,
            (false, true) => Side::End,
            _ => Side::Start,
        })
    };
    cells(line).into_iter().map(side).collect()
}

impl Reader {
    /// The same for what is inside something that takes up some of the width.
    fn inside(self, taken: usize) -> Reader {
        let width = self.width.saturating_sub(taken).max(1);
        Reader { width, depth: self.depth + 1, ..self }
    }

    fn blocks(self, lines: &[&str]) -> Outcome<Vec<Line>> {
        let mut drawn: Vec<Line> = Vec::new();
        let mut at = 0;
        while let Some(line) = lines.get(at) {
            if line.trim().is_empty() {
                at += 1;
                continue;
            }
            let (block, next) = self.block(lines, at)?;
            if !drawn.is_empty() {
                drawn.push(Line::new());
            }
            drawn.extend(block);
            at = next;
        }
        Ok(drawn)
    }

    /// One block, and the number of the line after it.
    fn block(self, lines: &[&str], start: usize) -> Outcome<(Vec<Line>, usize)> {
        let line = lines[start];
        if let Some((level, text)) = heading(line) {
            let marks = Style::BOLD | if level == 1 { Style::UNDERLINE } else { 0 };
            let color = (level < 3).then_some(HEADING);
            let style = Style { color, marks, ..Style::default() };
            return Ok((styled::wrap(&spans(text, style), self.width), start + 1));
        }
        if let Some((mark, language)) = fence(line) {
            let rest = &lines[start + 1..];
            let is_end = |line: &&str| {
                fence(line).is_some_and(|(end, rest)| end.starts_with(mark) && rest.is_empty())
            };
            let count = rest.iter().position(is_end).unwrap_or(rest.len());
            let outer = margin(line);
            let code = rest[..count].iter().map(|line| &line[margin(line).min(outer)..]);
            let code = code.collect::<Vec<_>>().join("\n");
            let mut code = match language {
                "ghost" | "gs" => colored(&code),
                _ => code.split('\n').map(|line| styled::plain(line, CODE)).collect(),
            };
            for line in code.iter_mut().filter(|line| !line.is_empty()) {
                line.splice(0..0, styled::blank(2, Style::default()));
            }
            return Ok((code, (start + count + 2).min(lines.len())));
        }
        if is_rule(line) {
            return Ok((vec![styled::plain(&"─".repeat(self.width), LINES)], start + 1));
        }
        if self.depth < DEEPEST {
            if line.trim_start().starts_with('>') {
                return self.quote(lines, start);
            }
            if item(line).is_some() {
                return self.list(lines, start);
            }
        }
        if line.contains('|')
            && let Some(sides) = lines.get(start + 1).and_then(|line| sides(line))
            && sides.len() == cells(line).len()
        {
            return self.table(lines, start, sides);
        }
        Ok(self.paragraph(lines, start))
    }

    fn quote(self, lines: &[&str], start: usize) -> Outcome<(Vec<Line>, usize)> {
        let inside = lines[start..].iter().map_while(|line| {
            let line = line.trim_start().strip_prefix('>')?;
            Some(line.strip_prefix(' ').unwrap_or(line))
        });
        let inside: Vec<_> = inside.collect();
        let next = start + inside.len();
        let mut drawn = self.inside(2).blocks(&inside)?;
        styled::paint(&mut drawn, Style::marked(Style::ITALIC));
        for line in &mut drawn {
            line.splice(0..0, styled::plain("│ ", LINES));
            if line.len() == 2 {
                line.pop();
            }
        }
        Ok((drawn, next))
    }

    fn list(self, lines: &[&str], start: usize) -> Outcome<(Vec<Line>, usize)> {
        let first = item(lines[start]).expect("this is one");
        let is_numbered = first.mark.is_some();
        // What each item is marked with, and its lines without what is before them.
        let mut items: Vec<(String, Vec<&str>)> = Vec::new();
        let mut at = start;
        let mut inner = 0;
        // Whether there is room between the items.
        let mut is_loose = false;
        while let Some(line) = lines.get(at) {
            let is_blank = line.trim().is_empty();
            let found = item(line).filter(|item| item.margin < inner.max(1) + first.margin);
            if let Some(found) = found
                && found.mark.is_some() == is_numbered
                && found.margin <= first.margin + 1
            {
                is_loose |= !items.is_empty() && lines[at - 1].trim().is_empty();
                let mark = found.mark.map_or("•".into(), |number| format!("{number}."));
                inner = found.start - first.margin.min(found.start);
                items.push((mark, vec![&line[found.start.min(line.len())..]]));
            } else if is_blank || margin(line) > first.margin {
                let text = &line[margin(line).min(first.margin + inner)..];
                items.last_mut().expect("the first line begins one").1.push(text);
            } else if lines[at - 1].trim().is_empty() || self.begins_other(line) {
                break;
            } else {
                // A paragraph goes on wherever its next line begins.
                items.last_mut().expect("the first line begins one").1.push(line);
            }
            at += 1;
        }
        let widest = items.iter().map(|(mark, _)| styled::width(&styled::plain(mark, LINES)));
        let widest = widest.max().unwrap_or(1);
        let mut drawn = Vec::new();
        for (index, (mark, mut lines)) in items.into_iter().enumerate() {
            let mut mark = mark;
            for (box_, sign) in [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")] {
                if let Some(rest) = lines[0].strip_prefix(box_) {
                    lines[0] = rest;
                    mark = sign.into();
                }
            }
            let mut mark = styled::plain(&mark, LINES);
            styled::pad(&mut mark, widest, Side::End, Style::default());
            mark.extend(styled::blank(1, Style::default()));
            if index > 0 && is_loose {
                drawn.push(Line::new());
            }
            let content = self.inside(widest + 1).item(&lines)?;
            for (index, mut line) in content.into_iter().enumerate() {
                if index == 0 {
                    line.splice(0..0, mark.iter().copied());
                } else if !line.is_empty() {
                    line.splice(0..0, styled::blank(widest + 1, Style::default()));
                }
                drawn.push(line);
            }
        }
        Ok((drawn, at))
    }

    /// What is in an item. A list right below its text stays close to it.
    fn item(self, lines: &[&str]) -> Outcome<Vec<Line>> {
        let list = lines.iter().skip(1).position(|line| item(line).is_some());
        if let Some(list) = list.map(|list| list + 1)
            && !lines[..list].iter().any(|line| line.trim().is_empty())
            && !lines.iter().any(|line| fence(line).is_some())
        {
            let mut drawn = self.blocks(&lines[..list])?;
            drawn.extend(self.blocks(&lines[list..])?);
            return Ok(drawn);
        }
        let drawn = self.blocks(lines)?;
        Ok(if drawn.is_empty() { vec![Line::new()] } else { drawn })
    }

    /// Whether a line ends the paragraph before it.
    fn begins_other(self, line: &str) -> bool {
        heading(line).is_some()
            || fence(line).is_some()
            || is_rule(line)
            || self.depth < DEEPEST && (line.trim_start().starts_with('>') || item(line).is_some())
    }

    fn table(self, lines: &[&str], start: usize, sides: Vec<Side>) -> Outcome<(Vec<Line>, usize)> {
        let row = |line: &str| {
            let cells = cells(line).into_iter().take(sides.len());
            cells.map(|cell| vec![spans(&cell, Style::default())]).collect::<Vec<_>>()
        };
        let rest = &lines[start + 2..];
        let rows = rest.iter().take_while(|line| line.contains('|')).map(|line| row(line));
        let rows: Vec<_> = rows.collect();
        let next = start + 2 + rows.len();
        let names = Some(row(lines[start]));
        let table = Table {
            is_filled: false,
            names,
            rows,
            sides,
            border: ROUNDED,
            line: LINES,
            has_lines: false,
            looks: Vec::new(),
        };
        Ok((table.draw(self.args, self.width)?, next))
    }

    fn paragraph(self, lines: &[&str], start: usize) -> (Vec<Line>, usize) {
        let mut next = start;
        // Its lines are one text, but for those that end with two spaces or a `\`.
        let mut texts = vec![String::new()];
        while let Some(line) = lines.get(next) {
            if line.trim().is_empty() || next > start && self.begins_other(line) {
                break;
            }
            let text = texts.last_mut().expect("there is one");
            if !text.is_empty() {
                text.push(' ');
            }
            let ends = line.ends_with("  ") || line.ends_with('\\');
            text.push_str(line.trim().trim_end_matches('\\'));
            if ends {
                texts.push(String::new());
            }
            next += 1;
        }
        texts.retain(|text| !text.is_empty());
        let lines = texts.iter().map(|text| spans(text, Style::default()));
        (lines.flat_map(|line| styled::wrap(&line, self.width)).collect(), next)
    }
}

/// The marks inside a line, and what each does.
const MARKS: [(&str, u8); 5] = [
    ("**", Style::BOLD),
    ("__", Style::BOLD),
    ("~~", Style::STRIKE),
    ("*", Style::ITALIC),
    ("_", Style::ITALIC),
];

/// A text with what is `**important**` in it.
fn spans(text: &str, style: Style) -> Line {
    // Only marks that are closed somewhere later do anything.
    let last: Vec<_> = MARKS.iter().map(|(mark, _)| text.rfind(mark).unwrap_or(0)).collect();
    let last_tick = text.rfind('`').unwrap_or(0);
    let mut line = Line::new();
    let mut open = [false; MARKS.len()];
    let mut at = 0;
    'text: while let Some(character) = text[at..].chars().next() {
        let rest = &text[at..];
        let now = MARKS.iter().zip(open).fold(style, |style, ((_, mark), open)| Style {
            marks: style.marks | if open { *mark } else { 0 },
            ..style
        });
        let next = rest[character.len_utf8()..].chars().next();
        match character {
            '\\' if next.is_some_and(|next| next.is_ascii_punctuation()) => {
                line.extend(styled::plain(&rest[1..2], now));
                at += 2;
                continue;
            }
            '`' if at < last_tick => {
                let ticks = rest.len() - rest.trim_start_matches('`').len();
                let inside = &rest[ticks..];
                if let Some(end) = inside.find(&rest[..ticks]) {
                    line.extend(styled::plain(inside[..end].trim(), CODE.over(now)));
                    at += 2 * ticks + end;
                    continue;
                }
                line.extend(styled::plain(&rest[..ticks], now));
                at += ticks;
                continue;
            }
            '[' | '!' => {
                if let Some((label, address, length)) = link(rest) {
                    let marks = Style::marked(Style::UNDERLINE);
                    line.extend(styled::plain(label, marks.over(now)));
                    if character == '[' && label != address && !address.is_empty() {
                        line.extend(styled::plain(&format!(" ({address})"), LINES.over(now)));
                    }
                    at += length;
                    continue;
                }
            }
            '<' => {
                if let Some(end) = rest.find('>')
                    && rest[1..end].contains("://")
                    && !rest[..end].contains(' ')
                {
                    let marks = Style::marked(Style::UNDERLINE);
                    line.extend(styled::plain(&rest[1..end], marks.over(now)));
                    at += end + 1;
                    continue;
                }
            }
            '*' | '_' | '~' => {
                let before = text[..at].chars().next_back();
                for (index, (mark, _)) in MARKS.iter().enumerate() {
                    if !rest.starts_with(mark) {
                        continue;
                    }
                    let after = rest[mark.len()..].chars().next();
                    let is_open = open[index];
                    let touches = |side: Option<char>| side.is_some_and(|c| !c.is_whitespace());
                    // A name such as `max_size` has no marks in it.
                    let is_inside = |side: Option<char>| {
                        character == '_' && side.is_some_and(char::is_alphanumeric)
                    };
                    let does = if is_open {
                        touches(before) && !is_inside(after)
                    } else {
                        touches(after) && !is_inside(before) && last[index] > at
                    };
                    if does {
                        open[index] = !is_open;
                        at += mark.len();
                        continue 'text;
                    }
                }
            }
            _ => {}
        }
        // Up to the next character that may mean something.
        let end = rest.char_indices().skip(1).find(|(_, c)| "\\`[!<*_~".contains(*c));
        let end = end.map_or(rest.len(), |(end, _)| end);
        line.extend(styled::plain(&rest[..end], now));
        at += end;
    }
    line
}

/// Reads `[label](address)`, or the same after a `!`, and answers how long it is.
fn link(text: &str) -> Option<(&str, &str, usize)> {
    let inside = text.strip_prefix('!').unwrap_or(text).strip_prefix('[')?;
    // Nobody writes a label this long, and looking on would take ages in a text of `[`.
    let near = inside.char_indices().take(1000);
    let middle = near.clone().find(|(_, c)| *c == ']')?.0;
    let address = inside[middle..].strip_prefix("](")?;
    let end = address.char_indices().take(4000).find(|(_, c)| *c == ')')?.0;
    let start = text.len() - inside.len();
    let length = start + middle + 2 + end + 1;
    Some((&inside[..middle], address[..end].split(' ').next().unwrap_or(""), length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::random::Random;

    /// Whatever a text has in it, it can be drawn, in the width there is.
    #[test]
    fn any_text_can_be_drawn() {
        let parts = [
            "a",
            "word ",
            "東京",
            "\n",
            "\n\n",
            "  ",
            "    ",
            "- ",
            "* ",
            "1. ",
            "10) ",
            "> ",
            "# ",
            "***",
            "**",
            "*",
            "_",
            "__",
            "~~",
            "`",
            "```",
            "```gs\n",
            "~~~",
            "[",
            "](",
            ")",
            "!",
            "<",
            ">",
            "://",
            "|",
            "|--|:-:|\n",
            "| a | b |\n",
            "\\",
            "---\n",
            "[ ] ",
            "❤️",
            "\"",
        ];
        let mut random = Random::new(7);
        let args = Args { name: "markdown()", start: 0, count: 1 };
        for round in 0..if cfg!(miri) { 20 } else { 20_000 } {
            let count = random.whole(0, 40);
            let text: String = (0..count)
                .map(|_| parts[random.whole(0, parts.len() as i64 - 1) as usize])
                .collect();
            let width = 1 + round % 30;
            let lines: Vec<_> = text.lines().collect();
            let drawn = Reader { args, width, depth: 0 }.blocks(&lines).unwrap();
            // Code is never broken, and some things have a least width.
            if width > 20 && !text.contains("```") && !text.contains("~~~") && !text.contains('|') {
                assert!(styled::widest(&drawn) <= width, "{text:?} in {width}: {drawn:?}");
            }
        }
        for text in ["*", "[", "`", "> ", "- ", "**a", "_a_", "\\", "<", "|", "`` "] {
            let text = text.repeat(if cfg!(miri) { 50 } else { 20_000 });
            Reader { args, width: 80, depth: 0 }.blocks(&[&text]).unwrap();
        }
    }
}
