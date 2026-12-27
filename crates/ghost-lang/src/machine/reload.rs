//! Changing a program while it runs.
//!
//! What was changed is run again, one statement at a time, against the names that the file
//! has already. What was not keeps what it has. So a program goes on where it was, with
//! other code.
//!
//! A class that is there already is not made anew: the new one takes its place in memory,
//! so whatever leads to it finds the new one, its instances among them. The same goes for
//! traits, and for functions. Everything else that depends on what a class was like is put
//! right by [`Machine::renew_all`], which looks at every object. That is before any code of
//! the program runs again.
#![allow(unsafe_code)]

use super::Machine;
use crate::bytecode::{Chunk, WrittenType};
use crate::class::{Body, Class, Declared, Member, What};
use crate::compiler::{self, Declaration, Whole};
use crate::fault::{Fault, Kind};
use crate::heap::Marker;
use crate::interpreter::Reloaded;
use crate::names::Symbol;
use crate::ops;
use crate::parser;
use crate::scanner::Scanner;
use crate::source::{Position, SourceId, Span};
use crate::token::TokenKind;
use crate::tree::{ExprId, ExprKind, MapKey, MemberKind, Place, Sort, Stmt, Target, Tree};
use crate::value::{Gc, Globals, Instance, Outcome, Value};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::mem::{self, discriminant};
use std::rc::Rc;

/// What is being changed.
#[derive(Default)]
pub(crate) struct Renewal {
    /// What the name of the declaration meant that is about to be run again.
    old: Option<Value>,
    /// The static fields and the cases of it that are written as they were.
    kept: HashSet<Symbol>,
    /// Its other fields that are not.
    changed: HashSet<Symbol>,
    /// The class it was, once the new one is there, and whether static fields have to be
    /// worked out for that.
    placed: Option<Gc<Class>>,
    has_statics: bool,
    /// What the static fields had that keep it.
    statics: Vec<(Gc<Cell<Value>>, Value)>,
    /// What the names had that the statement declares.
    before: Vec<Option<Value>>,
    /// The fields that begin again, by who declares them.
    fresh: Vec<(Gc<Body>, Symbol)>,
    /// What functions run now instead of what they did, by where that is.
    chunks: HashMap<*const Chunk, [Rc<Chunk>; 2]>,
    /// The classes whose instances have to change, by where they are.
    layouts: HashMap<usize, Layout>,
    /// Whether anything has been found out by code that is not so any more.
    is_stale: bool,
    /// The chunks that have forgotten it.
    seen: HashSet<*const Chunk>,
    /// Instances with fields that still have to be worked out.
    unfinished: Vec<(Gc<Instance>, Rc<[u32]>)>,
    /// Another instance, for which those of the last are being worked out.
    working: Option<Value>,
}

/// How an instance of a class gets the fields that the class has now.
struct Layout {
    class: Gc<Class>,
    fields: Vec<Filled>,
    /// Where the ones are that the class works out for each instance.
    worked_out: Rc<[u32]>,
}

/// Where the value of a field comes from.
#[derive(Clone, Copy)]
enum Filled {
    Old(u32),
    New(Value),
}

impl Renewal {
    /// Marks what is only known here.
    pub fn trace(&self, marker: &mut Marker) {
        let values = self.old.iter().chain(&self.working).chain(self.before.iter().flatten());
        values.for_each(|value| marker.value(*value));
        marker.mark_all(&self.placed);
        for (cell, value) in &self.statics {
            marker.mark(*cell);
            marker.value(*value);
        }
        marker.mark_all(self.fresh.iter().map(|fresh| &fresh.0));
        for chunks in self.chunks.values() {
            chunks.iter().for_each(|chunk| marker.chunk(chunk));
        }
        for layout in self.layouts.values() {
            marker.mark(layout.class);
            for field in &layout.fields {
                if let Filled::New(value) = field {
                    marker.value(*value);
                }
            }
        }
        marker.mark_all(self.unfinished.iter().map(|unfinished| &unfinished.0));
    }

