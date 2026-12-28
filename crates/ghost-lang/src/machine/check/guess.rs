//! What something probably is, for whoever is writing a program. `ghost check` never asks.
//!
//! A value is followed back to where it comes from: through variables and fields to what is put in
//! them, through parameters to what calls give, through lists to what is added to them. That can
//! lead to several things. How the value is used decides between them: what has a `play()` that is
//! called is no string. If it leads nowhere, how it is used is all there is to go by.

use super::{Body, Code, Declared, Known};
use crate::bindings::{Binding, From, contains};
use crate::class::Class;
use crate::host::HostClass;
use crate::machine::Machine;
use crate::names::Symbol;
use crate::source::{Position, Span};
use crate::tree::{
    BinaryOp, ExprId, ExprKind, Function, LogicalOp, MapKey, Member, MemberKind, Name, Place, Stmt,
    Target, Tree, Type, TypePart, UnaryOp,
};
use crate::value::{Gc, Member as ModuleMember, Module, Native, Value};
use std::collections::HashMap;

/// How many things are tried in all for one question.
pub(super) const FUEL: u32 = 12_000;
/// How many things that something could be are compared.
const MOST_TRIED: usize = 12;

/// The methods that put their last argument in a list.
const ADDING: &[&str] = &["push", "unshift", "insertAt"];
/// Those that answer one of its elements.
const TAKING: &[&str] =
    &["first", "last", "pop", "shift", "find", "removeAt", "min", "max", "minBy", "maxBy"];
/// Those that answer a list of the same ones.
const KEEPING: &[&str] = &[
    "filter", "sort", "sortBy", "reverse", "slice", "take", "drop", "tail", "unique", "each",
    "concat",
];
/// Those that give each element to a function.
const GIVING: &[&str] = &[
    "map",
    "filter",
    "find",
    "findIndex",
    "count",
    "some",
    "every",
    "each",
    "flatMap",
    "partition",
    "groupBy",
    "sortBy",
    "minBy",
    "maxBy",
];

/// A value that is put somewhere.
pub(super) struct Put {
    /// What it is put in, if it is not a variable.
    pub object: Option<ExprId>,
    pub name: Name,
    pub value: ExprId,
}

/// Where the value of a name comes from that is not simply declared with one.
enum Origin<'a> {
    /// It is in this one, at the end of these steps.
    Within(ExprId, Vec<Step>),
    /// It is in what is given to a function.
    Given(&'a Function, usize, Step),
    /// It is the key that a loop is at.
    Key(ExprId),
    Error,
}

/// Where a function without a name is.
#[derive(Clone, Copy)]
enum Home {
    /// Among the arguments of a call.
    Argument(ExprId, usize),
    /// In a variable, whose name begins there.
    Variable(Name),
    /// In a map.
    Entry(ExprId),
}

/// What something is that a condition is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum About {
    Name(Symbol),
    /// A field of `this`.
    Own(Symbol),
}

/// What is only of use for guessing.
#[derive(Default)]
pub(super) struct Notes<'a> {
    origins: HashMap<u32, Origin<'a>>,
    /// By where the code of each begins.
    homes: HashMap<u32, Home>,
    /// What is put in a list or under a key: the list, the key if it is known, and the value.
    adds: HashMap<Symbol, Vec<(ExprId, Step, ExprId)>>,
    /// The calls of something with a name, whether it is a function or a method.
    calls: HashMap<Symbol, Vec<ExprId>>,
    news: Vec<ExprId>,
    /// The members that are used of variables and of fields, by their names.
    used: HashMap<(bool, Symbol), Vec<Use>>,
    /// Where something is known to be of a class, because a condition says so.
    sure: Vec<(About, Span, ExprId)>,
}

impl Notes<'_> {
    /// Whether it is known where the value of a name comes from.
    pub fn has(&self, name: Name) -> bool {
        self.origins.contains_key(&name.span.start)
    }
}

struct Use {
    at: Span,
    member: Symbol,
    /// Whether it is a field of `this`.
    is_own: bool,
}

/// A step into a value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// To any of its elements or entries.
    Each,
    At(usize),
    Key(Symbol),
}

/// The steps from a value to what is looked for in it.
#[derive(Clone, Copy)]
struct Way<'w> {
    step: Step,
    then: Option<&'w Way<'w>>,
}

type Steps<'w> = Option<&'w Way<'w>>;

/// Takes what something could be, and answers whether that is enough.
type Take<'t, 'a> = &'t mut dyn FnMut(Known<'a>) -> bool;

/// The members that are used of something.
#[derive(Default)]
struct Wanted {
    /// Of this one.
    own: Vec<Symbol>,
    /// Of others in the file that are called the same, and may well be the same.
    more: Vec<Symbol>,
}

fn is_number(known: Known) -> bool {
    matches!(known, Known::Like(Value::Integer(_) | Value::Decimal(_)))
}

fn bare(tree: &Tree, mut id: ExprId) -> ExprId {
    while let ExprKind::Maybe(inner) | ExprKind::Chain(inner) = tree[id].kind {
        id = inner;
    }
    id
}

impl<'a> Declared<'a> {
    /// What stands in a `?.` or in brackets.
    fn bare(&self, id: ExprId) -> ExprId {
        bare(self.tree, id)
    }

    fn name_of(&self, id: ExprId) -> Option<Symbol> {
        match self.tree[id].kind {
            ExprKind::Name(name) => Some(name),
            _ => None,
        }
    }

