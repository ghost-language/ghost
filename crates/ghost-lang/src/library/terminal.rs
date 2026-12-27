//! `ghost:terminal`: what makes the output of a program nice to look at.
//!
//! Everything here answers a string, which may have several lines and styles in it. So a
//! box can be printed, written to a file, or put inside a table.

mod chart;
mod commands;
pub(crate) mod live;
pub(crate) mod look;
mod markdown;
mod table;

use super::options::{LARGEST, Options};
use super::{Args, Functions, Properties};
use crate::class::Class;
use crate::color::{self, COLORS, Color, Palette, Profile, Style};
use crate::fault::{Fault, Kind, Part};
use crate::heap::Marker;
use crate::highlight;
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::source::Sources;
use crate::styled::{self, Line, Side};
use crate::suggest::nearest;
use crate::value::{Arity, Gc, Map, Outcome, Value};
use look::{BORDERS, Border, LINES, ROUNDED};
use std::collections::{HashSet, VecDeque};
use std::time::Instant;

/// The attributes of `<Row>` and `<Column>`.
const IN_LINE: [&str; 3] = ["align", "children", "gap"];

/// The attributes of a function that tags call.
pub(crate) fn attributes(name: &str) -> Option<Vec<&'static str>> {
    match name {
        "<Row>" | "<Column>" => Some(IN_LINE.to_vec()),
        "<Box>" | "<Text>" => Some(look::known(true)),
        "<Overlay>" => Some(look::IN_FRONT.to_vec()),
        _ => None,
    }
}

pub(super) const METHODS: Functions = &[
    ("Box", "<Box>", Arity(1, 1), look::box_tag),
    ("Column", "<Column>", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &IN_LINE)?;
        let blocks = machine.children(args, &options)?;
        let lines = below(machine, args, &options, blocks)?;
        machine.draw(&lines)
    }),
    ("Overlay", "<Overlay>", Arity(1, 1), look::overlay_tag),
    ("Row", "<Row>", Arity(1, 1), |machine, args| {
        let options = Options::new(machine, args, 0, &IN_LINE)?;
        let blocks = machine.children(args, &options)?;
        let lines = beside(machine, args, &options, blocks)?;
        machine.draw(&lines)
    }),
    ("Text", "<Text>", Arity(1, 1), look::text_tag),
    ("bars", "bars()", Arity(1, 2), chart::bars),
    ("blend", "blend()", Arity(2, 2), look::blend),
    ("bullets", "bullets()", Arity(1, 2), bullets),
    ("code", "code()", Arity(1, 1), code),
    ("gradient", "gradient()", Arity(2, 3), gradient),
    ("markdown", "markdown()", Arity(1, 2), markdown::markdown),
    ("measure", "measure()", Arity(1, 1), |machine, args| {
        let lines = machine.block(args, machine.argument(args, 0))?;
        Ok(Value::Integer(styled::widest(&lines) as i64))
    }),
    ("meter", "meter()", Arity(1, 2), look::meter),
    ("notify", "notify()", Arity(1, 1), live::notify),
    ("pixels", "pixels()", Arity(1, 1), look::pixels),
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
    ("style", "style()", Arity(1, 1), look::style),
    ("table", "table()", Arity(1, 2), table::table),
    ("tree", "tree()", Arity(1, 2), tree),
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
    ("App", |machine| machine.terminal_part("App")),
    ("Command", |machine| {
        let parts = match machine.terminal.command {
            Some(parts) => parts,
            None => super::written(machine, COMMANDS, commands::FUNCTIONS.iter(), &[])?,
        };
        machine.terminal.command = Some(parts);
        Ok(super::part(machine, parts, "Command"))
    }),
    ("run", |machine| machine.terminal_part("run")),
    ("simulate", |machine| machine.terminal_part("simulate")),
    ("ask", |machine| machine.terminal_part("ask")),
    ("confirm", |machine| machine.terminal_part("confirm")),
    ("choose", |machine| machine.terminal_part("choose")),
    ("spin", |machine| machine.terminal_part("spin")),
    ("progress", |machine| machine.terminal_part("progress")),
    ("TextField", |machine| machine.terminal_part("TextField")),
    ("TextArea", |machine| machine.terminal_part("TextArea")),
    ("Spinner", |machine| machine.terminal_part("Spinner")),
    ("Stopwatch", |machine| machine.terminal_part("Stopwatch")),
    ("Timer", |machine| machine.terminal_part("Timer")),
    ("List", |machine| machine.terminal_part("List")),
    ("Table", |machine| machine.terminal_part("Table")),
    ("Viewport", |machine| machine.terminal_part("Viewport")),
    ("Pages", |machine| machine.terminal_part("Pages")),
    ("Tabs", |machine| machine.terminal_part("Tabs")),
    ("FilePicker", |machine| machine.terminal_part("FilePicker")),
    ("Motion", |machine| machine.terminal_part("Motion")),
    ("keyHelp", |machine| machine.terminal_part("keyHelp")),
];