    /// What a function runs now, if that is something else.
    pub fn chunk(&self, old: &Rc<Chunk>) -> Option<Rc<Chunk>> {
        let [_, new] = self.chunks.get(&Rc::as_ptr(old))?;
        // Nothing outside of functions is shared with one, so there is nothing to lack.
        (old.shared.is_empty() && new.shared.is_empty()).then(|| new.clone())
    }

    /// Makes code look again for what it has found.
    pub fn forget(&mut self, chunk: &Rc<Chunk>) {
        let mut waiting = vec![chunk];
        while let Some(chunk) = waiting.pop() {
            if !self.seen.insert(Rc::as_ptr(chunk)) {
                continue;
            }
            chunk.sites.iter().for_each(|site| site.forget());
            chunk.own_code.forget();
            for plan in &chunk.types {
                plan.met.class.set(None);
                plan.met.known.set(None);
            }
            waiting.extend(&chunk.functions);
        }
    }

    /// The fields that an instance has now, if its class has changed.
    pub fn fields(&mut self, instance: Gc<Instance>) -> Option<Box<[Cell<Value>]>> {
        let layout = self.layouts.get(&instance.class.address())?;
        if !layout.worked_out.is_empty() {
            self.unfinished.push((instance, layout.worked_out.clone()));
        }
        let fields = layout.fields.iter().map(|from| {
            Cell::new(match *from {
                Filled::Old(place) => instance.get(place),
                Filled::New(value) => value,
            })
        });
        Some(fields.collect())
    }

    fn replaces(&mut self, old: &Rc<Chunk>, new: &Rc<Chunk>) {
        self.is_stale = true;
        self.chunks.insert(Rc::as_ptr(old), [old.clone(), new.clone()]);
    }

    /// Notes which functions of a body do what others did.
    fn compare(&mut self, old: &Body, new: &Body) {
        let key = |member: &Declared| (member.name, discriminant(&member.what), member.is_static);
        let functions = old.members.iter().filter_map(|member| {
            member.what.function().map(|function| (key(member), function.chunk.clone()))
        });
        let functions: HashMap<_, _> = functions.collect();
        for member in &new.members {
            let old = functions.get(&key(member));
            if let (Some(old), Some(new)) = (old, member.what.function()) {
                self.replaces(old, &new.chunk);
            }
        }
    }
}

// Making a class or a trait in the place of the one that is there

impl Machine {
    /// Puts the body of a class or a trait on the heap, where the one was that it replaces.
    pub(super) fn place_body(&mut self, mut body: Body) -> Gc<Body> {
        let old = self.renewal.as_ref().and_then(|renewal| match renewal.old? {
            Value::Class(class) => Some(class.body),
            Value::Trait(old) => Some(old),
            _ => None,
        });
        let kind = |sort| match sort {
            Sort::Abstract => Sort::Class,
            other => other,
        };
        let Some(old) = old.filter(|old| kind(old.sort) == kind(body.sort)) else {
            return self.heap.add(body);
        };
        body.was = old.at.into_iter().chain(old.was.iter().copied()).collect();
        let renewal = self.renewal.as_mut().expect("something is being changed");
        renewal.compare(&old, &body);
        let changed = renewal.changed.iter().map(|name| (old, *name));
        renewal.fresh.extend(changed);
        // SAFETY: `old` was only looked at above, and what makes a class holds nothing of
        // the body that it replaces.
        unsafe { self.heap.replace(old, body) };
        old
    }

