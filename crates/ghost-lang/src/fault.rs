//! How Ghost says that something went wrong.
//!
//! A fault is a value, not a formatted string: what kind of failure it is,
//! where it happened, how wide the offending text is, what would fix it, and
//! which calls were in flight. One renderer turns it into every message Ghost
//! prints, so nothing else builds a message by hand.

use crate::color::Profile;
use crate::source::{Position, Sources};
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
            Kind::Internal => "internal error",
        })
    }
}

/// A runaway recursion has thousands of identical frames, and the first few say
/// all there is to say.
const MAX_FRAMES: usize = 8;

/// One call that was in progress when a fault was raised.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The function, or `None` for one without a name.
    pub name: Option<String>,
    /// Where it was called.
    pub position: Option<Position>,
}

/// A single failure, described rather than formatted.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// What sort of failure this is.
    pub kind: Kind,
    /// One sentence, lower case, without a full stop. It says what is wrong and
    /// never where, since the report shows that.
    pub message: String,
    /// What to do next, when there is something useful to suggest.
    pub help: Option<String>,
    /// The text at fault, when there is any to point at.
    pub position: Option<Position>,
    /// The calls it passed through, innermost first.
    pub trace: Vec<Frame>,
    /// How many calls were left out of the trace once it filled up.
    pub hidden: usize,
}

impl Fault {
    /// A fault with no position.
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Fault {
            kind,
            message: message.into(),
            help: None,
            position: None,
            trace: Vec::new(),
            hidden: 0,
        }
    }

    /// A fault that points at a piece of source.
    pub fn at(kind: Kind, position: Position, message: impl Into<String>) -> Self {
        Fault { position: Some(position), ..Fault::new(kind, message) }
    }

    /// Attaches a suggested fix.
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Records a call the fault passed through on its way out.
    pub fn with_frame(mut self, frame: Frame) -> Self {
        if self.trace.len() < MAX_FRAMES {
            self.trace.push(frame);
        } else {
            self.hidden += 1;
        }
        self
    }

    /// The full report, as a terminal shows it. There is no newline at the end.
    pub fn render(&self, sources: &Sources, profile: Profile) -> String {
        crate::render::report(self, sources, profile)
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
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Fault {}
