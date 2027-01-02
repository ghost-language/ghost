//! `ghost check`: finding what is wrong with programs without running them.
//!
//! Only what is certain to fail once the program gets there is reported, in the same
//! words as if it had. The rules are not written down here a second time: the compiler
//! says which names stand for nothing, and the classes, traits, interfaces and enums at
//! the top of each file are really made, from an outline without any code in it. What
//! the program does with them is then put to the functions that the machine asks.
//!
//! A value is only known if its name can't stand for anything else: it is declared once,
//! and nothing assigns to it. Of everything else nothing is said.

pub(crate) mod asking;
mod guess;
pub(crate) mod reference;
mod types;
mod unused;

use self::asking::Source;
use self::guess::{FUEL, Notes, Put, Step};
use self::types::{Given, given_by};
use super::class::not_a_class;
use super::import::{kept_private, not_found, nothing_to_take, place, reason};
use super::{Machine, not_callable, tag};
use crate::bindings::{Binding, From, contains};
use crate::bytecode::Nature;
use crate::class::{Class, Member as ClassMember};
use crate::compiler::{self, Declaration, Findings, Stars, Unknown, Whole};
use crate::explain::explain_all;
use crate::fault::{Clue, Fault, Kind};
use crate::host::{HostClass, Own};
use crate::interpreter::broken;
use crate::library::arguments::{check_count, too_few};
use crate::library::{options, terminal};
use crate::map::Key;
use crate::matrix::{Form, Numbers};
use crate::names::Symbol;
use crate::ops::fault;
use crate::parser::{self, is_package, scheme};
use crate::render::Look;
use crate::source::{Position, SourceId, Span};
use crate::tree::{
    Block, Expr, ExprId, ExprKind, Function, Import, Member, MemberKind, Name, Place, Stmt, Target,
    Tree,
};
use crate::value::{
    Gc, Globals, Map, Member as ModuleMember, Module, Native, Outcome, Pattern, Value,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::{env, fs, io, mem};

/// How many names in a row are followed to find out what one stands for.
const MAX_STEPS: usize = 8;

/// Finds what is wrong with programs without running them.
///
/// ```
/// let mut checker = ghost_lang::Checker::new();
/// checker.add_text("main.gs", "function greet(name) { console.log(nam); }");
/// let faults = checker.finish();
/// assert_eq!(faults[0].message, "there is no variable called `nam`");
/// ```
pub struct Checker {
    machine: Machine,
    /// The folder that files are named from, and the last one looked in for an import.
    root: PathBuf,
    files: Vec<File>,
    /// Which one each path is, or `None` if it could not be read as a program.
    by_path: HashMap<PathBuf, Option<usize>>,
    /// What files say that are being edited, whatever is on the disk.
    lent: HashMap<PathBuf, String>,
    /// What was added for a question, and is read once that is asked.
    added: Vec<PathBuf>,
    faults: Vec<Fault>,
    /// Whether it is there to answer questions, and not to find faults.
    is_asking: bool,
    /// What the pages say about what comes with Ghost.
    said: Rc<reference::Said>,
}

/// A file that could be read.
struct File {
    source: SourceId,
    path: PathBuf,
    tree: Rc<Tree>,
    /// What is known of the names at the top of it.
    globals: Gc<Globals>,
    unknown: Vec<Unknown>,
    /// The names it takes from other files: which file, and what the name is there.
    taken: HashMap<Symbol, (usize, Symbol)>,
    /// The names that stand for a whole file.
    whole: HashMap<Symbol, usize>,
    /// What each import has found, by where its path is, if somebody asks.
    found: Vec<(u32, Source)>,
}

/// What an import finds.
enum Found {
    Module(Gc<Module>),
    /// A function that is registered by itself.
    Alone(Value),
    File(usize),
}

impl Default for Checker {
    fn default() -> Self {
        Checker::new()
    }
}

impl Checker {
    /// One that names files from the current folder.
    pub fn new() -> Checker {
        Checker {
            machine: Machine::new(Box::new(io::sink())),
            root: env::current_dir().unwrap_or_default(),
            files: Vec::new(),
            by_path: HashMap::new(),
            lent: HashMap::new(),
            added: Vec::new(),
            faults: Vec::new(),
            is_asking: false,
            said: Rc::default(),
        }
    }

    /// Says which folder reports name files from. It is also the last one in which the
    /// files are looked for that others import.
    pub fn set_directory(&mut self, directory: impl AsRef<Path>) {
        let directory = directory.as_ref();
        self.root = std::path::absolute(directory).unwrap_or_else(|_| directory.into());
    }

    /// Adds a module that programs can import, as [`crate::Interpreter::add_module`] does.
    /// Nothing of it is called.
    ///
    /// # Panics
    ///
    /// For the same reasons.
    pub fn add_module(&mut self, scheme: &'static str, module: crate::host::Module) {
        self.machine.add_module(scheme, module);
    }

    /// Adds a program that is not in a file, or not yet.
    pub fn add_text(&mut self, name: &str, text: &str) {
        if self.is_asking {
            let path = tidy(&self.root.join(name));
            self.lent.insert(path.clone(), text.to_owned());
            self.added.push(path);
            return;
        }
        self.guarded(|checker| {
            checker.read(checker.root.join(name), name, text);
        });
    }

    /// Says what a file is to be taken to say, as an editor has it. Nothing is read until
    /// [`Checker::add_file`] adds it or another file imports it, so files that import each other
    /// can be lent in any order. It counts until the next answer.
    ///
    /// ```
    /// let mut checker = ghost_lang::Checker::new();
    /// checker.lend_text("main.gs", "import { Player } from \"player\";\nnew Player().jump();");
    /// checker.lend_text("player.gs", "export class Player { walk() {} }");
    /// checker.add_file("main.gs")?;
    /// assert_eq!(checker.finish()[0].message, "class `Player` has no method `jump`");
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn lend_text(&mut self, name: &str, text: &str) {
        self.lent.insert(tidy(&self.root.join(name)), text.to_owned());
    }

    /// What is in a file, or in what was lent for it.
    fn text_of(&self, path: &Path) -> io::Result<String> {
        match self.lent.get(path) {
            Some(text) => Ok(text.clone()),
            None => fs::read(path).map(|text| String::from_utf8_lossy(&text).into_owned()),
        }
    }

    /// Adds a file, and those it imports. Nothing is read twice.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        // Without the `.` and `..` in it, so that an import finds the same one.
        let path = tidy(&self.root.join(path));
        if !self.by_path.contains_key(&path) {
            let text = self.text_of(&path)?;
            if self.is_asking {
                // Until then it isn't known what the file says that is asked about, which
                // this one may import.
                self.lent.insert(path.clone(), text);
                self.added.push(path);
                return Ok(());
            }
            self.guarded(|checker| {
                let name = checker.name(&path);
                checker.read(path, &name, &text);
            });
        }
        Ok(())
    }

    /// Reads what was added for a question.
    fn read_added(&mut self) {
        for path in mem::take(&mut self.added) {
            if !self.by_path.contains_key(&path)
                && let Ok(text) = self.text_of(&path)
            {
                let name = self.name(&path);
                self.read(path, &name, &text);
            }
        }
    }

    /// How many files have been read, those that others import included.
    pub fn count(&self) -> usize {
        self.by_path.len()
    }

    /// Everything that is wrong with what was added, in the order it was read.
    pub fn finish(&mut self) -> Vec<Fault> {
        self.guarded(Checker::read_added);
        self.guarded(Checker::look_at_uses);
        let mut faults = mem::take(&mut self.faults);
        faults.sort_by_key(|fault| {
            fault.position.map(|at| (at.source.number(), at.span.start, at.span.end))
        });
        // What isn't there can't be used.
        let wrong: HashSet<_> = faults
            .iter()
            .filter(|fault| fault.kind != Kind::Unused)
            .map(|fault| fault.position)
            .collect();
        faults.retain(|fault| fault.kind != Kind::Unused || !wrong.contains(&fault.position));
        faults.dedup_by(|second, first| {
            first.position == second.position && first.message == second.message
        });
        explain_all(&mut faults, &self.machine.sources);
        self.files.clear();
        self.by_path.clear();
        self.lent.clear();
        self.machine.files.let_go();
        faults
    }

    /// Everything that is wrong, in one report.
    pub fn render_all(&self, faults: &[Fault], look: impl Into<Look>) -> String {
        crate::render::reports(faults, &self.machine.sources, look.into())
    }

    /// The same for programs that read reports: an object with a list of `problems`.
    pub fn to_json(&self, faults: &[Fault]) -> String {
        crate::render::json(faults, &self.machine.sources)
    }

    /// Nothing should panic, as for [`crate::Interpreter`].
    fn guarded(&mut self, work: impl FnOnce(&mut Checker)) {
        if catch_unwind(AssertUnwindSafe(|| work(self))).is_err() {
            self.faults.push(broken());
        }
    }

    fn note(&mut self, source: SourceId, span: Span, mut fault: Box<Fault>) {
        fault.position.get_or_insert(Position { source, span });
        // It stands for a value like the one there will be, and is not that one.
        fault.clues.retain(|clue| !matches!(clue, Clue::Value(..)));
        self.faults.push(*fault);
    }

    // Reading files

    /// What reports call a file.
    fn name(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }

    /// Reads a program and all that it imports. Each file is looked at once those it
    /// needs have been. A chain of them can be longer than there is room for calls.
    fn read(&mut self, path: PathBuf, name: &str, text: &str) {
        // Files that wait for others, and how far each has been searched for imports.
        let mut waiting: Vec<(usize, usize)> = Vec::new();
        waiting.extend(self.open(path, name, text).map(|file| (file, 0)));
        while let Some((file, from)) = waiting.last_mut() {
            let (index, tree) = (*file, self.files[*file].tree.clone());
            let Some(expression) = tree.expressions.get(*from) else {
                waiting.pop();
                self.look_at_file(index);
                continue;
            };
            *from += 1;
            let ExprKind::Import(import) = &expression.kind else { continue };
            let asked = self.machine.names.shared(import.path);
            let path = match scheme(&asked) {
                Some(_) => None,
                None => self.locate(index, &asked),
            };
            // One that can't be read is reported with the file that wants it.
            if let Some(path) = path.filter(|path| !self.by_path.contains_key(path))
                && let Ok(text) = self.text_of(&path)
            {
                let name = self.name(&path);
                let opened = self.open(path, &name, &text);
                waiting.extend(opened.map(|file| (file, 0)));
            }
        }
    }

    /// Parses a file.
    fn open(&mut self, path: PathBuf, name: &str, text: &str) -> Option<usize> {
        self.by_path.insert(path.clone(), None);
        let source = self.machine.sources.add(name, text);
        let (sources, names) = (&self.machine.sources, &mut self.machine.names);
        let tree = if self.is_asking {
            Rc::new(parser::parse_what_there_is(sources, source, names))
        } else {
            match parser::parse(sources, source, names) {
                Ok(tree) => Rc::new(tree),
                Err(faults) => {
                    self.faults.extend(faults);
                    return None;
                }
            }
        };
        let globals = self.machine.heap.add(Globals::default());
        self.machine.files.keep(globals);
        let index = self.files.len();
        self.files.push(File {
            source,
            path: path.clone(),
            tree,
            globals,
            unknown: Vec::new(),
            taken: HashMap::new(),
            whole: HashMap::new(),
            found: Vec::new(),
        });
        self.by_path.insert(path, Some(index));
        Some(index)
    }

    /// Finds out what the names at the top of a file stand for, and what is wrong with it
    /// as far as the compiler can tell.
    fn look_at_file(&mut self, index: usize) {
        let File { tree, globals, .. } = &self.files[index];
        let (tree, globals) = (tree.clone(), *globals);
        let mut stars = Stars::default();
        let mut all_read = true;
        let mut missing = HashSet::new();
        for (number, expression) in tree.expressions.iter().enumerate() {
            let ExprKind::Import(import) = &expression.kind else { continue };
            let is_statement = |statement: &Stmt| matches!(statement, Stmt::Expression(id) if id.0 as usize == number);
            let at_top = tree.body.statements.iter().any(is_statement);
            let found = self.look_at_import(index, import, expression.span, at_top);
            if found.is_none() {
                missing.insert(import.path_span);
            }
            match found {
                Some(names) if import.everything => {
                    stars.insert(import.path, names);
                }
                None if import.everything => all_read = false,
                _ => {}
            }
        }

        if self.is_asking {
            // What is only half written can't be compiled, and nobody wants to know why.
            self.make_classes(&tree, globals, None);
            return;
        }
        let findings = self.machine.look_through(&tree, &stars);
        // Where a name is misspelled, the right one looks as if nobody used it.
        if findings.faults.is_empty() && findings.unknown.is_empty() && !findings.runs_text {
            let source = self.files[index].source;
            for (span, fault) in unused::unused(&tree, &self.machine.names, &missing) {
                self.note(source, span, fault);
            }
        }
        self.faults.extend(findings.faults);
        if all_read {
            self.files[index].unknown = findings.unknown;
        }
        // A name that nothing declares can't be a class either.
        let is_closed = all_read && !findings.runs_text;
        let starred: HashSet<Symbol> = stars.values().flatten().copied().collect();
        self.make_classes(&tree, globals, is_closed.then_some(&starred));
    }

    /// Finds what an import means and checks that it has what is asked of it. Answers
    /// all the names it has, unless it can't be read.
    fn look_at_import(
        &mut self,
        index: usize,
        import: &Import,
        span: Span,
        at_top: bool,
    ) -> Option<Vec<Symbol>> {
        let source = self.files[index].source;
        let found = match self.find_import(index, import) {
            Ok(found) => found?,
            Err(fault) => {
                self.note(source, span, fault);
                return None;
            }
        };
        if self.is_asking {
            let source = match &found {
                Found::Module(module) => Source::Module(*module),
                Found::Alone(value) => Source::Alone(*value),
                Found::File(file) => Source::File(*file),
            };
            self.files[index].found.push((import.path_span.start, source));
        }
        let globals = self.files[index].globals;
        let whole = import.module_name().filter(|_| at_top);
        let mut names = import.names.clone();
        let offered: Vec<Symbol> = match &found {
            Found::Module(module) => module.members.iter().map(|member| member.0).collect(),
            Found::Alone(_) => Vec::new(),
            Found::File(file) => {
                self.files[*file].tree.exports.iter().map(|names| names.0.symbol).collect()
            }
        };
        if import.everything {
            names = offered
                .iter()
                .map(|symbol| Name { symbol: *symbol, span })
                .map(|n| (n, n))
                .collect();
        }
        match found {
            Found::Alone(value) => {
                if let Some(name) = whole {
                    globals.fill(name, value);
                }
                if !names.is_empty() || import.everything {
                    let fault = nothing_to_take(self.machine.names.text(import.path));
                    self.note(source, span, fault);
                }
            }
            Found::Module(module) => {
                if let Some(name) = whole {
                    globals.fill(name, Value::Module(module));
                }
                for (outside, here) in names {
                    match module.member(outside.symbol) {
                        Some(ModuleMember::Method(native)) if at_top => {
                            globals.fill(here.symbol, Value::Native(native));
                        }
                        // A class or a function that the library has in Ghost.
                        Some(ModuleMember::Part(part)) if at_top => {
                            if let Ok(value) = part.get(&mut self.machine) {
                                globals.fill(here.symbol, value);
                            }
                        }
                        Some(ModuleMember::Class(class))
                            if at_top && (self.is_asking || class.own.is_some()) =>
                        {
                            globals.fill(here.symbol, Value::Maker(class));
                        }
                        Some(_) => {}
                        None => {
                            let path = self.machine.names.intern(module.name);
                            let offered = offered.iter().copied();
                            let fault = self.machine.not_offered(path, outside.symbol, offered);
                            self.note(source, outside.span, fault);
                        }
                    }
                }
            }
            Found::File(file) => {
                if let Some(name) = whole {
                    self.files[index].whole.insert(name, file);
                }
                let other = self.files[file].tree.clone();
                for (outside, here) in names {
                    let mut exports = other.exports.iter();
                    let inside = exports.find(|export| export.0.symbol == outside.symbol);
                    if let Some((_, inside)) = inside {
                        if at_top {
                            self.files[index].taken.insert(here.symbol, (file, inside.symbol));
                            let there = self.files[file].globals;
                            if let Some(value) = there.known(inside.symbol) {
                                globals.fill(here.symbol, value);
                            }
                        }
                        continue;
                    }
                    let is_there = |known: &Binding| {
                        known.name.symbol == outside.symbol && known.scope == other.body.span
                    };
                    let fault = if other.bindings().iter().any(is_there) {
                        kept_private(&self.machine.names, import.path, outside.symbol)
                    } else {
                        let offered = offered.iter().copied();
                        self.machine.not_offered(import.path, outside.symbol, offered)
                    };
                    self.note(source, outside.span, fault);
                }
            }
        }
        Some(offered)
    }

    /// What a path stands for, or `None` for a file with a mistake that is known by now.
    fn find_import(&mut self, index: usize, import: &Import) -> Outcome<Option<Found>> {
        let asked = self.machine.names.shared(import.path);
        if let Some((scheme, name)) = scheme(&asked) {
            if import.module_name().is_none() {
                return self
                    .machine
                    .registered_module(scheme, name)
                    .map(|m| Some(Found::Module(m)));
            }
            return Ok(Some(match self.machine.registered(scheme, name)? {
                Value::Module(module) => Found::Module(module),
                value => Found::Alone(value),
            }));
        }
        let path = self.locate(index, &asked).ok_or_else(|| not_found(&asked))?;
        if let Some(known) = self.by_path.get(&path) {
            return Ok(known.map(Found::File));
        }
        // It has been tried before.
        let why = fs::read(&path).err();
        let why = why.map_or("it could not be opened".into(), |why| reason(&why));
        Err(fault(Kind::System, format!("could not read module `{asked}`: {why}")))
    }

    /// The file that an import in another one is about.
    fn locate(&self, index: usize, asked: &str) -> Option<PathBuf> {
        if is_package(asked) {
            return None;
        }
        let from = &self.files[index].path;
        // One file can be a part of several programs, and each looks in its own folder
        // after that of the file. Which that is can't be known.
        let folders = from.ancestors().skip(1);
        let around = folders.take_while(|folder| folder.starts_with(&self.root));
        let near = from.parent().into_iter().chain(around).chain([&*self.root]);
        let is_there = |path: &PathBuf| {
            self.by_path.contains_key(path) || self.lent.contains_key(path) || path.is_file()
        };
        let mut paths = near.map(|folder| place(folder, asked));
        let path = paths.find(|path| path != from && is_there(path));
        // If nothing else has the name, it imports itself.
        path.or_else(|| Some(from).filter(|from| place(&self.root, asked) == **from).cloned())
    }

    /// Makes what is declared at the top of a file: its functions, and the classes that
    /// are built only on what is known. Reports those that can't be made.
    /// Every name is known but for those in `starred`, unless that is `None`.
    fn make_classes(
        &mut self,
        tree: &Tree,
        globals: Gc<Globals>,
        starred: Option<&HashSet<Symbol>>,
    ) {
        let bindings = tree.bindings();
        let declared: HashSet<Symbol> =
            bindings.iter().filter(|b| b.scope == tree.body.span).map(|b| b.name.symbol).collect();
        let changed: HashSet<Symbol> = tree.changed().iter().map(|name| name.symbol).collect();
        let mut waiting: Vec<ExprId> = Vec::new();
        for statement in &tree.body.statements {
            let Stmt::Expression(id) = statement else { continue };
            let is_named = |function: &Function| function.name.is_some();
            let is_function = matches!(&tree[*id].kind, ExprKind::Function(f) if is_named(f));
            if is_function || Declaration::of(&tree[*id].kind).is_some() {
                waiting.push(*id);
            }
        }
        loop {
            let mut made: HashSet<Symbol> = HashSet::new();
            let mut chosen = Vec::new();
            for id in &waiting {
                let name = match &tree[*id].kind {
                    ExprKind::Function(function) => function.name.expect("it has one").symbol,
                    kind => {
                        let declared_here = Declaration::of(kind).expect("it is one");
                        let is_known = |name: &Name| {
                            let name = name.symbol;
                            let is_builtin = self.machine.builtins.contains_key(&name);
                            !changed.contains(&name)
                                && (made.contains(&name)
                                    || globals.known(name).is_some()
                                    || !declared.contains(&name)
                                        && (is_builtin
                                            || starred.is_some_and(|all| !all.contains(&name))))
                        };
                        if !declared_here.uses().all(is_known) {
                            continue;
                        }
                        declared_here.name.symbol
                    }
                };
                made.insert(name);
                chosen.push(*id);
            }
            let outline = outline(tree, &chosen);
            // Whether there are such types is for the compiler to say, which has them all.
            for name in outline.type_names() {
                globals.place(name);
            }
            let outcome = self
                .machine
                .compile(&outline, Whole::File, globals, Rc::default())
                .and_then(|chunk| self.machine.execute(chunk, globals));
            let Err(fault) = outcome else { return };
            // The rest is made without the one that is wrong.
            let at = fault.position.filter(|at| at.source == tree.source);
            let wrong = at.and_then(|at| {
                chosen.iter().find(|id| contains(tree[**id].whole, at.span)).copied()
            });
            let Some(wrong) = wrong else { return };
            self.faults.push(*fault);
            waiting.retain(|id| *id != wrong);
        }
    }

    // Looking at what the code does

    fn look_at_uses(&mut self) {
        let trees: Vec<Rc<Tree>> = self.files.iter().map(|file| file.tree.clone()).collect();
        let code = Code::of(self, &trees);
        for index in 0..trees.len() {
            self.machine.checking = None;
            for unknown in mem::take(&mut self.files[index].unknown) {
                let home = code.files[index].inside(unknown.span).map(|inside| inside.class);
                let fault = self.machine.unknown_name(unknown.name, home, &unknown.visible);
                self.note(self.files[index].source, unknown.span, fault);
            }
            code.files[index].look(self, &code, index);
        }
        self.machine.checking = None;
    }
}