    /// The same for the class itself.
    pub(super) fn place_class(&mut self, mut class: Class) -> Gc<Class> {
        let old = self.renewal.as_mut().and_then(|renewal| renewal.old.take());
        let Some(Value::Class(old)) = old.filter(|old| match old {
            Value::Class(old) => old.body == class.body,
            _ => false,
        }) else {
            return self.heap.add(class);
        };
        let renewal = self.renewal.as_mut().expect("something is being changed");
        for (name, member) in &mut class.statics {
            let Member::Static { cell, by, .. } = member else { continue };
            let Some(Member::Static { cell: before, .. }) = old.statics.get(name) else { continue };
            if by.body == class.body && renewal.kept.contains(name) {
                *cell = *before;
                renewal.statics.push((*before, before.get()));
            }
        }

        let place = |name: &Symbol| match old.members.get(name) {
            Some(Member::Field { place, .. }) => Some(*place),
            _ => None,
        };
        let mut fields = vec![Filled::New(Value::Null); class.template.len()];
        let mut worked_out = Vec::new();
        for (name, member) in &class.members {
            let Member::Field { place: to, by, .. } = member else { continue };
            let is_fresh = renewal.fresh.contains(&(by.body, *name));
            fields[*to as usize] = match place(name).filter(|_| !is_fresh) {
                Some(from) => Filled::Old(from),
                None => {
                    let declared = by.body.members.iter().rev().find(|other| other.name == *name);
                    match declared.map(|declared| declared.what) {
                        Some(What::Field(Some(value))) => Filled::New(value),
                        Some(What::Field(None)) => {
                            worked_out.push(*to);
                            Filled::New(Value::Null)
                        }
                        _ => Filled::New(Value::Null),
                    }
                }
            };
        }
        let is_same = fields.len() == old.template.len()
            && (0..)
                .zip(&fields)
                .all(|(to, from)| matches!(from, Filled::Old(from) if *from == to));
        if !is_same {
            let layout = Layout { class: old, fields, worked_out: worked_out.into() };
            renewal.layouts.insert(old.address(), layout);
        }
        renewal.is_stale = true;
        renewal.placed = Some(old);
        // SAFETY: as for the body.
        unsafe { self.heap.replace(old, class) };
        old
    }

    /// Whether the static fields of a class that was just made have to be worked out. All
    /// is put right first, because that runs the program's own code.
    #[cold]
    pub(super) fn begins_statics(&mut self, class: Gc<Class>) -> bool {
        let renewal = self.renewal.as_mut().expect("something is being changed");
        let begins = renewal.placed.take() != Some(class) || renewal.has_statics;
        if begins {
            self.renew_all();
        }
        begins
    }

    /// Puts right all that depends on what a class or a function was.
    fn renew_all(&mut self) {
        let Some(mut renewal) = self.renewal.take_if(|renewal| renewal.is_stale) else { return };
        // SAFETY: this is between two instructions, as when collecting, or nothing runs.
        // No code looks at the inside of an object then for longer than it takes to copy a
        // value, except at the function that runs. That is only a statement of a file, for
        // which there is no other.
        unsafe { self.heap.renew(&mut renewal) };
        renewal.chunks.clear();
        renewal.layouts.clear();
        renewal.seen.clear();
        renewal.is_stale = false;
        self.renewal = Some(renewal);
    }

    /// The same, and works out the new fields of the instances that there are.
    fn settle_all(&mut self) -> Outcome<()> {
        self.renew_all();
        loop {
            let renewal = self.renewal.as_mut().expect("something is being changed");
            // It stays there until this is done, so that it is not reclaimed.
            let Some((instance, places)) = renewal.unfinished.last().cloned() else {
                return Ok(());
            };
            // Another instance is made, up to where its constructor would run.
            let other = self.heap.instance(instance.class);
            renewal.working = Some(Value::Instance(other));
            let mut outcome = Ok(Value::Null);
            for initializer in instance.class.initializers.clone() {
                let run = self.bind(initializer, Value::Instance(other));
                outcome = outcome.and_then(|_| self.start(run, "a field", &[]));
            }
            for place in &*places {
                instance.set(&mut self.heap, *place, other.get(*place));
            }
            let renewal = self.renewal.as_mut().expect("something is being changed");
            (renewal.working, _) = (None, renewal.unfinished.pop());
            outcome?;
        }
    }
}

// Reading what has changed

/// A file of the program that runs.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    Main,
    Imported(usize),
}

/// A file that has to be gone through.
struct Part {
    which: Which,
    globals: Gc<Globals>,
    /// What it said when it was last gone through, and what it says now.
    old: SourceId,
    new: SourceId,
}

/// What a file says, without its blanks and comments.
struct Words {
    source: SourceId,
    spans: Vec<Span>,
}

impl Words {
    fn of(machine: &mut Machine, source: SourceId) -> Words {
        let mut scanner = Scanner::new(&machine.sources, source, &mut machine.names);
        let mut spans = Vec::new();
        loop {
            let token = scanner.token();
            if token.kind == TokenKind::EndOfFile {
                return Words { source, spans };
            }
            spans.push(token.span);
        }
    }

