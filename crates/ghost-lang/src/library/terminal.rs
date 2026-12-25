//! `ghost:terminal`: what makes the output of a program nice to look at.
//!
//! Everything here answers a string, which may have several lines and styles in it. So a
//! box can be printed, written to a file, or put inside a table.

mod chart;
pub(crate) mod live;
mod markdown;
mod options;
mod table;

use super::{Args, Functions, Properties};
use crate::class::Class;
use crate::color::{self, COLORS, Color, Palette, Profile, Style};
use crate::fault::{Fault, Kind, Part};
use crate::heap::Marker;
use crate::highlight;
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::source::Sources;
use crate::styled::{self, Glyph, Line, Side};
use crate::suggest::nearest;
use crate::value::{Arity, Gc, List, Native, Outcome, Run, Value};
use options::{LARGEST, Options};
use std::collections::{HashSet, VecDeque};
use std::time::Instant;

pub(super) const METHODS: Functions = &[
    ("bars", "bars()", Arity(1, 2), chart::bars),
    ("box", "box()", Arity(1, 2), boxed),
    ("bullets", "bullets()", Arity(1, 2), bullets),
    ("code", "code()", Arity(1, 1), code),
    ("column", "column()", Arity(1, 2), column),
    ("gradient", "gradient()", Arity(2, 2), gradient),
    ("markdown", "markdown()", Arity(1, 2), markdown::markdown),
    ("measure", "measure()", Arity(1, 1), |machine, args| {
        let lines = machine.block(args, machine.argument(args, 0))?;
        Ok(Value::Integer(styled::widest(&lines) as i64))
    }),
    ("row", "row()", Arity(1, 2), row),
    ("sparkline", "sparkline()", Arity(1, 1), chart::sparkline),
    ("strip", "strip()", Arity(1, 1), |machine, args| {
        let lines = machine.block(args, machine.argument(args, 0))?;
        let lines = lines.iter().map(|line| line.iter().map(|glyph| glyph.character));
        let mut text = String::new();
        for (index, line) in lines.enumerate() {
            text.extend((index > 0).then_some('\n'));
            text.extend(line);
        }
        machine.text(text)
    }),
    ("style", "style()", Arity(1, 1), style),
    ("table", "table()", Arity(1, 2), table::table),
    ("tree", "tree()", Arity(1, 1), tree),
    ("truncate", "truncate()", Arity(2, 2), |machine, args| {
        let mut lines = machine.block(args, machine.argument(args, 0))?;
        let width = machine.width_at(args, 1)?;
        lines.iter_mut().for_each(|line| styled::truncate(line, width));
        machine.draw(&lines)
    }),
    ("wrap", "wrap()", Arity(2, 2), |machine, args| {
        let lines = machine.block(args, machine.argument(args, 0))?;
        let width = machine.width_at(args, 1)?;
        machine.draw(&styled::wrap_all(lines, width))
    }),
];

/// What is written in Ghost.
pub(super) const PARTS: Properties = &[
    ("App", |machine| machine.terminal_part(0)),
    ("run", |machine| machine.terminal_part(1)),
    ("simulate", |machine| machine.terminal_part(2)),
    ("TextField", |machine| machine.terminal_part(3)),
    ("ask", |machine| machine.terminal_part(4)),
    ("confirm", |machine| machine.terminal_part(5)),
    ("choose", |machine| machine.terminal_part(6)),
    ("spin", |machine| machine.terminal_part(7)),
    ("progress", |machine| machine.terminal_part(8)),
];

pub(super) const PROPERTIES: Properties = &[
    ("height", |machine| Ok(Value::Integer(machine.screen().1 as i64))),
    ("width", |machine| Ok(Value::Integer(machine.screen().0 as i64))),
];

/// What a terminal is taken for that does not say how large it is.
const SCREEN: (usize, usize) = (80, 24);

/// What lines around something look like if nobody says.
const LINES: Style = Style::marked(Style::DIM);

/// What only `ghost:terminal` needs to know.
#[derive(Default)]
pub(crate) struct Terminal {
    /// How many colours there are, once anybody has wanted to know.
    palette: Option<Palette>,
    /// What is written in Ghost, once a program has asked for any of it.
    parts: Option<Gc<List>>,
    /// While an app runs.
    live: Option<live::Live>,
    /// What was typed between two apps.
    early: VecDeque<live::Event>,
    /// How large the terminal is that a test plays.
    played: Option<(usize, usize)>,
    /// When a program first wanted to know how long something takes.
    start: Option<Instant>,
}

