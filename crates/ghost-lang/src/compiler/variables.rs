//! Which variable a name means, and reading and assigning it.

use super::survey::Given;
use super::types::{At, Holds};
use super::{Compiler, Unknown};
use crate::bytecode::{Location, Op, Reg, Scope, Subject, TypePlan, Wanted};
use crate::fault::{Clue, Fault, Kind};
use crate::names::Symbol;
use crate::source::Span;
use crate::suggest::nearest;
use crate::tree::{BinaryOp, ExprId, Name, Target};
use crate::value::{Kinds, Value};
use std::rc::Rc;

/// What is known about a variable at one point in a program.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum State {
    /// Nothing has been assigned to it yet.
    Unset,
    /// That depends on what has run. Its register or shared variable holds
    /// the marker if nothing has.
    Maybe,
    /// It has a value, and will until its block ends.
    Set,
}

pub(super) struct Variable {
    pub name: Symbol,
    register: Reg,
    /// Whether the register holds a shared variable instead of the value.
    shared: bool,
    uncertain: bool,
    constant: bool,
    state: State,
    /// What it has to be, if that is written.
    wanted: Option<Holds>,
}

/// A block being compiled.
pub(super) struct OpenScope {
    pub variables: Vec<Variable>,
    /// Its number among the chunk's scopes, and that of the one around it.
    record: Option<u32>,
    outer: Option<u32>,
    /// The first register to give back when it closes.
    mark: usize,
}

/// Where a variable's value is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Access {
    Register(Reg),
    Cell(Reg),
    Upvalue(u16),
    Global(u32),
}

/// The type of a variable, and where the names in it are looked for.
pub(super) type Held = (Holds, Option<At>);

/// A variable around some text that a program runs.
pub(crate) struct Outer {
    pub name: Symbol,
    pub constant: bool,
    pub wanted: Option<Rc<TypePlan>>,
}

/// What a name means at one point in a program.
enum Meaning {
    /// A variable. If it is not certain to be set, that has to be looked at.
    Variable { access: Access, is_set: bool, constant: bool, held: Option<Held> },
    /// Something this function has not declared yet.
    Later,
    /// Nothing that the program declares.
    Nothing,
}

/// Whether a type is only of some kinds, and so is what is given.
fn plan_is(wanted: Kinds, kinds: Kinds, given: Option<Kinds>) -> bool {
    wanted == kinds && given.is_some_and(|given| kinds.has(given))
}

