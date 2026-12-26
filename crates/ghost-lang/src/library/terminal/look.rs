//! `style()` and `box()`: how something looks and how much room it takes.
//!
//! Both read the same options into a [`Look`]. One that only says something about letters
//! goes on them wherever they are. Anything about room makes a block of what it is given.

use super::{ACROSS, Args, DOWN, check_size};
use crate::color::{Color, Style};
use crate::fault::{Fault, Kind};
use crate::library::options::Options;
use crate::machine::Machine;
use crate::styled::{self, Glyph, Line, Side};
use crate::value::{Arity, Key, Map, Native, Outcome, Run, Value};
use std::rc::Rc;

/// What lines around something look like if nobody says.
pub(super) const LINES: Style = Style::marked(Style::DIM);

/// What the lines around something are drawn with.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Border {
    /// Along the top and bottom, and down the sides.
    pub across: char,
    pub down: char,
    /// The corners, from the top left as a clock goes.
    pub corners: [char; 4],
    /// Where a line begins at the top, right, bottom and left, and where two cross.
    pub joints: [char; 5],
}

pub(super) const BORDERS: [(&str, Option<Border>); 6] = [
    ("ascii", Some(border(['-', '|'], ['+'; 4], ['+'; 5]))),
    ("double", Some(border(['═', '║'], ['╔', '╗', '╝', '╚'], ['╦', '╣', '╩', '╠', '╬']))),
    ("none", None),
    ("rounded", Some(border(['─', '│'], ['╭', '╮', '╯', '╰'], ['┬', '┤', '┴', '├', '┼']))),
    ("square", Some(border(['─', '│'], ['┌', '┐', '┘', '└'], ['┬', '┤', '┴', '├', '┼']))),
    ("thick", Some(border(['━', '┃'], ['┏', '┓', '┛', '┗'], ['┳', '┫', '┻', '┣', '╋']))),
];

pub(super) const ROUNDED: Option<Border> = BORDERS[3].1;

const fn border([across, down]: [char; 2], corners: [char; 4], joints: [char; 5]) -> Border {
    Border { across, down, corners, joints }
}

/// The lines around one block. Any of them can be missing.
#[derive(Clone, Copy, Default)]
struct Frame {
    /// At the top, right, bottom and left.
    sides: [Option<char>; 4],
    /// From the top left as a clock goes.
    corners: [char; 4],
}

/// What a map calls the parts of a [`Frame`].
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const CORNERS: [&str; 4] = ["topLeft", "topRight", "bottomRight", "bottomLeft"];
const PARTS: [&str; 8] =
    ["bottom", "bottomLeft", "bottomRight", "left", "right", "top", "topLeft", "topRight"];

impl From<Border> for Frame {
    fn from(border: Border) -> Frame {
        let (across, down) = (Some(border.across), Some(border.down));
        Frame { sides: [across, down, across, down], corners: border.corners }
    }
}

/// How much room there is at the top, right, bottom and left.
type Room = [usize; 4];

/// All that `style()` and `box()` can say.
#[derive(Clone)]
pub(crate) struct Look {
    text: Style,
    /// Whether it says anything about room, and so makes a block.
    is_block: bool,
    frame: Frame,
    line: Style,
    title: Line,
    padding: Room,
    margin: Room,
    width: Option<usize>,
    height: Option<usize>,
    align: Side,
    vertical: Side,
    /// What is in the room that is left over, again and again.
    fill: Line,
    /// The colours that the line goes through, if there are several, and how much of the way
    /// round it begins.
    blend: Vec<Color>,
    turn: f64,
}

const MARKS: [(&str, u8); 6] = [
    ("bold", Style::BOLD),
    ("dim", Style::DIM),
    ("italic", Style::ITALIC),
    ("reverse", Style::REVERSE),
    ("strike", Style::STRIKE),
    ("underline", Style::UNDERLINE),
];

/// The options that make a block.
const BLOCK: [&str; 12] = [
    "align",
    "border",
    "borderColor",
    "borderTurn",
    "fill",
    "fillColor",
    "height",
    "margin",
    "padding",
    "title",
    "vertical",
    "width",
];

/// The options that are about letters.
pub(super) const LETTERS: [&str; 10] = [
    "background",
    "blink",
    "bold",
    "color",
    "cursor",
    "dim",
    "italic",
    "reverse",
    "strike",
    "underline",
];

const CURSORS: [(&str, u8); 3] = [("block", 1), ("underline", 3), ("bar", 5)];