    /// Notes what is only of use for guessing.
    pub(super) fn note_values(&mut self, machine: &Machine) {
        let tree = self.tree;
        let mut notes = Notes::default();
        let into = |steps: &[Step], target: &Target| -> Vec<(Name, Vec<Step>)> {
            let with = |step: Step| [steps, &[step]].concat();
            match target {
                Target::Place(_) => Vec::new(),
                Target::List { items, rest, .. } => {
                    let items = items.iter().enumerate();
                    let items = items.map(|(at, item)| (item.name, with(Step::At(at))));
                    items.chain(rest.map(|name| (name, steps.to_vec()))).collect()
                }
                Target::Map { items, rest, .. } => {
                    let items =
                        items.iter().map(|(key, item)| (item.name, with(Step::Key(key.symbol))));
                    items.chain(rest.map(|name| (name, steps.to_vec()))).collect()
                }
            }
        };
        let last_name = |id: ExprId| match tree[bare(tree, id)].kind {
            ExprKind::Name(name) => Some(name),
            ExprKind::Property { name, .. } => Some(name.symbol),
            _ => None,
        };
        for statement in tree.statements() {
            match statement {
                Stmt::Assign { target: Target::Place(place), value, .. } => {
                    let (object, name) = match place {
                        Place::Name(name) => (None, *name),
                        Place::Property { object, name, .. } => (Some(*object), *name),
                        Place::Index { object, index, .. } => {
                            if let Some(name) = last_name(*object) {
                                let step = self.step_of(*index);
                                notes.adds.entry(name).or_default().push((*object, step, *value));
                            }
                            continue;
                        }
                    };
                    self.puts.push(Put { object, name, value: *value });
                }
                Stmt::Return { value: Some(value), .. } => {
                    self.returns.push((tree[*value].whole, *value));
                }
                Stmt::Declare { target, constant, value, .. } => {
                    if *constant {
                        self.constants.extend(target.names().iter().map(|name| name.span.start));
                    }
                    let Some(value) = value else { continue };
                    for (name, steps) in into(&[], target) {
                        notes.origins.insert(name.span.start, Origin::Within(*value, steps));
                    }
                    if let (Target::Place(Place::Name(name)), ExprKind::Function(function)) =
                        (target, &tree[*value].kind)
                    {
                        notes.homes.insert(function.body.span.start, Home::Variable(*name));
                    }
                }
                _ => {}
            }
        }
        for (function, _) in tree.functions() {
            for (index, parameter) in function.parameters.iter().enumerate() {
                let Some(pattern) = &parameter.pattern else { continue };
                for (name, steps) in into(&[], pattern) {
                    if let [step] = steps[..] {
                        notes.origins.insert(name.span.start, Origin::Given(function, index, step));
                    }
                }
            }
        }
        for (number, expression) in tree.expressions.iter().enumerate() {
            let id = ExprId(number as u32);
            let mut among = |arguments: &[ExprId]| {
                for (index, argument) in arguments.iter().enumerate() {
                    if let ExprKind::Function(function) = &tree[*argument].kind {
                        notes.homes.insert(function.body.span.start, Home::Argument(id, index));
                    }
                }
            };
            match &expression.kind {
                ExprKind::Method { arguments, .. }
                | ExprKind::Call { arguments, .. }
                | ExprKind::New { arguments, .. } => among(arguments),
                _ => {}
            }
            match &expression.kind {
                ExprKind::Method { object, name, .. } | ExprKind::Property { object, name } => {
                    let object = self.bare(*object);
                    let (key, is_own) = match tree[object].kind {
                        ExprKind::Name(own) => ((false, own), false),
                        ExprKind::Property { object, name } => {
                            let is_own = matches!(tree[self.bare(object)].kind, ExprKind::This);
                            ((true, name.symbol), is_own)
                        }
                        _ => ((false, Symbol::NULL), false),
                    };
                    let it = Use { at: name.span, member: name.symbol, is_own };
                    notes.used.entry(key).or_default().push(it);
                }
                _ => {}
            }
            match &expression.kind {
                ExprKind::Method { object, name, arguments } => {
                    notes.calls.entry(name.symbol).or_default().push(id);
                    if ADDING.contains(&machine.names.text(name.symbol))
                        && let (Some(list), Some(value)) = (last_name(*object), arguments.last())
                    {
                        let add = (*object, Step::Each, *value);
                        notes.adds.entry(list).or_default().push(add);
                    }
                }
                ExprKind::Call { callee, .. } => {
                    let name = match tree[*callee].kind {
                        ExprKind::Name(name) => name,
                        _ => Symbol::NULL,
                    };
                    notes.calls.entry(name).or_default().push(id);
                }
                ExprKind::New { .. } => notes.news.push(id),
                ExprKind::Map(entries) => {
                    for (_, value) in entries {
                        if let ExprKind::Function(function) = &tree[*value].kind {
                            notes.homes.insert(function.body.span.start, Home::Entry(id));
                        }
                    }
                }
                ExprKind::For(parts) => {
                    if let Some((name, value)) = parts.start {
                        let origin = Origin::Within(value, Vec::new());
                        notes.origins.insert(name.span.start, origin);
                    }
                }
                ExprKind::ForIn(parts) => {
                    let each = [Step::Each];
                    let names = match &parts.pattern {
                        Some(pattern) => into(&each, pattern),
                        None => vec![(parts.value, each.to_vec())],
                    };
                    for (name, steps) in names {
                        notes.origins.insert(name.span.start, Origin::Within(parts.items, steps));
                    }
                    if let Some(key) = parts.key {
                        notes.origins.insert(key.span.start, Origin::Key(parts.items));
                    }
                }
                ExprKind::Try(parts) => {
                    if let Some(name) = parts.error {
                        notes.origins.insert(name.span.start, Origin::Error);
                    }
                }
                ExprKind::If { branches, .. } => {
                    for (condition, body) in branches {
                        self.note_sure(&mut notes, *condition, body.span);
                    }
                }
                ExprKind::While { condition, body } => {
                    self.note_sure(&mut notes, *condition, body.span);
                }
                ExprKind::Ternary { condition, then, .. } => {
                    self.note_sure(&mut notes, *condition, tree[*then].whole);
                }
                ExprKind::Logical(LogicalOp::And, left, right) => {
                    self.note_sure(&mut notes, *left, tree[*right].whole);
                }
                _ => {}
            }
        }
        self.notes = notes;
    }

    /// Notes what a condition says about the code that only runs if it holds.
    fn note_sure(&self, notes: &mut Notes<'a>, condition: ExprId, whole: Span) {
        match self.tree[condition].kind {
            ExprKind::Logical(LogicalOp::And, left, right) => {
                self.note_sure(notes, left, whole);
                self.note_sure(notes, right, whole);
            }
            ExprKind::Binary(BinaryOp::Is, value, class) => {
                if let Some(about) = self.about(value) {
                    notes.sure.push((about, whole, class));
                }
            }
            _ => {}
        }
    }

    fn about(&self, id: ExprId) -> Option<About> {
        match self.tree[self.bare(id)].kind {
            ExprKind::Name(name) => Some(About::Name(name)),
            ExprKind::Property { object, name } => {
                let is_own = matches!(self.tree[object].kind, ExprKind::This);
                is_own.then_some(About::Own(name.symbol))
            }
            _ => None,
        }
    }

    fn step_of(&self, index: ExprId) -> Step {
        match self.tree[index].kind {
            ExprKind::Integer(at) => usize::try_from(at).map_or(Step::Each, Step::At),
            ExprKind::String(key) => Step::Key(key),
            _ => Step::Each,
        }
    }

    /// What an expression probably is, if nothing is sure about it.
    pub(super) fn guess(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        // A name was looked for already.
        if matches!(self.tree[id].kind, ExprKind::Name(_)) {
            return None;
        }
        Guess { code, machine }.guess(code.same(self)?, id, steps)
    }

    /// What a variable probably holds.
    pub(super) fn guess_binding(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        binding: &Binding<'a>,
        steps: usize,
    ) -> Option<Known<'a>> {
        let guess = Guess { code, machine };
        let file = code.same(self)?;
        let wanted = guess.wanted_of(file, binding);
        guess.best(&wanted, |take| guess.binding(file, binding, None, steps, take))
    }

    /// The class that a condition around an expression says it is of.
    pub(super) fn narrowed(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        if self.notes.sure.is_empty() {
            return None;
        }
        let (about, at) = (self.about(id)?, self.tree[id].span);
        let all = self.notes.sure.iter().filter(|it| it.0 == about && contains(it.1, at));
        let nearest = all.min_by_key(|it| it.1.end - it.1.start)?;
        match self.resolve(code, machine, nearest.2, steps.checked_sub(1)?)? {
            Known::Class(class) => Some(Known::Kind(class)),
            Known::Host(class) => {
                Some(class.own.map_or(Known::Object(class), |own| code.like(own)))
            }
            _ => None,
        }
    }

    /// The maps that something could be which are written out.
    pub(super) fn guess_maps(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Vec<Known<'a>> {
        let file = code.same(self);
        file.map(|file| Guess { code, machine }.maps(file, id, steps)).unwrap_or_default()
    }

    /// What a field without a type probably holds.
    pub(super) fn guess_field(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        body: &Body<'a>,
        member: &'a Member,
        steps: usize,
    ) -> Option<Known<'a>> {
        let guess = Guess { code, machine };
        let file = code.same(self)?;
        guess.best(&Wanted::default(), |take| guess.held(file, body, member, None, steps, take))
    }

    /// What a function probably gives back.
    pub(super) fn guess_answer(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        function: &'a Function,
        steps: usize,
    ) -> Option<Known<'a>> {
        let guess = Guess { code, machine };
        let file = code.same(self)?;
        guess.best(&Wanted::default(), |take| guess.answer(file, function, None, steps, take))
    }
}

struct Guess<'c, 'a> {
    code: &'c Code<'a>,
    machine: &'c Machine,
}

impl<'c, 'a> Guess<'c, 'a> {
    // Which of several it is

    /// The best of what something could be: that with the most of what is used of it.
    fn best(&self, wanted: &Wanted, find: impl FnOnce(Take<'_, 'a>) -> bool) -> Option<Known<'a>> {
        // Of a map nobody knows what is in it. One that is written out is better.
        type Score = ([usize; 2], bool);
        let mut best: Option<(Score, Known<'a>)> = None;
        let mut tried: Vec<Known<'a>> = Vec::new();
        let all = [wanted.own.len(), wanted.more.len()];
        find(&mut |known| {
            if tried.iter().any(|it| is_same(*it, known)) {
                return false;
            }
            tried.push(known);
            let has = |names: &[Symbol]| names.iter().filter(|it| self.has(known, **it)).count();
            let is_clear = !matches!(known, Known::Like(Value::Map(_)));
            let score = ([has(&wanted.own), has(&wanted.more)], is_clear);
            if best.is_none_or(|it| it.0 < score) {
                best = Some((score, known));
            }
            score == (all, true) || tried.len() == MOST_TRIED
        });
        // What has nothing of all that is used is something else.
        let first = usize::from(wanted.own.is_empty());
        let fits = |it: &(Score, Known<'a>)| {
            all[first] == 0 || it.0.0[first] > 0 || self.below(it.1, wanted).is_some()
        };
        match best.filter(fits) {
            // Where it is made it is of one class, and what is used is of one that extends that.
            Some((score, known)) if score.0 != all => {
                Some(self.below(known, wanted).unwrap_or(known))
            }
            Some((_, known)) => Some(known),
            None => self.code.is_bold.get().then(|| self.alike(wanted))?,
        }
    }

