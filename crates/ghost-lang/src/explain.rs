//! Finds in the source what a fault only knows by its place: which piece of code
//! held each value, where a value that should not be null came from, and how the
//! line could be written instead.
//!
//! None of this happens until a fault is about to be shown, so a program that has
//! none pays nothing for it. The source is read again, and what cannot be told for
//! certain is left out.

use crate::bindings::{Binding, From, contains};
use crate::fault::{Clue, Differences, Fault, Label, Origin, Part};
use crate::names::{Names, Symbol};
use crate::parser;
use crate::source::{Position, SourceId, Sources, Span};
use crate::tree::{BinaryOp, ExprId, ExprKind, Function, Name, Place, Stmt, Target, Tree};

/// The longest a piece of code is when a sentence quotes it.
const QUOTED: usize = 30;

/// The same for code that a program asserts, which is what its report is about.
const ASSERTED: usize = 60;

/// What to do about a promise where its value was meant.
pub(crate) const AWAIT_HELP: &str = "write `await` before it to get what it comes to";

/// Works a fault's clues into what a report shows.
pub(crate) fn explain(fault: &mut Fault, sources: &Sources) {
    explain_with(fault, sources, &mut None);
}

/// The same for several, which are often in one file.
pub(crate) fn explain_all(faults: &mut [Fault], sources: &Sources) {
    let mut last = None;
    for fault in faults {
        explain_with(fault, sources, &mut last);
    }
}

/// Needs the program a fault is in, which can be the `last` one.
fn explain_with<'a>(fault: &mut Fault, sources: &'a Sources, last: &mut Option<Program<'a>>) {
    if let Some(cause) = &mut fault.cause {
        explain_with(cause, sources, last);
    }
    let clues = std::mem::take(&mut fault.clues);
    if clues.iter().any(|clue| matches!(clue, Clue::Value(_, kind, _) if kind == "promise")) {
        fault.help = Some(AWAIT_HELP.into());
        fault.fix = None;
    }
    if clues.contains(&Clue::Depth) {
        name_the_calls(fault);
    }
    let Some(position) = fault.position else { return };
    if clues.is_empty() || clues.contains(&Clue::Depth) {
        return;
    }
    if last.as_ref().is_none_or(|last| last.source != position.source) {
        *last = Program::read(sources, position.source);
    }
    let Some(program) = last else { return };

    let mut values = Vec::new();
    let mut so = None;
    for clue in &clues {
        match clue {
            Clue::Value(part, kind, text) => {
                if let Some(code) = program.part(position.span, *part) {
                    values.push(Held { part: *part, code, kind, text });
                }
            }
            Clue::Meant(name) => fault.meant = program.declared(name, position),
            Clue::Declared => fault.origin = program.declaration(position),
            Clue::So(consequence) => so = Some(consequence),
            Clue::Compared(_) | Clue::Asserted(_) | Clue::Depth => {}
        }
    }
    let asserted = clues.iter().find_map(|clue| match clue {
        Clue::Compared(wanted) => Some(program.compared(position.span, &values, *wanted, fault)),
        Clue::Asserted(wanted) => Some(program.asserted(&values, *wanted)),
        _ => None,
    });
    if let Some(message) = asserted {
        fault.message = message;
        values.retain(|held| !program.is_literal(held.code));
    }
    let is_asserted = clues.iter().any(|clue| matches!(clue, Clue::Asserted(_)));
    // `new Enemy()` says well enough what it is.
    values.retain(|held| !program.is_made(held.code));
    // Two values are only worth pointing out if the code does not say them itself.
    if !values.iter().all(|held| program.is_literal(held.code)) {
        fault.fix = fault.fix.take().or_else(|| program.template(position.span, &values));
        if fault.fix.is_some() {
            fault.help = Some("put it in a template".into());
        }
        // What was asserted by itself is in the message.
        for held in values.iter().filter(|held| !is_asserted || held.part == Part::Object) {
            let place = Position { source: position.source, span: held.code.span };
            let (what, value) = (held.kind.to_string(), held.text.to_string());
            fault.labels.push(Label { position: place, what, value });
        }
    }
    let Some((index, null)) = values.iter().enumerate().find(|(_, held)| held.kind == "null")
    else {
        return;
    };
    fault.origin = program.origin(null.code, fault).or(fault.origin.take());
    let written = null.code.span.of(program.text);
    if let (Some(consequence), true) = (so, is_path(written) && written != "null") {
        fault.message = format!("`{written}` is null, so {consequence}");
        // What reads something can also go without.
        let rest = match consequence.as_str() {
            "there is nothing to look up in it" => Some("[…]"),
            "it can't be called" => Some("(…)"),
            other => other.strip_prefix("it has no `").and_then(|rest| rest.strip_suffix('`')),
        };
        let or = rest.map(|rest| format!(", or write `{written}?.{rest}`")).unwrap_or_default();
        fault.help = Some(format!("check it first, as in `if ({written} != null) {{ … }}`{or}"));
        if let Some(label) = fault.labels.get_mut(index) {
            label.what.clear();
        }
    }
}