/// Reads the options that are about letters. What is not said is as it was before.
pub(super) fn letters(machine: &mut Machine, options: &Options, before: Style) -> Outcome<Style> {
    let mut text = Style {
        color: options.color(machine, "color")?.or(before.color),
        background: options.color(machine, "background")?.or(before.background),
        ..before
    };
    for (name, mark) in MARKS {
        if options.boolean_or(machine, name, before.marks & mark != 0)? {
            text.marks |= mark;
        } else {
            text.marks &= !mark;
        }
    }
    let blinks = options.boolean(machine, "blink")?;
    text.cursor = match options.get(machine, "cursor") {
        None => before.cursor,
        Some(Value::Bool(false)) => 0,
        // However it is where the reader is at home.
        Some(Value::Bool(true)) => 1,
        Some(_) => {
            let shape = options.choice(machine, "cursor", &CURSORS)?.unwrap_or(1);
            1 + shape + u8::from(!blinks)
        }
    };
    Ok(text)
}

const KNOWN: &[&str] = &[
    "align",
    "background",
    "blink",
    "bold",
    "border",
    "borderColor",
    "borderTurn",
    "children",
    "color",
    "cursor",
    "dim",
    "fill",
    "fillColor",
    "height",
    "italic",
    "margin",
    "padding",
    "reverse",
    "strike",
    "title",
    "underline",
    "vertical",
    "width",
];

/// `KNOWN` without what only a tag has.
pub(super) fn known(is_tag: bool) -> Vec<&'static str> {
    KNOWN.iter().copied().filter(|name| is_tag || *name != "children").collect()
}

impl Look {
    fn plain() -> Look {
        Look {
            text: Style::default(),
            is_block: false,
            frame: Frame::default(),
            line: LINES,
            title: Line::new(),
            padding: [0; 4],
            margin: [0; 4],
            width: None,
            height: None,
            align: Side::Start,
            vertical: Side::Start,
            fill: Line::new(),
            blend: Vec::new(),
            turn: 0.0,
        }
    }

    /// That of a box.
    fn boxed() -> Look {
        let frame = ROUNDED.map(Frame::from).unwrap_or_default();
        Look { is_block: true, frame, padding: [0, 1, 0, 1], ..Look::plain() }
    }

    /// Changes what some options say, and leaves the rest as it is.
    fn with(mut self, machine: &mut Machine, args: Args, options: &Options) -> Outcome<Look> {
        self.text = letters(machine, options, self.text)?;
        self.is_block |= BLOCK.iter().any(|name| options.get(machine, name).is_some());
        if let Some(frame) = frame(machine, options)? {
            self.frame = frame;
        }
        let background = self.text.background;
        let mut blend = options.colors(machine, "borderColor")?;
        if let Some(&color) = blend.first() {
            self.line = Style { color: Some(color), ..Style::default() };
            blend.truncate(if blend.len() > 1 { blend.len() } else { 0 });
            self.blend = blend;
        }
        self.line.background = background;
        if let Some(turn) = options.decimal(machine, "borderTurn")? {
            self.turn = turn.rem_euclid(1.0);
        }
        if let Some(title) = options.get(machine, "title") {
            self.title = machine.block(args, title)?.swap_remove(0);
        }
        if let Some(fill) = options.get(machine, "fill") {
            self.fill = machine.block(args, fill)?.swap_remove(0);
        }
        let color = options.color(machine, "fillColor")?;
        let color = if color.is_some() { Style { color, ..Style::default() } } else { LINES };
        styled::paint(std::slice::from_mut(&mut self.fill), color);
        self.padding = options.room(machine, "padding")?.unwrap_or(self.padding);
        self.margin = options.room(machine, "margin")?.unwrap_or(self.margin);
        self.width = options.number(machine, "width", 1)?.or(self.width);
        self.height = options.number(machine, "height", 1)?.or(self.height);
        self.align = options.choice(machine, "align", &ACROSS)?.unwrap_or(self.align);
        self.vertical = options.choice(machine, "vertical", &DOWN)?.unwrap_or(self.vertical);
        Ok(self)
    }

    /// What there is where nothing is written.
    fn blank(&self) -> Style {
        let is_reversed = self.text.marks & Style::REVERSE != 0;
        let color = self.text.color.filter(|_| is_reversed);
        let marks = self.text.marks & Style::REVERSE;
        Style { color, background: self.text.background, marks, cursor: 0 }
    }

