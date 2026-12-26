//! Small charts, drawn with blocks.

use super::{Args, check_size};
use crate::color::Style;
use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::library::options::Options;
use crate::machine::Machine;
use crate::styled::{self, Line, Side};
use crate::value::{Outcome, Value};

/// How wide a chart is if there is room.
const WIDTH: usize = 60;

/// One column that is filled from the left, by eighths.
const ACROSS: [&str; 9] = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];

/// The same from the bottom.
const UP: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

fn number(args: Args, value: Value) -> Outcome<f64> {
    let got = match value {
        Value::Integer(value) => return Ok(value as f64),
        Value::Decimal(value) if value.is_finite() => return Ok(value),
        Value::Decimal(_) => display::text(value),
        other => other.described(),
    };
    let message = format!("`{}` can only draw numbers, got {got}", args.name);
    Err(Box::new(Fault::new(Kind::Argument, message).about(Part::Argument(0), value)))
}

/// `bars(amounts, options)`: a bar for each entry of a map.
pub(super) fn bars(machine: &mut Machine, args: Args) -> Outcome {
    let entries = machine.map(args, 0)?.snapshot();
    let options = Options::new(machine, args, 1, &["color", "width"])?;
    let color = options.color(machine, "color")?;
    let style = Style { color, ..Style::default() };
    let whole = options.number(machine, "width", 1)?;
    let whole = whole.unwrap_or(machine.limit().min(WIDTH));

    let mut parts = Vec::new();
    for (name, value) in entries {
        let amount = number(args, value)?;
        if amount < 0.0 {
            let message = format!("`bars()` can't draw a number below zero, got {amount}");
            let fault = Fault::new(Kind::Value, message).about(Part::Argument(0), value);
            return Err(Box::new(fault));
        }
        let mut name = machine.block(args, name)?.swap_remove(0);
        styled::truncate(&mut name, (whole / 2).max(1));
        let said = styled::plain(&display::text(value), Style::default());
        parts.push((name, amount, said));
    }
    let widest = |of: fn(&(Line, f64, Line)) -> &Line| {
        parts.iter().map(|part| styled::width(of(part))).max().unwrap_or(0)
    };
    let (names, numbers) = (widest(|part| &part.0), widest(|part| &part.2));
    let room = whole.saturating_sub(names + numbers + 2).max(1);
    let most = parts.iter().map(|part| part.1).fold(0.0, f64::max);
    check_size(args, parts.len(), whole)?;

    let mut lines = Vec::new();
    for (mut line, amount, mut said) in parts {
        styled::pad(&mut line, names, Side::Start, Style::default());
        line.extend(styled::blank(1, Style::default()));
        let share = if most > 0.0 { amount / most } else { 0.0 };
        let eighths = (share * (room * 8) as f64).round() as usize;
        // Something that is there at all can be seen.
        let eighths = if amount > 0.0 { eighths.max(1) } else { 0 };
        let bar = ACROSS[8].repeat(eighths / 8) + ACROSS[eighths % 8];
        line.append(&mut styled::plain(&bar, style));
        if eighths > 0 {
            line.extend(styled::blank(1, Style::default()));
        }
        line.append(&mut said);
        lines.push(line);
    }
    machine.draw(&lines)
}

/// `sparkline(numbers)`: how some numbers go up and down, in one line. Null is a gap.
pub(super) fn sparkline(machine: &mut Machine, args: Args) -> Outcome {
    let numbers = machine.list(args, 0)?.snapshot().into_iter().map(|value| match value {
        Value::Null => Ok(None),
        value => number(args, value).map(Some),
    });
    let numbers: Vec<_> = numbers.collect::<Outcome<_>>()?;
    let there = || numbers.iter().flatten().copied();
    let low = there().fold(f64::INFINITY, f64::min);
    // Halves, because the difference of two numbers may be too large for one.
    let height = there().fold(f64::NEG_INFINITY, f64::max) / 2.0 - low / 2.0;
    let text = numbers.iter().map(|number| match number {
        None => ' ',
        Some(_) if height == 0.0 => UP[0],
        Some(number) => UP[((number / 2.0 - low / 2.0) / height * 7.0).round() as usize],
    });
    machine.text(text.collect())
}