    /// The words of a part of it, for comparing.
    fn within(&self, machine: &Machine, span: Span) -> String {
        let text = machine.sources.text(self.source);
        let first = self.spans.partition_point(|word| word.start < span.start);
        let words = self.spans[first..].iter().take_while(|word| word.end <= span.end);
        words.flat_map(|word| [word.of(text), "\n"]).collect()
    }
}

/// How the statements of a file are written.
struct Spelling {
    words: Words,
    /// What variables are given, by all the names that a statement declares.
    variables: HashMap<Vec<Symbol>, String>,
    /// The fields and cases of classes.
    fields: HashMap<(Symbol, Symbol), String>,
    /// Everything that declares nothing.
    others: HashSet<String>,
}

impl Spelling {
    fn of(machine: &mut Machine, tree: &Tree) -> Spelling {
        let words = Words::of(machine, tree.source);
        let (variables, fields_of) = (HashMap::new(), HashMap::new());
        let mut written = Spelling { words, variables, fields: fields_of, others: HashSet::new() };
        for statement in &tree.body.statements {
            if let Stmt::Declare { target, value, .. } = statement {
                let text = written.words.within(machine, declaration(tree, target, *value));
                written.variables.insert(symbols(target), text);
            } else if let Some(class) = class(tree, statement) {
                for (name, value) in fields(&class) {
                    let text = value.map(|value| written.words.within(machine, tree[value].whole));
                    written.fields.insert((class.name.symbol, name), text.unwrap_or_default());
                }
            } else if let Some(span) = other(tree, statement) {
                let text = written.words.within(machine, span);
                written.others.insert(text);
            }
        }
        written
    }
}

fn symbols(target: &Target) -> Vec<Symbol> {
    target.names().iter().map(|name| name.symbol).collect()
}

/// From the first name of a declaration to the end of its value.
fn declaration(tree: &Tree, target: &Target, value: Option<ExprId>) -> Span {
    let start = begin(tree, target);
    let end = value.map(|value| tree[value].whole.end);
    Span { start, end: end.unwrap_or(start) }
}

fn begin(tree: &Tree, target: &Target) -> u32 {
    match target {
        Target::Place(place) => place_begin(tree, place),
        Target::List { span, .. } | Target::Map { span, .. } => span.start,
    }
}

fn place_begin(tree: &Tree, place: &Place) -> u32 {
    match place {
        Place::Name(name) => name.span.start,
        Place::Property { object, .. } | Place::Index { object, .. } => tree[*object].whole.start,
    }
}

/// The class, or anything else with members, that a statement declares.
fn class<'a>(tree: &'a Tree, statement: &Stmt) -> Option<Declaration<'a>> {
    let Stmt::Expression(id) = statement else { return None };
    Declaration::of(&tree[*id].kind)
}

/// The fields and cases that have a value, or could have one.
fn fields(class: &Declaration<'_>) -> Vec<(Symbol, Option<ExprId>)> {
    let fields = class.members.iter().filter_map(|member| match &member.kind {
        MemberKind::Field { name, value } | MemberKind::Case { name, value } => {
            Some((name.symbol, *value))
        }
        _ => None,
    });
    fields.collect()
}

/// Where a statement is that neither declares nor imports anything.
fn other(tree: &Tree, statement: &Stmt) -> Option<Span> {
    let to = |start, value: ExprId| Span { start, end: tree[value].whole.end };
    Some(match statement {
        Stmt::Declare { .. } => return None,
        Stmt::Expression(id) => match &tree[*id].kind {
            ExprKind::Import(_) => return None,
            ExprKind::Function(function) if function.name.is_some() => return None,
            kind if Declaration::of(kind).is_some() => return None,
            _ => tree[*id].whole,
        },
        Stmt::Assign { target, value, .. } => to(begin(tree, target), *value),
        Stmt::Compound { target, value, .. } => to(place_begin(tree, target), *value),
        Stmt::Return { value, span } => value.map_or(*span, |value| to(span.start, value)),
        Stmt::Assert(id) => tree[*id].whole,
        // The parser refuses it outside of a function.
        Stmt::Yield { .. } => return None,
    })
}

