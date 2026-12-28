//! A syntax tree to the machine's instructions.
//!
//! Local variables live in registers. A name means the nearest thing declared with
//! it, which can be read off the program. Whether that has a value yet can depend on
//! what has run, as when a function uses what is declared below it. The compiler
//! follows each variable through its block and knows, at every use, whether it is
//! certainly set, certainly not, or either. Only the last needs a check.

mod class;
mod control;
mod element;
mod expression;
mod survey;
mod types;
mod variables;

use crate::bytecode::{
    Chunk, Given, ImportPlan, MAX_REGISTERS, Nature, Op, Reg, Scope, Shared, WrittenType,
};
use crate::class::Site;
use crate::fault::{Clue, Fault, Kind};
use crate::names::{Names, Symbol, Symbols};
use crate::source::{Position, Span};
use crate::tree::{
    Block, ExprId, ExprKind, Function, Import, Item, MapKey, Name, Parameter, Place, Stmt, Target,
    Tree,
};
use crate::value::{Globals, Heap, Outcome, Value};
pub(crate) use class::Declaration;
use std::collections::HashMap;
use std::rc::Rc;
use survey::Survey;
use types::Holds;
pub(crate) use types::{Around, plan_of};
pub(crate) use variables::Outer;
use variables::{OpenScope, State};

/// What a program is compiled against.
pub(crate) struct Surroundings<'a> {
    pub names: &'a Names,
    pub heap: &'a mut Heap,
    /// The names that need no import, such as `console`.
    pub builtins: &'a HashMap<Symbol, Value>,
    /// One string object for each name or string a program spells out.
    pub strings: &'a mut Strings,
    pub stars: &'a Stars,
    /// Where text that a program runs was run. See [`Chunk::outside`].
    pub outside: Rc<[Position]>,
    /// Whether this is a part of Ghost that is written in Ghost. Reports say
    /// nothing of what goes on in there.
    pub is_hidden: bool,
    /// Where to put everything that is wrong, for `ghost check`.
    pub findings: Option<&'a mut Findings>,
}

/// What compiling a program finds wrong with it.
#[derive(Default)]
pub(crate) struct Findings {
    pub faults: Vec<Fault>,
    pub unknown: Vec<Unknown>,
    /// Whether it seems to run text, which can use names that are nowhere in it.
    pub runs_text: bool,
}

/// A name that nothing declares. A program only fails when it gets there.
pub(crate) struct Unknown {
    pub name: Symbol,
    pub span: Span,
    /// The names that could be used there.
    pub visible: Vec<Symbol>,
}

/// The names that each path gives to `import *`, for those that could be read.
pub(crate) type Stars = Symbols<Vec<Symbol>>;

/// What a file offers to whoever imports it: each name outside, and in the file.
pub(crate) fn exports(tree: &Tree) -> Vec<(Symbol, Symbol)> {
    tree.exports.iter().map(|(out, name)| (out.symbol, name.symbol)).collect()
}

/// The string object for each name or string a program spells out, made when it
/// is first wanted.
#[derive(Default)]
pub(crate) struct Strings(Vec<Value>);

impl Strings {
    pub fn get(&mut self, symbol: Symbol, names: &Names, heap: &mut Heap) -> Value {
        let index = symbol.index();
        if index >= self.0.len() {
            self.0.resize(index + 1, Value::Unset);
        }
        let place = &mut self.0[index];
        if place.is_unset() {
            *place = heap.permanent_string(names.text(symbol));
        }
        *place
    }
}

/// What is being compiled.
#[derive(Clone, Copy)]
pub(crate) enum Whole<'a> {
    File,
    /// Text for the outermost level of a file, which answers its last value.
    Text,
    /// The same for inside a function or block, with the names of the variables
    /// there, and whether they are constant. Each one it uses is shared with it, by its place among them. What it
    /// declares is its own.
    Inside(&'a [Outer]),
}