/// What is written in Ghost.
const APP: &str =
    concat!(include_str!("terminal/app.gs"), "\n", include_str!("terminal/questions.gs"));

impl Terminal {
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.parts);
        marker.mark_all(self.live.as_ref().and_then(|live| live.waiting.as_ref()));
    }

    /// The class `App`, if anything has asked for it.
    fn app(&self) -> Option<Gc<Class>> {
        match self.parts?.get(0) {
            Some(Value::Class(app)) => Some(app),
            _ => None,
        }
    }
}

impl Machine {
    /// One of the parts that are written in Ghost, by its place in the list there.
    fn terminal_part(&mut self, index: usize) -> Outcome {
        if self.terminal.parts.is_none() {
            let mut helpers = self.builtins.clone();
            for &(name, full, arity, run) in METHODS.iter().chain(live::FUNCTIONS) {
                let native = Native { name: full, arity, run: Run::Own(run) };
                let native = Value::Native(self.heap.add_permanent(native));
                helpers.insert(self.names.intern(name), native);
            }
            let math = self.schemes[0].entries.iter().find(|entry| entry.0 == "math");
            helpers.insert(self.names.intern("math"), math.expect("it is there").1);
            let Value::List(parts) = self.run_hidden_inside("parts", APP, &helpers)? else {
                unreachable!("it is a list")
            };
            self.terminal.parts = Some(parts);
        }
        Ok(self.terminal.parts.and_then(|parts| parts.get(index)).expect("it is there"))
    }

    /// Whether what is printed now goes to a terminal.
    fn is_shown(&self) -> bool {
        self.on_terminal && self.page.is_none()
    }

    fn screen(&self) -> (usize, usize) {
        if let Some(size) = self.terminal.played {
            return size;
        }
        let size = if self.is_shown() { color::size(&std::io::stdout()) } else { None };
        size.unwrap_or(SCREEN)
    }

    /// How wide something can be before it no longer fits where it is printed.
    fn limit(&self) -> usize {
        if self.is_shown() || self.terminal.played.is_some() { self.screen().0 } else { usize::MAX }
    }

    fn palette(&mut self) -> Palette {
        *self.terminal.palette.get_or_insert_with(Palette::detect)
    }

    /// Sets how many colours a program is shown with, whatever the terminal says.
    pub fn set_palette(&mut self, palette: Palette) {
        self.terminal.palette = Some(palette);
    }

    /// Whether any styles are shown. In a test none are, so that a text is the same
    /// wherever it runs.
    fn has_styles(&self) -> bool {
        self.profile == Profile::Colored && self.page.is_none() && !self.tests.are_wanted()
    }

    /// Lines as a string of the program.
    fn draw(&mut self, lines: &[Line]) -> Outcome {
        let palette = self.palette();
        if self.has_styles() {
            return self.text(styled::write(lines, palette));
        }
        let mut lines = lines.to_vec();
        for glyph in lines.iter_mut().flatten() {
            glyph.style = Style::default();
        }
        self.text(styled::write(&lines, palette))
    }

    /// Any value as lines of text.
    fn block(&mut self, args: Args, value: Value) -> Outcome<Vec<Line>> {
        let mut text = String::new();
        self.write(args, &mut text, value)?;
        Ok(styled::read(&text))
    }

    /// Each of a list as lines of text. Null is nothing at all, so that a part of a page
    /// can be there or not.
    fn blocks(&mut self, args: Args) -> Outcome<Vec<Vec<Line>>> {
        let items = self.list(args, 0)?.snapshot();
        self.hold(items.clone());
        let mut blocks = Vec::new();
        for item in items {
            if !matches!(item, Value::Null) {
                blocks.push(self.block(args, item)?);
            }
        }
        Ok(blocks)
    }

    fn width_at(&mut self, args: Args, index: usize) -> Outcome<usize> {
        let width = self.integer(args, index)?;
        match usize::try_from(width) {
            Ok(width @ 1..=LARGEST) => Ok(width),
            _ => {
                let message = format!(
                    "`{}` expects argument {} to be between 1 and {LARGEST}, got {width}",
                    args.name,
                    index + 1
                );
                Err(fault(Kind::Value, message))
            }
        }
    }
}