    /// Fills a line up to a width.
    fn pad(&self, line: &mut Line, to: usize) {
        if self.fill.is_empty() {
            return styled::pad(line, to, self.align, self.blank());
        }
        let room = to.saturating_sub(styled::width(line));
        let before = self.align.before(room);
        let mut start = styled::repeat(&self.fill, before, self.blank());
        start.append(line);
        start.append(&mut styled::repeat(&self.fill, room - before, self.blank()));
        *line = start;
    }

    fn draw(&self, args: Args, lines: Vec<Line>, limit: usize) -> Outcome<Vec<Line>> {
        let [above, right, below, left] = self.padding;
        let edge = self.frame.sides.map(|side| usize::from(side.is_some()));
        // How much is around the content, and so how wide that can be.
        let around = edge[1] + edge[3] + left + right;
        let limit = limit.saturating_sub(self.margin[1] + self.margin[3]);
        let limit = self.width.unwrap_or(limit).saturating_sub(around).max(1);
        let mut lines = styled::wrap_all(lines, limit);
        let mut room = self.width.map_or(styled::widest(&lines), |_| limit);
        let has_title = !self.title.is_empty() && edge[0] > 0;
        if has_title && self.width.is_none() {
            // It has a gap at both sides, and a piece of the line at both ends.
            let title = styled::width(&self.title) + 4 + edge[1] + edge[3];
            room = room.max(title.saturating_sub(around)).min(limit);
        }
        let room = room.max(styled::widest(&lines));
        let wide = room + left + right;
        let outside = edge[0] + edge[2] + above + below;
        let height = self.height.unwrap_or(0).saturating_sub(outside).max(lines.len());
        check_size(
            args,
            height + outside + self.margin[0] + self.margin[2],
            wide + self.margin[1] + self.margin[3],
        )?;

        styled::paint(&mut lines, self.text);
        let blank = self.blank();
        let before = self.vertical.before(height - lines.len());
        lines.splice(0..0, vec![Line::new(); before]);
        lines.resize(height, Line::new());
        for line in &mut lines {
            self.pad(line, room);
        }
        lines.splice(0..0, vec![styled::blank(room, blank).collect(); above]);
        lines.extend(vec![styled::blank(room, blank).collect(); below]);
        for line in &mut lines {
            line.splice(0..0, styled::blank(left, blank));
            line.extend(styled::blank(right, blank));
        }
        self.surround(&mut lines, wide, has_title);
        self.set_apart(&mut lines, wide + edge[1] + edge[3]);
        Ok(lines)
    }

    /// Draws the lines around it.
    fn surround(&self, lines: &mut Vec<Line>, wide: usize, has_title: bool) {
        let glyph = |character| Glyph { character, width: 1, style: self.line };
        let [top, right, bottom, left] = self.frame.sides;
        for content in lines.iter_mut() {
            if let Some(left) = left {
                content.insert(0, glyph(left));
            }
            content.extend(right.map(glyph));
        }
        // A corner is only where two lines meet.
        let across = |side: char, start: char, end: char, title: Line| {
            let mut line = Line::new();
            line.extend(left.map(|_| glyph(start)));
            if !title.is_empty() {
                line.push(glyph(side));
                line.extend(styled::blank(1, self.line));
                line.extend(title);
                line.extend(styled::blank(1, self.line));
            }
            let rest = (wide + usize::from(left.is_some())).saturating_sub(styled::width(&line));
            line.extend(std::iter::repeat_n(glyph(side), rest));
            line.extend(right.map(|_| glyph(end)));
            line
        };
        let [top_left, top_right, bottom_right, bottom_left] = self.frame.corners;
        if let Some(top) = top {
            let mut title = Line::new();
            if has_title && wide > 4 {
                title.clone_from(&self.title);
                styled::truncate(&mut title, wide - 4);
                let background = self.text.background;
                let under = Style { background, ..Style::default() };
                styled::paint(std::slice::from_mut(&mut title), under);
            }
            lines.insert(0, across(top, top_left, top_right, title));
        }
        if let Some(bottom) = bottom {
            lines.push(across(bottom, bottom_left, bottom_right, Line::new()));
        }
        if !self.blend.is_empty() {
            let frame = [top, right, bottom, left].map(|side| usize::from(side.is_some()));
            self.color_round(lines, wide + frame[1] + frame[3], frame);
        }
    }