/// A path without `.` and `..`.
fn tidy(path: &Path) -> PathBuf {
    let mut tidied = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                tidied.pop();
            }
            _ => tidied.push(part),
        }
    }
    tidied
}

/// Copies declarations without the code in them.
fn outline(tree: &Tree, ids: &[ExprId]) -> Tree {
    const NOTHING: ExprId = ExprId(0);
    let mut expressions =
        vec![Expr { kind: ExprKind::Null, span: Span::default(), whole: Span::default() }];
    fn empty(function: &mut Function) {
        function.body.statements = Vec::new();
        for parameter in &mut function.parameters {
            parameter.pattern = None;
            parameter.default = parameter.default.map(|_| NOTHING);
        }
    }
    /// Copies the value of a case, which is written out.
    fn copy(tree: &Tree, id: ExprId, to: &mut Vec<Expr>) -> ExprId {
        let mut copied = tree[id].clone();
        match &mut copied.kind {
            ExprKind::Unary(_, inner) => *inner = copy(tree, *inner, to),
            ExprKind::Missing => copied.kind = ExprKind::Null,
            _ => {}
        }
        to.push(copied);
        ExprId(to.len() as u32 - 1)
    }
    let mut statements = Vec::new();
    for id in ids {
        let mut declared = tree[*id].clone();
        let members = match &mut declared.kind {
            ExprKind::Function(function) => {
                empty(function);
                &mut Vec::new()
            }
            ExprKind::Class(class) => &mut class.members,
            ExprKind::Trait(declared) => &mut declared.members,
            ExprKind::Interface(declared) => &mut declared.members,
            ExprKind::Enum(declared) => &mut declared.members,
            ExprKind::Type(_) => &mut Vec::new(),
            _ => unreachable!("only these are asked for"),
        };
        for member in members {
            let is_typed = member.is_static && member.wanted.is_some();
            match &mut member.kind {
                MemberKind::Field { value, .. } => {
                    *value = value.filter(|_| !is_typed).map(|_| NOTHING);
                }
                MemberKind::Case { value, .. } => {
                    *value = value.map(|value| copy(tree, value, &mut expressions));
                }
                MemberKind::Method(function)
                | MemberKind::Required(function)
                | MemberKind::Get(function)
                | MemberKind::Set(function) => empty(function),
                MemberKind::Given(_) | MemberKind::Assigned(_) | MemberKind::Use(_) => {}
            }
        }
        expressions.push(declared);
        statements.push(Stmt::Expression(ExprId(expressions.len() as u32 - 1)));
    }
    let body = Block { statements, span: tree.body.span };
    Tree { source: tree.source, body, exports: Vec::new(), stars: Vec::new(), expressions }
}