/// Says which calls never end, if they were seen to repeat.
fn name_the_calls(fault: &mut Fault) {
    let Some((end, repeats)) =
        fault.trace.iter().enumerate().find_map(|(at, frame)| Some((at, frame.repeats?)))
    else {
        return;
    };
    let mut names: Vec<&str> = Vec::new();
    for frame in &fault.trace[end + 1 - repeats.calls..=end] {
        let Some(name) = &frame.name else { return };
        if !names.contains(&&**name) {
            names.push(name);
        }
    }
    fault.message = match names[..] {
        [name] => format!("`{name}` never stops calling itself"),
        [first, second] => format!("`{first}` and `{second}` never stop calling each other"),
        [first, second, third] => {
            format!("`{first}`, `{second}` and `{third}` never stop calling each other")
        }
        _ => return,
    };
}

/// Whether some code is only names and dots.
fn is_path(code: &str) -> bool {
    code.chars().count() <= QUOTED
        && code.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '?'))
}

/// A piece of code, which most of the time is an expression.
#[derive(Clone, Copy)]
struct Code {
    span: Span,
    id: Option<ExprId>,
}

/// A value, and the code it came from.
#[derive(Clone, Copy)]
struct Held<'a> {
    part: Part,
    code: Code,
    kind: &'a str,
    text: &'a str,
}

impl Held<'_> {
    /// The value as a sentence says it.
    fn said(&self) -> String {
        match (self.kind, self.text) {
            ("null", _) => "null".into(),
            ("instance", class) => format!("an instance of `{class}`"),
            ("case", case) => format!("`{case}`"),
            (kind @ ("class" | "trait" | "interface" | "enum" | "module"), name) => {
                format!("the {kind} `{name}`")
            }
            (kind, "") => format!("a {kind}"),
            (_, text) => text.into(),
        }
    }
}

struct Program<'a> {
    sources: &'a Sources,
    source: SourceId,
    text: &'a str,
    names: Names,
    tree: Tree,
}