/// Whether an expression only puts together what it names, so that working it out again
/// does nothing else, and one of the names is among some.
fn follows(tree: &Tree, id: ExprId, changed: &HashSet<Symbol>) -> bool {
    let mut names_one = false;
    let mut waiting = vec![id];
    while let Some(id) = waiting.pop() {
        match &tree[id].kind {
            ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Integer(_)
            | ExprKind::Decimal(_)
            | ExprKind::String(_) => {}
            ExprKind::Name(name) => names_one |= changed.contains(name),
            ExprKind::Template { values, .. }
            | ExprKind::Children { parts: values, .. }
            | ExprKind::List(values) => waiting.extend(values),
            ExprKind::Map(entries) => {
                for (key, value) in entries {
                    waiting.push(*value);
                    if let MapKey::Value(key) = key {
                        waiting.push(*key);
                    }
                }
            }
            ExprKind::Spread(only)
            | ExprKind::Unary(_, only)
            | ExprKind::Maybe(only)
            | ExprKind::Chain(only)
            | ExprKind::Property { object: only, .. } => waiting.push(*only),
            ExprKind::Binary(_, left, right)
            | ExprKind::Logical(_, left, right)
            | ExprKind::Fallback(left, right)
            | ExprKind::Index { object: left, index: right } => waiting.extend([left, right]),
            ExprKind::Ternary { condition, then, otherwise } => {
                waiting.extend([condition, then, otherwise]);
            }
            _ => return false,
        }
    }
    names_one
}

impl Machine {
    /// Changes one of the files of the program that runs. See
    /// [`Interpreter::reload`](crate::Interpreter::reload).
    pub fn reload(&mut self, name: &str, text: &str) -> Result<Option<Reloaded>, Vec<Fault>> {
        if self.program_waits() {
            let message = "a program can't be changed while it waits outside of its functions";
            let fault = Fault::new(Kind::Value, message)
                .with_help("change it again once it has got to its end");
            return Err(vec![fault]);
        }
        self.frames.clear();
        self.files.forget_unfinished();
        self.renewal = None;
        let name = name.replace('\\', "/");
        let Some((mut parts, changed)) = self.parts_of_program(&name) else { return Ok(None) };

        // Nothing is touched before it is certain that the file can be read.
        let source = self.sources.add(name, text);
        if let Which::Imported(file) = parts[changed].which {
            self.files.is_now(file, source);
        }
        let tree = parser::parse(&self.sources, source, &mut self.names)?;
        let scratch = self.heap.add(Globals::default());
        self.compile_file(&tree, scratch).map_err(|fault| vec![*fault])?;
        parts[changed].new = source;
        match parts[changed].which {
            Which::Main => self.program = Some(source),
            Which::Imported(file) => {
                self.files.becomes(file, source, compiler::exports(&tree).into());
            }
        }

        let mut reloaded = Reloaded::default();
        let mut faults = Vec::new();
        self.renewal = Some(Box::default());
        let trees = self.trees(&parts)?;
        let imports = self.imports(&parts, &trees);
        for part in in_order(changed, &imports) {
            let is_over = self.change_file(&parts[part], &trees[part], &mut reloaded, &mut faults);
            if is_over {
                break;
            }
        }
        if let Err(fault) = self.settle_all() {
            faults.push(*fault);
        }
        self.renewal = None;
        if faults.is_empty() || self.exit.is_some() { Ok(Some(reloaded)) } else { Err(faults) }
    }

    /// Every file that has run, and which of them has a name.
    fn parts_of_program(&self, name: &str) -> Option<(Vec<Part>, usize)> {
        let main = self.session.zip(self.program).map(|(globals, source)| Part {
            which: Which::Main,
            globals,
            old: source,
            new: source,
        });
        let imported = self.files.done().map(|(file, source, globals)| Part {
            which: Which::Imported(file),
            globals,
            old: source,
            new: source,
        });
        let parts: Vec<Part> = main.into_iter().chain(imported).collect();
        let is_it = |part: &Part| self.sources.name(part.old).replace('\\', "/") == name;
        let changed = parts.iter().position(is_it)?;
        Some((parts, changed))
    }