impl Machine {
    /// Compiles a program only to find what is wrong with it.
    fn look_through(&mut self, tree: &Tree, stars: &Stars) -> Findings {
        let mut findings = Findings::default();
        let globals = self.heap.add(Globals::default());
        let around = compiler::Surroundings {
            names: &self.names,
            heap: &mut self.heap,
            builtins: &self.builtins,
            strings: &mut self.strings,
            stars,
            outside: Rc::default(),
            is_hidden: false,
            findings: Some(&mut findings),
        };
        // What it answers is among the findings.
        let _ = compiler::compile(tree, Whole::File, &globals, around);
        findings
    }
}

/// What is known about an expression.
#[derive(Clone, Copy)]
enum Known<'a> {
    Class(Gc<Class>),
    /// An instance of exactly this class.
    Instance(Gc<Class>),
    /// An instance of it or of a class that extends it.
    Kind(Gc<Class>),
    /// `this`, which is one, too.
    This(Inside),
    Module(Gc<Module>),
    Native(Gc<Native>),
    /// A function and the file it is in.
    Function(&'a Function, SourceId),
    /// A function that the library has in Ghost, which is in none of the files.
    Part(Gc<crate::value::Function>),
    File(usize),
    /// A value of this type, but not this one.
    Like(Value),
    // The rest is only known to somebody who asks.
    /// A class of the host's.
    Host(Gc<HostClass>),
    /// An instance of one.
    Object(Gc<HostClass>),
    /// A map that is written out, and the file it is in.
    Written(ExprId, usize),
    /// A map whose type says what is in it, and the file that is written in.
    Shaped(&'a [(Name, crate::tree::Type)], usize),
}

impl Known<'_> {
    /// What sort of function a method of it is.
    fn nature_of(&self, name: Symbol) -> Option<Nature> {
        let (class, is_static) = match self {
            Known::Class(class) => (class, true),
            Known::Instance(class) | Known::Kind(class) => (class, false),
            Known::This(inside) => (&inside.class, inside.is_static),
            _ => return Some(Nature::Plain),
        };
        match class.table(is_static).get(&name)? {
            ClassMember::Method { function, .. } => Some(function.chunk.nature),
            _ => Some(Nature::Plain),
        }
    }

    fn is_promise(&self, machine: &Machine) -> bool {
        matches!(self, Known::Instance(class) | Known::Kind(class) if Some(*class) == machine.promise)
    }
}