    /// Gives the lines around it their colours, as a clock goes from the top left.
    fn color_round(&self, lines: &mut [Line], wide: usize, [top, right, bottom, left]: [usize; 4]) {
        let high = lines.len();
        let round = (2 * (wide + high)).saturating_sub(4).max(1);
        let title = Style { background: self.text.background, ..Style::default() };
        for (row, line) in lines.iter_mut().enumerate() {
            let is_across = row < top || row + bottom >= high;
            let mut column = 0;
            for glyph in line {
                let at = column;
                column += usize::from(glyph.width);
                let is_side = at < left || at + right >= wide;
                // What has another style is the title.
                let is_line = glyph.style == self.line && glyph.style != title;
                if !(is_across || is_side) || !is_line {
                    continue;
                }
                let place = if row == 0 {
                    at
                } else if at + 1 >= wide {
                    wide - 1 + row
                } else if row + 1 == high {
                    2 * wide + high - 3 - at
                } else {
                    round - row
                };
                let share = (place as f64 / round as f64 + self.turn).fract();
                glyph.style.color = Some(mix_at(&self.blend, share));
            }
        }
    }

    /// Leaves room around it.
    fn set_apart(&self, lines: &mut Vec<Line>, wide: usize) {
        let [above, right, below, left] = self.margin;
        let none = Style::default();
        for line in lines.iter_mut() {
            line.splice(0..0, styled::blank(left, none));
            line.extend(styled::blank(right, none));
        }
        let empty: Line = styled::blank(left + wide + right, none).collect();
        lines.splice(0..0, vec![empty.clone(); above]);
        lines.extend(vec![empty; below]);
    }
}

/// The lines around a block: the name of some, or a map with a character for each.
fn frame(machine: &mut Machine, options: &Options) -> Outcome<Option<Frame>> {
    if !matches!(options.get(machine, "border"), Some(Value::Map(_))) {
        let border = options.choice(machine, "border", &BORDERS)?;
        return Ok(border.map(|border| border.map(Frame::from).unwrap_or_default()));
    }
    let parts = options.inside(machine, "border", &PARTS)?;
    let mut frame = Frame::default();
    for (side, name) in frame.sides.iter_mut().zip(SIDES) {
        *side = parts.character(machine, name)?;
    }
    let [top, _, bottom, _] = frame.sides;
    let along = [top, top, bottom, bottom];
    for ((corner, name), along) in frame.corners.iter_mut().zip(CORNERS).zip(along) {
        // Without a corner of its own, a line just goes on.
        *corner = parts.character(machine, name)?.or(along).unwrap_or(' ');
    }
    Ok(Some(frame))
}

/// `borders`: the characters of each border that has a name, to make others of.
pub(super) fn borders(machine: &mut Machine) -> Outcome {
    let all = machine.heap.add(Map::default());
    let set = |machine: &mut Machine, map: crate::value::Gc<Map>, name: &str, value| {
        let name = Key::new(machine.heap.string(name)).expect("a string can be a key");
        map.set(&mut machine.heap, name, value);
    };
    for (name, border) in BORDERS {
        let map = machine.heap.add(Map::default());
        if let Some(border) = border {
            let frame = Frame::from(border);
            let sides = SIDES.into_iter().zip(frame.sides.into_iter().flatten());
            for (name, character) in sides.chain(CORNERS.into_iter().zip(frame.corners)) {
                let character = machine.heap.string(String::from(character));
                set(machine, map, name, character);
            }
        }
        set(machine, all, name, Value::Map(map));
    }
    Ok(Value::Map(all))
}

/// `style(options)`: a function that gives something this look.
pub(super) fn style(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 0, &known(false))?;
    let look = Rc::new(Look::plain().with(machine, args, &options)?);
    let native = Native { name: "style(…)()", arity: Arity(1, 1), run: Run::Style(look) };
    Ok(Value::Native(machine.heap.add(native)))
}

/// Calls what `style()` answered, with a value or as a tag.
pub(crate) fn paint(machine: &mut Machine, args: Args, look: &Look) -> Outcome {
    let value = machine.argument(args, 0);
    if let Value::Map(_) = value {
        return draw_tag(machine, args, look.clone());
    }
    if !look.is_block && !machine.has_styles() {
        let mut text = String::new();
        machine.write(args, &mut text, value)?;
        return machine.text(text);
    }
    let lines = machine.block(args, value)?;
    draw(machine, args, look, lines)
}

fn draw(machine: &mut Machine, args: Args, look: &Look, mut lines: Vec<Line>) -> Outcome {
    if look.is_block {
        lines = look.draw(args, lines, machine.limit())?;
    } else {
        styled::paint(&mut lines, look.text);
    }
    machine.draw(&lines)
}