    fn trees(&mut self, parts: &[Part]) -> Result<Vec<Tree>, Vec<Fault>> {
        let read = |part: &Part| parser::parse(&self.sources, part.new, &mut self.names);
        parts.iter().map(read).collect()
    }

    /// Which of the files each of them imports.
    fn imports(&mut self, parts: &[Part], trees: &[Tree]) -> Vec<Vec<usize>> {
        let mut imports = Vec::new();
        for tree in trees {
            let paths = tree.expressions.iter().filter_map(|expression| match &expression.kind {
                ExprKind::Import(import) => Some(import.path),
                _ => None,
            });
            let paths: Vec<Symbol> = paths.collect();
            let files = paths.into_iter().filter_map(|path| {
                let name = self.names.shared(path);
                let file = self.files.found(tree.source, &name)?;
                parts.iter().position(|part| part.which == Which::Imported(file))
            });
            imports.push(files.collect());
        }
        imports
    }

    /// Runs what has changed in a file, and makes the rest go over to what it imports now.
    /// It answers whether the program has ended itself.
    fn change_file(
        &mut self,
        part: &Part,
        tree: &Tree,
        reloaded: &mut Reloaded,
        faults: &mut Vec<Fault>,
    ) -> bool {
        let globals = part.globals;
        let new = Spelling::of(self, tree);
        let old = if part.old == part.new {
            None
        } else {
            let old = parser::parse(&self.sources, part.old, &mut self.names).ok();
            old.map(|old| {
                self.forget_missing(&old, tree, globals);
                Spelling::of(self, &old)
            })
        };
        let old = old.as_ref().unwrap_or(&new);
        self.declare_all(tree, globals);

        // The names that mean something else than they did.
        let mut changed: HashSet<Symbol> = HashSet::new();
        // What is run is a tree with a single statement.
        let mut single = Tree {
            source: tree.source,
            body: Default::default(),
            exports: Vec::new(),
            stars: tree.stars.clone(),
            expressions: tree.expressions.clone(),
        };
        for statement in &tree.body.statements {
            if let Some(span) = other(tree, statement) {
                let is_repeated = self.is_repeated(tree, statement, globals);
                if !is_repeated && old.others.contains(&new.words.within(self, span)) {
                    continue;
                }
                // Doing it now would be wrong for anything else than an assignment.
                if !is_repeated && !matches!(statement, Stmt::Assign { .. }) {
                    let span = Span { end: span.start, ..span };
                    let place = self.sources.locate(Position { source: tree.source, span });
                    reloaded.later.extend(place.map(|place| place.line));
                    continue;
                }
            } else if !begins_again(tree, statement, globals, [old, &new], &changed) {
                continue;
            }

            let mut names = declared(tree, statement);
            if let Some(path) = everything_of(tree, statement) {
                names.extend(self.offered(tree.source, path).unwrap_or_default());
            }
            let before = names.iter().map(|name| globals.known(*name)).collect();
            self.renewal.as_mut().expect("something is being changed").before = before;
            let is_code = self.expect(tree, statement, globals, [old, &new], &changed);
            single.body.statements = vec![statement.clone()];
            // Making a function or a class runs nothing of the program.
            let settled = if is_code { Ok(()) } else { self.settle_all() };
            let outcome = settled.and_then(|()| {
                let chunk = self.compile(&single, Whole::Text, globals, Rc::default())?;
                self.execute(chunk, globals)?;
                // What comes next may need what this waits for. The rest of the program goes
                // on meanwhile, which it may, since all is right again by now.
                self.finish_statement()
            });
            if self.exit.is_some() {
                return true;
            }
            if let Err(fault) = outcome {
                faults.push(*fault);
                if self.is_stopped() {
                    return true;
                }
            }
            self.keep_statics();
            let renewal = self.renewal.as_mut().expect("something is being changed");
            for (name, before) in names.iter().zip(mem::take(&mut renewal.before)) {
                let after = self.keep_function(tree, statement, *name, before, part.old, globals);
                let is_same = match (before, after) {
                    (Some(before), Some(after)) => ops::same(before, after),
                    (None, None) => true,
                    _ => false,
                };
                if !is_same {
                    changed.insert(*name);
                }
            }
        }
        false
    }