impl<'a> Program<'a> {
    fn read(sources: &'a Sources, source: SourceId) -> Option<Program<'a>> {
        let mut names = Names::default();
        let tree = parser::parse(sources, source, &mut names).ok()?;
        Some(Program { sources, source, text: sources.text(source), names, tree })
    }

    fn ids(&self) -> impl Iterator<Item = ExprId> {
        (0..self.tree.expressions.len() as u32).map(ExprId)
    }

    fn position(&self, span: Span) -> Position {
        Position { source: self.source, span }
    }

    /// The code that held a value, of what a report at a place is about.
    fn part(&self, at: Span, part: Part) -> Option<Code> {
        let whole = |id: ExprId| Code { span: self.tree[id].whole, id: Some(id) };
        if let Some(id) = self.ids().find_map(|id| self.part_of(id, at, part)) {
            return Some(whole(id));
        }
        // What is asserted is pointed at as a whole.
        let is_whole = |id: &ExprId| self.tree[*id].whole == at;
        if matches!(part, Part::Operand | Part::Object)
            && self.tree.statements().iter().any(|statement| {
                matches!(statement, Stmt::Assert(id) if contains(self.tree[*id].whole, at))
            })
            && let Some(id) = self.ids().filter(is_whole).last()
        {
            return match self.tree[id].kind {
                ExprKind::Method { object, .. } if part == Part::Object => Some(whole(object)),
                _ => (part == Part::Operand).then(|| whole(id)),
            };
        }
        // What is read and changed at once is no expression of its own, and ends
        // where the operator begins.
        let changed = |place: &Place| {
            let start = match *place {
                Place::Name(name) => name.span.start,
                Place::Property { object, .. } | Place::Index { object, .. } => {
                    self.tree[object].whole.start
                }
            };
            let written = Span { start, end: at.start }.of(self.text).trim_end();
            Code { span: Span { start, end: start + written.len() as u32 }, id: None }
        };
        let steps = self.tree.expressions.iter().find_map(|expression| match &expression.kind {
            ExprKind::Step { target, .. } if expression.span == at && part == Part::Operand => {
                Some(changed(target))
            }
            _ => None,
        });
        steps.or_else(|| {
            self.tree.statements().into_iter().find_map(|statement| match statement {
                Stmt::Compound { target, value, span, .. } if *span == at => match part {
                    Part::Left | Part::Argument(0) => Some(changed(target)),
                    Part::Right | Part::Argument(1) => Some(whole(*value)),
                    _ => None,
                },
                Stmt::Declare {
                    target: Target::List { span, .. } | Target::Map { span, .. },
                    value: Some(value),
                    ..
                }
                | Stmt::Assign {
                    target: Target::List { span, .. } | Target::Map { span, .. },
                    value,
                    ..
                } if *span == at && part == Part::Operand => Some(whole(*value)),
                Stmt::Assign { target: Target::Place(place), value, .. }
                    if part == Part::Assigned =>
                {
                    self.part_of_place(place, at, Part::Object).map(|_| whole(*value))
                }
                Stmt::Assign { target: Target::Place(place), .. }
                | Stmt::Compound { target: place, .. } => {
                    self.part_of_place(place, at, part).map(whole)
                }
                _ => None,
            })
        })
    }

    fn part_of(&self, id: ExprId, at: Span, part: Part) -> Option<ExprId> {
        let here = self.tree[id].span == at;
        let argument = |arguments: &[ExprId]| {
            let Part::Argument(index) = part else { return None };
            // What came out of a spread list could be any of them.
            let is_spread = |id: &ExprId| matches!(self.tree[*id].kind, ExprKind::Spread(_));
            let before = arguments.get(..=index)?;
            (!before.iter().any(is_spread)).then(|| before[index])
        };
        match (&self.tree[id].kind, part) {
            (ExprKind::Binary(_, left, _), Part::Left | Part::Argument(0)) if here => Some(*left),
            (ExprKind::Binary(_, _, right), Part::Right | Part::Argument(1)) if here => {
                Some(*right)
            }
            (ExprKind::Unary(_, inner) | ExprKind::Spread(inner), Part::Operand) if here => {
                Some(*inner)
            }
            (ExprKind::ForIn(parts), Part::Operand) => {
                let items = &self.tree[parts.items];
                (here || items.span == at).then_some(parts.items)
            }
            (ExprKind::Property { object, name }, Part::Object) => {
                (here || name.span == at).then_some(*object)
            }
            (ExprKind::Index { object, .. }, Part::Object) if here => Some(*object),
            (ExprKind::Index { index, .. }, Part::Index) if here => Some(*index),
            (ExprKind::Method { object, name, arguments }, _) if name.span == at => match part {
                Part::Object => Some(*object),
                _ => argument(arguments),
            },
            (ExprKind::Call { callee, arguments, .. }, _) => {
                let called = &self.tree[*callee];
                let is_at = match called.kind {
                    ExprKind::Name(_) => called.span == at,
                    ExprKind::Property { name, .. } => name.span == at,
                    _ => here,
                };
                match part {
                    _ if !is_at => None,
                    Part::Callee => Some(*callee),
                    _ => argument(arguments),
                }
            }
            (ExprKind::New { class, .. }, Part::Callee) if here => Some(*class),
            (ExprKind::New { arguments, .. }, Part::Argument(_)) if here => argument(arguments),
            (ExprKind::Step { target, .. }, _) => self.part_of_place(target, at, part),
            _ => None,
        }
    }

    fn part_of_place(&self, place: &Place, at: Span, part: Part) -> Option<ExprId> {
        match *place {
            Place::Property { object, name, span } if span == at || name.span == at => {
                (part == Part::Object).then_some(object)
            }
            Place::Index { object, index, span } if span == at => match part {
                Part::Object => Some(object),
                Part::Index => Some(index),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether some code says its own value.
    fn is_literal(&self, code: Code) -> bool {
        let Some(id) = code.id else { return false };
        matches!(
            self.tree[id].kind,
            ExprKind::Null
                | ExprKind::Bool(_)
                | ExprKind::Integer(_)
                | ExprKind::Decimal(_)
                | ExprKind::String(_)
                | ExprKind::Template { .. }
                | ExprKind::List(_)
                | ExprKind::Children { .. }
                | ExprKind::Map(_)
                | ExprKind::Function(_)
        )
    }

    /// Whether some code makes an instance of a class with a name.
    fn is_made(&self, code: Code) -> bool {
        let Some(ExprKind::New { class, .. }) = code.id.map(|id| &self.tree[id].kind) else {
            return false;
        };
        matches!(self.tree[*class].kind, ExprKind::Name(_))
    }

    // Assertions

    /// Some code as a sentence quotes it, unless it is too long for that.
    fn quoted(&self, code: Code) -> Option<String> {
        let written = code.span.of(self.text);
        let is_short = written.chars().count() <= ASSERTED && !written.contains(['\n', '`']);
        is_short.then(|| format!("`{written}`"))
    }

    /// What is wrong with two values that a program asserts something about.
    fn compared(&self, at: Span, values: &[Held], wanted: bool, fault: &mut Fault) -> String {
        let differences = std::mem::take(&mut fault.differences);
        let mut held = [Part::Left, Part::Right]
            .map(|part| values.iter().find(|held| held.part == part).copied());
        let is_here = |id: &ExprId| self.tree[*id].span == at;
        let comparison = self.ids().filter(is_here).find_map(|id| match self.tree[id].kind {
            ExprKind::Binary(operator, left, right) => {
                let (left, right) = (self.tree[left].whole, self.tree[right].whole);
                Some((operator, Span { start: left.start, end: right.end }))
            }
            _ => None,
        });
        let (Some((operator, whole)), [Some(left), Some(right)]) = (comparison, held) else {
            return fault.message.clone();
        };
        let mut differences = differences;
        // `3 == score` is about the score, too.
        let is_equality = matches!(operator, BinaryOp::Equal | BinaryOp::NotEqual);
        if is_equality && self.is_literal(left.code) && !self.is_literal(right.code) {
            held.reverse();
            for difference in &mut differences.shown {
                std::mem::swap(&mut difference.is, &mut difference.should);
            }
        }
        let [Some(left), Some(right)] = held else { unreachable!("both are there") };
        let name = self.quoted(left.code).unwrap_or_else(|| "what was asserted".into());
        let (is, other) = (left.said(), right.said());
        let whole = self.quoted(Code { span: whole, id: None });
        let whole = whole.unwrap_or_else(|| "what was asserted".into());
        match operator {
            _ if wanted && self.is_literal(left.code) => format!("{whole} is false"),
            BinaryOp::Equal if wanted && is == "NaN" => {
                format!("{name} is NaN, which is not equal to anything")
            }
            // Which ones they are is of no use if they look the same.
            BinaryOp::Equal if wanted && differences.count == 0 && is == other => {
                let other = self.quoted(right.code).unwrap_or_else(|| "the other side".into());
                format!("{name} and {other} are not the same one")
            }
            BinaryOp::Equal if wanted => self.different(left, &is, &other, differences, fault),
            BinaryOp::NotEqual if wanted => format!("{name} is {is}, which it should not be"),
            BinaryOp::Less if wanted => format!("{name} is {is}, which is not less than {other}"),
            BinaryOp::LessEqual if wanted => format!("{name} is {is}, which is more than {other}"),
            BinaryOp::Greater if wanted => {
                format!("{name} is {is}, which is not more than {other}")
            }
            BinaryOp::GreaterEqual if wanted => {
                format!("{name} is {is}, which is less than {other}")
            }
            _ if wanted => format!("{whole} is false"),
            _ => format!("{whole} is true, which it should not be"),
        }
    }

    /// What is wrong with something that should have been equal to something else.
    fn different(
        &self,
        left: Held,
        is: &str,
        other: &str,
        mut differences: Differences,
        fault: &mut Fault,
    ) -> String {
        let name = self.quoted(left.code);
        // `[2].health` of a list that has no name of its own is still found by that.
        let path = left.code.span.of(self.text);
        let path = if is_path(path) { path } else { "" };
        let is_inside = |place: &str, line: Option<usize>| !place.is_empty() || line.is_some();
        for difference in &mut differences.shown {
            if is_inside(&difference.path, difference.line) {
                difference.path = format!("{path}{}", difference.path);
            }
        }
        let owner =
            if path.is_empty() { name.as_ref().map(|name| format!("in {name}, ")) } else { None };
        match &differences.shown[..] {
            [only] if differences.count == 1 => {
                if is_inside(&only.path, only.line) {
                    let is_line = only.line.is_some() && only.path.is_empty();
                    let owner = owner.filter(|_| !is_line || name.is_some()).unwrap_or_default();
                    return format!("{owner}{} {}", only.place(), only.said());
                }
                format!("{} {}", name.unwrap_or_else(|| "what was asserted".into()), only.said())
            }
            [] => {
                let name = name.unwrap_or_else(|| "what was asserted".into());
                format!("{name} is {is}, not {other}")
            }
            _ => {
                let count = differences.count;
                fault.differences = differences;
                let name = name.unwrap_or_else(|| "what was asserted".into());
                format!("{name} is not as it should be in {count} places")
            }
        }
    }

    /// What is wrong with a single value that a program asserts.
    fn asserted(&self, values: &[Held], wanted: bool) -> String {
        let Some(value) = values.iter().find(|held| held.part == Part::Operand) else {
            return "an assertion does not hold".into();
        };
        if self.is_literal(value.code) {
            return "the program got to an assertion that never holds".into();
        }
        let name = self.quoted(value.code).unwrap_or_else(|| "what was asserted".into());
        let after = if wanted { "" } else { ", which it should not be" };
        format!("{name} is {}{after}", value.said())
    }

    /// The line that adds up a string and something else, with a template instead.
    fn template(&self, at: Span, values: &[Held]) -> Option<String> {
        let [Held { part: Part::Left, code: left, kind: a, .. }, Held { code: right, kind: b, .. }] =
            values
        else {
            return None;
        };
        let plain = |kind: &str| matches!(kind, "string" | "number" | "boolean" | "date");
        if !(plain(a) && plain(b) && (*a == "string" || *b == "string")) {
            return None;
        }
        let sum = |id: &ExprId| matches!(self.tree[*id].kind, ExprKind::Binary(BinaryOp::Add, ..));
        let Some(mut whole) = self.ids().find(|id| sum(id) && self.tree[*id].span == at) else {
            // `text += number`
            let made =
                self.in_template(right.id.filter(|_| at.of(self.text) == "+=" && *a == "string")?);
            return self.replaced(right.span, &format!("`{made}`"));
        };
        let mut parts = vec![left.id?, right.id?];
        // What is added after it goes into the same template.
        while let Some((outer, right)) = self.ids().find_map(|id| match self.tree[id].kind {
            ExprKind::Binary(BinaryOp::Add, first, right) if first == whole => Some((id, right)),
            _ => None,
        }) {
            // Between brackets it may have been meant to end here.
            whole = outer;
            parts.push(right);
        }

        let made: String = parts.iter().map(|part| self.in_template(*part)).collect();
        self.replaced(self.tree[whole].whole, &format!("`{made}`"))
    }

    /// The line some code is on, with other code in its place.
    fn replaced(&self, span: Span, with: &str) -> Option<String> {
        let number = self.sources.locate(self.position(span))?.line;
        let (start, line) = self.sources.line(self.source, number)?;
        let (from, to) = (span.start as usize - start, span.end as usize - start);
        let line = [line.get(..from)?, with, line.get(to..)?].concat();
        Some(line.trim().to_string())
    }

    /// An expression as a piece of a template.
    fn in_template(&self, id: ExprId) -> String {
        let written = self.tree[id].whole.of(self.text);
        match self.tree[id].kind {
            ExprKind::String(_) => {
                let inside = written.get(1..written.len() - 1).unwrap_or_default();
                if !inside.contains(['\\', '`', '$']) {
                    return inside.to_string();
                }
            }
            ExprKind::Template { .. } => return written[1..written.len() - 1].to_string(),
            _ => {}
        }
        format!("${{{written}}}")
    }

    // Where names get their values

    /// What a name used at a place stands for: of everything it was given to, the
    /// one with the least code around it.
    fn find<'b>(bindings: &'b [Binding<'b>], name: Symbol, at: Span) -> Option<&'b Binding<'b>> {
        let known = bindings.iter().filter(|b| b.name.symbol == name && contains(b.scope, at));
        known.min_by_key(|binding| binding.scope.end - binding.scope.start)
    }

    /// Where a name that can be used at a place was declared.
    fn declared(&self, name: &str, at: Position) -> Option<Position> {
        let bindings = self.tree.bindings();
        let is_meant = |b: &&Binding| self.names.text(b.name.symbol) == name;
        let symbol = bindings.iter().find(is_meant)?.name.symbol;
        Some(self.position(Self::find(&bindings, symbol, at.span)?.name.span))
    }

    /// The declaration of the name that is at a place.
    fn declaration(&self, at: Position) -> Option<Origin> {
        let name = at.span.of(self.text);
        let position = self.declared(name, at)?;
        let label = Label { position, what: String::new(), value: String::new() };
        (position != at).then(|| Origin { name: name.into(), what: "is declared", label })
    }

    /// Where some code that turned out to be null got that from, if there is only
    /// one place it could have been.
    fn origin(&self, code: Code, fault: &Fault) -> Option<Origin> {
        let bindings = self.tree.bindings();
        let written = code.span.of(self.text);
        let name = bindings.iter().find(|b| self.names.text(b.name.symbol) == written)?;
        let name = name.name.symbol;
        let binding = Self::find(&bindings, name, code.span)?;
        let is_changed = |changed: Name| {
            changed.symbol == name
                && Self::find(&bindings, name, changed.span)
                    .is_some_and(|found| found.name.span == binding.name.span)
        };
        if self.tree.changed().into_iter().any(is_changed) {
            return None;
        }
        let name = self.names.text(name).to_string();
        let label = |span: Span, what: String| Label {
            position: self.position(span),
            what,
            value: String::new(),
        };
        match binding.from {
            From::Value(Some(value), _) if matches!(self.tree[value].kind, ExprKind::Null) => {
                let label = label(binding.name.span, String::new());
                Some(Origin { name, what: "was made null", label })
            }
            From::Value(Some(value), _) => {
                let label = label(self.tree[value].whole, self.why_null(value));
                Some(Origin { name, what: "got its value", label })
            }
            // A loop gives its variable a value, and only its type says so here.
            From::Value(None, _) if !self.is_of_loop(binding.name) => {
                let label = label(binding.name.span, "without a value".into());
                Some(Origin { name, what: "was made", label })
            }
            From::Parameter(function, index) if function.parameters[index].default.is_none() => {
                // The call has to be the one that is still going on.
                let inside = self
                    .tree
                    .functions()
                    .into_iter()
                    .filter(|(_, scope)| contains(*scope, code.span));
                let nearest = inside.min_by_key(|(_, scope)| scope.end - scope.start)?;
                if !std::ptr::eq(nearest.0, function) {
                    return None;
                }
                let call = fault.trace.first()?.position?;
                let called = self.names.text(function.name?.symbol);
                let caller = Program::read(self.sources, call.source)?;
                let label = caller.argument(call.span, called, index)?;
                Some(Origin { name, what: "was passed in", label })
            }
            _ => None,
        }
    }

    /// Whether a name is what a loop calls each value it is at.
    fn is_of_loop(&self, name: Name) -> bool {
        self.tree.expressions.iter().any(|expression| match &expression.kind {
            ExprKind::ForIn(parts) => {
                let mut names = parts.key.iter().chain([&parts.value]);
                names.any(|own| own.span == name.span)
            }
            _ => false,
        })
    }

    /// What a call at a place gives as an argument.
    fn argument(&self, at: Span, called: &str, index: usize) -> Option<Label> {
        let is_new = |id: &ExprId| {
            self.tree[*id].span == at && matches!(self.tree[*id].kind, ExprKind::New { .. })
        };
        let given = if called == "constructor" {
            let id = self.ids().find(is_new)?;
            let ExprKind::New { arguments, .. } = &self.tree[id].kind else { return None };
            *arguments.get(index)?
        } else if at.of(self.text) == called {
            self.part(at, Part::Argument(index))?.id?
        } else {
            return None;
        };
        let position = self.position(self.tree[given].whole);
        Some(Label { position, what: self.why_null(given), value: String::new() })
    }

    /// What makes some code null, as far as it is known.
    fn why_null(&self, id: ExprId) -> String {
        match self.tree[id].kind {
            ExprKind::Method { name, .. } => {
                let name = self.names.text(name.symbol);
                let reason = match name {
                    "find" => "null when nothing matches",
                    "first" | "last" | "pop" | "shift" => "null when the list is empty",
                    _ => return "null".into(),
                };
                // The program may have a method of its own with that name.
                let is_own = |(function, _): &(&Function, Span)| {
                    function.name.is_some_and(|own| self.names.text(own.symbol) == name)
                };
                let is_own = self.tree.functions().iter().any(is_own);
                if is_own { "null".into() } else { reason.into() }
            }
            ExprKind::Index { .. } => "null when there is nothing there".into(),
            _ => "null".into(),
        }
    }
}