/// The class that some code is in.
#[derive(Clone, Copy)]
struct Inside {
    class: Gc<Class>,
    /// Whether `this` is the class itself.
    is_static: bool,
    /// Whether it is the constructor's own code.
    is_first: bool,
}

/// What a use of a member is.
#[derive(Clone, Copy)]
enum Use<'t> {
    Read,
    /// Of a value, if that is not worked out from what it was.
    Assign(Option<ExprId>),
    /// With these arguments, if none of them stands for several.
    Call(Option<&'t [ExprId]>),
}

/// What all the files declare.
struct Code<'a> {
    files: Vec<Declared<'a>>,
    /// Members of what could not be made, which might be a part of anything.
    elsewhere: HashSet<Symbol>,
    /// What may be there in an instance, or static, although the class does not have it.
    added: HashSet<(Option<Position>, bool, Symbol)>,
    /// One of each, to ask about all of them.
    string: Value,
    list: Value,
    set: Value,
    bytes: Value,
    matrix: Value,
    pattern: Value,
    html: Value,
    map: Value,
    /// What each file is to one that imports it whole, as far as that is known.
    maps: Vec<Value>,
    /// What is used of modules that are imported whole and that the library has in Ghost.
    parts: HashMap<(&'static str, Symbol), Value>,
    /// Whether a guess will do, and how many more there may be.
    is_asking: bool,
    fuel: Cell<u32>,
    /// Whether how something is used is enough to guess what it is.
    is_bold: Cell<bool>,
    /// The expressions that are being followed, and the steps into each.
    busy: RefCell<Vec<(SourceId, ExprId, Vec<Step>)>>,
    said: Rc<reference::Said>,
}

/// What one file declares.
struct Declared<'a> {
    tree: &'a Tree,
    source: SourceId,
    globals: Gc<Globals>,
    bindings: HashMap<Symbol, Vec<Binding<'a>>>,
    changed: HashSet<Symbol>,
    /// Functions, by where their name is.
    functions: HashMap<u32, &'a Function>,
    /// All of each function without a name of a member.
    plain: Vec<Span>,
    /// Everything with members.
    classes: Vec<Body<'a>>,
    taken: HashMap<Symbol, (usize, Symbol)>,
    whole: HashMap<Symbol, usize>,
    /// What is put where, which answers there are, and where the names of constants are, if
    /// guesses will do.
    puts: Vec<Put>,
    returns: Vec<(Span, ExprId)>,
    constants: HashSet<u32>,
    notes: Notes<'a>,
}