/// A look as a tag. Its attributes can change it, and what is in it stands below each other.
fn draw_tag(machine: &mut Machine, mut args: Args, look: Look) -> Outcome {
    if !args.is_tag() {
        args.name = "style(…)";
    }
    let options = Options::new(machine, args, 0, &known(true))?;
    let look = look.with(machine, args, &options)?;
    let mut lines = machine.children(args, &options)?.concat();
    if lines.is_empty() {
        lines.push(Line::new());
    }
    draw(machine, args, &look, lines)
}

/// `<Box>`: something with a line around it.
pub(super) fn box_tag(machine: &mut Machine, args: Args) -> Outcome {
    draw_tag(machine, args, Look::boxed())
}

/// `<Text>`: something with any look.
pub(super) fn text_tag(machine: &mut Machine, args: Args) -> Outcome {
    draw_tag(machine, args, Look::plain())
}

/// The attributes of `<Overlay>`.
pub(super) const IN_FRONT: [&str; 5] = ["align", "children", "column", "row", "vertical"];

/// `<Overlay>`: things in front of each other, the first of them behind all others.
pub(super) fn overlay_tag(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 0, &IN_FRONT)?;
    let align = options.choice(machine, "align", &ACROSS)?.unwrap_or(Side::Center);
    let vertical = options.choice(machine, "vertical", &DOWN)?.unwrap_or(Side::Center);
    let (column, row) = (options.number(machine, "column", 0)?, options.number(machine, "row", 0)?);
    let mut blocks = machine.children(args, &options)?.into_iter();
    let mut under = blocks.next().unwrap_or_default();
    for over in blocks {
        let wide = styled::widest(&over);
        let free = |all: usize, taken: usize| all.saturating_sub(taken);
        let column = column.unwrap_or_else(|| align.before(free(styled::widest(&under), wide)));
        let row = row.unwrap_or_else(|| vertical.before(free(under.len(), over.len())));
        let height = under.len().max(row + over.len());
        check_size(args, height, styled::widest(&under).max(column + wide))?;
        under.resize(height, Line::new());
        for (line, mut part) in under[row..].iter_mut().zip(over) {
            // It hides what is behind it, also where its own lines are short.
            styled::pad(&mut part, wide, Side::Start, Style::default());
            styled::cover(line, column, part);
        }
    }
    machine.draw(&under)
}

/// `blend(colors, count)`: so many colours from the first to the last of some.
pub(super) fn blend(machine: &mut Machine, args: Args) -> Outcome {
    let colors = super::colors(machine, args, 0)?;
    let count = machine.width_at(args, 1)?;
    let blended = (0..count).map(|at| {
        let (red, green, blue) = mix(&colors, at, count - 1).parts();
        machine.heap.string(format!("#{red:02x}{green:02x}{blue:02x}"))
    });
    let blended = blended.collect();
    Ok(machine.heap.list(blended))
}

/// The colour at one of some steps from the first to the last.
pub(super) fn mix(colors: &[Color], at: usize, last: usize) -> Color {
    mix_at(colors, at as f64 / last.max(1) as f64)
}

/// The colour after some part of the way from the first to the last.
pub(super) fn mix_at(colors: &[Color], share: f64) -> Color {
    let place = share.clamp(0.0, 1.0) * (colors.len() - 1) as f64;
    let from = (place as usize).min(colors.len() - 2);
    let far = place - from as f64;
    if far == 0.0 || far == 1.0 {
        let (red, green, blue) = colors[from + far as usize].parts();
        return Color::Mixed(red, green, blue);
    }
    let (a, b) = (seen(colors[from]), seen(colors[from + 1]));
    shown([0, 1, 2].map(|part| a[part] + (b[part] - a[part]) * far))
}

/// A colour as eyes see it: how light it is, and where between green and red, and between
/// blue and yellow. Halfway between two of these looks halfway, which it does not between
/// amounts of light. This is Oklab, by Björn Ottosson.
fn seen(color: Color) -> [f64; 3] {
    let light = |part: u8| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
    };
    let (red, green, blue) = color.parts();
    let (red, green, blue) = (light(red), light(green), light(blue));
    let long = (0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue).cbrt();
    let middle = (0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue).cbrt();
    let short = (0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue).cbrt();
    [
        0.2104542553 * long + 0.7936177850 * middle - 0.0040720468 * short,
        1.9779984951 * long - 2.4285922050 * middle + 0.4505937099 * short,
        0.0259040371 * long + 0.7827717662 * middle - 0.8086757660 * short,
    ]
}