/// Reports it if something with this many lines, each this wide, would be too much.
fn check_size(args: Args, lines: usize, width: usize) -> Outcome<()> {
    if lines.saturating_mul(width) <= MAX_TEXT / 16 {
        return Ok(());
    }
    let message = format!("`{}` can't draw {lines} lines that are {width} wide", args.name);
    Err(fault(Kind::Value, message))
}

/// The colour with a name.
fn color_of(args: Args, part: Part, value: Value) -> Outcome<Color> {
    let Value::String(text) = value else {
        let message =
            format!("`{}` expects a color to be a string, got {}", args.name, value.described());
        return Err(Box::new(Fault::new(Kind::Argument, message).about(part, value)));
    };
    Color::named(&text).ok_or_else(|| {
        let fault = Fault::new(Kind::Value, format!("there is no color {:?}", &**text));
        let fault = match nearest(&text, COLORS.iter().map(|(name, _)| *name)) {
            Some(meant) => fault.with_help(format!("did you mean {meant:?}?")),
            None => fault.with_help("write its name, such as \"pink\", or \"#ff7eb6\""),
        };
        Box::new(fault.about(part, value))
    })
}

/// `style(options)`: a function that gives a text this look.
fn style(machine: &mut Machine, args: Args) -> Outcome {
    const MARKS: [(&str, u8); 6] = [
        ("bold", Style::BOLD),
        ("dim", Style::DIM),
        ("italic", Style::ITALIC),
        ("reverse", Style::REVERSE),
        ("strike", Style::STRIKE),
        ("underline", Style::UNDERLINE),
    ];
    const KNOWN: &[&str] =
        &["background", "bold", "color", "dim", "italic", "reverse", "strike", "underline"];
    let options = Options::new(machine, args, 0, KNOWN)?;
    let mut style = Style {
        color: options.color(machine, "color")?,
        background: options.color(machine, "background")?,
        marks: 0,
    };
    for (name, mark) in MARKS {
        if options.boolean(machine, name)? {
            style.marks |= mark;
        }
    }
    let native = Native { name: "style(…)()", arity: Arity(1, 1), run: Run::Style(style) };
    Ok(Value::Native(machine.heap.add(native)))
}

/// Calls what `style()` answered.
pub(crate) fn paint(machine: &mut Machine, args: Args, style: Style) -> Outcome {
    let value = machine.argument(args, 0);
    if !machine.has_styles() {
        let mut text = String::new();
        machine.write(args, &mut text, value)?;
        return machine.text(text);
    }
    let mut lines = machine.block(args, value)?;
    styled::paint(&mut lines, style);
    machine.draw(&lines)
}

/// `gradient(text, colors)`: a text that goes from one colour to the next.
fn gradient(machine: &mut Machine, args: Args) -> Outcome {
    let mut lines = machine.block(args, machine.argument(args, 0))?;
    let list = machine.list(args, 1)?;
    let colors = list.snapshot().into_iter();
    let colors: Vec<_> =
        colors.map(|color| color_of(args, Part::Argument(1), color)).collect::<Outcome<_>>()?;
    if colors.len() < 2 {
        let message = format!("`gradient()` needs at least 2 colors, got {}", colors.len());
        let help = "write them in a list, as in `[\"pink\", \"purple\"]`";
        return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
    }
    let last = styled::widest(&lines).saturating_sub(1).max(1);
    for line in &mut lines {
        let mut at = 0;
        for glyph in line {
            let color = blend(&colors, at.min(last), last);
            glyph.style = glyph.style.over(Style { color: Some(color), ..Style::default() });
            at += usize::from(glyph.width);
        }
    }
    machine.draw(&lines)
}