impl Compiler<'_> {
    /// Begins the file itself, whose names are not in registers.
    pub(super) fn open_file(&mut self) {
        self.next_scope = 1;
        self.building().scopes.push(OpenScope {
            variables: Vec::new(),
            record: None,
            outer: None,
            mark: 1,
        });
    }

    /// Begins what is around some text that a program runs: a function that has
    /// only the variables the text can use.
    pub(super) fn open_outside(&mut self, names: &[Outer]) {
        let variables = names.iter().enumerate().map(|(index, outer)| Variable {
            name: outer.name,
            constant: outer.constant,
            register: index as Reg,
            shared: true,
            uncertain: false,
            state: State::Set,
            wanted: outer.wanted.clone().map(Holds::Known),
        });
        let variables = variables.collect();
        self.building().chunk.is_method = names.iter().any(|outer| outer.name == Symbol::THIS);
        self.building().scopes.push(OpenScope { variables, record: None, outer: None, mark: 1 });
    }

    /// Begins a block, giving its variables registers. A loop's first variable
    /// already has one, because its first value was worked out outside.
    pub(super) fn open_scope(&mut self, first: Option<Reg>) {
        let mark = first.map_or_else(|| self.mark(), usize::from);
        let surveyed = std::mem::take(&mut self.survey.scopes[self.next_scope]);
        let (declared, sees_everything) = (surveyed.names, surveyed.sees_everything);
        self.next_scope += 1;
        let of_function = self.building().scopes.is_empty();
        let mut variables = Vec::with_capacity(declared.len());
        for (index, declared) in declared.into_iter().enumerate() {
            let register = match first {
                Some(first) if index == 0 => first,
                // It is already in the first register.
                _ if declared.name == Symbol::THIS && !declared.shared => 0,
                _ => self.temporary(),
            };
            variables.push(Variable {
                name: declared.name,
                register,
                shared: declared.shared,
                uncertain: declared.uncertain,
                constant: declared.constant,
                state: match declared.given {
                    Given::Always => State::Set,
                    Given::Sometimes => State::Maybe,
                    Given::No => State::Unset,
                },
                wanted: declared.wanted.map(Holds::Written),
            });
        }

        let around = if of_function && self.functions.len() > 1 {
            let outside = self.outside_names(sees_everything);
            let scopes = &mut self.building().chunk.scopes;
            scopes.push(outside);
            Some(scopes.len() as u32 - 1)
        } else {
            self.building().scopes.last().and_then(|scope| scope.record)
        };
        let here = self.here() as u32;
        let chunk = &mut self.building().chunk;
        chunk.scopes.push(Scope { outer: around, ..Scope::default() });
        let record = Some(chunk.scopes.len() as u32 - 1);
        chunk.scope_starts.push((here, record));
        let outer = self.building().scopes.last().and_then(|scope| scope.record);
        self.building().scopes.push(OpenScope { variables, record, outer, mark });

        let count = self.innermost().len();
        for index in 0..count {
            let Variable { register, shared, state, .. } = self.innermost()[index];
            if state != State::Unset {
                if shared {
                    if self.innermost()[index].name == Symbol::THIS {
                        self.emit(Op::Move(register, 0), Span::default());
                    }
                    self.emit(Op::Share(register), Span::default());
                }
                self.see(index);
            }
        }
        self.begin_turn();
    }

    /// Makes the block's variables new, as each turn of a loop does.
    pub(super) fn begin_turn(&mut self) {
        for index in 0..self.innermost().len() {
            let Variable { register, shared, uncertain, state, .. } = self.innermost()[index];
            if state != State::Unset {
                continue;
            }
            if shared {
                self.emit(Op::NewCell(register), Span::default());
            } else if uncertain {
                self.emit(Op::Unset(register), Span::default());
            }
            if uncertain {
                self.innermost()[index].state = State::Maybe;
                self.see(index);
            }
        }
    }

    /// Ends a turn of a counting loop: its variable carries on into the next,
    /// and everything else in the block starts again.
    pub(super) fn next_turn(&mut self, carried: bool) {
        for index in 0..self.innermost().len() {
            if carried && index == 0 {
                let Variable { register, shared, .. } = self.innermost()[0];
                if shared {
                    self.emit(Op::Renew(register), Span::default());
                }
            } else {
                self.innermost()[index].state = State::Unset;
            }
        }
        self.begin_turn();
    }

    /// Ends a block, giving back its registers.
    pub(super) fn close_scope(&mut self, keep: usize) {
        let scope = self.building().scopes.pop().expect("a scope is open");
        let here = self.here() as u32;
        if scope.record.is_some() {
            self.building().chunk.scope_starts.push((here, scope.outer));
        }
        self.release(scope.mark.max(keep));
    }

    fn innermost(&mut self) -> &mut Vec<Variable> {
        &mut self.building().scopes.last_mut().expect("a scope is open").variables
    }

    /// Records that a variable can be seen from here on.
    fn see(&mut self, index: usize) {
        let here = self.here() as u32;
        let Variable { name, register, shared, constant, .. } = self.innermost()[index];
        if matches!(name, Symbol::THIS | Symbol::ARGUMENT) {
            return;
        }
        let location = if shared { Location::Cell(register) } else { Location::Register(register) };
        let record = self.building().scopes.last().and_then(|scope| scope.record);
        if let Some(record) = record {
            let scope = &mut self.building().chunk.scopes[record as usize];
            scope.names.push((name, location, here));
            if constant {
                scope.constants.push(name);
            }
            // Text that is run can assign to it as well.
            if let Some(holds) = self.innermost()[index].wanted.clone() {
                let at = self.at_here();
                let plan = self.type_of_variable(&holds, at);
                let scope = &mut self.building().chunk.scopes[record as usize];
                scope.typed.push((name, plan));
            }
        }
    }

    /// The register of a parameter or loop variable of the innermost block.
    pub(super) fn register_of(&mut self, name: Symbol) -> Reg {
        let found = self.innermost().iter().find(|variable| variable.name == name);
        found.expect("the block declares it").register
    }

    /// Shares every variable of the functions around with the one just begun, and
    /// answers where each is, the nearest first.
    pub(super) fn everything_outside(&mut self) -> Scope {
        let (mut names, mut constants, mut typed) = (Vec::new(), Vec::new(), Vec::new());
        for level in (0..self.functions.len() - 1).rev() {
            for scope in (0..self.functions[level].scopes.len()).rev() {
                let variables = &self.functions[level].scopes[scope].variables;
                let found = variables.iter().map(|known| {
                    (known.name, known.register, known.constant, known.wanted.clone())
                });
                for (name, register, constant, wanted) in found.collect::<Vec<_>>() {
                    let is_nearest = !names.iter().any(|known: &(Symbol, _, _)| known.0 == name);
                    if constant && is_nearest {
                        constants.push(name);
                    }
                    if let Some(holds) = wanted.filter(|_| is_nearest) {
                        let at = Some(At { level, scopes: scope + 1 });
                        typed.push((name, self.type_of_variable(&holds, at)));
                    }
                    names.push((name, Location::Upvalue(self.upvalue(level, register)), 0));
                }
            }
        }
        Scope { outer: None, names, constants, typed }
    }

    /// What a name means here: the nearest thing declared with it, whether that has
    /// run yet or not.
    fn meaning(&mut self, name: Symbol) -> Meaning {
        let innermost = self.functions.len() - 1;
        for level in (0..=innermost).rev() {
            for scope in (0..self.functions[level].scopes.len()).rev() {
                let variables = &self.functions[level].scopes[scope].variables;
                let Some(found) = variables.iter().find(|variable| variable.name == name) else {
                    continue;
                };
                let Variable { register, shared, state, constant, .. } = *found;
                let at = Some(At { level, scopes: scope + 1 });
                let held = found.wanted.clone().map(|holds| (holds, at));
                let access = if level < innermost {
                    // A function runs later, and may find set what is not yet.
                    debug_assert!(shared, "a closure uses a variable that is not shared");
                    Access::Upvalue(self.upvalue(level, register))
                } else if state == State::Unset {
                    return Meaning::Later;
                } else if shared {
                    Access::Cell(register)
                } else {
                    Access::Register(register)
                };
                return Meaning::Variable { access, is_set: state == State::Set, constant, held };
            }
        }
        let place = match self.globals.find(name) {
            Some(place) => place,
            // Text that has not been read yet may declare it.
            None if self.open => {
                self.global_states.push(State::Maybe);
                self.globals.place(name)
            }
            None => return Meaning::Nothing,
        };
        let state = self.global_states[place as usize];
        if state == State::Unset && innermost == 0 {
            return Meaning::Later;
        }
        let constant = self.globals.is_constant(place);
        let held = self.globals.wanted(place).map(|wanted| (Holds::Written(wanted), None));
        let access = Access::Global(place);
        Meaning::Variable { access, is_set: state == State::Set, constant, held }
    }

    /// What the variable of a name has to be, if it is one and that is written.
    pub(super) fn held_by(&mut self, name: Symbol) -> Option<Held> {
        match self.meaning(name) {
            Meaning::Variable { held, .. } => held,
            _ => None,
        }
    }

    /// Reports a name that is used before the line that declares it.
    fn too_early(&mut self, name: Symbol, span: Span) {
        let text = self.around.names.text(name);
        let message = format!("`{text}` is used before it is declared");
        self.report(Kind::Name, span, message, Some("move its declaration further up"));
        self.clue(Clue::Declared);
    }

    /// Copies a variable to a register, the marker included.
    fn fetch(&mut self, access: Access, to: Reg, span: Span) {
        self.emit(
            match access {
                Access::Register(register) => Op::Move(to, register),
                Access::Cell(register) => Op::GetCell(to, register),
                Access::Upvalue(index) => Op::GetUpvalue(to, index),
                Access::Global(place) => Op::PeekGlobal(to, place),
            },
            span,
        );
    }

    fn store(&mut self, access: Access, value: Reg, span: Span) {
        self.emit(
            match access {
                Access::Register(register) => Op::Move(register, value),
                Access::Cell(register) => Op::SetCell(register, value),
                Access::Upvalue(index) => Op::SetUpvalue(index, value),
                Access::Global(place) => Op::SetGlobal(value, place),
            },
            span,
        );
    }

    /// Reads a variable. Without somewhere to put it, one that is already in a
    /// register is used where it is.
    pub(super) fn read(&mut self, name: Symbol, span: Span, to: Option<Reg>) -> Reg {
        self.read_or(name, span, to, |_| Op::Undefined(name))
    }

    /// Reads a variable, or the marker if nothing has that name.
    pub(super) fn read_if_set(&mut self, name: Symbol, span: Span, to: Reg) {
        self.read_or(name, span, Some(to), Op::Unset);
    }

    /// Reads a variable, with an instruction for when there is none. It is
    /// given the register to fill.
    fn read_or(
        &mut self,
        name: Symbol,
        span: Span,
        to: Option<Reg>,
        otherwise: impl Fn(Reg) -> Op,
    ) -> Reg {
        let meaning = self.meaning(name);
        if let (Meaning::Variable { access: Access::Register(register), is_set: true, .. }, None) =
            (&meaning, to)
        {
            return *register;
        }
        let to = to.unwrap_or_else(|| self.temporary());
        let builtin = self.around.builtins.get(&name).copied();
        match meaning {
            Meaning::Variable { access: Access::Register(register), is_set: true, .. }
                if register == to => {}
            Meaning::Variable { access, is_set: true, .. } => self.fetch(access, to, span),
            // A name of the file is the common case, with its own check.
            Meaning::Variable { access: Access::Global(place), .. } if builtin.is_none() => {
                let faults = matches!(otherwise(to), Op::Undefined(_));
                let op = if faults { Op::GetGlobal } else { Op::PeekGlobal };
                self.emit(op(to, place), span);
            }
            Meaning::Variable { access, .. } => {
                self.fetch(access, to, span);
                let set = self.emit(Op::JumpSet(to, 0), span);
                match builtin.filter(|_| matches!(access, Access::Global(_))) {
                    Some(value) => self.load(value, to, span),
                    None => {
                        self.emit(otherwise(to), span);
                    }
                }
                self.aim_here(vec![set]);
            }
            Meaning::Later => {
                self.too_early(name, span);
                self.emit(otherwise(to), span);
            }
            Meaning::Nothing => match builtin {
                Some(value) => self.load(value, to, span),
                None => {
                    if matches!(otherwise(to), Op::Undefined(_)) {
                        self.find_unknown(name, span);
                    }
                    self.emit(otherwise(to), span);
                }
            },
        }
        to
    }

    /// The variable an assignment to a name changes, and whether it is certain to
    /// be set. Reports it if there is none, or none that can change.
    fn changeable(&mut self, name: Symbol, span: Span) -> Option<(Access, bool)> {
        match self.meaning(name) {
            Meaning::Variable { access, is_set, constant: false, .. } => {
                return Some((access, is_set));
            }
            Meaning::Variable { .. } => {
                let text = self.around.names.text(name);
                let message = format!("`{text}` is a `const`, so it can't be assigned to again");
                let help = "make it with `let` if it has to change";
                self.report(Kind::Name, span, message, Some(help));
                self.clue(Clue::Declared);
            }
            Meaning::Later => self.too_early(name, span),
            Meaning::Nothing => {
                let names = self.around.names;
                let text = names.text(name);
                let fault = Fault::unknown(text);
                let known = self.visible_names().into_iter();
                let fault = match nearest(text, known.map(|known| names.text(known))) {
                    Some(meant) => fault.meaning(meant),
                    None => fault.with_help(format!("write `let {text} = …` to make it")),
                };
                self.report_fault(fault, span);
            }
        }
        None
    }

    /// The names of every variable that can be seen here, set or not.
    pub(super) fn visible_names(&self) -> Vec<Symbol> {
        let scopes = self.functions.iter().flat_map(|function| &function.scopes);
        let locals = scopes.flat_map(|scope| &scope.variables).map(|known| known.name);
        let globals = (0..self.globals.len() as u32).map(|place| self.globals.name(place));
        let known = locals.chain(globals);
        known.filter(|known| !matches!(*known, Symbol::THIS | Symbol::ARGUMENT)).collect()
    }

    /// Notes a name that nothing declares, if anyone wants to know before it is used.
    fn find_unknown(&mut self, name: Symbol, span: Span) {
        let is_known = |fault: &Fault| fault.position.is_some_and(|known| known.span == span);
        if self.around.findings.is_none() || self.problems.iter().any(is_known) {
            return;
        }
        let visible = self.visible_names();
        if let Some(findings) = &mut self.around.findings {
            findings.unknown.push(Unknown { name, span, visible });
        }
    }

    /// Checks that a name about to be read and assigned to can be.
    pub(super) fn check_changeable(&mut self, name: Symbol, span: Span) {
        self.changeable(name, span);
    }

    /// The register of the variable an assignment to a name changes, when the
    /// value can be worked out straight into it.
    pub(super) fn plain_target(&mut self, name: Symbol) -> Option<Reg> {
        match self.meaning(name) {
            Meaning::Variable {
                access: Access::Register(register),
                is_set: true,
                constant: false,
                ..
            } => Some(register),
            _ => None,
        }
    }

    /// `let name = value`, or `null` without one.
    pub(super) fn declare_value(&mut self, name: Name, value: Option<ExprId>) {
        let own = match self.own(name.symbol) {
            Access::Register(register) => Some(register),
            _ => None,
        };
        let held = value.and_then(|value| Some((value, self.own_type(name.symbol)?)));
        let value = match value {
            Some(value) => self.value(value, own),
            None => {
                let to = own.unwrap_or_else(|| self.temporary());
                self.load(Value::Null, to, name.span);
                to
            }
        };
        if let Some((given, held)) = held {
            self.check_first(name, &held, value, given);
        }
        match own {
            Some(_) => self.declared(name.symbol, State::Set),
            None => self.declare(name.symbol, value, name.span),
        }
    }

    /// The type of a variable that the innermost block declares.
    fn own_type(&mut self, name: Symbol) -> Option<Held> {
        match self.innermost().iter().position(|variable| variable.name == name) {
            Some(index) => {
                let holds = self.innermost()[index].wanted.clone()?;
                Some((holds, self.at_here()))
            }
            None => {
                let place = self.globals.find(name)?;
                self.globals.wanted(place).map(|wanted| (Holds::Written(wanted), None))
            }
        }
    }

    /// Checks the first value of a variable.
    fn check_first(&mut self, name: Name, held: &Held, register: Reg, value: ExprId) {
        let plan = self.type_of_variable(&held.0, held.1);
        self.check_known(value, plan, name, "it begins as");
        self.expect_held(name.symbol, held, register, value);
    }

    /// Checks a variable of the innermost block that a loop has given a value, which is
    /// that of an expression if there is one.
    pub(super) fn check_turn(&mut self, name: Name, span: Span, value: Option<ExprId>) {
        let Some(held) = self.own_type(name.symbol) else { return };
        let mark = self.mark();
        let index = self.innermost().iter().position(|variable| variable.name == name.symbol);
        let register = match self.own_at(index.expect("the loop declares it")) {
            Access::Register(register) => register,
            other => {
                let register = self.temporary();
                self.fetch(other, register, Span::default());
                register
            }
        };
        match value {
            Some(value) => self.check_first(name, &held, register, value),
            None => {
                let plan = self.type_of_variable(&held.0, held.1);
                self.expect(register, plan, Subject::Variable, name.symbol, span);
            }
        }
        self.release(mark);
    }

    /// Whether a variable may refuse a number that comes of another by `++`.
    pub(super) fn is_choosy(&mut self, name: Symbol) -> bool {
        let Some((holds, at)) = self.held_by(name) else { return false };
        let plan = self.type_of_variable(&holds, at);
        !self.building().chunk.types[plan as usize].kinds.has(Kinds::NUMBER)
    }

    /// Checks what `++` or `--` has made of a variable, before that is put there.
    pub(super) fn expect_stepped(&mut self, name: Symbol, register: Reg, span: Span) {
        if self.is_choosy(name)
            && let Some((holds, at)) = self.held_by(name)
        {
            let plan = self.type_of_variable(&holds, at);
            self.expect(register, plan, Subject::Variable, name, span);
        }
    }

    /// Records the state of a variable of the innermost block.
    fn declared(&mut self, name: Symbol, state: State) {
        if let Some(index) = self.innermost().iter().position(|variable| variable.name == name) {
            self.declared_at(index, state);
        } else if let Some(place) = self.globals.find(name) {
            let known = &mut self.global_states[place as usize];
            if *known == State::Unset {
                *known = state;
            }
        }
    }

    fn declared_at(&mut self, index: usize, state: State) {
        let variable = &mut self.innermost()[index];
        // Whether an uncertain one has been set can only be known by looking.
        if !variable.uncertain {
            let seen = variable.state != State::Unset;
            variable.state = state;
            if !seen {
                self.see(index);
            }
        }
    }

    /// Where a variable of the innermost block is.
    fn own_at(&mut self, index: usize) -> Access {
        match self.innermost()[index] {
            Variable { register, shared: true, .. } => Access::Cell(register),
            Variable { register, .. } => Access::Register(register),
        }
    }

    /// Takes apart the parameter or loop variable that is at a place of the innermost
    /// block.
    pub(super) fn take_argument(&mut self, index: usize, pattern: &Target) {
        let mark = self.mark();
        let whole = match self.own_at(index) {
            Access::Register(register) => register,
            other => {
                let register = self.temporary();
                self.fetch(other, register, Span::default());
                register
            }
        };
        self.take_apart(pattern, whole, true);
        self.release(mark);
    }

    /// Checks the type of the argument that is at a place of the innermost block.
    pub(super) fn expect_argument(&mut self, index: usize, plan: u32, name: Name, is_rest: bool) {
        let mark = self.mark();
        let register = match self.own_at(index) {
            Access::Register(register) => register,
            other => {
                let register = self.temporary();
                self.fetch(other, register, Span::default());
                register
            }
        };
        let number = index as u16;
        let subject = if is_rest { Subject::Rest(number) } else { Subject::Argument(number) };
        self.expect(register, plan, subject, name.symbol, name.span);
        self.release(mark);
    }

    /// Where a type finds what a name in it stands for.
    pub(super) fn wanted(&mut self, name: Symbol, at: Option<At>) -> Option<Wanted> {
        let innermost = self.functions.len() - 1;
        for level in at.iter().flat_map(|at| (0..=at.level).rev()) {
            let scopes = &self.functions[level].scopes;
            let count = at.filter(|at| at.level == level).map_or(scopes.len(), |at| at.scopes);
            for scope in scopes[..count].iter().rev() {
                let found = scope.variables.iter().find(|variable| variable.name == name);
                if let Some(&Variable { register, shared, .. }) = found {
                    debug_assert!(shared, "a type uses a variable that is not shared");
                    return Some(if level == innermost {
                        Wanted::Cell(register)
                    } else {
                        Wanted::Upvalue(self.upvalue(level, register))
                    });
                }
            }
        }
        if let Some(place) = self.globals.find(name) {
            return Some(Wanted::Global(place));
        }
        if let Some(known) = self.around.builtins.get(&name) {
            return Some(Wanted::Known(*known));
        }
        if self.open {
            self.global_states.push(State::Maybe);
            return Some(Wanted::Global(self.globals.place(name)));
        }
        None
    }

    /// The innermost block's own variable of a name it declares.
    fn own(&mut self, name: Symbol) -> Access {
        match self.innermost().iter().position(|variable| variable.name == name) {
            Some(index) => self.own_at(index),
            None => Access::Global(self.globals.find(name).expect("the survey found every name")),
        }
    }

    /// `name = value`, where the value comes from an expression if there is one.
    pub(super) fn assign_name(
        &mut self,
        name: Symbol,
        value: Reg,
        span: Span,
        given: Option<ExprId>,
    ) {
        let Some((access, is_set)) = self.changeable(name, span) else { return };
        if let Some(held) = self.held_by(name) {
            match given {
                Some(given) => {
                    let plan = self.type_of_variable(&held.0, held.1);
                    self.check_known(given, plan, Name { symbol: name, span }, "it is given");
                    self.expect_held(name, &held, value, given);
                }
                None => {
                    let plan = self.type_of_variable(&held.0, held.1);
                    self.expect(value, plan, Subject::Variable, name, span);
                }
            }
        }
        if is_set {
            return self.store(access, value, span);
        }
        let done = if let Access::Global(place) = access {
            self.emit(Op::TrySetGlobal(value, place), span);
            self.emit_jump()
        } else {
            let mark = self.mark();
            let found = self.temporary();
            self.fetch(access, found, span);
            let set = self.emit(Op::JumpSet(found, 0), span);
            self.emit(Op::Undefined(name), span);
            self.aim_here(vec![set]);
            self.release(mark);
            return self.store(access, value, span);
        };
        self.emit(Op::Undefined(name), span);
        self.aim_here(vec![done]);
    }

    /// Assigns to a name that has just been read, so it is set.
    pub(super) fn assign_known(&mut self, name: Symbol, value: Reg, span: Span) {
        if let Meaning::Variable { access, .. } = self.meaning(name) {
            self.store(access, value, span);
        }
    }

    /// Gives the innermost block a variable, whatever is outside.
    pub(super) fn declare(&mut self, name: Symbol, value: Reg, span: Span) {
        let own = self.own(name);
        self.store(own, value, span);
        self.declared(name, State::Set);
    }

    /// Fills in a parameter that no argument was given for.
    pub(super) fn default_value(
        &mut self,
        index: usize,
        value: ExprId,
        wanted: Option<(u32, Name)>,
    ) {
        let own = self.own_at(index);
        let mark = self.mark();
        let register = match own {
            Access::Register(register) => register,
            _ => {
                let register = self.temporary();
                self.fetch(own, register, Span::default());
                register
            }
        };
        let given = self.emit(Op::JumpSet(register, 0), Span::default());
        self.release(mark);
        let place = self.tree[value].whole;
        if let Some((plan, name)) = wanted {
            self.check_default(value, plan, name);
        }
        let value = self.value(value, None);
        if let Some((plan, name)) = wanted {
            self.expect(value, plan, Subject::Default(index as u16), name.symbol, place);
        }
        self.store(own, value, Span::default());
        self.aim_here(vec![given]);
        self.release(mark);
        self.declared_at(index, State::Set);
    }

    /// Whether a variable is sure to be of its type after `operator=`, as a number is that
    /// another is added to.
    fn is_steady(&mut self, name: Symbol, operator: BinaryOp, value: ExprId) -> bool {
        let Some((holds, at)) = self.held_by(name) else { return true };
        let plan = self.type_of_variable(&holds, at);
        let plan = &self.building().chunk.types[plan as usize];
        let is_adding = operator == BinaryOp::Add;
        let kinds = plan.kinds;
        let given = self.sure_kinds(value, 8);
        plan_is(kinds, Kinds::NUMBER, given)
            || is_adding && Kinds::named(Symbol::STRING).is_some_and(|s| plan_is(kinds, s, given))
    }

    /// `name += value`
    pub(super) fn compound_name(
        &mut self,
        name: Symbol,
        name_span: Span,
        operator: BinaryOp,
        value: ExprId,
        span: Span,
    ) {
        self.check_changeable(name, name_span);
        let mark = self.mark();
        let mut left = self.read(name, name_span, None);
        if (left as usize) < mark {
            // The variable's own register, which can be changed in place unless
            // working out the value changes it first.
            let is_checked = self.held_by(name).is_some() && !self.is_steady(name, operator, value);
            if !self.survey.assigns(value) && !is_checked {
                return self.binary(operator, left, value, left, span);
            }
            left = self.copy(left);
        }
        self.binary(operator, left, value, left, span);
        if !self.is_steady(name, operator, value)
            && let Some((holds, at)) = self.held_by(name)
        {
            let plan = self.type_of_variable(&holds, at);
            self.expect(left, plan, Subject::Variable, name, span);
        }
        self.assign_known(name, left, name_span);
    }
}