/// Compiles a file or some text, adding the names it declares to `globals`.
pub(crate) fn compile(
    tree: &Tree,
    whole: Whole<'_>,
    globals: &Globals,
    around: Surroundings<'_>,
) -> Outcome<Rc<Chunk>> {
    let survey = Survey::of(tree, around.stars);
    let open = survey.runs_text || !matches!(whole, Whole::File);
    let unset = if open { State::Maybe } else { State::Unset };
    // A name that has a value already never loses it.
    let mut states: Vec<State> = (0..globals.len() as u32)
        .map(|place| if globals.is_set(place) { State::Set } else { unset })
        .collect();
    let inside = matches!(whole, Whole::Inside(_));
    for declared in survey.scopes[0].names.iter().filter(|_| !inside) {
        let place = globals.place(declared.name) as usize;
        if place >= states.len() {
            states.push(unset);
        }
        globals.declare(place as u32, declared.constant, declared.wanted.clone());
        if declared.uncertain && states[place] == State::Unset {
            states[place] = State::Maybe;
        }
    }

    let mut compiler = Compiler {
        tree,
        around,
        globals,
        global_states: states,
        open,
        survey,
        next_scope: 0,
        functions: Vec::new(),
        chain: Vec::new(),
        shown: None,
        problems: Vec::new(),
    };
    // A file that could not be read is reported when it is imported.
    let all_known = tree.stars.iter().all(|path| compiler.around.stars.contains_key(path));
    for (_, name) in tree.exports.iter().filter(|_| all_known && !inside) {
        if globals.find(name.symbol).is_none() {
            let text = compiler.around.names.text(name.symbol);
            let message = format!("can't export `{text}`, which this file does not define");
            compiler.report(Kind::Name, name.span, message, None);
        }
    }
    for (name, span) in std::mem::take(&mut compiler.survey.twice) {
        let text = compiler.around.names.text(name);
        let message = format!("`{text}` is already declared in this block");
        let help = "leave out `let` to change it, or choose another name";
        compiler.report(Kind::Name, span, message, Some(help));
    }
    compiler.functions.push(Building::new());
    if let Whole::Inside(names) = whole {
        compiler.open_outside(names);
        compiler.functions.push(Building::new());
        compiler.open_scope(None);
    } else {
        compiler.open_file();
    }
    if matches!(whole, Whole::File) {
        compiler.statements(&tree.body, None);
    } else {
        let answer = compiler.temporary();
        compiler.statements(&tree.body, Some(answer));
        compiler.emit(Op::Return(answer), Span::default());
    }
    compiler.close_scope(1);
    compiler.building().chunk.is_file = true;
    let chunk = compiler.finish_function();
    let problems = compiler.problems;
    let first = problems.first().cloned();
    if let Some(findings) = compiler.around.findings {
        findings.faults = problems;
        findings.runs_text = open;
    }
    match first {
        Some(problem) => Err(Box::new(problem)),
        None => Ok(chunk),
    }
}

struct Compiler<'a> {
    tree: &'a Tree,
    around: Surroundings<'a>,
    globals: &'a Globals,
    global_states: Vec<State>,
    /// Whether names may turn up that are nowhere in the program. One that is
    /// not known gets a place among those of the file, and is looked for there.
    open: bool,
    survey: Survey,
    /// The number of the next block in the survey.
    next_scope: usize,
    /// The functions being compiled, the innermost last.
    functions: Vec<Building>,
    /// Chains of expressions being compiled. See [`Tree::first_part`].
    chain: Vec<ExprId>,
    /// A method call whose object a report may want to show, and where to keep that.
    shown: Option<(ExprId, Reg)>,
    /// What could not be compiled. A program that is run is told of the first.
    problems: Vec<Fault>,
}

/// What a function is for.
#[derive(Clone, Copy, PartialEq)]
enum Job {
    /// To be called by itself.
    Plain,
    Method,
    Constructor,
    /// A getter or a setter.
    Accessor,
}

/// How many arguments a function has to be given.
pub(crate) fn required(function: &Function) -> usize {
    let fixed = function.parameters.len() - usize::from(function.rest);
    let last = function.parameters[..fixed].iter().rposition(|p| p.default.is_none());
    last.map_or(0, |last| last + 1)
}

/// The names that a function looks for in the map it is given, if it is that sort of function
/// and does not keep the others as well.
pub(crate) fn taken(function: &Function) -> Option<Vec<Symbol>> {
    match &function.parameters[..] {
        [] => Some(Vec::new()),
        [Parameter { pattern: Some(Target::Map { items, rest: None, .. }), .. }] => {
            Some(items.iter().map(|(key, _)| key.symbol).collect())
        }
        _ => None,
    }
}