/// The colour at one of some steps from the first to the last.
fn blend(colors: &[Color], at: usize, last: usize) -> Color {
    let place = at as f64 / last as f64 * (colors.len() - 1) as f64;
    let from = (place as usize).min(colors.len() - 2);
    let (a, b) = (colors[from].parts(), colors[from + 1].parts());
    let far = place - from as f64;
    let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * far).round() as u8;
    Color::Mixed(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// What the lines around something are drawn with.
#[derive(Clone, Copy, PartialEq)]
struct Border {
    /// Along the top and bottom, and down the sides.
    across: char,
    down: char,
    /// The corners, from the top left as a clock goes.
    corners: [char; 4],
    /// Where a line begins at the top, right, bottom and left, and where two cross.
    joints: [char; 5],
}

const BORDERS: [(&str, Option<Border>); 6] = [
    ("ascii", Some(border(['-', '|'], ['+'; 4], ['+'; 5]))),
    ("double", Some(border(['═', '║'], ['╔', '╗', '╝', '╚'], ['╦', '╣', '╩', '╠', '╬']))),
    ("none", None),
    ("rounded", Some(border(['─', '│'], ['╭', '╮', '╯', '╰'], ['┬', '┤', '┴', '├', '┼']))),
    ("square", Some(border(['─', '│'], ['┌', '┐', '┘', '└'], ['┬', '┤', '┴', '├', '┼']))),
    ("thick", Some(border(['━', '┃'], ['┏', '┓', '┛', '┗'], ['┳', '┫', '┻', '┣', '╋']))),
];

const ROUNDED: Option<Border> = BORDERS[3].1;

const fn border([across, down]: [char; 2], corners: [char; 4], joints: [char; 5]) -> Border {
    Border { across, down, corners, joints }
}

const ACROSS: [(&str, Side); 3] =
    [("left", Side::Start), ("center", Side::Center), ("right", Side::End)];
const DOWN: [(&str, Side); 3] =
    [("top", Side::Start), ("center", Side::Center), ("bottom", Side::End)];

/// `box(content, options)`: something with a line around it.
fn boxed(machine: &mut Machine, args: Args) -> Outcome {
    const KNOWN: &[&str] =
        &["align", "background", "border", "color", "height", "padding", "title", "width"];
    let options = Options::new(machine, args, 1, KNOWN)?;
    let border = options.choice(machine, "border", &BORDERS)?.unwrap_or(ROUNDED);
    let align = options.choice(machine, "align", &ACROSS)?.unwrap_or(Side::Start);
    let (above, beside) = options.padding(machine, "padding")?.unwrap_or((0, 1));
    let color = options.color(machine, "color")?;
    let background = options.color(machine, "background")?;
    let inside = Style { background, ..Style::default() };
    let line = Style { color, background, marks: if color.is_some() { 0 } else { LINES.marks } };
    let title = match options.get(machine, "title") {
        Some(title) => machine.block(args, title)?.swap_remove(0),
        None => Line::new(),
    };

    // How much is around the content, and so how wide that can be.
    let edge = 2 * usize::from(border.is_some());
    let around = edge + 2 * beside;
    let whole = options.number(machine, "width", 1)?;
    let limit = whole.unwrap_or(machine.limit()).saturating_sub(around).max(1);
    let mut lines = styled::wrap_all(machine.block(args, machine.argument(args, 0))?, limit);
    let mut room = whole.map_or(styled::widest(&lines), |_| limit);
    if !title.is_empty() && whole.is_none() {
        // It has a gap at both sides, and a piece of the line at both ends.
        room = room.max((styled::width(&title) + 4 + edge).saturating_sub(around)).min(limit);
    }
    let height = options.number(machine, "height", 1)?.unwrap_or(0).saturating_sub(edge);
    let wide = room.max(styled::widest(&lines)) + 2 * beside;
    check_size(args, lines.len().max(height) + 2 * above, wide)?;

    styled::paint(&mut lines, inside);
    lines.splice(0..0, vec![Line::new(); above]);
    lines.extend(vec![Line::new(); above]);
    if height > 0 {
        lines.resize(height, Line::new());
    }
    for line in &mut lines {
        styled::pad(line, wide - 2 * beside, align, inside);
        line.splice(0..0, styled::blank(beside, inside));
        line.extend(styled::blank(beside, inside));
    }
    let Some(border) = border else {
        return machine.draw(&lines);
    };

    let glyph = |character| Glyph { character, width: 1, style: line };
    let [top_left, top_right, bottom_right, bottom_left] = border.corners;
    for content in &mut lines {
        content.insert(0, glyph(border.down));
        content.push(glyph(border.down));
    }
    let mut top = vec![glyph(top_left)];
    let mut title = title;
    if !title.is_empty() && wide > 4 {
        styled::truncate(&mut title, wide - 4);
        styled::paint(std::slice::from_mut(&mut title), Style { background, ..Style::default() });
        top.push(glyph(border.across));
        top.extend(styled::blank(1, line));
        top.append(&mut title);
        top.extend(styled::blank(1, line));
    }
    let rest = (wide + 1).saturating_sub(styled::width(&top));
    top.extend(std::iter::repeat_n(glyph(border.across), rest));
    top.push(glyph(top_right));
    let mut bottom = vec![glyph(bottom_left)];
    bottom.extend(std::iter::repeat_n(glyph(border.across), wide));
    bottom.push(glyph(bottom_right));
    lines.insert(0, top);
    lines.push(bottom);
    machine.draw(&lines)
}

/// `row(blocks, options)`: blocks beside each other.
fn row(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["align", "gap"])?;
    let gap = options.number(machine, "gap", 0)?.unwrap_or(0);
    let align = options.choice(machine, "align", &DOWN)?.unwrap_or(Side::Start);
    let blocks = machine.blocks(args)?;
    let height = blocks.iter().map(Vec::len).max().unwrap_or(0);
    let width: usize = blocks.iter().map(|block| styled::widest(block) + gap).sum();
    check_size(args, height, width)?;
    let mut lines = vec![Line::new(); height];
    let mut start = 0;
    for block in blocks {
        let wide = styled::widest(&block);
        let above = align.before(height - block.len());
        for (line, mut part) in lines[above..].iter_mut().zip(block) {
            // Only what has something after it is filled up.
            if !part.is_empty() {
                styled::pad(line, start, Side::Start, Style::default());
                line.append(&mut part);
            }
        }
        start += wide + gap;
    }
    machine.draw(&lines)
}