pub(super) const PROPERTIES: Properties = &[
    ("borders", look::borders),
    // How many there are: 16777216, 256, 16 or none.
    ("colors", |machine| {
        let count = match machine.palette() {
            _ if !machine.has_styles() => 0,
            Palette::Full => 1 << 24,
            Palette::Many => 256,
            Palette::Basic => 16,
        };
        Ok(Value::Integer(count))
    }),
    ("isDark", live::is_dark),
    ("height", |machine| Ok(Value::Integer(machine.screen().1 as i64))),
    ("width", |machine| Ok(Value::Integer(machine.screen().0 as i64))),
];

/// What a terminal is taken for that does not say how large it is.
const SCREEN: (usize, usize) = (80, 24);

/// What only `ghost:terminal` needs to know.
#[derive(Default)]
pub(crate) struct Terminal {
    /// What the program can be told to do, and what of that is written in Ghost.
    commands: Vec<crate::commands::Command>,
    command: Option<Gc<Map>>,
    /// How many colours there are, once anybody has wanted to know.
    palette: Option<Palette>,
    /// What is written in Ghost, once a program has asked for any of it.
    parts: Option<Gc<Map>>,
    /// While an app runs.
    live: Option<live::Live>,
    /// What was typed between two apps.
    early: VecDeque<live::Event>,
    /// How large the terminal is that a test plays.
    played: Option<(usize, usize)>,
    /// Whether what is behind the letters is dark, once the terminal has said so.
    is_dark: Option<bool>,
    /// When a program first wanted to know how long something takes.
    start: Option<Instant>,
}

/// This is written in Ghost too, and on its own, because a program that has commands may have
/// nothing to do with apps.
const COMMANDS: &str = include_str!("terminal/commands.gs");

/// What is written in Ghost.
const APP: &str = concat!(
    include_str!("terminal/app.gs"),
    "\n",
    include_str!("terminal/parts.gs"),
    "\n",
    include_str!("terminal/questions.gs")
);

impl Terminal {
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.parts);
        marker.mark_all(&self.command);
        marker.mark_all(self.live.as_ref().and_then(|live| live.waiting.as_ref()));
    }

    /// The class `App`, if anything has asked for it.
    fn app(&self) -> Option<Gc<Class>> {
        let (_, app) = self.parts?.snapshot()[0];
        match app {
            Value::Class(app) => Some(app),
            _ => None,
        }
    }
}

impl Machine {
    /// One of the parts that are written in Ghost, by its name.
    fn terminal_part(&mut self, name: &str) -> Outcome {
        let parts = match self.terminal.parts {
            Some(parts) => parts,
            None => {
                let functions = METHODS.iter().chain(live::FUNCTIONS);
                {
                    let parts = super::written(self, APP, functions, &["math"])?;
                    self.terminal.parts = Some(parts);
                    parts
                }
            }
        };
        Ok(super::part(self, parts, name))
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
        // Without colours somebody still has to see where they write.
        let has_cursor = self.terminal.live.is_some();
        for glyph in lines.iter_mut().flatten() {
            let cursor = if has_cursor { glyph.style.cursor } else { 0 };
            glyph.style = Style { cursor, ..Style::default() };
        }
        self.text(styled::write(&lines, palette))
    }

