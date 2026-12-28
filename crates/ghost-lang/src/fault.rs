//! How Ghost says that something went wrong.
//!
//! A fault is a value, not a formatted string: what kind of failure it is,
//! where it happened, how wide the offending text is, what would fix it, and
//! which calls were in flight. One renderer turns it into every message Ghost
//! prints, so nothing else builds a message by hand.

use crate::display;
use crate::render::Look;
use crate::source::{Position, Sources};
use crate::value::Value;
use std::fmt;

/// What sort of thing went wrong.
///
/// There is no general "runtime error". A failure that fits none of these has a
/// message that has not been thought through yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Source that could not be read.
    Syntax,
    /// A reference to something that was never defined.
    Name,
    /// An operation applied to the wrong sort of value.
    Type,
    /// A call whose arguments do not fit the thing being called.
    Argument,
    /// A subscript out of bounds, or a key that cannot be one.
    Index,
    /// A value of the right type that the operation cannot accept.
    Value,
    /// A member the value or class does not have.
    Property,
    /// A module that could not be found or read, or lacks what was asked of it.
    Import,
    /// The world outside the program failing.
    System,
    /// Calls inside calls, more than there is room for.
    Overflow,
    /// Something that a program declares and never uses, which only `ghost check` reports.
    Unused,
    /// Something that a program or a test asserts and is not so.
    Assertion,
    /// An error that the program threw itself.
    Thrown,
    /// A bug in Ghost itself.
    Internal,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Syntax => "syntax error",
            Kind::Name => "name error",
            Kind::Type => "type error",
            Kind::Argument => "argument error",
            Kind::Index => "index error",
            Kind::Value => "value error",
            Kind::Property => "property error",
            Kind::Import => "import error",
            Kind::System => "system error",
            Kind::Overflow => "stack overflow",
            Kind::Unused => "unused",
            Kind::Assertion => "assertion error",
            Kind::Thrown => "error",
            Kind::Internal => "internal error",
        })
    }
}

/// How many calls a report names, besides those it folds up.
const MAX_FRAMES: usize = 8;

/// How many calls can take turns and still be seen to repeat.
const MAX_CYCLE: usize = 3;

/// One call that was in progress when a fault was raised.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The function, or `None` for one without a name.
    pub name: Option<String>,
    /// Where it was called.
    pub position: Option<Position>,
    /// Set where a runaway recursion was folded up.
    pub repeats: Option<Repeats>,
    /// Whether the place is where the function was waited for, and not where it was called.
    pub awaited: bool,
}

impl Frame {
    /// A call to a function, and where it was made.
    pub fn new(name: Option<String>, position: Option<Position>) -> Self {
        Frame { name, position, repeats: None, awaited: false }
    }

    /// A call to an `async` function, and where what came of it was waited for.
    pub fn awaited(name: Option<String>, position: Option<Position>) -> Self {
        Frame { awaited: true, ..Frame::new(name, position) }
    }

    fn is_like(&self, other: &Frame) -> bool {
        self.name == other.name && self.position == other.position
    }
}

/// Calls that came again and again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeats {
    /// How many calls take turns, this one being the last of them.
    pub calls: usize,
    /// How many more times they came.
    pub times: usize,
}

/// A piece of source that a report says something about.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Where it is.
    pub position: Position,
    /// The type of the value there, or another remark. It is empty where the
    /// message has said it all.
    pub what: String,
    /// The value, shortened, unless its type says everything.
    pub value: String,
}

/// Where something in a report began.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// The variable it is about.
    pub name: String,
    /// What happened there, such as `got its value`.
    pub what: &'static str,
    /// The place.
    pub label: Label,
}

/// What is not the same in two lists, maps or texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Differences {
    /// The first of them.
    pub shown: Vec<Difference>,
    /// How many there are.
    pub count: usize,
}

/// One thing that is not the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// Where it is, as in `players[1].health`.
    pub path: String,
    /// The number of the line, in a text of several.
    pub line: Option<usize>,
    /// What is there, or `None` if nothing is.
    pub is: Option<String>,
    /// What should be there.
    pub should: Option<String>,
}

