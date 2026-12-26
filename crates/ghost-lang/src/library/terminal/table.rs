//! `table()`: rows and columns with lines between them.

use super::look::{LETTERS, letters};
use super::{ACROSS, Args, BORDERS, Border, LINES, ROUNDED, check_size};
use crate::color::Style;
use crate::fault::{Fault, Kind, Part};
use crate::library::options::Options;
use crate::machine::Machine;
use crate::styled::{self, Glyph, Line, Side};
use crate::value::{Key, Map, Outcome, Value};

type Cell = Vec<Line>;

/// What there is to draw.
#[derive(Default)]
pub(super) struct Table {
    /// The names of the columns, if they have any.
    pub names: Option<Vec<Cell>>,
    pub rows: Vec<Vec<Cell>>,
    /// Where the text of each column goes. The rest are at the left.
    pub sides: Vec<Side>,
    pub border: Option<Border>,
    pub line: Style,
    /// Whether there is a line between all rows.
    pub has_lines: bool,
    /// Whether it is as wide as it may be, even if it needs less.
    pub is_filled: bool,
    /// How each cell looks, the names first, if anybody has said.
    pub looks: Vec<Vec<(Style, Option<Side>)>>,
}

/// What can be said of one cell.
const OF_CELL: [&str; LETTERS.len() + 1] = {
    let mut all = ["align"; LETTERS.len() + 1];
    let mut at = 0;
    while at < LETTERS.len() {
        all[at] = LETTERS[at];
        at += 1;
    }
    all
};

/// How far columns are apart if there is no line between them.
const GAP: usize = 2;

const KNOWN: &[&str] = &["border", "borderColor", "columns", "fill", "lines", "style", "width"];

/// `table(rows, options)`
pub(super) fn table(machine: &mut Machine, args: Args) -> Outcome {
    let (table, limit) = read(machine, args, KNOWN)?;
    let lines = table.draw(args, limit)?;
    machine.draw(&lines)
}

/// The same for the class `Table`: what is above the rows, each row, and what is below them.
pub(super) fn parts(machine: &mut Machine, args: Args) -> Outcome {
    let known: Vec<_> = KNOWN.iter().copied().chain(["height"]).collect();
    Options::new(machine, args, 1, &known)?.number(machine, "height", 1)?;
    let (table, limit) = read(machine, args, &known)?;
    let (lines, starts) = table.lay_out(args, limit)?;
    let mut drawn = Vec::new();
    let mut from = 0;
    for start in starts.into_iter().chain([lines.len()]) {
        let part = if from == start {
            machine.text(String::new())
        } else {
            machine.draw(&lines[from..start])
        }?;
        machine.hold(vec![part]);
        drawn.push(part);
        from = start;
    }
    let (above, below) = (drawn.remove(0), drawn.pop().expect("there are at least two"));
    let rows = machine.heap.list(drawn);
    Ok(machine.entries([("above", above), ("rows", rows), ("below", below)]))
}