/// The names in the map that a tag gives.
pub(crate) fn attributes(tree: &Tree, map: ExprId) -> Vec<(Symbol, Span)> {
    let ExprKind::Map(entries) = &tree[map].kind else { return Vec::new() };
    let names = entries.iter().filter_map(|(key, _)| match key {
        MapKey::Name(name) => Some((name.symbol, name.span)),
        _ => None,
    });
    names.collect()
}

/// A function being compiled.
struct Building {
    job: Job,
    chunk: Chunk,
    /// Where each constant is, by its bits. Strings are found by address.
    constants: HashMap<(u8, u64), u32>,
    scopes: Vec<OpenScope>,
    /// The first register not in use.
    next: usize,
    loops: Vec<Loop>,
    /// The jumps out of the chain being compiled, for when what is before a `?.` is
    /// null.
    skips: Vec<usize>,
    /// How many `try` blocks the code being compiled is in.
    attempts: usize,
    /// Which of the chunk's types is that of what it gives back.
    gives: Option<u32>,
    /// Which of them are those of variables.
    held: Vec<(Holds, u32)>,
}

/// The jumps out of a loop, waiting to learn where they go.
#[derive(Default)]
struct Loop {
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

impl Building {
    fn new() -> Self {
        Building {
            job: Job::Plain,
            chunk: Chunk::default(),
            constants: HashMap::new(),
            scopes: Vec::new(),
            // The first holds the function itself.
            next: 1,
            loops: Vec::new(),
            skips: Vec::new(),
            attempts: 0,
            gives: None,
            held: Vec::new(),
        }
    }
}

impl Compiler<'_> {
    // Writing instructions

    fn building(&mut self) -> &mut Building {
        self.functions.last_mut().expect("something is being compiled")
    }

    fn emit(&mut self, op: Op, span: Span) -> usize {
        let chunk = &mut self.building().chunk;
        chunk.code.push(op);
        chunk.spans.push(span);
        chunk.code.len() - 1
    }

    /// Writes an instruction that uses a property or method.
    fn emit_named(&mut self, op: Op, span: Span, name: Symbol, name_span: Span) {
        self.emit(op, span);
        let sites = &mut self.building().chunk.sites;
        sites.push(Site::new(name));
        let index = sites.len() as u32 - 1;
        self.emit(Op::Site(index), name_span);
    }

    /// Where the next instruction will be.
    fn here(&mut self) -> usize {
        self.building().chunk.code.len()
    }

    /// Writes a jump to be aimed later.
    fn emit_jump(&mut self) -> usize {
        self.emit(Op::Jump(0), Span::default())
    }

    fn emit_jump_to(&mut self, target: usize) {
        let jump = self.emit_jump();
        self.aim(jump, target);
    }

    fn aim(&mut self, jump: usize, target: usize) {
        let distance = target as i64 - (jump as i64 + 1);
        match i32::try_from(distance) {
            Ok(distance) => self.building().chunk.code[jump].aim(distance),
            Err(_) => self.too_big(Span::default(), "this function is too long"),
        }
    }

    fn aim_all(&mut self, jumps: Vec<usize>, target: usize) {
        for jump in jumps {
            self.aim(jump, target);
        }
    }

    fn aim_here(&mut self, jumps: Vec<usize>) {
        let here = self.here();
        self.aim_all(jumps, here);
    }

    // Registers

    fn temporary(&mut self) -> Reg {
        self.reserve(1)
    }

    /// Takes the next registers and answers the first.
    fn reserve(&mut self, count: usize) -> Reg {
        let building = self.building();
        let first = building.next;
        let after = first.saturating_add(count);
        if after > MAX_REGISTERS {
            self.too_big(Span::default(), "this function has too many variables or values");
            return 0;
        }
        building.next = after;
        building.chunk.registers = building.chunk.registers.max(after);
        first as Reg
    }

    /// Copies a register that is about to change.
    fn copy(&mut self, register: Reg) -> Reg {
        let copy = self.temporary();
        self.emit(Op::Move(copy, register), Span::default());
        copy
    }

    fn mark(&mut self) -> usize {
        self.building().next
    }

    fn release(&mut self, mark: usize) {
        self.building().next = mark;
    }

    // Problems