/// `column(blocks, options)`: blocks below each other.
fn column(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["align", "gap"])?;
    let gap = options.number(machine, "gap", 0)?.unwrap_or(0);
    let align = options.choice(machine, "align", &ACROSS)?.unwrap_or(Side::Start);
    let blocks = machine.blocks(args)?;
    let width = blocks.iter().map(|block| styled::widest(block)).max().unwrap_or(0);
    let height: usize = blocks.iter().map(|block| block.len() + gap).sum();
    check_size(args, height, width.max(1))?;
    let mut lines = Vec::new();
    for (index, block) in blocks.into_iter().enumerate() {
        if index > 0 {
            lines.extend(vec![Line::new(); gap]);
        }
        // A block moves as a whole, so that what is in it stays in line.
        let before = align.before(width - styled::widest(&block));
        for mut line in block {
            if !line.is_empty() {
                line.splice(0..0, styled::blank(before, Style::default()));
            }
            lines.push(line);
        }
    }
    machine.draw(&lines)
}

/// `bullets(items, options)`: a list for people. A list inside it belongs to the item
/// before it.
fn bullets(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["color", "marker", "numbered"])?;
    let color = options.color(machine, "color")?;
    let style = Style { color, marks: if color.is_some() { 0 } else { LINES.marks }, ..LINES };
    let marker = match options.get(machine, "marker") {
        Some(marker) => machine.block(args, marker)?.swap_remove(0),
        None => styled::plain("•", Style::default()),
    };
    let is_numbered = options.boolean(machine, "numbered")?;
    let list = machine.list(args, 0)?;
    // The lists that are open, how far each is, and which number is next.
    machine.hold(list.snapshot());
    let mut open = vec![(list, 0, 1)];
    let mut inside = HashSet::from([list.address()]);
    let limit = machine.limit();
    let mut lines = Vec::new();
    // How far in the items of each open list are.
    let mut margins = vec![0];
    while let Some((list, index, number)) = open.last_mut() {
        let Some(item) = list.get(*index) else {
            inside.remove(&list.address());
            open.pop();
            margins.pop();
            continue;
        };
        *index += 1;
        let margin = *margins.last().expect("each list has one");
        let mut mark = marker.clone();
        if is_numbered {
            let digits = list.len().to_string().len();
            mark = styled::plain(&format!("{number:>digits$}."), Style::default());
        }
        let step = styled::width(&mark) + 1;
        if let Value::List(inner) = item {
            if !inside.insert(inner.address()) {
                return Err(fault(Kind::Value, "a list that contains itself can't be drawn"));
            }
            machine.hold(vec![item]);
            open.push((inner, 0, 1));
            margins.push(margin + step);
            check_size(args, lines.len(), margin + step)?;
            continue;
        }
        *number += 1;
        styled::paint(std::slice::from_mut(&mut mark), style);
        let room = limit.saturating_sub(margin + step).max(1);
        let content = styled::wrap_all(machine.block(args, item)?, room);
        for (index, mut part) in content.into_iter().enumerate() {
            let mut line: Line = styled::blank(margin, Style::default()).collect();
            if index == 0 {
                line.append(&mut mark);
                line.extend(styled::blank(1, Style::default()));
            } else {
                line.extend(styled::blank(step, Style::default()));
            }
            line.append(&mut part);
            lines.push(line);
        }
    }
    machine.draw(&lines)
}

