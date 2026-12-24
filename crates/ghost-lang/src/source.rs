//! The text of everything Ghost has read, so that a failure can quote the line
//! it happened on long after parsing finished.

/// A file, or a piece of text run by `ghost.execute`, that has been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceId(u32);

/// A stretch of source text, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// Where it begins.
    pub start: u32,
    /// Just past its last byte.
    pub end: u32,
}

impl Span {
    /// The span between two byte offsets. Sources are limited to 4 GB, which
    /// [`Sources::add`] checks.
    pub fn new(start: usize, end: usize) -> Self {
        Span { start: start as u32, end: end as u32 }
    }

    /// The text this covers.
    pub fn of(self, text: &str) -> &str {
        &text[self.start as usize..self.end as usize]
    }
}

/// A place in a particular source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// Which source.
    pub source: SourceId,
    /// Where in it.
    pub span: Span,
}

/// Every source read so far. An interpreter owns one, so two interpreters in
/// one process never see each other's files.
#[derive(Debug, Default)]
pub struct Sources {
    all: Vec<Source>,
}

#[derive(Debug)]
struct Source {
    name: String,
    text: String,
    /// The offset each line starts at.
    lines: Vec<u32>,
}

/// A position as a reader counts it: lines and characters, both from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    /// The name of the source.
    pub name: &'a str,
    /// Which line it is on.
    pub line: usize,
    /// Which character of the line it begins at.
    pub column: usize,
    /// How many characters the span covers, at least one.
    pub length: usize,
    /// The line, unless it is the empty one after the last newline.
    pub text: Option<&'a str>,
}

impl Sources {
    /// Files a source under the name reports will use. An empty name means
    /// reports leave the location out.
    ///
    /// A byte-order mark is dropped: it is not part of the program, and would
    /// shift every column on the first line.
    ///
    /// # Panics
    ///
    /// If the text is 4 GB or larger.
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> SourceId {
        let mut text = text.into();
        if text.starts_with('\u{feff}') {
            text.drain(..'\u{feff}'.len_utf8());
        }
        assert!(u32::try_from(text.len()).is_ok(), "a source has to be smaller than 4 GB");
        let mut lines = vec![0];
        lines.extend(text.match_indices('\n').map(|(at, _)| at as u32 + 1));
        self.all.push(Source { name: name.into(), text, lines });
        SourceId(self.all.len() as u32 - 1)
    }

    /// The text of a source.
    pub fn text(&self, id: SourceId) -> &str {
        &self.all[id.0 as usize].text
    }

    /// The name of a source.
    pub fn name(&self, id: SourceId) -> &str {
        &self.all[id.0 as usize].name
    }

    /// `main.gs:3:12`, the form editors know how to jump to.
    pub fn describe(&self, position: Position) -> Option<String> {
        let place = self.locate(position)?;
        Some(format!("{}:{}:{}", place.name, place.line, place.column))
    }

    /// How many lines a source has.
    pub(crate) fn line_count(&self, id: SourceId) -> usize {
        self.all[id.0 as usize].lines.len()
    }

    /// A line, counted from one, and where it starts.
    pub(crate) fn line(&self, id: SourceId, number: usize) -> Option<(usize, &str)> {
        let source = &self.all[id.0 as usize];
        let start = *source.lines.get(number.checked_sub(1)?)? as usize;
        let line = source.text[start..].split('\n').next()?;
        Some((start, line.strip_suffix('\r').unwrap_or(line)))
    }

    /// Where a position is, unless its source has no name.
    pub fn locate(&self, position: Position) -> Option<Place<'_>> {
        let source = &self.all[position.source.0 as usize];
        if source.name.is_empty() {
            return None;
        }
        let Span { start, end } = position.span;
        let line = source.lines.partition_point(|&at| at <= start);
        let line_start = source.lines[line - 1] as usize;
        let characters = |from: usize, to: usize| source.text[from..to].chars().count();

        let rest = &source.text[line_start..];
        let text = rest.split('\n').next().unwrap_or(rest);
        // Nothing follows a final newline, so there is no line there to quote.
        let beyond = line_start == source.text.len() && line > 1;
        Some(Place {
            name: &source.name,
            line,
            column: characters(line_start, start as usize) + 1,
            length: characters(start as usize, end as usize).max(1),
            text: (!beyond).then(|| text.strip_suffix('\r').unwrap_or(text)),
        })
    }
}