    fn report(&mut self, kind: Kind, span: Span, message: String, help: Option<&str>) {
        let mut fault = Fault::new(kind, message);
        fault.help = help.map(str::to_string);
        self.report_fault(fault, span);
    }

    fn report_fault(&mut self, mut fault: Fault, span: Span) {
        let position = Some(Position { source: self.tree.source, span });
        // What is read and then changed is looked up twice.
        if !self.problems.iter().any(|known| known.position == position) {
            fault.position = position;
            self.problems.push(fault);
        }
    }

    /// Adds to what was just reported.
    fn clue(&mut self, clue: Clue) {
        if let Some(fault) = self.problems.last_mut() {
            fault.clues = vec![clue];
        }
    }

    fn too_big(&mut self, span: Span, message: &str) {
        self.report(Kind::Value, span, message.into(), Some("split it into several functions"));
    }

    // Constants

    fn constant(&mut self, value: Value) -> u32 {
        let key = match value {
            Value::Integer(value) => (0, value as u64),
            Value::Decimal(value) => (1, value.to_bits()),
            Value::String(text) => (2, text.address() as u64),
            Value::Native(native) => (3, native.address() as u64),
            Value::Module(module) => (3, module.address() as u64),
            Value::Class(class) => (3, class.address() as u64),
            Value::Maker(class) => (3, class.address() as u64),
            _ => unreachable!("only these are kept as constants"),
        };
        let building = self.building();
        *building.constants.entry(key).or_insert_with(|| {
            building.chunk.constants.push(value);
            building.chunk.constants.len() as u32 - 1
        })
    }

    fn string(&mut self, symbol: Symbol) -> Value {
        let Surroundings { names, heap, strings, .. } = &mut self.around;
        strings.get(symbol, names, heap)
    }

    /// Puts a value known now into a register.
    fn load(&mut self, value: Value, to: Reg, span: Span) {
        let op = match value {
            Value::Null => Op::Null(to),
            Value::Bool(value) => Op::Bool(to, value),
            Value::Integer(value) if i32::try_from(value).is_ok() => Op::Integer(to, value as i32),
            _ => Op::Constant(to, self.constant(value)),
        };
        self.emit(op, span);
    }

    // Statements