/// `tree(value)`: a map as branches, with what is in each below it.
fn tree(machine: &mut Machine, args: Args) -> Outcome {
    let value = machine.argument(args, 0);
    if !matches!(value, Value::Map(_) | Value::List(_)) {
        return Err(args.refuse(0, "a map or a list", value));
    }
    let mut lines = Vec::new();
    let mut inside = HashSet::new();
    branches(machine, args, value, &mut Line::new(), true, &mut inside, &mut lines)?;
    machine.draw(&lines)
}

/// How deep a tree can be.
const DEEPEST: usize = 100;

fn branches(
    machine: &mut Machine,
    args: Args,
    value: Value,
    margin: &mut Line,
    is_top: bool,
    inside: &mut HashSet<usize>,
    lines: &mut Vec<Line>,
) -> Outcome<()> {
    let (address, items) = match value {
        Value::Map(map) => (map.address(), map.snapshot()),
        Value::List(list) => {
            let mut items = Vec::new();
            for item in list.snapshot() {
                match item {
                    // In a list, a map is a few branches more and no level of its own.
                    Value::Map(map) => items.extend(map.snapshot()),
                    other => items.push((other, Value::Null)),
                }
            }
            (list.address(), items)
        }
        _ => unreachable!("only those have branches"),
    };
    if !inside.insert(address) {
        return Err(fault(Kind::Value, "a tree can't have itself as a branch"));
    }
    if inside.len() > DEEPEST {
        let message = format!("a tree can't be more than {DEEPEST} levels deep");
        return Err(fault(Kind::Value, message));
    }
    machine.hold(items.iter().flat_map(|(name, value)| [*name, *value]).collect());
    let count = items.len();
    for (index, (name, value)) in items.into_iter().enumerate() {
        let is_last = index + 1 == count;
        let has_branches = matches!(value, Value::Map(_) | Value::List(_));
        let mut content = machine.block(args, name)?;
        if !has_branches && !matches!(value, Value::Null) {
            let mut said = machine.block(args, value)?;
            let last = content.last_mut().expect("there is always one line");
            last.extend(styled::plain(": ", LINES));
            last.append(&mut said[0]);
            content.extend(said.drain(1..));
        }
        for (row, mut part) in content.into_iter().enumerate() {
            let mut line = margin.clone();
            if !is_top {
                let mark = match (row, is_last) {
                    (0, true) => "╰ ",
                    (0, false) => "├ ",
                    (_, true) => "  ",
                    (_, false) => "│ ",
                };
                line.extend(styled::plain(mark, LINES));
            }
            line.append(&mut part);
            lines.push(line);
        }
        if has_branches {
            let length = margin.len();
            if !is_top {
                margin.extend(styled::plain(if is_last { "  " } else { "│ " }, LINES));
            }
            branches(machine, args, value, margin, false, inside, lines)?;
            margin.truncate(length);
        }
        check_size(args, lines.len(), margin.len())?;
    }
    inside.remove(&address);
    Ok(())
}

/// `code(text)`: a program in Ghost, in colour.
fn code(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let lines = colored(&text);
    machine.draw(&lines)
}

/// The lines of a program in Ghost, each in the colours that reports have.
fn colored(text: &str) -> Vec<Line> {
    // It is read as a program first, so it can't have styles in it yet.
    let clean: String = text.chars().filter(|c| !c.is_control() || "\n\t".contains(*c)).collect();
    let mut sources = Sources::default();
    let source = sources.add("code.gs", clean.as_str());
    let parts = highlight::parts(&sources, source);
    let mut lines = Vec::new();
    let mut start = 0;
    for text in clean.split('\n') {
        let mut line = Line::new();
        for (at, character) in text.char_indices() {
            let style = Style::from(highlight::role_at(&parts, start + at));
            let mut encoded = [0; 4];
            line.append(&mut if character == '\t' {
                styled::blank(4 - styled::width(&line) % 4, style).collect()
            } else {
                styled::plain(character.encode_utf8(&mut encoded), style)
            });
        }
        lines.push(line);
        start += text.len() + 1;
    }
    lines
}
