//! Finds in the source what a fault only knows by its place: which piece of code
//! held each value, where a value that should not be null came from, and how the
//! line could be written instead.
//!
//! None of this happens until a fault is about to be shown, so a program that has
//! none pays nothing for it. The source is read again, and what cannot be told for
//! certain is left out.

use crate::fault::{Clue, Fault, Label, Origin, Part};
use crate::names::{Names, Symbol};
use crate::parser;
use crate::source::{Position, SourceId, Sources, Span};
use crate::tree::{
    BinaryOp, Block, ExprId, ExprKind, Function, ModuleName, Name, Place, Stmt, Target, Tree,
};

/// The longest a piece of code is when a sentence quotes it.
const QUOTED: usize = 30;

/// Works a fault's clues into what a report shows.
pub(crate) fn explain(fault: &mut Fault, sources: &Sources) {
    if let Some(cause) = &mut fault.cause {
        explain(cause, sources);
    }
    let clues = std::mem::take(&mut fault.clues);
    if clues.contains(&Clue::Depth) {
        name_the_calls(fault);
    }
    let Some(position) = fault.position else { return };
    if clues.is_empty() || clues.contains(&Clue::Depth) {
        return;
    }
    let Some(program) = Program::read(sources, position.source) else { return };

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
            Clue::Depth => {}
        }
    }
    // Two values are only worth pointing out if the code does not say them itself.
    if !values.iter().all(|held| program.is_literal(held.code)) {
        fault.fix = fault.fix.take().or_else(|| program.template(position.span, &values));
        if fault.fix.is_some() {
            fault.help = Some("put it in a template".into());
        }
        for held in &values {
            let place = Position { source: position.source, span: held.code.span };
            let (what, value) = (held.kind.to_string(), held.text.to_string());
            fault.labels.push(Label { position: place, what, value });
        }
    }
    let Some((index, null)) = values.iter().enumerate().find(|(_, held)| held.kind == "null")
    else {
        return;
    };
    fault.origin = program.origin(null.code, fault);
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
struct Held<'a> {
    part: Part,
    code: Code,
    kind: &'a str,
    text: &'a str,
}

/// What a name was given to.
#[derive(Clone, Copy)]
struct Binding<'a> {
    name: Name,
    /// The code it can be used in.
    scope: Span,
    from: From<'a>,
}