    /// The only class that extends another one and has more of what is used.
    fn below(&self, known: Known<'a>, wanted: &Wanted) -> Option<Known<'a>> {
        let Known::Kind(above) = known else { return None };
        let count = |class: Gc<Class>| {
            [&wanted.own, &wanted.more]
                .map(|names| names.iter().filter(|it| class.table(false).contains_key(it)).count())
        };
        let all = self.code.extending(known).into_iter();
        let scored: Vec<_> = all.map(|class| (count(class), class)).collect();
        let most = scored.iter().map(|it| it.0).max().filter(|most| *most > count(above))?;
        let mut best = scored.iter().filter(|it| it.0 == most).map(|it| it.1);
        // One that extends another one of them has it from there.
        let first = best.next()?;
        let is_top = |class: Gc<Class>| {
            scored.iter().all(|it| it.0 != most || it.1 == class || is_above(class, it.1))
        };
        std::iter::once(first).chain(best).find(|class| is_top(*class)).map(Known::Kind)
    }

    /// The maps that something could be which are written out.
    fn maps(&self, file: &'c Declared<'a>, id: ExprId, steps: usize) -> Vec<Known<'a>> {
        let mut found: Vec<Known<'a>> = Vec::new();
        self.expression(file, id, None, steps, &mut |known| {
            let is_map = matches!(known, Known::Written(..));
            if is_map && !found.iter().any(|it| is_same(*it, known)) {
                found.push(known);
            }
            found.len() == MOST_TRIED * 2
        });
        found
    }

    /// Whether something has a member, or something that extends it does.
    fn has(&self, known: Known<'a>, name: Symbol) -> bool {
        match known {
            Known::Like(Value::Map(_)) | Known::File(_) => true,
            Known::Written(id, file) => {
                self.machine.methods.map.get(name).is_some() || {
                    let file = &self.code.files[file];
                    let ExprKind::Map(entries) = &file.tree[id].kind else { return true };
                    let is_it = |key: &MapKey| match key {
                        MapKey::Name(own) => own.symbol == name,
                        MapKey::Value(key) => {
                            matches!(file.tree[*key].kind, ExprKind::String(own) if own == name)
                        }
                        MapKey::Spread => true,
                    };
                    entries.iter().any(|entry| is_it(&entry.0))
                        || self
                            .code
                            .files
                            .iter()
                            .flat_map(|file| &file.puts)
                            .any(|put| put.object.is_some() && put.name.symbol == name)
                }
            }
            Known::Shaped(fields, _) => {
                let is_field = fields.iter().any(|(own, _)| own.symbol == name);
                is_field || self.machine.methods.map.get(name).is_some()
            }
            Known::Like(value) => {
                name == Symbol::TO_STRING || self.machine.methods.arity(value, name).is_some()
            }
            Known::Object(class) => class.has(name),
            Known::Module(module) => module.member(name).is_some(),
            Known::Function(..) | Known::Part(_) | Known::Native(_) => false,
            Known::Host(_) => true,
            _ => known.class().is_some_and(|(class, is_static)| {
                class.table(is_static).get(&name).is_some() || name == Symbol::TO_STRING
            }),
        }
    }