fn read(machine: &mut Machine, args: Args, known: &[&str]) -> Outcome<(Table, usize)> {
    let options = Options::new(machine, args, 1, known)?;
    let color = options.color(machine, "borderColor")?;
    let border = options.choice(machine, "border", &BORDERS)?.unwrap_or(ROUNDED);
    let has_lines = options.boolean(machine, "lines")?;
    let is_filled = options.boolean(machine, "fill")?;
    let limit = options.number(machine, "width", 1)?.unwrap_or(machine.limit());
    let columns = options.get(machine, "columns");
    let rows = machine.list(args, 0)?.snapshot();
    machine.hold(rows.clone());

    // What to look up in rows that are maps, and what to call each column.
    let mut keys: Vec<Value> = Vec::new();
    let mut names: Option<Vec<Value>> = None;
    match columns {
        Some(Value::List(list)) => {
            keys = list.snapshot();
            names = Some(keys.clone());
        }
        Some(Value::Map(map)) => {
            keys = map.snapshot().into_iter().map(|(key, _)| key).collect();
            names = Some(map.snapshot().into_iter().map(|(_, name)| name).collect());
        }
        Some(other) => {
            let message = format!(
                "`{}` expects `columns` to be a list of names, or a map with a name for each key, got {}",
                args.name,
                other.described()
            );
            return Err(Box::new(
                Fault::new(Kind::Argument, message).about(Part::Argument(1), other),
            ));
        }
        None => {
            let seen = machine.heap.add(Map::default());
            machine.hold(vec![Value::Map(seen)]);
            let mut has_maps = false;
            for row in &rows {
                if let Value::Map(map) = row {
                    has_maps = true;
                    for (key, _) in map.snapshot() {
                        if let Some(name) = Key::new(key)
                            && seen.get(name).is_none()
                        {
                            seen.set(&mut machine.heap, name, Value::Null);
                            keys.push(key);
                        }
                    }
                }
            }
            names = has_maps.then(|| keys.clone()).or(names);
        }
    }
    machine.hold(keys.iter().chain(names.iter().flatten()).copied().collect());

    let style = match options.get(machine, "style") {
        Some(style @ (Value::Function(_) | Value::Native(_))) => Some(style),
        Some(other) => return Err(options.refuse("style", "a function", other, false)),
        None => None,
    };
    let mut table =
        Table { border, has_lines, is_filled, line: line_style(color), ..Table::default() };
    // What a column is called where it is asked for the look of a cell.
    let called: Vec<Value> = if names.is_some() { keys.clone() } else { Vec::new() };
    let look = |machine: &mut Machine, values: &[Value], row: Value| {
        let Some(style) = style else { return Ok(Vec::new()) };
        let cells = values.iter().enumerate();
        cells
            .map(|(index, value)| {
                let column = called.get(index).copied().unwrap_or(Value::Integer(index as i64));
                let answer = machine.call(args, style, &[*value, column, row])?;
                machine.hold(vec![answer]);
                let options = Options::answered(args, 1, answer, "style", &OF_CELL)?;
                let side = options.choice(machine, "align", &ACROSS)?;
                Ok((letters(machine, &options, Style::default())?, side))
            })
            .collect::<Outcome<Vec<_>>>()
    };
    if let Some(names) = names {
        machine.hold(names.clone());
        table.looks.push(look(machine, &names, Value::Null)?);
        table.names = Some(cells(machine, args, names)?);
    } else {
        table.looks.push(Vec::new());
    }
    for (place, row) in rows.into_iter().enumerate() {
        let values = match row {
            Value::List(list) => list.snapshot(),
            Value::Map(map) => {
                let value = |key: &Value| Key::new(*key).and_then(|key| map.get(key));
                keys.iter().map(|key| value(key).unwrap_or(Value::Null)).collect()
            }
            other => {
                let wanted = "a list whose rows are lists or maps";
                let got = format!("one with {} in it", other.described());
                return Err(args.refuse_for(0, wanted, &got, other));
            }
        };
        machine.hold(values.clone());
        table.looks.push(look(machine, &values, Value::Integer(place as i64))?);
        table.rows.push(cells(machine, args, values)?);
    }
    let count = table.count();
    table.sides = (0..count)
        .map(|column| {
            let mut cells = table.rows.iter().filter_map(|row| row.get(column)).peekable();
            // Numbers are easier to compare if their ends are below each other.
            let is_empty = |cell: &Cell| styled::widest(cell) == 0;
            let any = table.rows.iter().any(|row| row.get(column).is_some_and(|c| !is_empty(c)));
            let all = cells.all(|cell| is_empty(cell) || is_number(cell));
            if any && all { Side::End } else { Side::Start }
        })
        .collect();
    Ok((table, limit))
}

fn line_style(color: Option<crate::color::Color>) -> Style {
    if color.is_some() { Style { color, ..Style::default() } } else { LINES }
}

/// Null is an empty cell.
fn cells(machine: &mut Machine, args: Args, values: Vec<Value>) -> Outcome<Vec<Cell>> {
    machine.hold(values.clone());
    let mut cells = Vec::with_capacity(values.len());
    for value in values {
        cells.push(match value {
            Value::Null => vec![Line::new()],
            value => machine.block(args, value)?,
        });
    }
    Ok(cells)
}

/// Whether a cell reads as an amount, such as `12`, `-0.5`, `$1,200.00` or `40%`.
fn is_number(cell: &Cell) -> bool {
    let [line] = &cell[..] else { return false };
    let text: String = line.iter().map(|glyph| glyph.character).collect();
    let text = text.trim().trim_start_matches(['-', '+', '$', '€', '£']).trim_end_matches('%');
    text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
}

impl Table {
    fn count(&self) -> usize {
        let names = self.names.as_ref().map_or(0, Vec::len);
        self.rows.iter().map(Vec::len).max().unwrap_or(0).max(names)
    }

    /// The lines of it, no wider than a limit if there is any way to do that.
    pub fn draw(&self, args: Args, limit: usize) -> Outcome<Vec<Line>> {
        Ok(self.lay_out(args, limit)?.0)
    }