#[derive(Clone, Copy)]
enum From<'a> {
    /// `let` or `const`, with the value if it has one that is a single expression.
    Value(Option<ExprId>),
    /// A parameter of a function, by its place.
    Parameter(&'a Function, usize),
    /// Anything else, about which there is no more to say.
    Other,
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
            self.statements().into_iter().find_map(|statement| match statement {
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
            (
                ExprKind::Binary(_, left, _) | ExprKind::Logical(_, left, _),
                Part::Left | Part::Argument(0),
            ) if here => Some(*left),
            (
                ExprKind::Binary(_, _, right) | ExprKind::Logical(_, _, right),
                Part::Right | Part::Argument(1),
            ) if here => Some(*right),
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
            (ExprKind::Call { callee, arguments }, _) => {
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
                | ExprKind::Map(_)
                | ExprKind::Function(_)
        )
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

    /// Every block there is.
    fn blocks(&self) -> Vec<&Block> {
        let mut blocks = vec![&self.tree.body];
        for expression in &self.tree.expressions {
            match &expression.kind {
                ExprKind::If { branches, otherwise } => {
                    blocks.extend(branches.iter().map(|branch| &branch.1));
                    blocks.extend(otherwise);
                }
                ExprKind::While { body, .. } => blocks.push(body),
                ExprKind::For(parts) => blocks.push(&parts.body),
                ExprKind::ForIn(parts) => blocks.push(&parts.body),
                ExprKind::Try(parts) => blocks.extend([&parts.body, &parts.handler]),
                ExprKind::Switch { cases, .. } => {
                    blocks.extend(cases.iter().map(|case| &case.body));
                }
                _ => {}
            }
        }
        blocks.extend(self.functions().iter().map(|(function, _)| &function.body));
        blocks
    }

    /// Every statement there is.
    fn statements(&self) -> Vec<&Stmt> {
        let steps = self.tree.expressions.iter().filter_map(|expression| match &expression.kind {
            ExprKind::For(parts) => parts.step.as_ref(),
            _ => None,
        });
        self.blocks().into_iter().flat_map(|block| &block.statements).chain(steps).collect()
    }

    /// Every function and method there is, and where its parameters can be used.
    fn functions(&self) -> Vec<(&Function, Span)> {
        let mut functions = Vec::new();
        for expression in &self.tree.expressions {
            let members = match &expression.kind {
                ExprKind::Function(function) => {
                    functions.push((&**function, expression.whole));
                    continue;
                }
                ExprKind::Class(class) => &class.members,
                ExprKind::Trait(declared) => &declared.members,
                ExprKind::Interface(declared) => &declared.members,
                ExprKind::Enum(declared) => &declared.members,
                _ => continue,
            };
            for member in members {
                if let Some(function) = member.function() {
                    let start = function.name.map_or(function.body.span.start, |n| n.span.start);
                    functions.push((function, Span { start, end: function.body.span.end }));
                }
            }
        }
        functions
    }

    fn bindings(&self) -> Vec<Binding<'_>> {
        let blocks = self.blocks();
        let mut bindings = Vec::new();
        for block in &blocks {
            let mut bind =
                |name: Name, from| bindings.push(Binding { name, scope: block.span, from });
            for statement in &block.statements {
                let Stmt::Declare { target, value, .. } = statement else { continue };
                match target {
                    Target::Place(Place::Name(name)) => bind(*name, From::Value(*value)),
                    _ => target.names().into_iter().for_each(|name| bind(name, From::Other)),
                }
            }
        }
        for (function, scope) in self.functions() {
            for (index, parameter) in function.parameters.iter().enumerate() {
                if parameter.pattern.is_some() {
                    let names = parameter.names().into_iter();
                    bindings.extend(names.map(|name| Binding { name, scope, from: From::Other }));
                    continue;
                }
                let from = From::Parameter(function, index);
                bindings.push(Binding { name: parameter.name, scope, from });
            }
        }
        // What the rest declare is known in the block around them.
        for expression in &self.tree.expressions {
            let around = || {
                let around = blocks.iter().filter(|b| contains(b.span, expression.whole));
                around.map(|block| block.span).min_by_key(|span| span.end - span.start)
            };
            let mut bind = |name: Name, scope: Option<Span>| {
                let scope = scope.unwrap_or(self.tree.body.span);
                bindings.push(Binding { name, scope, from: From::Other });
            };
            match &expression.kind {
                ExprKind::Function(function) => {
                    if let Some(name) = function.name {
                        bind(name, around());
                    }
                }
                ExprKind::Class(class) => bind(class.name, around()),
                ExprKind::Trait(declared) => bind(declared.name, around()),
                ExprKind::Interface(declared) => bind(declared.name, around()),
                ExprKind::Enum(declared) => bind(declared.name, around()),
                ExprKind::For(parts) => {
                    if let Some((name, _)) = parts.start {
                        bind(name, Some(expression.whole));
                    }
                }
                ExprKind::ForIn(parts) => {
                    let value = parts.pattern.as_ref();
                    let value = value.map_or_else(|| vec![parts.value], Target::names);
                    let names = parts.key.into_iter().chain(value);
                    names.for_each(|name| bind(name, Some(expression.whole)));
                }
                ExprKind::Try(parts) => {
                    if let Some(name) = parts.error {
                        bind(name, Some(parts.handler.span));
                    }
                }
                ExprKind::Import(import) => {
                    let scope = around();
                    import.names.iter().for_each(|(_, name)| bind(*name, scope));
                    match import.module {
                        ModuleName::Given(name) => bind(name, scope),
                        ModuleName::FromPath(symbol) => {
                            bind(Name { symbol, span: import.path_span }, scope);
                        }
                        ModuleName::Unbound => {}
                    }
                }
                _ => {}
            }
        }
        bindings
    }

    /// What a name used at a place stands for: of everything it was given to, the
    /// one with the least code around it.
    fn find<'b>(bindings: &'b [Binding<'b>], name: Symbol, at: Span) -> Option<&'b Binding<'b>> {
        let known = bindings.iter().filter(|b| b.name.symbol == name && contains(b.scope, at));
        known.min_by_key(|binding| binding.scope.end - binding.scope.start)
    }

    /// Where a name that can be used at a place was declared.
    fn declared(&self, name: &str, at: Position) -> Option<Position> {
        let bindings = self.bindings();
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
        let bindings = self.bindings();
        let written = code.span.of(self.text);
        let name = bindings.iter().find(|b| self.names.text(b.name.symbol) == written)?;
        let name = name.name.symbol;
        let binding = Self::find(&bindings, name, code.span)?;
        let is_changed = |changed: Name| {
            changed.symbol == name
                && Self::find(&bindings, name, changed.span)
                    .is_some_and(|found| found.name.span == binding.name.span)
        };
        if self.changed().into_iter().any(is_changed) {
            return None;
        }
        let name = self.names.text(name).to_string();
        let label = |span: Span, what: String| Label {
            position: self.position(span),
            what,
            value: String::new(),
        };
        match binding.from {
            From::Value(Some(value)) if matches!(self.tree[value].kind, ExprKind::Null) => {
                let label = label(binding.name.span, String::new());
                Some(Origin { name, what: "was made null", label })
            }
            From::Value(Some(value)) => {
                let label = label(self.tree[value].whole, self.why_null(value));
                Some(Origin { name, what: "got its value", label })
            }
            From::Value(None) => {
                let label = label(binding.name.span, "without a value".into());
                Some(Origin { name, what: "was made", label })
            }
            From::Parameter(function, index) if function.parameters[index].default.is_none() => {
                // The call has to be the one that is still going on.
                let inside =
                    self.functions().into_iter().filter(|(_, scope)| contains(*scope, code.span));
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

    /// The names that something after their declaration changes.
    fn changed(&self) -> Vec<Name> {
        let mut changed = Vec::new();
        for statement in self.statements() {
            match statement {
                Stmt::Compound { target: Place::Name(name), .. } => changed.push(*name),
                Stmt::Assign { target, .. } => changed.extend(target.names()),
                _ => {}
            }
        }
        for expression in &self.tree.expressions {
            if let ExprKind::Step { target: Place::Name(name), .. } = expression.kind {
                changed.push(name);
            }
        }
        // Text that is run can change whatever it likes.
        if self.tree.expressions.iter().any(|expression| {
            matches!(expression.kind, ExprKind::Method { name, .. } | ExprKind::Property { name, .. }
                if self.names.text(name.symbol) == "execute")
        }) {
            changed.extend(self.bindings().iter().map(|binding| binding.name));
        }
        changed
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
                let is_own = self.functions().iter().any(is_own);
                if is_own { "null".into() } else { reason.into() }
            }
            ExprKind::Index { .. } => "null when there is nothing there".into(),
            _ => "null".into(),
        }
    }
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}