/// The colour that is seen as this.
fn shown([lightness, a, b]: [f64; 3]) -> Color {
    let long = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let middle = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let short = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    let part = |light: f64| {
        let part =
            if light <= 0.0031308 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
        (part * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Color::Mixed(
        part(4.0767416621 * long - 3.3077115913 * middle + 0.2309699292 * short),
        part(-1.2684380046 * long + 2.6097574011 * middle - 0.3413193965 * short),
        part(-0.0041960863 * long - 0.7034186147 * middle + 1.7076147010 * short),
    )
}

/// `meter(share, options)`: how much of something there is, between none and all.
pub(super) fn meter(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["color", "label", "width"])?;
    let share = match machine.number(args, 0)? {
        Value::Integer(share) => share as f64,
        Value::Decimal(share) => share,
        _ => unreachable!("it is a number"),
    };
    if !(0.0..=1.0).contains(&share) {
        let message = format!("`meter()` expects a number from 0 to 1, got {share}");
        let value = machine.argument(args, 0);
        let fault = Fault::new(Kind::Value, message);
        return Err(Box::new(fault.about(crate::fault::Part::Argument(0), value)));
    }
    let colors = options.colors(machine, "color")?;
    let label = match options.get(machine, "label") {
        Some(label) => machine.block(args, label)?.swap_remove(0),
        None => styled::plain(&format!("{:.0}%", (share * 100.0).floor()), Style::default()),
    };
    let beside = if label.is_empty() { 0 } else { styled::width(&label) + 1 };
    let width = options.number(machine, "width", 1)?;
    let width = width.unwrap_or_else(|| machine.limit().min(40)).saturating_sub(beside).max(1);
    let full = (share * width as f64).round() as usize;
    let mut line = styled::plain(&"━".repeat(width), LINES);
    if !machine.has_styles() {
        // Colour can't tell the two parts from each other.
        line = styled::plain(&("█".repeat(full) + &"░".repeat(width - full)), LINES);
    }
    for (at, glyph) in line[..full].iter_mut().enumerate() {
        let color = match &colors[..] {
            [] => Color::Numbered(5),
            [color] => *color,
            colors => mix(colors, at, width - 1),
        };
        glyph.style = Style { color: Some(color), ..Style::default() };
    }
    if beside > 0 {
        line.extend(styled::blank(1, Style::default()));
        line.extend(label);
    }
    machine.draw(&[line])
}

/// `pixels(rows)`: a picture made of colours. Each letter shows two of them, one above the other.
pub(super) fn pixels(machine: &mut Machine, args: Args) -> Outcome {
    let rows = machine.list(args, 0)?.snapshot();
    let wrong = |value: Value| {
        let got = format!("one with {} in it", value.described());
        args.refuse_for(0, "a list with a list of colors for each row", &got, value)
    };
    let part = crate::fault::Part::Argument(0);
    let mut picture = Vec::with_capacity(rows.len());
    for row in rows {
        let Value::List(row) = row else { return Err(wrong(row)) };
        check_size(args, picture.len() + 1, row.len())?;
        let colors = row.snapshot().into_iter().map(|color| match color {
            Value::Null => Ok(None),
            color => super::color_of(args, part, color).map(Some),
        });
        picture.push(colors.collect::<Outcome<Vec<_>>>()?);
    }
    let has_styles = machine.has_styles();
    let lines = picture.chunks(2).map(|rows| {
        let below = rows.get(1).map_or(&[][..], |row| &row[..]);
        let at = |row: &[Option<Color>], column: usize| row.get(column).copied().flatten();
        let columns = 0..rows[0].len().max(below.len());
        let glyphs = columns.map(|column| {
            let (above, below) = (at(&rows[0], column), at(below, column));
            if !has_styles {
                // Darker and lighter is all that is left.
                let light = |color: Option<Color>| color.map_or(0.0, |color| seen(color)[0]);
                let light = (light(above) + light(below)) / 2.0;
                let character = [' ', '░', '▒', '▓', '█'][(light * 4.0).round().min(4.0) as usize];
                return Glyph { character, width: 1, style: Style::default() };
            }
            let (character, color, background) = match (above, below) {
                (None, None) => (' ', None, None),
                (None, below) => ('▄', below, None),
                (above, below) => ('▀', above, below),
            };
            let style = Style { color, background, ..Style::default() };
            Glyph { character, width: 1, style }
        });
        glyphs.collect::<Line>()
    });
    let lines: Vec<Line> = lines.collect();
    machine.draw(&lines)
}