    /// Compiles statements. With somewhere to put it, the value of the last one
    /// is kept, and one that has none gives null.
    fn statements(&mut self, block: &Block, to: Option<Reg>) {
        let last = block.statements.len().saturating_sub(1);
        for (index, statement) in block.statements.iter().enumerate() {
            match (statement, to) {
                (Stmt::Expression(id), Some(to)) if index == last => {
                    self.value(*id, Some(to));
                    return;
                }
                _ => self.statement(statement),
            }
        }
        if let Some(to) = to {
            self.emit(Op::Null(to), Span::default());
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        let mark = self.mark();
        match statement {
            Stmt::Expression(id) => self.effect(*id),
            Stmt::Declare { target: Target::Place(Place::Name(name)), value, .. } => {
                self.declare_value(*name, *value);
            }
            Stmt::Declare { target, value, wanted, .. } => {
                let value = value.expect("the parser wants one for a pattern");
                if wanted.is_none() && self.give_each(target, value, true) {
                    self.release(mark);
                    return;
                }
                // One of the names may be the variable it is in.
                let whole = self.temporary();
                self.value(value, Some(whole));
                if let Some(wanted) = wanted {
                    let source = self.tree.source;
                    let written = Rc::new(WrittenType { wanted: wanted.clone(), source });
                    let at = self.at_here();
                    let holds = (Holds::Written(written), at);
                    self.expect_held(Symbol::ARGUMENT, &holds, whole, value);
                }
                self.take_apart(target, whole, true);
            }
            Stmt::Assign { target, value, .. } => self.assign(target, *value),
            Stmt::Compound { target, operator, value, span } => {
                self.compound(target, *operator, *value, *span);
            }
            Stmt::Return { value, span } => match value {
                Some(value) => {
                    let mut answer = self.value(*value, None);
                    let is_async = self.building().chunk.nature == Nature::Async;
                    if is_async && self.known_kind(*value).is_none() {
                        // Whoever waits for this waits for what a promise comes to.
                        let promise = answer;
                        answer = self.temporary();
                        self.emit(Op::Await(answer, promise), *span);
                    }
                    let checked = self.expect_answer(answer, *value);
                    if is_async {
                        self.emit(Op::Settle(answer), *span);
                    } else if self.building().job == Job::Accessor {
                        self.emit(Op::Answer(answer), *span);
                    } else if !checked {
                        self.emit(Op::Return(answer), *span);
                    }
                }
                None => self.return_nothing(*span),
            },
            Stmt::Yield { value, span } => {
                let given = match value {
                    Some(value) => self.value(*value, None),
                    None => {
                        let null = self.temporary();
                        self.emit(Op::Null(null), *span);
                        null
                    }
                };
                if let Some(value) = value {
                    self.expect_answer(given, *value);
                } else {
                    self.expect_no_answer(*span);
                }
                self.emit(Op::Yield(given), *span);
            }
            Stmt::Assert(condition) => self.assertion(*condition, true),
        }
        self.release(mark);
    }

    fn return_nothing(&mut self, span: Span) {
        let nature = self.building().chunk.nature;
        if nature == Nature::Generator {
            self.emit(Op::Over, span);
            return;
        }
        self.expect_no_answer(span);
        if nature == Nature::Async {
            // The end of the function comes after everything in it has let go of its
            // registers, and the promise is still needed.
            let building = self.building();
            building.next = building.next.max(building.chunk.own as usize + 1);
            let null = self.temporary();
            self.emit(Op::Null(null), span);
            self.emit(Op::Settle(null), span);
        } else if self.building().job == Job::Accessor {
            let null = self.temporary();
            self.emit(Op::Null(null), span);
            self.emit(Op::Answer(null), span);
        } else {
            self.emit(Op::ReturnNull, span);
        }
    }

    fn assign(&mut self, target: &Target, value: ExprId) {
        match target {
            Target::Place(Place::Name(name)) => {
                // Something may be put there before the value is known, which nobody
                // is to see if working it out fails and the program goes on.
                let is_safe = self.building().attempts == 0;
                if let Some(register) = self.plain_target(name.symbol).filter(|_| is_safe) {
                    self.value(value, Some(register));
                    if let Some(held) = self.held_by(name.symbol) {
                        let plan = self.type_of_variable(&held.0, held.1);
                        self.check_known(value, plan, *name, "it is given");
                        self.expect_held(name.symbol, &held, register, value);
                    }
                } else {
                    let register = self.value(value, None);
                    self.assign_name(name.symbol, register, name.span, Some(value));
                }
            }
            Target::Place(Place::Property { object, name, span }) => {
                let held = self.held(*object, &[value]);
                let value = self.value(value, None);
                let op = self.assign_property(*object, held, value);
                self.emit_named(op, *span, name.symbol, name.span);
            }
            Target::Place(Place::Index { object, index, span }) => {
                let object = self.held(*object, &[*index, value]);
                let index = self.held(*index, &[value]);
                let value = self.value(value, None);
                self.emit(Op::SetIndex(object, index, value), *span);
            }
            Target::List { .. } | Target::Map { .. } => {
                if self.give_each(target, value, false) {
                    return;
                }
                // One of the names may be the variable it is in.
                let whole = self.temporary();
                self.value(value, Some(whole));
                self.take_apart(target, whole, false);
            }
        }
    }

    /// Gives the names of a pattern what is written across from them, as in
    /// `[a, b] = [b, a]`, without making a list that nobody would see. Answers
    /// false if that isn't how it is written.
    fn give_each(&mut self, pattern: &Target, value: ExprId, is_new: bool) -> bool {
        let tree = self.tree;
        let Target::List { items, rest: None, .. } = pattern else { return false };
        let ExprKind::List(values) = &tree[value].kind else { return false };
        let is_spread = |id: &ExprId| matches!(tree[*id].kind, ExprKind::Spread(_));
        if values.len() != items.len() || values.iter().any(is_spread) {
            return false;
        }
        // Every value is there before the first name is given one.
        let first = self.reserve(items.len());
        for (index, value) in values.iter().enumerate() {
            self.value(*value, Some(first + index as Reg));
        }
        for (index, item) in items.iter().enumerate() {
            self.give(*item, first + index as Reg, is_new);
        }
        true
    }

    /// Gives the names of a pattern what is in a list or a map.
    fn take_apart(&mut self, pattern: &Target, from: Reg, is_new: bool) {
        match pattern {
            Target::Place(_) => unreachable!("this is not a pattern"),
            Target::List { items, rest, span } => {
                let first = self.reserve(items.len());
                self.emit(Op::Unpack(first, from, items.len() as u16), *span);
                for (index, item) in items.iter().enumerate() {
                    self.give(*item, first + index as Reg, is_new);
                }
                if let Some(name) = *rest {
                    let list = self.temporary();
                    self.emit(Op::RestOfList(list, from, items.len() as u16), *span);
                    self.give(Item { name, default: None }, list, is_new);
                }
            }
            Target::Map { items, rest, span } => {
                self.emit(Op::ExpectMap(from), *span);
                let entry = self.temporary();
                for (key, item) in items {
                    self.emit_named(Op::GetProperty(entry, from), key.span, key.symbol, key.span);
                    self.give(*item, entry, is_new);
                }
                if let Some(name) = *rest {
                    let map = self.temporary();
                    let first = self.reserve(items.len());
                    for (index, (key, _)) in items.iter().enumerate() {
                        let text = self.string(key.symbol);
                        self.loaded(text, Some(first + index as Reg), key.span);
                    }
                    self.emit(Op::RestOfMap(map, from, items.len() as u16), *span);
                    self.give(Item { name, default: None }, map, is_new);
                }
            }
        }
    }

    /// Gives a name of a pattern its value, or its default if that is null.
    fn give(&mut self, item: Item, value: Reg, is_new: bool) {
        let Item { name, default } = item;
        if let Some(default) = default {
            let given = self.emit(Op::JumpNotNull(value, 0), Span::default());
            self.value(default, Some(value));
            self.aim_here(vec![given]);
        }
        if is_new {
            self.declare(name.symbol, value, name.span);
        } else {
            self.assign_name(name.symbol, value, name.span, None);
        }
    }

    /// Compiles an import. The module goes in one register, and what is taken
    /// from it in the ones after.
    fn import(&mut self, import: &Import, span: Span) {
        let mut names: Vec<_> = import.names.iter().map(|(name, _)| name.symbol).collect();
        let mut here: Vec<_> = import.names.iter().map(|(_, name)| name.symbol).collect();
        if import.everything {
            names = self.around.stars.get(&import.path).cloned().unwrap_or_default();
            here.clone_from(&names);
        }
        let first = self.reserve(1 + names.len());
        let imports = &mut self.building().chunk.imports;
        let whole = import.module_name();
        let everything = import.everything;
        imports.push(ImportPlan { path: import.path, whole: whole.is_some(), names, everything });
        let index = imports.len() as u32 - 1;
        self.emit(Op::Import(first, index), span);
        self.emit(Op::Imported(first, index), span);
        if let Some(name) = whole {
            self.declare(name, first, span);
        }
        for (index, name) in here.into_iter().enumerate() {
            let register = first + 1 + index as Reg;
            if everything {
                let set = self.emit(Op::JumpSet(register, 0), span);
                let unset = self.emit_jump();
                self.aim_here(vec![set]);
                self.declare(name, register, span);
                self.aim_here(vec![unset]);
            } else {
                self.declare(name, register, span);
            }
        }
    }

    // Functions

    /// Compiles a function and puts it in a register.
    fn function(&mut self, function: &Function, to: Reg, span: Span) {
        let index = self.function_in(function, Job::Plain);
        self.emit(Op::Function(to, index), span);
    }

    /// Compiles a function and answers its number in the one around it.
    fn function_in(&mut self, function: &Function, job: Job) -> u32 {
        self.functions.push(Building { job, ..Building::new() });
        self.building().chunk.is_method = job != Job::Plain;
        self.open_scope(None);

        let count = function.parameters.len();
        let fixed = count - usize::from(function.rest);
        let chunk = &mut self.building().chunk;
        chunk.parameters = fixed;
        chunk.rest = function.rest;
        chunk.required = required(function);
        chunk.takes = taken(function);

        self.building().chunk.name = function.name.map(|name| name.symbol);

        // Each default can use the parameters before it.
        for (index, parameter) in function.parameters.iter().enumerate() {
            let wanted = parameter.wanted.as_ref().map(|wanted| self.type_plan(wanted));
            let default = parameter.default.and_then(|value| self.known(value));
            self.building().chunk.given.push(Given {
                name: parameter.name.symbol,
                wanted,
                is_optional: parameter.default.is_some(),
                default,
            });
            if let Some(value) = parameter.default {
                self.default_value(index, value, wanted.map(|plan| (plan, parameter.name)));
            }
            if let Some(plan) = wanted {
                let is_rest = function.rest && index == fixed;
                self.expect_argument(index, plan, parameter.name, is_rest);
            }
            if let Some(pattern) = &parameter.pattern {
                self.take_argument(index, pattern);
            }
        }
        let gives = function.gives.as_ref().map(|gives| self.type_plan(gives));
        self.building().gives = gives;
        self.building().chunk.gives = gives;
        for parameter in function.parameters.iter().filter(|parameter| parameter.is_field) {
            let Name { symbol, span } = parameter.name;
            let mark = self.mark();
            let value = self.read(symbol, span, None);
            self.emit_named(Op::InitProperty(0, value), span, symbol, span);
            self.release(mark);
        }
        self.begin(function);
        self.statements(&function.body, None);
        // Something that has to give a value back must not get to its end.
        let end = function.body.span.end;
        if !function.yields {
            self.expect_no_answer(Span { start: end.saturating_sub(1), end });
        }
        self.close_scope(1);
        self.building().gives = None;
        self.finish_inner_function()
    }

    /// Makes the promise or the generator that a call answers. The arguments have been
    /// checked by then, so that a wrong one is reported where the call is.
    fn begin(&mut self, function: &Function) {
        if !(function.is_async || function.yields) {
            return;
        }
        let own = self.temporary();
        let chunk = &mut self.building().chunk;
        chunk.own = own;
        let (nature, op) = match function.is_async {
            true => (Nature::Async, Op::Begin(own)),
            false => (Nature::Generator, Op::Generate(own)),
        };
        chunk.nature = nature;
        self.emit(op, Span::default());
    }

    fn finish_inner_function(&mut self) -> u32 {
        let chunk = self.finish_function();
        let functions = &mut self.building().chunk.functions;
        functions.push(chunk);
        functions.len() as u32 - 1
    }

    fn finish_function(&mut self) -> Rc<Chunk> {
        self.return_nothing(Span::default());
        let mut chunk = self.functions.pop().expect("a function was being compiled").chunk;
        chunk.source = (!self.around.is_hidden).then_some(self.tree.source);
        chunk.outside = self.around.outside.clone();
        chunk.registers = chunk.registers.max(1);
        if self.problems.is_empty()
            && let Err(why) = chunk.verify(self.globals.len())
        {
            debug_assert!(false, "the compiler made unsound code: {why}");
            self.report(Kind::Internal, Span::default(), format!("unsound bytecode: {why}"), None);
        }
        Rc::new(chunk)
    }

    /// The number of a variable of a function further out, sharing it with every
    /// function on the way in.
    fn upvalue(&mut self, outer: usize, register: Reg) -> u16 {
        let mut shared = Shared::Register(register);
        let mut number = 0;
        for level in outer + 1..self.functions.len() {
            let list = &mut self.functions[level].chunk.shared;
            let index = list.iter().position(|known| *known == shared).unwrap_or_else(|| {
                list.push(shared);
                list.len() - 1
            });
            if index >= u16::MAX as usize {
                self.too_big(Span::default(), "this function uses too many outside variables");
                return 0;
            }
            number = index as u16;
            shared = Shared::Upvalue(number);
        }
        number
    }

    /// The names of the functions around the one just begun. They are only for
    /// suggestions, unless it `sees_everything` and may use any of them.
    fn outside_names(&mut self, sees_everything: bool) -> Scope {
        if sees_everything {
            return self.everything_outside();
        }
        let around = &self.functions[..self.functions.len() - 1];
        let names = around
            .iter()
            .flat_map(|function| &function.scopes)
            .flat_map(|scope| &scope.variables)
            .filter(|variable| !matches!(variable.name, Symbol::THIS | Symbol::ARGUMENT))
            .map(|variable| (variable.name, crate::bytecode::Location::Outside, 0))
            .collect();
        Scope { names, ..Scope::default() }
    }
}