    /// Any value as lines of text.
    fn block(&mut self, args: Args, value: Value) -> Outcome<Vec<Line>> {
        let mut text = String::new();
        self.write(args, &mut text, value)?;
        Ok(styled::read(&text))
    }

    fn blocks_of(&mut self, args: Args, items: Vec<Value>) -> Outcome<Vec<Vec<Line>>> {
        self.hold(items.clone());
        let mut blocks = Vec::new();
        for item in items {
            if !matches!(item, Value::Null) {
                blocks.push(self.block(args, item)?);
            }
        }
        Ok(blocks)
    }

    /// What is in a tag. A list in it is a text with what touches that, and so stands on
    /// one line.
    fn children(&mut self, args: Args, options: &Options) -> Outcome<Vec<Vec<Line>>> {
        let children = match options.get(self, "children") {
            Some(Value::List(children)) => children.snapshot(),
            child => child.into_iter().collect(),
        };
        let mut blocks = Vec::new();
        for child in children {
            blocks.push(match child {
                Value::Null => continue,
                Value::List(parts) => {
                    let parts = self.blocks_of(args, parts.snapshot())?;
                    beside_each_other(args, parts, 0, Side::Start)?
                }
                child => self.block(args, child)?,
            });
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
pub(super) fn color_of(args: Args, part: Part, value: Value) -> Outcome<Color> {
    let text = match value {
        Value::String(text) => text,
        Value::Integer(number @ 0..=255) => return Ok(Color::Numbered(number as u8)),
        Value::Integer(number) => {
            let message = format!("there is no color {number}");
            let help = "the colors with a number go from 0 to 255";
            let fault = Fault::new(Kind::Value, message).with_help(help);
            return Err(Box::new(fault.about(part, value)));
        }
        _ => {
            let got = value.described();
            let message = format!("`{}` expects a color to be a string, got {got}", args.name);
            return Err(Box::new(Fault::new(Kind::Argument, message).about(part, value)));
        }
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

/// The colours in a list, of which there have to be at least two.
fn colors(machine: &mut Machine, args: Args, index: usize) -> Outcome<Vec<Color>> {
    let colors = machine.list(args, index)?.snapshot().into_iter();
    let colors: Vec<_> =
        colors.map(|color| color_of(args, Part::Argument(index), color)).collect::<Outcome<_>>()?;
    if colors.len() < 2 {
        let message = format!("`{}` needs at least 2 colors, got {}", args.name, colors.len());
        let help = "write them in a list, as in `[\"pink\", \"purple\"]`";
        return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
    }
    Ok(colors)
}

/// `gradient(text, colors, options)`: a text that goes from one colour to the next.
fn gradient(machine: &mut Machine, args: Args) -> Outcome {
    let mut lines = machine.block(args, machine.argument(args, 0))?;
    let colors = colors(machine, args, 1)?;
    let options = Options::new(machine, args, 2, &["angle"])?;
    let angle = options.decimal(machine, "angle")?.unwrap_or(0.0).to_radians();
    let last = styled::widest(&lines).saturating_sub(1).max(1);
    // How far from the middle each place is in the direction that the colours go. A line is
    // twice as high as a letter is wide.
    let (right, down) = (angle.cos(), angle.sin());
    let half = [last as f64 / 2.0, lines.len().saturating_sub(1) as f64];
    let most = (half[0] * right).abs() + (half[1] * down).abs();
    for (row, line) in lines.iter_mut().enumerate() {
        let mut at = 0;
        for glyph in line {
            let color = if angle == 0.0 {
                look::mix(&colors, at.min(last), last)
            } else {
                let place = [at as f64 - half[0], 2.0 * row as f64 - half[1]];
                let far = place[0] * right + place[1] * down;
                look::mix_at(&colors, if most > 0.0 { (far / most + 1.0) / 2.0 } else { 0.0 })
            };
            glyph.style = glyph.style.over(Style { color: Some(color), ..Style::default() });
            at += usize::from(glyph.width);
        }
    }
    machine.draw(&lines)
}

const ACROSS: [(&str, Side); 3] =
    [("left", Side::Start), ("center", Side::Center), ("right", Side::End)];
const DOWN: [(&str, Side); 3] =
    [("top", Side::Start), ("center", Side::Center), ("bottom", Side::End)];

/// Blocks beside each other, as some options say.
fn beside(
    machine: &mut Machine,
    args: Args,
    options: &Options,
    blocks: Vec<Vec<Line>>,
) -> Outcome<Vec<Line>> {
    let gap = options.number(machine, "gap", 0)?.unwrap_or(0);
    let align = options.choice(machine, "align", &DOWN)?.unwrap_or(Side::Start);
    beside_each_other(args, blocks, gap, align)
}

fn beside_each_other(
    args: Args,
    blocks: Vec<Vec<Line>>,
    gap: usize,
    align: Side,
) -> Outcome<Vec<Line>> {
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
    Ok(lines)
}

/// Blocks below each other, as some options say.
fn below(
    machine: &mut Machine,
    args: Args,
    options: &Options,
    blocks: Vec<Vec<Line>>,
) -> Outcome<Vec<Line>> {
    let gap = options.number(machine, "gap", 0)?.unwrap_or(0);
    let align = options.choice(machine, "align", &ACROSS)?.unwrap_or(Side::Start);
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
    Ok(lines)
}

/// `bullets(items, options)`: a list for people. A list inside it belongs to the item
/// before it.
fn bullets(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["color", "marker", "numbered"])?;
    let color = options.color(machine, "color")?;
    let style = Style { color, marks: if color.is_some() { 0 } else { LINES.marks }, ..LINES };
    let given = options.get(machine, "marker");
    let asks = matches!(given, Some(Value::Function(_) | Value::Native(_)));
    let marker = match given.filter(|_| !asks) {
        Some(marker) => machine.block(args, marker)?,
        None => vec![styled::plain("•", Style::default())],
    };
    let is_roman = options
        .get(machine, "numbered")
        .is_some_and(|numbered| matches!(numbered, Value::String(kind) if &**kind == "roman"));
    let is_numbered = is_roman
        || match options.get(machine, "numbered") {
            None => false,
            Some(Value::Bool(is_numbered)) => is_numbered,
            Some(other) => {
                let is_text = matches!(other, Value::String(_));
                return Err(options.refuse("numbered", "a boolean or \"roman\"", other, is_text));
            }
        };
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
            let called = |number: usize| match is_roman {
                true => roman(number),
                false => number.to_string(),
            };
            // They end below each other.
            let last = if is_roman { list.len().min(100) } else { 0 };
            let widest = (0..=last).map(|number| called(number).len()).max().unwrap_or(0);
            let digits = widest.max(if is_roman { 0 } else { list.len().to_string().len() });
            let text = format!("{:>digits$}.", called(*number));
            mark = vec![styled::plain(&text, Style::default())];
        }
        let mut step = styled::widest(&mark) + 1;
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
        if let Some(marker) = given.filter(|_| asks) {
            // Each item has a mark of its own.
            let own = machine.call(args, marker, &[item])?;
            machine.hold(vec![item]);
            mark = machine.block(args, own)?;
            step = styled::widest(&mark) + 1;
        }
        // One that has a colour of its own keeps it as bright as it is.
        for glyph in mark.iter_mut().flatten() {
            if glyph.style.color.is_none() {
                glyph.style = glyph.style.over(style);
            }
        }
        let room = limit.saturating_sub(margin + step).max(1);
        let mut content = styled::wrap_all(machine.block(args, item)?, room);
        // A mark can go on beside the lines below the first.
        content.resize(content.len().max(mark.len()), Line::new());
        let mut marks = mark.into_iter();
        for mut part in content {
            let mut line: Line = styled::blank(margin, Style::default()).collect();
            line.append(&mut marks.next().unwrap_or_default());
            if !part.is_empty() || styled::width(&line) > margin {
                styled::pad(&mut line, margin + step, Side::Start, Style::default());
            }
            line.append(&mut part);
            lines.push(line);
        }
    }
    machine.draw(&lines)
}

/// A number as the Romans wrote it.
fn roman(number: usize) -> String {
    const ONES: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let (mut left, mut text) = (number, String::new());
    for (value, letters) in ONES {
        text.push_str(&letters.repeat(left / value));
        left %= value;
    }
    text
}

/// How the branches of a tree are drawn.
struct Branches {
    /// Before an item, before the last one, below an item that others follow, and below the
    /// last.
    marks: [String; 4],
    color: Option<Color>,
    /// A function that is asked for the colour below each branch.
    asked: Option<Value>,
}

/// `tree(value, options)`: a map as branches, with what is in each below it.
fn tree(machine: &mut Machine, args: Args) -> Outcome {
    let value = machine.argument(args, 0);
    if !matches!(value, Value::Map(_) | Value::List(_)) {
        return Err(args.refuse(0, "a map or a list", value));
    }
    let options = Options::new(machine, args, 1, &["color", "marks"])?;
    let given = options.get(machine, "color");
    let asked = given.filter(|given| matches!(given, Value::Function(_) | Value::Native(_)));
    let color = if asked.is_some() { None } else { options.color(machine, "color")? };
    let mut marks = ["├ ", "╰ ", "│ ", "  "].map(String::from);
    match options.get(machine, "marks") {
        None => {}
        Some(Value::Map(_)) => {
            const NAMES: [&str; 4] = ["down", "gap", "item", "last"];
            let own = options.inside(machine, "marks", &NAMES)?;
            for (mark, name) in marks.iter_mut().zip(["item", "last", "down", "gap"]) {
                if let Some(value) = own.get(machine, name) {
                    let Value::String(text) = value else {
                        return Err(own.refuse(name, "a string", value, false));
                    };
                    *mark = text.to_string();
                }
            }
        }
        Some(other) => return Err(options.refuse("marks", "a map", other, false)),
    }
    let mut look = Branches { marks, color, asked };
    let mut lines = Vec::new();
    let mut inside = HashSet::new();
    let top = (Value::Null, &mut Line::new());
    branches(machine, args, value, top, &mut look, &mut inside, &mut lines)?;
    machine.draw(&lines)
}

/// How deep a tree can be.
const DEEPEST: usize = 100;

fn branches(
    machine: &mut Machine,
    args: Args,
    value: Value,
    // What these are below, which is nothing for the first.
    (above, margin): (Value, &mut Line),
    look: &mut Branches,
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
    let is_top = inside.len() == 1;
    let before = look.color;
    if let Some(asked) = look.asked.filter(|_| !is_top) {
        let color = machine.call(args, asked, &[above])?;
        machine.hold(vec![color]);
        if !matches!(color, Value::Null) {
            look.color = Some(color_of(args, Part::Argument(1), color)?);
        }
    }
    let style =
        if look.color.is_some() { Style { color: look.color, ..Style::default() } } else { LINES };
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
                    (0, false) => 0,
                    (0, true) => 1,
                    (_, false) => 2,
                    (_, true) => 3,
                };
                line.extend(styled::plain(&look.marks[mark], style));
            }
            line.append(&mut part);
            lines.push(line);
        }
        if has_branches {
            let length = margin.len();
            if !is_top {
                let mark = &look.marks[if is_last { 3 } else { 2 }];
                margin.extend(styled::plain(mark, style));
            }
            branches(machine, args, value, (name, margin), look, inside, lines)?;
            margin.truncate(length);
        }
        check_size(args, lines.len(), margin.len())?;
    }
    look.color = before;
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