    /// Lets go of the names that a file does not declare any more.
    fn forget_missing(&mut self, old: &Tree, new: &Tree, globals: Gc<Globals>) {
        let names = |tree: &Tree| -> HashSet<Symbol> {
            tree.body.statements.iter().flat_map(|statement| declared(tree, statement)).collect()
        };
        names(old).difference(&names(new)).for_each(|name| globals.forget(*name));
    }

    /// Notes what a file declares, for the code that is compiled before that.
    fn declare_all(&mut self, tree: &Tree, globals: Gc<Globals>) {
        for statement in &tree.body.statements {
            let (constant, wanted) = match statement {
                Stmt::Declare { target, constant, wanted, .. } => {
                    let is_plain = matches!(target, Target::Place(_));
                    (*constant, wanted.as_ref().filter(|_| is_plain))
                }
                _ => (false, None),
            };
            let source = tree.source;
            let wanted =
                wanted.map(|wanted| Rc::new(WrittenType { wanted: wanted.clone(), source }));
            for name in declared(tree, statement) {
                globals.declare(globals.place(name), constant, wanted.clone());
            }
        }
    }

    /// Whether a statement calls a function that the host wants called again.
    fn is_repeated(&self, tree: &Tree, statement: &Stmt, globals: Gc<Globals>) -> bool {
        let Stmt::Expression(id) = statement else { return false };
        let known = |id: ExprId| match tree[id].kind {
            ExprKind::Name(name) => globals.known(name),
            _ => None,
        };
        let native = match &tree[*id].kind {
            ExprKind::Call { callee, .. } => match known(*callee) {
                Some(Value::Native(native)) => Some(native),
                _ => None,
            },
            ExprKind::Method { object, name, .. } => match known(*object) {
                Some(Value::Module(module)) => module.methods.get(&name.symbol).copied(),
                _ => None,
            },
            _ => None,
        };
        native.is_some_and(|native| self.repeated.contains(&native))
    }

    /// Prepares for a statement that is about to be run, and answers whether all that it
    /// does is to make a function or a class.
    fn expect(
        &mut self,
        tree: &Tree,
        statement: &Stmt,
        globals: Gc<Globals>,
        [old, new]: [&Spelling; 2],
        changed: &HashSet<Symbol>,
    ) -> bool {
        let renewal = self.renewal.as_mut().expect("something is being changed");
        (renewal.old, renewal.placed, renewal.has_statics) = (None, None, false);
        renewal.kept.clear();
        renewal.changed.clear();
        let Some(class) = class(tree, statement) else {
            return match statement {
                Stmt::Expression(id) => is_function(tree, *id),
                Stmt::Declare { value, .. } => value.is_some_and(|value| is_function(tree, value)),
                _ => false,
            };
        };
        let name = class.name.symbol;
        renewal.old = globals.known(name);
        for (field, value) in fields(&class) {
            let key = (name, field);
            let is_same = old.fields.get(&key) == new.fields.get(&key)
                && !value.is_some_and(|value| follows(tree, value, changed));
            let is_known = old.fields.contains_key(&key);
            // A case is what it was to whoever has it, even if its value is another.
            if is_known && (is_same || class.sort == Sort::Enum) {
                renewal.kept.insert(field);
            } else if is_known {
                renewal.changed.insert(field);
            }
        }
        let statics = class.members.iter().filter(|member| member.is_static);
        let mut statics = statics.filter_map(|member| match member.kind {
            MemberKind::Field { name, .. } => Some(name.symbol),
            _ => None,
        });
        let has_old = matches!(renewal.old, Some(Value::Class(_)));
        renewal.has_statics = statics.any(|name| !has_old || !renewal.kept.contains(&name));
        true
    }

    /// Gives the static fields back what they had, where that is to be kept.
    fn keep_statics(&mut self) {
        let renewal = self.renewal.as_mut().expect("something is being changed");
        (renewal.old, renewal.placed) = (None, None);
        for (cell, value) in mem::take(&mut renewal.statics) {
            self.heap.assign(&cell, value);
        }
    }