/// A class, trait, interface or enum.
struct Body<'a> {
    /// Its name.
    at: Name,
    whole: Span,
    members: &'a [Member],
    /// The class it is, if that could be made.
    class: Option<Gc<Class>>,
}

impl<'a> Code<'a> {
    fn of(checker: &mut Checker, trees: &'a [Rc<Tree>]) -> Code<'a> {
        let mut files = Vec::new();
        for (file, tree) in checker.files.iter_mut().zip(trees) {
            let mut declared = Declared::of(file, tree);
            if checker.is_asking {
                declared.note_values(&checker.machine);
            }
            files.push(declared);
        }
        let parts = parts_used(checker, &files);
        let all = || files.iter().flat_map(|file: &Declared| &file.classes);
        let made: Vec<_> = all().filter_map(|body| body.class).collect();
        let others = all().filter(|body| body.class.is_none()).flat_map(|body| body.members);
        let elsewhere = others.filter_map(|member| Some(member.name()?.symbol)).collect();
        let Machine { heap, strings, names, .. } = &mut checker.machine;
        let mut maps = Vec::new();
        for file in &files {
            let map = heap.add(Map::default());
            for (outside, inside) in &file.tree.exports {
                if let Some(value) = file.globals.known(inside.symbol) {
                    let key = strings.get(outside.symbol, names, heap);
                    map.set(heap, Key::new(key).expect("a string is a key"), value);
                }
            }
            maps.push(Value::Map(map));
        }
        let (string, list) = (heap.string(""), heap.list(Vec::new()));
        let (set, bytes) = (heap.set([]), heap.bytes(Vec::new()));
        let matrix = heap.matrix(0, 0, Numbers::zeros(Form::Double, 0));
        let pattern = Value::Pattern(heap.add(Pattern::empty()));
        let html = heap.html(String::new());
        let map = Value::Map(heap.add(Map::default()));
        let (added, is_asking) = (added(&made), checker.is_asking);
        let fuel = Cell::new(FUEL);
        Code {
            files,
            elsewhere,
            added,
            string,
            list,
            set,
            bytes,
            matrix,
            pattern,
            html,
            maps,
            parts,
            map,
            is_asking,
            fuel,
            is_bold: Cell::new(false),
            busy: RefCell::default(),
            said: checker.said.clone(),
        }
    }

    /// One of the values that a class of the library's makes.
    fn like(&self, own: Own) -> Known<'a> {
        Known::Like(match own {
            Own::Set => self.set,
            Own::Bytes => self.bytes,
            Own::Matrix => self.matrix,
            Own::Pattern => self.pattern,
            Own::Html => self.html,
        })
    }

    /// What a module has that the library has in Ghost, if a file uses it.
    fn part(&self, module: Gc<Module>, name: Symbol) -> Option<Known<'a>> {
        match self.parts.get(&(module.name, name))? {
            Value::Function(function) => Some(Known::Part(*function)),
            Value::Class(class) => Some(Known::Class(*class)),
            Value::Instance(instance) => Some(Known::Instance(instance.class)),
            _ => None,
        }
    }

    /// Whether a class that extends this one may have a member of its own.
    fn may_have(&self, class: Gc<Class>, is_static: bool, name: Symbol) -> bool {
        self.elsewhere.contains(&name) || self.added.contains(&(class.body.at, is_static, name))
    }
}

/// The parts of modules that files use, as in `http.fetch()`. They are loaded for it, which only
/// has to happen for a program that has them.
fn parts_used(checker: &mut Checker, files: &[Declared]) -> HashMap<(&'static str, Symbol), Value> {
    let mut parts = HashMap::new();
    for file in files {
        for expression in &file.tree.expressions {
            let (ExprKind::Property { object, name } | ExprKind::Method { object, name, .. }) =
                &expression.kind
            else {
                continue;
            };
            let ExprKind::Name(module) = file.tree[*object].kind else { continue };
            let Some(Value::Module(module)) = file.globals.known(module) else { continue };
            if let Some(ModuleMember::Part(part)) = module.member(name.symbol)
                && let Ok(value) = part.get(&mut checker.machine)
            {
                parts.insert((module.name, name.symbol), value);
            }
        }
    }
    parts
}

/// What the classes that extend others have more than those, or differently.
fn added(classes: &[Gc<Class>]) -> HashSet<(Option<Position>, bool, Symbol)> {
    let mut added = HashSet::new();
    for class in classes {
        let Some(parent) = class.parent else { continue };
        for is_static in [false, true] {
            for (name, member) in class.table(is_static) {
                if parent
                    .table(is_static)
                    .get(name)
                    .is_some_and(|known| known.by().body == member.by().body)
                {
                    continue;
                }
                let mut above = Some(parent);
                while let Some(class) = above {
                    // Then all those above have it, too.
                    if !added.insert((class.body.at, is_static, *name)) {
                        break;
                    }
                    above = class.parent;
                }
            }
        }
    }
    added
}