impl Differences {
    /// Each on its own, with code in backticks, and how many more there are.
    pub fn sentences(&self) -> Vec<String> {
        let said = |one: &Difference| format!("{} {}", one.place(), one.said());
        let mut sentences: Vec<_> = self.shown.iter().map(said).collect();
        if self.count > sentences.len() {
            sentences.push(format!("and {} more", self.count - sentences.len()));
        }
        sentences
    }
}

impl Difference {
    /// The path in backticks and the line, whichever there are.
    pub fn place(&self) -> String {
        match (self.line, &*self.path) {
            (None, path) => format!("`{path}`"),
            (Some(line), "") => format!("line {line}"),
            (Some(line), path) => format!("line {line} of `{path}`"),
        }
    }

    /// What goes after the place in a sentence: `is 100, not 90`.
    pub fn said(&self) -> String {
        match (&self.is, &self.should) {
            (Some(is), Some(should)) => format!("is {is}, not {should}"),
            (Some(is), None) => format!("is {is}, but should not be there"),
            (None, Some(should)) => format!("is missing, and should be {should}"),
            (None, None) => String::new(),
        }
    }
}

/// Which part of the code at fault a value was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Left,
    Right,
    /// What an operator with one side was given.
    Operand,
    /// What a property, a method or an index was asked of.
    Object,
    Index,
    /// What was called.
    Callee,
    Argument(usize),
    /// What was assigned.
    Assigned,
}

/// What the machine knows when something fails and only a report needs.
/// [`crate::explain`] turns it into labels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Clue {
    /// A value, by its type and written out.
    Value(Part, String, String),
    /// The variable that was probably meant.
    Meant(String),
    /// The fault is about a name that was declared somewhere else.
    Declared,
    /// What follows from the value being null, to put after "so".
    So(String),
    /// How deep the calls went is the fault.
    Depth,
    /// An assertion about two values does not hold, or does and should not.
    Compared(bool),
    /// One about a single value.
    Asserted(bool),
}

/// A single failure, described rather than formatted.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// What sort of failure this is.
    pub kind: Kind,
    /// The class of an error that the program threw, unless that is `Error` itself.
    pub class: Option<String>,
    /// One sentence, lower case, without a full stop. It says what is wrong and
    /// never where, since the report shows that.
    pub message: String,
    /// What to do next, when there is something useful to suggest.
    pub help: Option<String>,
    /// The text at fault, when there is any to point at.
    pub position: Option<Position>,
    /// The calls it passed through, innermost first.
    pub trace: Vec<Frame>,
    /// How many calls were left out before the last one, once the trace filled up.
    pub hidden: usize,
    /// The values that did not fit, and where in the source they are.
    pub labels: Vec<Label>,
    /// Where a value that did not fit came from, if that is certain.
    pub origin: Option<Origin>,
    /// The line at fault as it could be written instead.
    pub fix: Option<String>,
    /// What differs between two values that should be equal.
    pub differences: Differences,
    /// Where the name that `help` suggests was declared.
    pub meant: Option<Position>,
    /// What led to it, if the program said.
    pub cause: Option<Box<Fault>>,
    /// Whether it ends the program, so that nothing catches it.
    pub(crate) is_final: bool,
    /// Whether it stands for an error that the machine keeps for it.
    pub(crate) is_thrown: bool,
    pub(crate) clues: Vec<Clue>,
    /// The option it is about, which has a place of its own if it was given in a tag.
    pub(crate) option: Option<String>,
    /// How far into its next turn a recursion being folded up is.
    turn: usize,
}