    /// The lines, and at which of them each row begins and the last one ends.
    fn lay_out(&self, args: Args, limit: usize) -> Outcome<(Vec<Line>, Vec<usize>)> {
        let count = self.count();
        if count == 0 {
            return Ok((vec![Line::new()], vec![0; self.rows.len() + 1]));
        }
        let mut widths = vec![0; count];
        for row in self.names.iter().chain(&self.rows) {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = styled::widest(cell).max(*width);
            }
        }
        let between = if self.border.is_some() { 3 * count + 1 } else { GAP * (count - 1) };
        narrow(&mut widths, limit.saturating_sub(between));
        if self.is_filled {
            let left = limit.saturating_sub(widths.iter().sum::<usize>() + between);
            for (place, width) in widths.iter_mut().enumerate() {
                *width += left / count + usize::from(place < left % count);
            }
        }
        let whole = widths.iter().sum::<usize>() + between;
        check_size(args, self.rows.len(), whole)?;

        let (mut lines, mut starts) = (Vec::new(), Vec::new());
        lines.extend(self.across(&widths, [0, 0, 1]));
        if let Some(names) = &self.names {
            let mut names = names.clone();
            for name in &mut names {
                styled::paint(name, Style::marked(Style::BOLD));
            }
            self.row(&names, 0, &widths, &mut lines);
            lines.extend(self.across(&widths, [3, 4, 1]));
        }
        for (index, row) in self.rows.iter().enumerate() {
            if index > 0 && self.has_lines {
                lines.extend(self.across(&widths, [3, 4, 1]));
            }
            starts.push(lines.len());
            self.row(row, index + 1, &widths, &mut lines);
            check_size(args, lines.len(), whole)?;
        }
        starts.push(lines.len());
        lines.extend(self.across(&widths, [2, 2, 3]));
        Ok((lines, starts))
    }

    /// A line across all columns. `at` says which one: the joint or corner that it begins
    /// with, the joint between columns, and the one that it ends with.
    fn across(&self, widths: &[usize], at: [usize; 3]) -> Option<Line> {
        let border = self.border?;
        let [first, joint, last] = match at {
            [0, ..] => [border.corners[0], border.joints[0], border.corners[1]],
            [2, ..] => [border.corners[3], border.joints[2], border.corners[2]],
            _ => [border.joints[3], border.joints[4], border.joints[1]],
        };
        let glyph = |character| Glyph { character, width: 1, style: self.line };
        let mut line = vec![glyph(first)];
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                line.push(glyph(joint));
            }
            line.extend(std::iter::repeat_n(glyph(border.across), width + 2));
        }
        line.push(glyph(last));
        Some(line)
    }

    /// Draws one row, or the names, which come first.
    fn row(&self, cells: &[Cell], place: usize, widths: &[usize], lines: &mut Vec<Line>) {
        let cells = cells.iter().zip(widths);
        let cells: Vec<_> =
            cells.map(|(cell, width)| styled::wrap_all(cell.clone(), *width)).collect();
        let height = cells.iter().map(Vec::len).max().unwrap_or(1);
        for index in 0..height {
            let mut line = Line::new();
            for (column, width) in widths.iter().enumerate() {
                let part = cells.get(column).and_then(|cell| cell.get(index));
                let mut part = part.cloned().unwrap_or_default();
                let looks = self.looks.get(place).and_then(|looks| looks.get(column));
                let (look, own) = looks.copied().unwrap_or_default();
                let side = own.or(self.sides.get(column).copied()).unwrap_or(Side::Start);
                styled::paint(std::slice::from_mut(&mut part), look);
                // Behind the room around it there is only its background.
                let none = Style { background: look.background, ..Style::default() };
                let is_last = column + 1 == widths.len();
                match self.border {
                    Some(border) => {
                        let down = Glyph { character: border.down, width: 1, style: self.line };
                        line.push(down);
                        line.extend(styled::blank(1, none));
                        styled::pad(&mut part, *width, side, none);
                        line.append(&mut part);
                        line.extend(styled::blank(1, none));
                        line.extend(is_last.then_some(down));
                    }
                    None => {
                        styled::pad(&mut part, *width, side, none);
                        line.append(&mut part);
                        line.extend(styled::blank(if is_last { 0 } else { GAP }, Style::default()));
                    }
                }
            }
            if self.border.is_none() {
                styled::trim_end(&mut line);
            }
            lines.push(line);
        }
    }
}

/// Makes the widest columns narrower until they all fit.
fn narrow(widths: &mut [usize], room: usize) {
    let total = |most: usize| widths.iter().map(|width| *width.min(&most)).sum::<usize>();
    let widest = widths.iter().copied().max().unwrap_or(0);
    if total(widest) <= room {
        return;
    }
    let (mut low, mut high) = (1, widest);
    while low < high {
        let middle = (low + high).div_ceil(2);
        if total(middle) <= room {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    let mut left = room.saturating_sub(total(low));
    for width in widths {
        if *width > low {
            *width = low + usize::from(left > 0);
            left = left.saturating_sub(1);
        }
    }
}