impl<'a> Declared<'a> {
    fn of(file: &mut File, tree: &'a Tree) -> Declared<'a> {
        let mut bindings: HashMap<Symbol, Vec<Binding<'a>>> = HashMap::new();
        for binding in tree.bindings() {
            bindings.entry(binding.name.symbol).or_default().push(binding);
        }
        let mut functions = HashMap::new();
        let mut plain = Vec::new();
        let mut classes = Vec::new();
        for expression in &tree.expressions {
            if let ExprKind::Function(function) = &expression.kind {
                plain.push(expression.whole);
                if let Some(name) = function.name {
                    functions.insert(name.span.start, &**function);
                }
            }
            let Some(declared) = Declaration::of(&expression.kind) else { continue };
            let at = Position { source: file.source, span: expression.whole };
            let class = match file.globals.known(declared.name.symbol) {
                Some(Value::Class(class)) if class.body.at == Some(at) => Some(class),
                _ => None,
            };
            let (at, whole) = (declared.name, expression.whole);
            classes.push(Body { at, whole, members: declared.members, class });
        }
        Declared {
            tree,
            source: file.source,
            globals: file.globals,
            bindings,
            changed: tree.changed().iter().map(|name| name.symbol).collect(),
            functions,
            plain,
            classes,
            taken: mem::take(&mut file.taken),
            whole: mem::take(&mut file.whole),
            puts: Vec::new(),
            returns: Vec::new(),
            constants: HashSet::new(),
            notes: Notes::default(),
        }
    }

    /// The class whose code is at a place, if that is known.
    fn inside(&self, at: Span) -> Option<Inside> {
        let around = self.classes.iter().filter(|body| contains(body.whole, at));
        let body = around.min_by_key(|body| body.whole.end - body.whole.start)?;
        let class = body.class?;
        let is_around = |member: &&Member| match (&member.kind, member.function()) {
            (MemberKind::Field { value: Some(value), .. }, _) => {
                contains(self.tree[*value].whole, at)
            }
            (_, Some(function)) => {
                let start = function.name.map_or(function.body.span.start, |n| n.span.start);
                contains(Span { start, end: function.body.span.end }, at)
            }
            _ => false,
        };
        let member = body.members.iter().find(is_around)?;
        let is_constructor = member.function().is_some_and(|function| {
            let own = function.body.span;
            function.name.is_some_and(|name| name.symbol == Symbol::CONSTRUCTOR)
                && !self.plain.iter().any(|inner| contains(own, *inner) && contains(*inner, at))
        });
        Some(Inside { class, is_static: member.is_static, is_first: is_constructor })
    }

    /// What an expression is, if there is only one thing it could be. For somebody who asks
    /// it is what it probably is.
    fn resolve(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        if !code.is_asking {
            return self.certain(code, machine, id, steps);
        }
        let known = self.narrowed(code, machine, id, steps);
        let known = known.or_else(|| self.certain(code, machine, id, steps));
        known.or_else(|| self.guess(code, machine, id, steps))
    }

    fn certain(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        id: ExprId,
        steps: usize,
    ) -> Option<Known<'a>> {
        if steps == 0 {
            return None;
        }
        let next = |id: ExprId| self.resolve(code, machine, id, steps - 1);
        let expression = &self.tree[id];
        match &expression.kind {
            ExprKind::Name(name) => self.named(code, machine, *name, expression.span, steps - 1),
            ExprKind::This => self.inside(expression.span).map(Known::This),
            ExprKind::Function(function) => Some(Known::Function(function, self.source)),
            ExprKind::Integer(value) => Some(Known::Like(Value::Integer(*value))),
            ExprKind::Decimal(value) => Some(Known::Like(Value::Decimal(*value))),
            ExprKind::String(_) | ExprKind::Template { .. } => Some(Known::Like(code.string)),
            ExprKind::List(_) | ExprKind::Children { .. } => Some(Known::Like(code.list)),
            ExprKind::Call { callee, .. }
                if matches!(self.tree[*callee].kind, ExprKind::Element(_)) =>
            {
                Some(Known::Like(code.html))
            }
            ExprKind::Maybe(inner) => next(*inner),
            ExprKind::New { class, .. } => match next(*class)? {
                Known::Class(class) => Some(Known::Instance(class)),
                Known::Host(class) => class.own.map(|own| code.like(own)),
                _ => None,
            },
            ExprKind::Property { object, name } => match next(*object)? {
                Known::Class(class) if class.is_enum() => {
                    let is_case = class.cases().any(|case| case == name.symbol);
                    is_case.then_some(Known::Instance(class))
                }
                Known::File(file) => {
                    let other = &code.files[file];
                    let mut exports = other.tree.exports.iter();
                    let inside = exports.find(|export| export.0.symbol == name.symbol)?.1.symbol;
                    other.named(code, machine, inside, Span::default(), steps - 1)
                }
                Known::Module(module) => match module.member(name.symbol)? {
                    ModuleMember::Method(native) => Some(Known::Native(native)),
                    ModuleMember::Class(class) if class.own.is_some() => Some(Known::Host(class)),
                    ModuleMember::Part(_) => code.part(module, name.symbol),
                    _ => None,
                },
                object => self.of_member(code, machine, object, name.symbol, false, steps - 1),
            },
            ExprKind::Method { .. } | ExprKind::Call { .. } => {
                self.called_for(code, machine, id, steps, false)
            }
            ExprKind::Await(inner) => match &self.tree[*inner].kind {
                ExprKind::Method { .. } | ExprKind::Call { .. } => {
                    self.called_for(code, machine, *inner, steps, true)
                }
                _ => next(*inner).filter(|known| !known.is_promise(machine)),
            },
            _ => None,
        }
    }