impl Fault {
    /// A fault with no position.
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Fault {
            kind,
            class: None,
            message: message.into(),
            help: None,
            position: None,
            trace: Vec::new(),
            hidden: 0,
            labels: Vec::new(),
            origin: None,
            fix: None,
            differences: Differences::default(),
            meant: None,
            cause: None,
            is_final: false,
            is_thrown: false,
            option: None,
            clues: Vec::new(),
            turn: 0,
        }
    }

    /// A fault that points at a piece of source.
    pub fn at(kind: Kind, position: Position, message: impl Into<String>) -> Self {
        Fault { position: Some(position), ..Fault::new(kind, message) }
    }

    /// Makes it one that nothing catches.
    pub(crate) fn finally(mut self: Box<Self>) -> Box<Self> {
        self.is_final = true;
        self
    }

    /// What reports begin with: the kind, or the class of an error of the program's
    /// own.
    pub fn label(&self) -> impl fmt::Display {
        self.class.clone().unwrap_or_else(|| self.kind.to_string())
    }

    /// Attaches a suggested fix.
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// A name that stands for nothing.
    pub(crate) fn unknown(name: &str) -> Self {
        Fault::new(Kind::Name, format!("there is no variable called `{name}`"))
    }

    /// Suggests the name that was probably meant.
    pub(crate) fn meaning(self, name: &str) -> Self {
        let is_variable = self.kind == Kind::Name;
        let fault = self.with_help(format!("did you mean `{name}`?"));
        if is_variable { fault.with_clue(Clue::Meant(name.into())) } else { fault }
    }

    pub(crate) fn with_clue(mut self, clue: Clue) -> Self {
        self.clues.push(clue);
        self
    }

    /// Notes a value that took part in the fault.
    pub(crate) fn about(self, part: Part, value: Value) -> Self {
        let kind = value.type_name();
        let (kind, text) = match value {
            Value::Instance(instance) => match instance.case() {
                Some(case) => ("case", case),
                None if let Some((_, what)) = instance.waits().and_then(|w| w.split_once(' ')) => {
                    (what, String::new())
                }
                None => ("instance", instance.class.body.name.to_string()),
            },
            Value::Class(class) => (kind, class.body.name.to_string()),
            Value::Maker(class) => (kind, class.name.to_owned()),
            Value::Trait(body) => (kind, body.name.to_string()),
            Value::Module(module) => ("module", module.name.to_string()),
            Value::Matrix(matrix) => (kind, matrix.size()),
            _ => (kind, display::brief(value)),
        };
        let text = if text == kind { String::new() } else { text };
        self.with_clue(Clue::Value(part, kind.into(), text))
    }

    /// Records a call the fault passed through on its way out. Calls that repeat
    /// are folded up, and the last one is always kept: it is where it all began.
    pub fn with_frame(mut self, frame: Frame) -> Self {
        let count = self.trace.len();
        if self.hidden > 0 {
            self.hidden += 1;
            self.trace[count - 1] = frame;
            return self;
        }
        if let Some(Frame { repeats: Some(Repeats { calls, .. }), .. }) = self.trace.last() {
            let (calls, start) = (*calls, count - *calls);
            let turn = self.turn;
            if self.trace[start + turn].is_like(&frame) {
                self.turn = (turn + 1) % calls;
                if self.turn == 0
                    && let Some(repeats) = &mut self.trace[count - 1].repeats
                {
                    repeats.times += 1;
                }
                return self;
            }
            // It stopped partway through a turn, whose calls are named after all.
            self.turn = 0;
            let begun: Vec<_> = self.trace[start..start + turn].to_vec();
            begun.into_iter().for_each(|frame| self.push(frame));
        }
        self.push(frame);
        self
    }

    fn push(&mut self, frame: Frame) {
        if self.trace.len() >= MAX_FRAMES
            && self.trace.last().is_some_and(|last| last.repeats.is_none())
        {
            // The one that was last is not any more.
            self.hidden += 1;
            self.trace.pop();
        }
        self.trace.push(frame);
        let all = &self.trace;
        let cycle = (1..=MAX_CYCLE).find(|calls| {
            let Some(start) = all.len().checked_sub(3 * calls) else { return false };
            (start..all.len() - calls).all(|index| {
                all[index].repeats.is_none() && all[index].is_like(&all[index + calls])
            })
        });
        if let Some(calls) = cycle {
            self.trace.truncate(self.trace.len() - 2 * calls);
            let last = self.trace.last_mut().expect("one turn is left");
            last.repeats = Some(Repeats { calls, times: 2 });
            self.turn = 0;
        }
    }

    /// The full report. There is no newline at the end.
    pub fn render(&self, sources: &Sources, look: impl Into<Look>) -> String {
        crate::render::report(self, sources, look.into())
    }

    /// The fault on one line, `main.gs:3:12: type error: …`, for tools.
    pub fn summary(&self, sources: &Sources) -> String {
        match self.position.and_then(|position| sources.describe(position)) {
            Some(place) => format!("{place}: {self}"),
            None => self.to_string(),
        }
    }
}

/// The kind and message, without the position.
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.label(), self.message)
    }
}

impl std::error::Error for Fault {}