    /// Lets a function that was there take on what the new one of that name does, so that
    /// whoever has it does the same. It answers what the name means now.
    fn keep_function(
        &mut self,
        tree: &Tree,
        statement: &Stmt,
        name: Symbol,
        before: Option<Value>,
        old: SourceId,
        globals: Gc<Globals>,
    ) -> Option<Value> {
        let after = globals.known(name)?;
        let makes_one = match statement {
            Stmt::Expression(id) => is_function(tree, *id),
            // Another function could be in a variable by now.
            Stmt::Declare { value: Some(value), constant: true, .. } => is_function(tree, *value),
            _ => false,
        };
        if makes_one
            && let (Some(Value::Function(before)), Value::Function(new)) = (before, after)
            && before != new
            && before.chunk.source == Some(old)
            && before.chunk.shared.is_empty()
            && before.chunk.is_method == new.chunk.is_method
        {
            let renewal = self.renewal.as_mut().expect("something is being changed");
            renewal.replaces(&before.chunk, &new.chunk);
            let place = globals.find(name).expect("it has a value");
            globals.set(&mut self.heap, place, Value::Function(before));
            return Some(Value::Function(before));
        }
        Some(after)
    }
}

/// Whether a statement that declares something has to be run.
fn begins_again(
    tree: &Tree,
    statement: &Stmt,
    globals: Gc<Globals>,
    [old, new]: [&Spelling; 2],
    changed: &HashSet<Symbol>,
) -> bool {
    let Stmt::Declare { target, value, constant, .. } = statement else { return true };
    let names = symbols(target);
    old.variables.get(&names) != new.variables.get(&names)
        || names.iter().any(|name| globals.known(*name).is_none())
        || *constant
            && value.is_some_and(|value| is_function(tree, value) || follows(tree, value, changed))
}

fn is_function(tree: &Tree, id: ExprId) -> bool {
    matches!(tree[id].kind, ExprKind::Function(_))
}

/// The path that a statement imports everything from, if it does that.
fn everything_of(tree: &Tree, statement: &Stmt) -> Option<Symbol> {
    let Stmt::Expression(id) = statement else { return None };
    match &tree[*id].kind {
        ExprKind::Import(import) if import.everything => Some(import.path),
        _ => None,
    }
}

/// The names that a statement declares outside any block.
fn declared(tree: &Tree, statement: &Stmt) -> Vec<Symbol> {
    match statement {
        Stmt::Declare { target, .. } => symbols(target),
        Stmt::Expression(id) => match &tree[*id].kind {
            ExprKind::Function(function) => function.name.iter().map(|name| name.symbol).collect(),
            ExprKind::Import(import) => {
                let names = import.names.iter().map(|(_, name)| name.symbol);
                names.chain(import.module_name()).collect()
            }
            kind => Declaration::of(kind).iter().map(|class| class.name.symbol).collect(),
        },
        _ => Vec::new(),
    }
}

/// The files that have to be gone through once one has changed: that one, and all that
/// import it, however far around. Each comes after the ones that it imports.
fn in_order(changed: usize, imports: &[Vec<usize>]) -> Vec<usize> {
    let mut is_affected = vec![false; imports.len()];
    is_affected[changed] = true;
    loop {
        let more = (0..imports.len()).filter(|file| {
            !is_affected[*file] && imports[*file].iter().any(|imported| is_affected[*imported])
        });
        let more: Vec<usize> = more.collect();
        if more.is_empty() {
            break;
        }
        more.into_iter().for_each(|file| is_affected[file] = true);
    }
    let mut order: Vec<usize> = Vec::new();
    while let Some(next) = (0..imports.len()).find(|file| {
        let is_ready = |imported: &usize| {
            !is_affected[*imported] || order.contains(imported) || imported == file
        };
        is_affected[*file] && !order.contains(file) && imports[*file].iter().all(is_ready)
    }) {
        order.push(next);
    }
    // There are no circles, except through imports inside functions.
    let rest = (0..imports.len()).filter(|file| is_affected[*file] && !order.contains(file));
    let rest: Vec<usize> = rest.collect();
    order.extend(rest);
    order
}