    /// What a call answers, or what that comes to if it is waited for.
    fn called_for(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        call: ExprId,
        steps: usize,
        is_awaited: bool,
    ) -> Option<Known<'a>> {
        let next = |id: ExprId| self.resolve(code, machine, id, steps - 1);
        let made = |nature: Nature| match nature {
            Nature::Async if !is_awaited => machine.promise.map(Known::Instance),
            Nature::Generator => machine.generator.map(Known::Instance),
            _ => None,
        };
        let answer = match &self.tree[call].kind {
            ExprKind::Method { object, name, .. } => {
                let object = next(*object)?;
                if let Known::Module(module) = object
                    && let Some(Known::Part(function)) = code.part(module, name.symbol)
                {
                    let answer = made(function.chunk.nature)
                        .or_else(|| given_by(code, machine, &function))?;
                    return (!is_awaited || !answer.is_promise(machine)).then_some(answer);
                }
                made(object.nature_of(name.symbol)?)
                    .or_else(|| self.of_member(code, machine, object, name.symbol, true, steps - 1))
            }
            ExprKind::Call { callee, .. } => match next(*callee)? {
                Known::Function(function, source) => {
                    let nature = match (function.is_async, function.yields) {
                        (true, _) => Nature::Async,
                        (_, true) => Nature::Generator,
                        _ => Nature::Plain,
                    };
                    made(nature).or_else(|| {
                        let file = code.files.iter().find(|file| file.source == source)?;
                        file.of_type(code, machine, function.gives.as_ref()?, steps - 1)
                    })
                }
                Known::Part(function) => {
                    made(function.chunk.nature).or_else(|| given_by(code, machine, &function))
                }
                _ => None,
            },
            _ => unreachable!("only calls are asked about"),
        }?;
        (!is_awaited || !answer.is_promise(machine)).then_some(answer)
    }

    /// What a name stands for at a place. An empty one is the top of the file.
    fn named(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        name: Symbol,
        at: Span,
        steps: usize,
    ) -> Option<Known<'a>> {
        let is_changed = self.changed.contains(&name) && !code.is_asking;
        let top = self.tree.body.span;
        let at_top = at == Span::default();
        let can_be = |binding: &&Binding| {
            if at_top { binding.scope == top } else { contains(binding.scope, at) }
        };
        let all = self.bindings.get(&name).into_iter().flatten();
        let mut nearest: Vec<&Binding> = all.filter(can_be).collect();
        let size = nearest.iter().map(|b| b.scope.end - b.scope.start).min();
        nearest.retain(|binding| Some(binding.scope.end - binding.scope.start) == size);
        // Whatever it is given later is of its type as well.
        if let [Binding { from: From::Value(value, Some(wanted)), .. }] = nearest[..] {
            let first = value.filter(|_| !is_changed && !self.changed.contains(&name));
            let first =
                first.and_then(|value| self.resolve(code, machine, value, steps.checked_sub(1)?));
            let known =
                first.or_else(|| self.of_type(code, machine, wanted, steps.checked_sub(1)?));
            if known.is_some() || !code.is_asking {
                return known;
            }
        }
        if is_changed {
            return None;
        }
        let scope = match nearest[..] {
            [] => top,
            [binding] => {
                let is_plain = matches!(binding.from, From::Value(..) | From::Parameter(..))
                    || self.notes.has(binding.name);
                let is_import = binding.scope == top && !is_plain;
                if code.is_asking
                    && !is_import
                    && !self.functions.contains_key(&binding.name.span.start)
                {
                    // Of those that take all the rest, it is the type of each.
                    if let From::Parameter(function, index) = binding.from
                        && let Some(wanted) = &function.parameters[index].wanted
                        && !(function.rest && index + 1 == function.parameters.len())
                        && let Some(known) =
                            self.of_type(code, machine, wanted, steps.checked_sub(1)?)
                    {
                        return Some(known);
                    }
                    return self.guess_binding(code, machine, binding, steps);
                }
                if let From::Value(value, _) = binding.from {
                    return self.resolve(code, machine, value?, steps);
                }
                if let From::Parameter(function, index) = binding.from {
                    let wanted = function.parameters[index].wanted.as_ref()?;
                    let is_rest = function.rest && index + 1 == function.parameters.len();
                    let steps = steps.checked_sub(1).filter(|_| !is_rest)?;
                    return self.of_type(code, machine, wanted, steps);
                }
                if let Some(function) = self.functions.get(&binding.name.span.start) {
                    return Some(Known::Function(function, self.source));
                }
                binding.scope
            }
            _ => return None,
        };
        if scope != top {
            return None;
        }
        if let Some((file, inside)) = self.taken.get(&name) {
            let steps = steps.checked_sub(1)?;
            return code.files[*file].named(code, machine, *inside, Span::default(), steps);
        }
        if let Some(file) = self.whole.get(&name) {
            return Some(Known::File(*file));
        }
        let builtin = || machine.builtins.get(&name).copied().filter(|_| nearest.is_empty());
        match self.globals.known(name).or_else(builtin)? {
            Value::Class(class) => Some(Known::Class(class)),
            Value::Module(module) => Some(Known::Module(module)),
            Value::Native(native) => Some(Known::Native(native)),
            Value::Function(function) => Some(Known::Part(function)),
            Value::Instance(instance) => Some(Known::Instance(instance.class)),
            Value::Maker(class) if code.is_asking || class.own.is_some() => {
                Some(Known::Host(class))
            }
            _ => None,
        }
    }

    /// Looks at everything the code of the file does.
    fn look(&self, checker: &mut Checker, code: &Code<'a>, index: usize) {
        // The left side of an assignment was read as an expression first, which is still
        // among the others.
        let places = self.tree.statements().into_iter().filter_map(|statement| match statement {
            Stmt::Assign { target: Target::Place(Place::Property { name, .. }), .. }
            | Stmt::Compound { target: Place::Property { name, .. }, .. } => Some(name.span.start),
            _ => None,
        });
        let places: HashSet<u32> = places.collect();
        for expression in &self.tree.expressions {
            fn known<'t>(tree: &Tree, arguments: &'t [ExprId]) -> Option<&'t [ExprId]> {
                let is_spread = |id: &ExprId| matches!(tree[*id].kind, ExprKind::Spread(_));
                (!arguments.iter().any(is_spread)).then_some(arguments)
            }
            let count = |arguments| known(self.tree, arguments);
            let (object, name, how) = match &expression.kind {
                ExprKind::Property { name, .. } if places.contains(&name.span.start) => continue,
                ExprKind::Property { object, name } => (*object, *name, Use::Read),
                ExprKind::Method { object, name, arguments } => {
                    (*object, *name, Use::Call(count(arguments)))
                }
                ExprKind::Step { target: Place::Property { object, name, .. }, .. } => {
                    self.look_at_member(checker, code, *object, *name, Use::Read);
                    (*object, *name, Use::Assign(None))
                }
                ExprKind::Call { callee, arguments, is_tag } => {
                    if *is_tag && self.look_at_tag(checker, code, *callee, arguments[0]) {
                        continue;
                    }
                    let span = self.tree[*callee].span;
                    self.look_at_call(checker, code, *callee, span, count(arguments));
                    continue;
                }
                ExprKind::New { class, arguments } => {
                    self.look_at_new(checker, code, *class, expression.span, count(arguments));
                    continue;
                }
                _ => continue,
            };
            self.look_at_member(checker, code, object, name, how);
        }
        for statement in self.tree.statements() {
            match statement {
                Stmt::Assign {
                    target: Target::Place(Place::Property { object, name, .. }),
                    value,
                    ..
                } => {
                    self.look_at_member(checker, code, *object, *name, Use::Assign(Some(*value)));
                }
                Stmt::Compound { target: Place::Property { object, name, .. }, .. } => {
                    self.look_at_member(checker, code, *object, *name, Use::Read);
                    self.look_at_member(checker, code, *object, *name, Use::Assign(None));
                }
                _ => {}
            }
        }
        self.look_at_types(checker, code);
        debug_assert_eq!(checker.files[index].source, self.source);
    }

    /// Checks what a tag calls, and the names of its attributes. Answers whether that is
    /// all there is to say.
    fn look_at_tag(
        &self,
        checker: &mut Checker,
        code: &Code<'a>,
        callee: ExprId,
        map: ExprId,
    ) -> bool {
        let Expr { span, whole, .. } = self.tree[callee];
        // The compiler has seen to it.
        if let ExprKind::Element(_) = self.tree[callee].kind {
            return true;
        }
        let written = whole.of(checker.machine.sources.text(self.source)).to_string();
        let names = compiler::attributes(self.tree, map);
        let faults: Vec<_> = match self.resolve(code, &checker.machine, callee, MAX_STEPS) {
            Some(Known::Class(class)) if !class.is_enum() => {
                vec![(span, tag::class_in_tag(&class.body.name))]
            }
            Some(Known::Host(class)) => vec![(span, tag::class_in_tag(class.name))],
            Some(Known::Function(function, _)) => {
                let Some(taken) = compiler::taken(function) else { return false };
                let others = names.iter().filter(|(name, _)| !taken.contains(name));
                let fault = |name| tag::not_taken(&checker.machine.names, &written, name, &taken);
                others.map(|(name, span)| (*span, fault(*name))).collect()
            }
            Some(Known::Native(native)) => {
                let Some(known) = terminal::attributes(native.name) else { return false };
                let text = |name| checker.machine.names.text(name);
                let others = names.iter().filter(|(name, _)| !known.contains(&text(*name)));
                let fault = |name| options::unknown(native.name, "attribute", text(name), &known);
                others.map(|(name, span)| (*span, Box::new(fault(*name)))).collect()
            }
            _ => return false,
        };
        let is_wrong = !faults.is_empty();
        for (span, fault) in faults {
            checker.note(self.source, span, fault);
        }
        is_wrong
    }

    /// Checks a call of something by itself.
    fn look_at_call(
        &self,
        checker: &mut Checker,
        code: &Code<'a>,
        callee: ExprId,
        span: Span,
        given: Option<&[ExprId]>,
    ) {
        let machine = &checker.machine;
        let Some(known) = self.resolve(code, machine, callee, MAX_STEPS) else { return };
        let is_name = matches!(self.tree[callee].kind, ExprKind::Name(_));
        let outcome = match (known, given) {
            (Known::File(file), _) => Err(not_callable(code.maps[file])),
            (Known::Function(function, source), Some(arguments)) => {
                let written =
                    if is_name { span.of(machine.sources.text(self.source)) } else { "function" };
                let given = Given { called: format!("{written}()"), arguments };
                let of = code.files.iter().find(|file| file.source == source);
                enough(&given.called, arguments.len(), compiler::required(function)).and_then(
                    |()| {
                        self.check_given(code, machine, function, of.expect("it is in one"), &given)
                    },
                )
            }
            (Known::Native(native), Some(arguments)) => {
                check_count(native.name, native.arity, arguments.len())
            }
            (Known::Part(function), Some(arguments)) => {
                enough(&called_as(machine, &function), arguments.len(), function.chunk.required)
            }
            (Known::Class(class), _) => Err(not_callable(Value::Class(class))),
            (Known::Host(class), _) => Err(not_callable(Value::Maker(class))),
            (Known::Module(module), _) => Err(not_callable(Value::Module(module))),
            (Known::Like(value), _) => Err(not_callable(value)),
            _ => Ok(()),
        };
        if let Err(fault) = outcome {
            checker.note(self.source, span, fault);
        }
    }

    /// Checks a `new`.
    fn look_at_new(
        &self,
        checker: &mut Checker,
        code: &Code<'a>,
        class: ExprId,
        span: Span,
        given: Option<&[ExprId]>,
    ) {
        checker.machine.checking = Some(Position { source: self.source, span });
        let machine = &checker.machine;
        let outcome = match self.resolve(code, machine, class, MAX_STEPS) {
            Some(Known::Class(class)) => {
                let makeable =
                    if class.is_guarded { machine.check_makeable(&class) } else { Ok(()) };
                makeable.and_then(|()| match (class.constructor, given) {
                    (Some(constructor), Some(arguments)) => {
                        let given = Given { called: format!("{}()", class.body.name), arguments };
                        enough(&given.called, arguments.len(), constructor.chunk.required)?;
                        self.check_given_to_method(code, machine, &constructor, &given)
                    }
                    _ => Ok(()),
                })
            }
            Some(Known::Host(class)) => match (class.arity(), given) {
                (Some(arity), Some(arguments)) => {
                    check_count(&format!("new {}()", class.name), arity, arguments.len())
                }
                _ => Ok(()),
            },
            Some(Known::Module(module)) => Err(not_a_class(Value::Module(module))),
            Some(Known::Native(native)) => Err(not_a_class(Value::Native(native))),
            Some(Known::Like(value)) => Err(not_a_class(value)),
            _ => Ok(()),
        };
        if let Err(fault) = outcome {
            checker.note(self.source, span, fault);
        }
    }

    /// Checks a use of a member of something.
    fn look_at_member(
        &self,
        checker: &mut Checker,
        code: &Code<'a>,
        object: ExprId,
        name: Name,
        how: Use<'_>,
    ) {
        checker.machine.checking = Some(Position { source: self.source, span: name.span });
        let machine = &checker.machine;
        let Some(known) = self.resolve(code, machine, object, MAX_STEPS) else { return };
        let symbol = name.symbol;
        let outcome = match (known, how) {
            (Known::Class(class), _) => self.look_at_class(
                code,
                machine,
                class,
                Some(Value::Class(class)),
                None,
                symbol,
                how,
            ),
            (Known::Instance(class), _) => {
                self.look_at_class(code, machine, class, None, None, symbol, how)
            }
            (Known::Kind(class), _) => {
                let inside = Inside { class, is_static: false, is_first: false };
                self.look_at_class(code, machine, class, None, Some(inside), symbol, how)
            }
            (Known::This(inside), _) => {
                let class = inside.class;
                let object = inside.is_static.then_some(Value::Class(class));
                self.look_at_class(code, machine, class, object, Some(inside), symbol, how)
            }
            (Known::Module(module), Use::Read) if module.member(symbol).is_none() => {
                Err(machine.no_property(Value::Module(module), symbol))
            }
            (Known::Module(module), Use::Call(given)) => match module.methods.get(&symbol) {
                None if matches!(module.member(symbol), Some(ModuleMember::Part(_))) => {
                    match (code.part(module, symbol), given) {
                        (Some(Known::Part(function)), Some(given)) => {
                            let called = called_as(machine, &function);
                            enough(&called, given.len(), function.chunk.required)
                        }
                        _ => Ok(()),
                    }
                }
                None => Err(machine.no_method(Value::Module(module), symbol)),
                Some(native) => given
                    .map_or(Ok(()), |given| check_count(native.name, native.arity, given.len())),
            },
            (Known::File(file), Use::Call(given)) if machine.methods.map.get(symbol).is_none() => {
                let other = &code.files[file];
                let mut exports = other.tree.exports.iter();
                match exports.find(|export| export.0.symbol == symbol) {
                    None if symbol == Symbol::TO_STRING => Ok(()),
                    None => Err(machine.no_method(code.maps[file], symbol)),
                    Some((_, inside)) => {
                        let top = Span::default();
                        match (other.named(code, machine, inside.symbol, top, MAX_STEPS), given) {
                            (Some(Known::Function(function, _)), Some(arguments)) => {
                                let called = format!("{}()", machine.names.text(symbol));
                                enough(&called, arguments.len(), compiler::required(function))
                            }
                            _ => Ok(()),
                        }
                    }
                }
            }
            (Known::Like(value), Use::Read) if machine.has_property(value, symbol) => Ok(()),
            (Known::Like(value), Use::Read) => Err(machine.no_property(value, symbol)),
            (Known::Like(value), Use::Call(given)) => match machine.methods.arity(value, symbol) {
                Some((name, arity)) => {
                    given.map_or(Ok(()), |given| check_count(name, arity, given.len()))
                }
                None if symbol == Symbol::TO_STRING => Ok(()),
                None => Err(machine.no_method(value, symbol)),
            },
            _ => Ok(()),
        };
        if let Err(fault) = outcome {
            checker.note(self.source, name.span, fault);
        }
    }

    /// Checks a use of a member of an instance, or of a class if that is the `object`.
    /// With `this` it may be that of a class which extends it.
    #[allow(clippy::too_many_arguments)]
    fn look_at_class(
        &self,
        code: &Code<'a>,
        machine: &Machine,
        class: Gc<Class>,
        object: Option<Value>,
        this: Option<Inside>,
        name: Symbol,
        how: Use<'_>,
    ) -> Outcome<()> {
        let table = class.table(object.is_some());
        let found = table.get(&name).copied();
        let is_enum_method =
            object.is_some() && class.is_enum() && matches!(name, Symbol::CASES | Symbol::FROM);
        if found.is_none()
            && matches!(how, Use::Call(_))
            && (name == Symbol::TO_STRING || is_enum_method)
        {
            return Ok(());
        }
        // An abstract class can leave a method to those that extend it.
        let is_promised = class.promises.iter().any(|promise| promise.name == name);
        if found.is_none() && object.is_none() && is_promised {
            return Ok(());
        }
        if this.is_some() && code.may_have(class, object.is_some(), name) {
            return Ok(());
        }
        let object = object.unwrap_or(Value::Null);
        match how {
            Use::Assign(value) => {
                let is_first = this.is_some_and(|this| this.is_first);
                machine.check_assigned(class, object, found, name, is_first)?;
                match value {
                    Some(value) => self.check_put(code, machine, found, name, value),
                    None => Ok(()),
                }
            }
            Use::Read => machine.check_read(class, object, found, name, false),
            Use::Call(given) => {
                machine.check_read(class, object, found, name, true)?;
                match (found, given) {
                    (Some(ClassMember::Method { function, .. }), Some(arguments)) => {
                        let text = machine.names.text(name);
                        let called = format!("{}.{text}()", class.body.name);
                        enough(&called, arguments.len(), function.chunk.required)?;
                        let given = Given { called, arguments };
                        self.check_given_to_method(code, machine, &function, &given)
                    }
                    _ => Ok(()),
                }
            }
        }
    }
}

/// How a report names a function of the library's.
fn called_as(machine: &Machine, function: &crate::value::Function) -> String {
    let name = function.chunk.name.map_or("function", |name| machine.names.text(name));
    format!("{name}()")
}

/// Checks that a call has as many arguments as a function needs.
fn enough(name: &str, count: usize, required: usize) -> Outcome<()> {
    if count < required { Err(too_few(&format!("`{name}`"), count, required)) } else { Ok(()) }
}