    /// The only thing that has all the members that are used of something.
    fn alike(&self, wanted: &Wanted) -> Option<Known<'a>> {
        let mut names = if wanted.own.is_empty() { &wanted.more } else { &wanted.own }.clone();
        names.retain(|it| *it != Symbol::TO_STRING);
        if names.is_empty() || !self.code.burn() {
            return None;
        }
        let has_all = |class: Gc<Class>| names.iter().all(|it| class.table(false).contains_key(it));
        let mut found: Vec<Known<'a>> = Vec::new();
        for file in &self.code.files {
            let classes = file.classes.iter().filter_map(|body| body.class);
            for class in classes.filter(|class| has_all(*class)) {
                // One that extends it has it from there.
                if !class.parent.is_some_and(has_all) {
                    found.push(Known::Kind(class));
                }
            }
        }
        let of_host = self.host_classes().map(Known::Object);
        let code = self.code;
        let values = [code.string, code.list, Value::Integer(0), code.set].map(Known::Like);
        let others = of_host.chain(values);
        found.extend(others.filter(|it| names.iter().all(|name| self.has(*it, *name))));
        if let [only] = found[..] {
            return Some(only);
        }
        let count =
            |known: &Known<'a>| wanted.more.iter().filter(|it| self.has(*known, **it)).count();
        let most = found.iter().map(count).max()?;
        found.retain(|it| count(it) == most);
        if let [only] = found[..] { Some(only) } else { None }
    }

    /// The members that are used of what an expression stands for.
    fn wanted(&self, file: &'c Declared<'a>, id: ExprId) -> Wanted {
        let id = file.bare(id);
        let at = file.tree[id].span;
        let ExprKind::Property { object, name } = file.tree[id].kind else {
            let ExprKind::Name(name) = file.tree[id].kind else { return Wanted::default() };
            let binding = file.nearest(name, at);
            return binding.map(|it| self.wanted_of(file, it)).unwrap_or_default();
        };
        let is_own = matches!(file.tree[file.bare(object)].kind, ExprKind::This);
        let around = file.around(at).filter(|_| is_own).map(|body| body.whole);
        let is_it =
            |it: &&Use| it.is_own == is_own && around.is_none_or(|all| contains(all, it.at));
        let used = file.notes.used.get(&(true, name.symbol)).into_iter().flatten();
        let own = self.different(used.clone().filter(is_it));
        let more = self.different(used.filter(|it| !is_it(it)));
        Wanted { own, more: if around.is_some() { Vec::new() } else { more } }
    }

    fn wanted_of(&self, file: &'c Declared<'a>, binding: &Binding<'a>) -> Wanted {
        let used = || {
            let all = file.notes.used.get(&(false, binding.name.symbol));
            all.into_iter().flatten()
        };
        let own = self.different(used().filter(|it| contains(binding.scope, it.at)));
        if !matches!(binding.from, From::Parameter(..)) {
            return Wanted { own, more: Vec::new() };
        }
        // Parameters that are called the same mostly are the same.
        let all = file.bindings.get(&binding.name.symbol).into_iter().flatten();
        let others: Vec<Span> = all
            .filter(|it| matches!(it.from, From::Parameter(..)) && it.scope != binding.scope)
            .map(|it| it.scope)
            .collect();
        let more = used().filter(|it| others.iter().any(|scope| contains(*scope, it.at)));
        Wanted { own, more: self.different(more) }
    }

    /// The names of the members, each once, without the one that is only being written.
    fn different<'u>(&self, used: impl Iterator<Item = &'u Use>) -> Vec<Symbol> {
        let here = self.machine.checking;
        let is_here = |it: &Use| here.is_some_and(|here| contains(it.at, here.span));
        let mut names = Vec::new();
        for it in used {
            if !is_here(it) && !names.contains(&it.member) {
                names.push(it.member);
            }
        }
        names
    }

    // Following a value

    fn resolve(&self, file: &'c Declared<'a>, id: ExprId, steps: usize) -> Option<Known<'a>> {
        file.resolve(self.code, self.machine, id, steps)
    }

    fn guess(&self, file: &'c Declared<'a>, id: ExprId, steps: usize) -> Option<Known<'a>> {
        let wanted = self.wanted(file, id);
        self.best(&wanted, |take| self.expression(file, id, None, steps, take))
    }

    /// What is at the end of some steps into an expression.
    fn follow(
        &self,
        file: &'c Declared<'a>,
        id: ExprId,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        if way.is_some() {
            return self.expression(file, id, way, steps, take);
        }
        let (code, machine) = (self.code, self.machine);
        if let Some(known) = file.narrowed(code, machine, id, steps) {
            return take(known);
        }
        if let ExprKind::Name(name) = file.tree[id].kind
            && let Some(binding) = file.nearest(name, file.tree[id].span)
            && file.has_origin(binding)
        {
            // It can be several things, but nothing that does not fit how it is used there.
            let own = self.wanted_of(file, binding).own;
            return self.expression(file, id, way, steps, &mut |known| {
                (own.is_empty() || own.iter().any(|it| self.has(known, *it))) && take(known)
            });
        }
        match file.certain(code, machine, id, steps) {
            Some(known) => take(known),
            None => self.expression(file, id, way, steps, take),
        }
    }

    fn expression(
        &self,
        file: &'c Declared<'a>,
        id: ExprId,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(steps) = steps.checked_sub(1).filter(|_| self.code.burn()) else { return false };
        // One that leads back to itself says nothing more.
        let mut inside = Vec::new();
        let mut next = way;
        while let Some(way) = next {
            inside.push(way.step);
            next = way.then;
        }
        let kept = (file.source, id, inside);
        if self.code.busy.borrow().contains(&kept) {
            return false;
        }
        self.code.busy.borrow_mut().push(kept);
        let is_enough = self.expression_once(file, id, way, steps, take);
        self.code.busy.borrow_mut().pop();
        is_enough
    }

    fn expression_once(
        &self,
        file: &'c Declared<'a>,
        id: ExprId,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let code = self.code;
        let number = Known::Like(Value::Integer(0));
        let expression = &file.tree[id];
        match &expression.kind {
            ExprKind::Name(name) => {
                if let Some(binding) = file.nearest(*name, expression.span) {
                    return self.binding(file, binding, way, steps, take);
                }
                let Some((other, inside)) = file.taken.get(name) else { return false };
                let other = &code.files[*other];
                let Some(binding) = other.at_top(*inside) else { return false };
                self.binding(other, binding, way, steps, take)
            }
            ExprKind::Maybe(inner) | ExprKind::Chain(inner) | ExprKind::Spread(inner) => {
                self.follow(file, *inner, way, steps, take)
            }
            ExprKind::Fallback(first, second)
            | ExprKind::Ternary { then: first, otherwise: second, .. } => {
                self.follow(file, *first, way, steps, take)
                    || self.follow(file, *second, way, steps, take)
            }
            ExprKind::Super if way.is_none() => {
                let inside = file.inside(expression.span);
                let above = inside.and_then(|it| Some((it.class.parent?, it.is_static)));
                above.is_some_and(|(class, is_static)| {
                    take(if is_static { Known::Class(class) } else { Known::Kind(class) })
                })
            }
            ExprKind::This => {
                let Some(Way { step: Step::Key(name), then }) = way else { return false };
                let Some(known) = self.resolve(file, id, steps) else { return false };
                known.class().is_some_and(|(class, is_static)| {
                    self.member(class, is_static, *name, *then, steps, take)
                })
            }
            ExprKind::List(elements) => {
                let Some(Way { step, then }) = way else { return false };
                let is_spread = |id: &ExprId| matches!(file.tree[*id].kind, ExprKind::Spread(_));
                let one = match step {
                    Step::At(at) if !elements.iter().any(is_spread) => elements.get(*at),
                    Step::Key(_) => return false,
                    _ => None,
                };
                if let Some(one) = one {
                    return self.follow(file, *one, *then, steps, take);
                }
                elements.iter().take(MOST_TRIED).any(|id| {
                    let way = if is_spread(id) { way } else { *then };
                    self.follow(file, *id, way, steps, take)
                })
            }
            ExprKind::Map(entries) => {
                let Some(way) = way else {
                    return code.index_of(file).is_some_and(|at| take(Known::Written(id, at)));
                };
                self.entry(file, id, entries, *way, steps, take)
            }
            ExprKind::Unary(operator, value) if way.is_none() => match operator {
                UnaryOp::Negate => match self.resolve(file, *value, steps) {
                    Some(it @ Known::Object(class)) if class.has_negated() => take(it),
                    _ => take(number),
                },
                UnaryOp::Not => take(Known::Like(Value::Bool(true))),
            },
            ExprKind::Bool(_) | ExprKind::Logical(..) if way.is_none() => {
                take(Known::Like(Value::Bool(true)))
            }
            ExprKind::Step { .. } if way.is_none() => take(number),
            ExprKind::Binary(BinaryOp::Range | BinaryOp::RangeBelow, ..) => {
                matches!(way, Some(Way { then: None, .. })) && take(number)
            }
            ExprKind::Binary(operator, left, right) if way.is_none() => {
                self.sum(file, *operator, *left, *right, steps).is_some_and(take)
            }
            ExprKind::New { class, .. } => match self.resolve(file, *class, steps) {
                Some(Known::Host(class)) if way.is_none() => take(Known::Object(class)),
                Some(Known::Class(class)) => {
                    let Some(Way { step: Step::Key(name), then }) = way else { return false };
                    self.member(class, false, *name, *then, steps, take)
                }
                _ => false,
            },
            ExprKind::Property { object, name } => {
                let step = Way { step: Step::Key(name.symbol), then: way };
                let known = self.resolve(file, *object, steps);
                match known {
                    Some(Known::Module(module)) => match module.member(name.symbol) {
                        Some(ModuleMember::Class(class)) => {
                            way.is_none() && take(Known::Host(class))
                        }
                        Some(ModuleMember::Method(_)) | None => false,
                        Some(_) => {
                            way.is_none()
                                && self.said(&self.path_of(module), name.symbol).is_some_and(take)
                        }
                    },
                    Some(Known::Object(class)) => {
                        way.is_none() && self.said(class.name, name.symbol).is_some_and(take)
                    }
                    Some(known) => match known.class() {
                        Some((class, is_static)) => {
                            self.member(class, is_static, name.symbol, way, steps, take)
                        }
                        None => self.expression(file, *object, Some(&step), steps, take),
                    },
                    None => self.expression(file, *object, Some(&step), steps, take),
                }
            }
            ExprKind::Index { object, index } => {
                if way.is_none()
                    && let Some(known @ Known::Like(Value::String(_))) =
                        self.resolve(file, *object, steps)
                {
                    return take(known);
                }
                let step = Way { step: file.step_of(*index), then: way };
                self.expression(file, *object, Some(&step), steps, take)
            }
            ExprKind::Method { object, name, arguments } => {
                self.method(file, *object, *name, arguments, way, steps, take)
            }
            ExprKind::Await(inner) => {
                let Some((other, function)) = self.called(file, *inner, steps) else {
                    return false;
                };
                function.is_async && self.given_back(other, function, way, steps, take)
            }
            ExprKind::Call { callee, .. } => match self.resolve(file, *callee, steps) {
                Some(Known::Function(function, source)) => {
                    let Some(other) = code.files.iter().find(|file| file.source == source) else {
                        return false;
                    };
                    self.answer(other, function, way, steps, take)
                }
                Some(Known::Native(native)) if way.is_none() => {
                    let named = file.name_of(*callee);
                    self.said_of_native(native, named).is_some_and(take)
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// What an operator between two values makes.
    fn sum(
        &self,
        file: &'c Declared<'a>,
        operator: BinaryOp,
        left: ExprId,
        right: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        use BinaryOp::{Add, Divide, Multiply, Remainder, Subtract};
        if !matches!(operator, Add | Divide | Multiply | Remainder | Subtract) {
            return Some(Known::Like(Value::Bool(true)));
        }
        let both = [left, right].map(|id| self.resolve(file, id, steps));
        let one = |is_it: fn(&Value) -> bool| {
            both.iter().flatten().copied().find(|it| matches!(it, Known::Like(it) if is_it(it)))
        };
        if let Some(list) = one(|it| matches!(it, Value::List(_))) {
            return Some(list);
        }
        // An instance of the host's most often makes another one.
        let is_object = |it: &Known| matches!(it, Known::Object(class) if class.has_arithmetic());
        if let Some(object) = both.iter().flatten().copied().find(is_object) {
            return Some(object);
        }
        if operator == Add
            && let Some(string) = one(|it| matches!(it, Value::String(_)))
        {
            return Some(string);
        }
        let is_other = both.iter().flatten().any(|it| !is_number(*it));
        let is_known = both.iter().any(Option::is_some);
        // Nothing else can be subtracted or multiplied but dates.
        let is_number = !is_other && (is_known || operator != Add);
        is_number.then_some(Known::Like(Value::Integer(0)))
    }

    fn entry(
        &self,
        file: &'c Declared<'a>,
        map: ExprId,
        entries: &[(MapKey, ExprId)],
        way: Way<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let is_it = |key: &MapKey| match (way.step, key) {
            (_, MapKey::Spread) => false,
            (Step::Key(name), MapKey::Name(own)) => own.symbol == name,
            (Step::Key(name), MapKey::Value(key)) => match file.tree[*key].kind {
                ExprKind::String(own) => own == name,
                _ => false,
            },
            _ => true,
        };
        let some = entries.iter().filter(|entry| is_it(&entry.0)).take(MOST_TRIED);
        for (_, value) in some {
            if self.follow(file, *value, way.then, steps, take) {
                return true;
            }
        }
        if let Step::Key(name) = way.step {
            let index = self.code.index_of(file);
            for put in file.puts.iter().filter(|put| put.name.symbol == name).take(MOST_TRIED) {
                let Some(object) = put.object else { continue };
                if let Some(Known::Written(id, of)) = self.resolve(file, object, steps)
                    && (id, Some(of)) == (map, index)
                    && self.follow(file, put.value, way.then, steps, take)
                {
                    return true;
                }
            }
        }
        let spread = entries.iter().filter(|entry| matches!(entry.0, MapKey::Spread));
        for (_, value) in spread {
            if self.follow(file, *value, Some(&way), steps, take) {
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn method(
        &self,
        file: &'c Declared<'a>,
        object: ExprId,
        name: Name,
        arguments: &[ExprId],
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let known = match file.tree[object].kind {
            ExprKind::Super => {
                file.around(name.span).and_then(|body| Some(Known::Kind(body.class?.parent?)))
            }
            _ => self.resolve(file, object, steps),
        };
        if let Some((class, is_static)) = known.and_then(|it| it.class()) {
            let Some((of, _, member)) = self.code.declared(class, is_static, name.symbol) else {
                return false;
            };
            let Some(function) = member.function() else { return false };
            return self.answer(&self.code.files[of], function, way, steps, take);
        }
        if let Some(Known::Written(..)) = known {
            let step = Way { step: Step::Key(name.symbol), then: None };
            let mut entry = None;
            self.expression(file, object, Some(&step), steps, &mut |known| {
                entry = Some(known);
                true
            });
            if let Some(Known::Function(function, source)) = entry
                && let Some(other) = self.code.files.iter().find(|file| file.source == source)
            {
                return self.answer(other, function, way, steps, take);
            }
        }
        let text = self.machine.names.text(name.symbol);
        let is_list = matches!(known, None | Some(Known::Like(Value::List(_))));
        let is_map = matches!(
            known,
            None | Some(Known::Like(Value::Map(_)) | Known::Written(..) | Known::Shaped(..))
        );
        let inside = |step: Step, then: Steps<'_>, take: Take<'_, 'a>| {
            self.expression(file, object, Some(&Way { step, then }), steps, take)
        };
        let rest = way.and_then(|way| way.then);
        let answered = |way: Steps<'_>, take: Take<'_, 'a>| {
            let function = arguments.first().map(|id| &file.tree[*id].kind);
            let Some(ExprKind::Function(function)) = function else { return false };
            self.answer(file, function, way, steps, take)
        };
        if is_list && TAKING.contains(&text) {
            return inside(Step::Each, way, take);
        }
        if way.is_some() {
            if is_list && KEEPING.contains(&text) {
                if text == "filter"
                    && rest.is_none()
                    && self.kept(file, arguments, steps).is_some_and(&mut *take)
                {
                    return true;
                }
                let is_enough = inside(Step::Each, rest, take);
                return is_enough
                    || text == "concat"
                        && arguments.iter().any(|id| self.expression(file, *id, way, steps, take));
            }
            match text {
                "map" if is_list => return answered(rest, take),
                "flatMap" if is_list => return answered(way, take),
                "flatten" if is_list => return inside(Step::Each, way, take),
                "partition" | "chunk" | "groupBy" if is_list => {
                    return rest.is_some_and(|rest| inside(Step::Each, rest.then, take));
                }
                "values" if is_map => return inside(Step::Each, rest, take),
                "keys" if is_map && rest.is_none() => return take(Known::Like(self.code.string)),
                "entries" if is_map => match rest.map(|it| (it.step, it.then)) {
                    Some((Step::At(1), then)) => return inside(Step::Each, then, take),
                    Some((Step::At(0), None)) => return take(Known::Like(self.code.string)),
                    _ => return false,
                },
                "split" if rest.is_none() && !matches!(known, Some(Known::Object(_))) => {
                    return take(Known::Like(self.code.string));
                }
                _ => {}
            }
        }
        if text == "get" && is_map {
            let step = arguments.first().map_or(Step::Each, |id| file.step_of(*id));
            return inside(step, way, take)
                || arguments.get(1).is_some_and(|id| self.follow(file, *id, way, steps, take));
        }
        if text == "reduce" && is_list {
            return arguments.get(1).is_some_and(|id| self.follow(file, *id, way, steps, take));
        }
        if way.is_some() {
            return false;
        }
        match known {
            Some(Known::Module(module)) => self.said(&self.path_of(module), name.symbol),
            Some(Known::Object(class)) => self.said(class.name, name.symbol),
            Some(Known::Written(..) | Known::Shaped(..)) => self.said("map", name.symbol),
            Some(Known::Like(value)) => self.said(value.type_name(), name.symbol),
            _ => None,
        }
        .is_some_and(take)
    }

    /// The class that all are of that a function lets through.
    fn kept(
        &self,
        file: &'c Declared<'a>,
        arguments: &[ExprId],
        steps: usize,
    ) -> Option<Known<'a>> {
        let ExprKind::Function(function) = &file.tree[*arguments.first()?].kind else {
            return None;
        };
        let body = function.body.span;
        let mut returns = file.returns.iter().filter(|it| contains(body, it.0));
        let mut condition = returns.next()?.1;
        while let ExprKind::Logical(LogicalOp::And, left, _) = file.tree[condition].kind {
            condition = left;
        }
        let ExprKind::Binary(BinaryOp::Is, value, class) = file.tree[condition].kind else {
            return None;
        };
        let own = About::Name(function.parameters.first()?.name.symbol);
        match self.resolve(file, class, steps).filter(|_| file.about(value) == Some(own))? {
            Known::Class(class) => Some(Known::Kind(class)),
            _ => None,
        }
    }

    // Where values come from

    /// Whether what a type says about the end of some steps into a value is enough. If it says
    /// nothing about that, where the value comes from does.
    fn typed(
        &self,
        file: &'c Declared<'a>,
        wanted: &'a Type,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> Option<bool> {
        let steps = steps.checked_sub(1).filter(|_| self.code.burn())?;
        let mut said = None;
        for part in &wanted.parts {
            let is_enough = match (part, way) {
                (TypePart::Name(name), _) if file.stands_for(self.code, name.symbol).is_some() => {
                    let (other, wanted) = file.stands_for(self.code, name.symbol)?;
                    self.typed(other, wanted, way, steps, take)
                }
                (TypePart::Fields(fields, _), None) => {
                    let known = self.code.index_of(file).map(|of| Known::Shaped(fields, of));
                    known.map(&mut *take)
                }
                (_, None) => file.of_part(self.code, self.machine, part, steps).map(&mut *take),
                (TypePart::Fields(fields, _), Some(way)) => {
                    let is_it = |name: Name| match way.step {
                        Step::Key(key) => key == name.symbol,
                        Step::Each => true,
                        Step::At(_) => false,
                    };
                    let mut said = None;
                    for (_, wanted) in fields.iter().filter(|field| is_it(field.0)) {
                        let is_enough = self.typed(file, wanted, way.then, steps, take);
                        said = is_enough.or(said);
                        if said == Some(true) {
                            break;
                        }
                    }
                    said
                }
                (TypePart::Filled(_, inner), Some(way)) => {
                    let wanted = inner.last()?;
                    self.typed(file, wanted, way.then, steps, take)
                }
                (TypePart::Name(_), Some(Way { step: Step::Key(name), then })) => {
                    let known = file.of_part(self.code, self.machine, part, steps);
                    known.and_then(|known| known.class()).map(|(class, is_static)| {
                        self.member(class, is_static, *name, *then, steps, take)
                    })
                }
                _ => None,
            };
            said = is_enough.or(said);
            if said == Some(true) {
                break;
            }
        }
        said
    }

    fn binding(
        &self,
        file: &'c Declared<'a>,
        binding: &Binding<'a>,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let name = binding.name;
        if let From::Value(_, Some(wanted)) = binding.from
            && let Some(is_enough) = self.typed(file, wanted, way, steps, take)
        {
            return is_enough;
        }
        let is_enough = match binding.from {
            From::Value(Some(value), _) => self.follow(file, value, way, steps, take),
            From::Parameter(function, index) => {
                self.parameter(file, function, index, way, steps, take)
            }
            _ => match file.notes.origins.get(&name.span.start) {
                Some(Origin::Within(value, inside)) => {
                    self.along(file, *value, inside, way, steps, take)
                }
                Some(Origin::Given(function, index, step)) => {
                    let way = Way { step: *step, then: way };
                    self.parameter(file, function, *index, Some(&way), steps, take)
                }
                Some(Origin::Key(items)) if way.is_none() => {
                    match self.resolve(file, *items, steps) {
                        Some(
                            Known::Written(..) | Known::Shaped(..) | Known::Like(Value::Map(_)),
                        ) => take(Known::Like(self.code.string)),
                        Some(Known::Like(Value::List(_))) => take(Known::Like(Value::Integer(0))),
                        _ => false,
                    }
                }
                Some(Origin::Error) if way.is_none() => self.error().is_some_and(&mut *take),
                _ => false,
            },
        };
        if is_enough {
            return true;
        }
        let puts = file.puts.iter().filter(|put| {
            put.object.is_none()
                && put.name.symbol == name.symbol
                && contains(binding.scope, put.name.span)
        });
        for put in puts.take(MOST_TRIED) {
            if self.follow(file, put.value, way, steps, take) {
                return true;
            }
        }
        let is_it = |object: ExprId| {
            matches!(file.tree[file.bare(object)].kind, ExprKind::Name(_))
                && contains(binding.scope, file.tree[object].span)
        };
        self.added(file, name.symbol, is_it, way, steps, take)
    }

    /// What is put in a list or a map with a name, one after the other.
    fn added(
        &self,
        file: &'c Declared<'a>,
        name: Symbol,
        is_it: impl Fn(ExprId) -> bool,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(way) = way else { return false };
        let adds = file.notes.adds.get(&name).into_iter().flatten();
        let fits = |step: Step| match (way.step, step) {
            (Step::Key(wanted), Step::Key(own)) => wanted == own,
            _ => true,
        };
        let adds = adds.filter(|it| fits(it.1) && is_it(it.0));
        for (_, _, value) in adds.take(MOST_TRIED) {
            if let ExprKind::Spread(all) = file.tree[*value].kind {
                if self.follow(file, all, Some(way), steps, take) {
                    return true;
                }
            } else if self.follow(file, *value, way.then, steps, take) {
                return true;
            }
        }
        false
    }

    /// Goes some steps into a value, and then the rest of the way.
    fn along(
        &self,
        file: &'c Declared<'a>,
        id: ExprId,
        inside: &[Step],
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        match inside {
            [] => self.follow(file, id, way, steps, take),
            [before @ .., last] => {
                let way = Way { step: *last, then: way };
                self.along(file, id, before, Some(&way), steps, take)
            }
        }
    }

    /// What is given to a parameter: by default, or by the calls there are.
    fn parameter(
        &self,
        file: &'c Declared<'a>,
        function: &'a Function,
        index: usize,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(steps) = steps.checked_sub(1).filter(|_| self.code.burn()) else { return false };
        let parameter = &function.parameters[index];
        let is_rest = function.rest && index + 1 == function.parameters.len();
        if let Some(wanted) = &parameter.wanted {
            let said = match way {
                _ if !is_rest => self.typed(file, wanted, way, steps, take),
                // It is the type of each that is given.
                Some(way) => self.typed(file, wanted, way.then, steps, take),
                None => None,
            };
            if let Some(is_enough) = said {
                return is_enough;
            }
        }
        if parameter.default.is_some_and(|value| self.follow(file, value, way, steps, take)) {
            return true;
        }
        if is_rest && way.is_none() {
            return take(Known::Like(self.code.list));
        }
        let give = |from: &'c Declared<'a>, arguments: &[ExprId], take: Take<'_, 'a>| {
            let is_spread = |id: &&ExprId| matches!(from.tree[**id].kind, ExprKind::Spread(_));
            if let Some(ExprKind::Spread(all)) = arguments.first().map(|id| &from.tree[*id].kind) {
                let way = Way { step: Step::At(index), then: way };
                return self.expression(from, *all, Some(&way), steps, take);
            }
            if is_rest {
                let rest = way.and_then(|way| way.then);
                return arguments
                    .iter()
                    .skip(index)
                    .any(|id| self.follow(from, *id, rest, steps, take));
            }
            let given = arguments.iter().take_while(|id| !is_spread(id)).nth(index);
            given.is_some_and(|id| self.follow(from, *id, way, steps, take))
        };
        if let Some(home) = file.notes.homes.get(&function.body.span.start) {
            return match home {
                Home::Argument(call, place) => {
                    self.called_back(file, *call, *place, index, way, steps, take)
                }
                Home::Variable(name) => {
                    let calls = file.notes.calls.get(&name.symbol).into_iter().flatten();
                    calls.take(MOST_TRIED).any(|id| match &file.tree[*id].kind {
                        ExprKind::Call { arguments, .. } => give(file, arguments, take),
                        _ => false,
                    })
                }
                Home::Entry(map) => {
                    let whole = file.tree[*map].whole;
                    self.code.files.iter().any(|from| {
                        let calls = from.notes.calls.values().flatten();
                        calls.into_iter().any(|id| {
                            let arguments = match &from.tree[*id].kind {
                                ExprKind::Call { callee, arguments, .. } => {
                                    let known = self.resolve(from, *callee, steps);
                                    let Some(Known::Function(it, source)) = known else {
                                        return false;
                                    };
                                    if source != file.source || !contains(whole, it.body.span) {
                                        return false;
                                    }
                                    arguments
                                }
                                _ => return false,
                            };
                            give(from, arguments, take)
                        })
                    })
                }
            };
        }
        let Some(name) = function.name.map(|name| name.symbol) else { return false };
        let start = function.body.span.start;
        let is_own =
            |member: &Member| member.function().is_some_and(|own| own.body.span.start == start);
        let body = file.classes.iter().find(|body| body.members.iter().any(is_own));
        let Some(body) = body else {
            // A function that is called by its name.
            return self.code.files.iter().any(|from| {
                let calls = from.notes.calls.get(&name).into_iter().flatten();
                calls.take(MOST_TRIED).any(|id| match &from.tree[*id].kind {
                    ExprKind::Call { arguments, .. } => give(from, arguments, take),
                    _ => false,
                })
            });
        };
        let is_setter =
            |member: &&Member| is_own(member) && matches!(member.kind, MemberKind::Set(_));
        if body.members.iter().any(|member| is_setter(&member)) {
            let puts = self.code.files.iter().flat_map(|from| {
                from.puts.iter().filter(|put| put.name.symbol == name).map(move |put| (from, put))
            });
            return puts
                .filter(|(_, put)| put.object.is_some())
                .take(MOST_TRIED)
                .any(|(from, put)| self.follow(from, put.value, way, steps, take));
        }
        // Calls of something that nothing is known about come last.
        let mut others = Vec::new();
        for from in &self.code.files {
            if name == Symbol::CONSTRUCTOR {
                for id in &from.notes.news {
                    let ExprKind::New { class, arguments } = &from.tree[*id].kind else { continue };
                    let is_it = match (self.resolve(from, *class, steps), body.class) {
                        (Some(Known::Class(made)), Some(own)) => {
                            let member = made.table(false).get(&name);
                            member.is_some_and(|it| it.by().body.at == own.body.at)
                        }
                        _ => from.name_of(*class) == Some(body.at.symbol),
                    };
                    if is_it && give(from, arguments, take) {
                        return true;
                    }
                }
            }
            for id in from.notes.calls.get(&name).into_iter().flatten() {
                let ExprKind::Method { object, arguments, .. } = &from.tree[*id].kind else {
                    continue;
                };
                let is_super = matches!(from.tree[*object].kind, ExprKind::Super);
                let known = if is_super {
                    let around = from.around(from.tree[*id].span);
                    around.and_then(|body| Some(Known::Kind(body.class?.parent?)))
                } else if name == Symbol::CONSTRUCTOR {
                    None
                } else {
                    self.resolve(from, *object, steps)
                };
                match (known, body.class) {
                    (Some(known), Some(own)) => {
                        let Some((class, _)) = known.class() else { continue };
                        let is_it = if is_super {
                            let member = class.table(false).get(&name);
                            member.is_some_and(|it| it.by().body.at == own.body.at)
                        } else {
                            is_related(class, own, name)
                        };
                        if is_it && give(from, arguments, take) {
                            return true;
                        }
                    }
                    _ if is_super => {}
                    _ => others.push((from, arguments)),
                }
            }
        }
        others.into_iter().take(MOST_TRIED).any(|(from, arguments)| give(from, arguments, take))
    }

    /// What a function is called with that is given to another one.
    #[allow(clippy::too_many_arguments)]
    fn called_back(
        &self,
        file: &'c Declared<'a>,
        call: ExprId,
        place: usize,
        index: usize,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        if let ExprKind::Method { object, name, arguments } = &file.tree[call].kind {
            let known = self.resolve(file, *object, steps);
            let text = self.machine.names.text(name.symbol);
            if matches!(known, None | Some(Known::Like(Value::List(_)))) {
                let number = Known::Like(Value::Integer(0));
                let is_element = match text {
                    "sort" => true,
                    "reduce" => index == 1,
                    _ => GIVING.contains(&text) && index == 0,
                };
                if is_element {
                    let way = Way { step: Step::Each, then: way };
                    return self.expression(file, *object, Some(&way), steps, take);
                }
                if text == "reduce" && index == 0 {
                    return arguments
                        .get(1)
                        .is_some_and(|id| self.follow(file, *id, way, steps, take));
                }
                if GIVING.contains(&text) || text == "reduce" {
                    return way.is_none() && take(number);
                }
            }
        }
        let Some((other, function)) = self.called(file, call, steps) else { return false };
        let Some(parameter) = function.parameters.get(place) else { return false };
        let calls = other.notes.calls.get(&parameter.name.symbol).into_iter().flatten();
        let mut calls = calls.filter(|id| contains(function.body.span, other.tree[**id].span));
        calls.any(|id| match &other.tree[*id].kind {
            ExprKind::Call { arguments, .. } => {
                let given = arguments.get(index);
                given.is_some_and(|id| self.follow(other, *id, way, steps, take))
            }
            _ => false,
        })
    }

    /// What a member of a class probably holds, or what a getter answers.
    fn member(
        &self,
        class: Gc<Class>,
        is_static: bool,
        name: Symbol,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(steps) = steps.checked_sub(1).filter(|_| self.code.burn()) else { return false };
        let Some((of, body, member)) = self.code.declared(class, is_static, name) else {
            return false;
        };
        self.held(&self.code.files[of], body, member, way, steps, take)
    }

    /// What a member probably holds that is written there.
    fn held(
        &self,
        file: &'c Declared<'a>,
        body: &Body<'a>,
        member: &'a Member,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(name) = member.name().map(|name| name.symbol) else { return false };
        if let Some(wanted) = &member.wanted
            && let Some(is_enough) = self.typed(file, wanted, way, steps, take)
        {
            return is_enough;
        }
        let is_enough = match &member.kind {
            MemberKind::Get(function) => return self.answer(file, function, way, steps, take),
            MemberKind::Field { value, .. } => {
                value.is_some_and(|value| self.follow(file, value, way, steps, take))
            }
            MemberKind::Given(name) => {
                let mut functions = body.members.iter().filter_map(Member::function);
                functions.any(|function| {
                    let mut parameters = function.parameters.iter();
                    let index = parameters.position(|own| own.name.span == name.span);
                    index.is_some_and(|at| self.parameter(file, function, at, way, steps, take))
                })
            }
            MemberKind::Assigned(_) => false,
            _ => return false,
        };
        if is_enough {
            return true;
        }
        let own = body.class;
        // Whether something is an instance of this class, or of one that extends it.
        let is_of = |from: &'c Declared<'a>, object: ExprId| {
            if matches!(from.tree[object].kind, ExprKind::This) {
                let around = from.around(from.tree[object].span);
                return around.is_some_and(|it| {
                    it.whole == body.whole && from.source == file.source
                        || matches!((it.class, own), (Some(it), Some(own)) if is_related(it, own, name))
                });
            }
            let known = self.resolve(from, object, steps).and_then(|it| it.class());
            matches!((known, own), (Some((it, _)), Some(own)) if is_related(it, own, name))
        };
        // What the class does itself says the most.
        for is_near in [true, false] {
            for from in &self.code.files {
                let is_there = |object: ExprId| {
                    let is_this = matches!(from.tree[object].kind, ExprKind::This);
                    is_this == is_near && is_of(from, object)
                };
                let puts = from.puts.iter().filter(|put| put.name.symbol == name);
                for put in puts {
                    if put.object.is_some_and(is_there)
                        && self.follow(from, put.value, way, steps, take)
                    {
                        return true;
                    }
                }
                let is_field = |id: ExprId| match from.tree[from.bare(id)].kind {
                    ExprKind::Property { object, .. } => is_there(from.bare(object)),
                    _ => false,
                };
                if self.added(from, name, is_field, way, steps, take) {
                    return true;
                }
            }
        }
        false
    }

    /// What a function probably gives back.
    fn answer(
        &self,
        file: &'c Declared<'a>,
        function: &'a Function,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        let Some(steps) = steps.checked_sub(1).filter(|_| self.code.burn()) else { return false };
        !function.is_async && self.given_back(file, function, way, steps, take)
    }

    /// The function of the program that a call is of.
    fn called(
        &self,
        file: &'c Declared<'a>,
        call: ExprId,
        steps: usize,
    ) -> Option<(&'c Declared<'a>, &'a Function)> {
        let member = |class: Gc<Class>, is_static: bool, name: Symbol| {
            let (of, _, member) = self.code.declared(class, is_static, name)?;
            Some((&self.code.files[of], member.function()?))
        };
        match &file.tree[file.bare(call)].kind {
            ExprKind::Method { object, name, .. } => {
                let (class, is_static) = self.resolve(file, *object, steps)?.class()?;
                member(class, is_static, name.symbol)
            }
            ExprKind::New { class, .. } => match self.resolve(file, *class, steps)? {
                Known::Class(class) => member(class, false, Symbol::CONSTRUCTOR),
                _ => None,
            },
            ExprKind::Call { callee, .. } => match self.resolve(file, *callee, steps)? {
                Known::Function(function, source) => {
                    let other = self.code.files.iter().find(|file| file.source == source)?;
                    Some((other, function))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// What a function gives back, or what its promise comes to.
    fn given_back(
        &self,
        file: &'c Declared<'a>,
        function: &'a Function,
        way: Steps<'_>,
        steps: usize,
        take: Take<'_, 'a>,
    ) -> bool {
        if function.yields {
            return false;
        }
        if let Some(gives) = &function.gives
            && let Some(is_enough) = self.typed(file, gives, way, steps, take)
        {
            return is_enough;
        }
        let whole = function.body.span;
        let is_inner = |inner: &Span, at: Span| {
            contains(whole, *inner) && *inner != whole && contains(*inner, at)
        };
        // What a function in this one gives back is not what this one does.
        let mut own = file.returns.iter().filter(|(at, value)| {
            let is_function = matches!(file.tree[*value].kind, ExprKind::Function(_));
            let mut inner = file.plain.iter().filter(|it| !is_function || *it != at);
            contains(whole, *at) && !inner.any(|inner| is_inner(inner, *at))
        });
        own.any(|(_, value)| self.follow(file, *value, way, steps, take))
    }

    // What comes with Ghost or with a host

    fn host_classes(&self) -> impl Iterator<Item = Gc<HostClass>> + use<'c, 'a> {
        let entries = self.machine.schemes.iter().flat_map(|scheme| &scheme.entries);
        entries.flat_map(|(_, value)| {
            let members = match value {
                Value::Module(module) => &module.members[..],
                _ => &[],
            };
            members.iter().filter_map(|(_, member)| match member {
                ModuleMember::Class(class) => Some(*class),
                _ => None,
            })
        })
    }

    /// What a module is imported as.
    fn path_of(&self, module: Gc<Module>) -> String {
        let mut all = self.machine.schemes.iter().flat_map(|scheme| {
            scheme.entries.iter().map(move |(name, value)| (scheme.name, *name, *value))
        });
        let found = all.find(|it| matches!(it.2, Value::Module(own) if own == module));
        found.map_or_else(|| module.name.into(), |it| format!("{}:{}", it.0, it.1))
    }

    /// What the pages say that a member gives back or holds.
    fn said(&self, of: &str, name: Symbol) -> Option<Known<'a>> {
        let holds = self.code.said.holds(of, self.machine.names.text(name))?;
        let first = holds.split(['|', '=']).next()?.trim().trim_end_matches('?');
        let code = self.code;
        Some(Known::Like(match first {
            "number" => Value::Integer(0),
            "string" => code.string,
            "boolean" => Value::Bool(true),
            "list" => code.list,
            "map" => code.map,
            "Set" => code.set,
            "Bytes" => code.bytes,
            "Matrix" => code.matrix,
            _ => {
                let class = self.host_classes().find(|it| it.name == first)?;
                return Some(class.own.map_or(Known::Object(class), |own| code.like(own)));
            }
        }))
    }

    fn said_of_native(&self, native: Gc<Native>, name: Option<Symbol>) -> Option<Known<'a>> {
        let entries = self.machine.schemes.iter().flat_map(|scheme| &scheme.entries);
        let mut modules = entries.filter_map(|(_, value)| match value {
            Value::Module(module) => Some(*module),
            _ => None,
        });
        let is_it =
            |member: &ModuleMember| matches!(member, ModuleMember::Method(own) if *own == native);
        let found = modules.find_map(|module| {
            let member = module.members.iter().find(|(_, member)| is_it(member))?;
            Some((module, member.0))
        });
        match found {
            Some((module, name)) => self.said(&self.path_of(module), name),
            None => self.said("Always there", name?),
        }
    }

    fn error(&self) -> Option<Known<'a>> {
        match self.machine.builtins.get(&self.machine.names.find("Error")?)? {
            Value::Class(class) => Some(Known::Kind(*class)),
            _ => None,
        }
    }
}

fn is_same(one: Known, other: Known) -> bool {
    match (one, other) {
        (Known::Class(one), Known::Class(other)) => one == other,
        (Known::Instance(one) | Known::Kind(one), Known::Instance(other) | Known::Kind(other)) => {
            one == other
        }
        (Known::Object(one), Known::Object(other)) => one == other,
        (Known::Written(one, file), Known::Written(other, of)) => (one, file) == (other, of),
        (Known::Shaped(one, _), Known::Shaped(other, _)) => std::ptr::eq(one, other),
        (Known::Like(one), Known::Like(other)) => one.type_name() == other.type_name(),
        _ => false,
    }
}

/// Whether a class is the parent of another one, or further up.
fn is_above(above: Gc<Class>, mut class: Gc<Class>) -> bool {
    while let Some(parent) = class.parent {
        if parent == above {
            return true;
        }
        class = parent;
    }
    false
}

/// Whether two classes have a member from the same one, though each may have its own.
fn is_related(one: Gc<Class>, other: Gc<Class>, name: Symbol) -> bool {
    let first = |mut class: Gc<Class>| {
        while let Some(parent) = class.parent
            && parent.table(false).contains_key(&name)
        {
            class = parent;
        }
        class.body.at
    };
    first(one) == first(other)
}

impl<'a> Declared<'a> {
    /// Whether a name is a variable, and not something that is declared.
    pub(super) fn has_origin(&self, binding: &Binding) -> bool {
        self.notes.has(binding.name)
            || matches!(binding.from, From::Value(..) | From::Parameter(..))
                && !self.functions.contains_key(&binding.name.span.start)
    }

    /// The declaration that a name at a place is about.
    fn nearest(&self, name: Symbol, at: Span) -> Option<&Binding<'a>> {
        let all = self.bindings.get(&name)?.iter().filter(|it| contains(it.scope, at));
        let nearest = all.min_by_key(|it| it.scope.end - it.scope.start)?;
        // What is imported is not declared here.
        let is_taken = nearest.scope == self.tree.body.span && self.taken.contains_key(&name);
        (!is_taken).then_some(nearest)
    }

    fn at_top(&self, name: Symbol) -> Option<&Binding<'a>> {
        self.bindings.get(&name)?.iter().find(|it| it.scope == self.tree.body.span)
    }

    /// The class around some code.
    fn around(&self, at: Span) -> Option<&Body<'a>> {
        let all = self.classes.iter().filter(|body| contains(body.whole, at));
        all.min_by_key(|body| body.whole.end - body.whole.start)
    }
}

impl<'a> Code<'a> {
    /// Uses some of what there is for guessing, if there is any left.
    fn burn(&self) -> bool {
        let left = self.fuel.get();
        self.fuel.set(left.saturating_sub(1));
        left > 0
    }

    /// From here on how something is used is enough to guess what it is.
    pub(super) fn dare(&self) {
        self.is_bold.set(true);
        self.fuel.set(FUEL);
    }

    /// The classes that extend the one something is of.
    pub(super) fn extending(&self, known: Known<'a>) -> Vec<Gc<Class>> {
        let Some((above, false)) = known.class() else { return Vec::new() };
        let all = self.files.iter().flat_map(|file| &file.classes);
        all.filter_map(|body| body.class).filter(|class| is_above(above, *class)).collect()
    }

    fn index_of(&self, file: &Declared<'a>) -> Option<usize> {
        self.files.iter().position(|own| own.source == file.source)
    }

    fn same(&self, file: &Declared<'a>) -> Option<&Declared<'a>> {
        self.files.iter().find(|own| own.source == file.source)
    }

    /// Where something with members is written.
    pub(super) fn body(&self, at: Option<Position>) -> Option<(usize, &Body<'a>)> {
        let at = at?;
        let file = self.files.iter().position(|file| file.source == at.source)?;
        let body = self.files[file].classes.iter().find(|body| body.whole == at.span)?;
        Some((file, body))
    }

    /// Where a member of a class is written, whoever it comes from.
    pub(super) fn declared(
        &self,
        class: Gc<Class>,
        is_static: bool,
        name: Symbol,
    ) -> Option<(usize, &Body<'a>, &'a Member)> {
        let member = class.table(is_static).get(&name)?;
        let (file, body) = self.body(member.by().body.at)?;
        let is_it = |own: &&Member| {
            own.name().is_some_and(|own| own.symbol == name)
                && (own.is_static || matches!(own.kind, MemberKind::Case { .. })) == is_static
        };
        let mut all = body.members.iter().filter(is_it);
        let first = all.next()?;
        // What a getter gives back says more than what a setter takes.
        let getter = all.find(|own| matches!(own.kind, MemberKind::Get(_)));
        Some((file, body, getter.unwrap_or(first)))
    }
}

impl Known<'_> {
    /// The class whose members it has, and whether those are the static ones.
    fn class(&self) -> Option<(Gc<Class>, bool)> {
        match *self {
            Known::Class(class) => Some((class, true)),
            Known::Instance(class) | Known::Kind(class) => Some((class, false)),
            Known::This(inside) => Some((inside.class, inside.is_static)),
            _ => None,
        }
    }
}
