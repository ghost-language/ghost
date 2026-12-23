//! Which variable a name means, and reading and assigning it.

use super::Compiler;
use super::survey::Given;
use crate::bytecode::{Location, Op, Reg, Scope};
use crate::names::Symbol;
use crate::source::Span;
use crate::tree::{BinaryOp, ExprId};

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
    state: State,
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

/// The variables a name could mean, nearest first.
struct Candidates {
    /// Those that may not be set. The first that is wins.
    maybe: Vec<Access>,
    /// The one it means if none of those is set.
    certain: Option<Access>,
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
    pub(super) fn open_outside(&mut self, names: &[Symbol]) {
        let variables = names.iter().enumerate().map(|(index, name)| Variable {
            name: *name,
            register: index as Reg,
            shared: true,
            uncertain: false,
            state: State::Set,
        });
        let variables = variables.collect();
        self.building().chunk.is_method = names.contains(&Symbol::THIS);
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
                state: match declared.given {
                    Given::Always => State::Set,
                    Given::Sometimes => State::Maybe,
                    Given::No => State::Unset,
                },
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
        chunk.scopes.push(Scope { outer: around, names: Vec::new() });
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
        let Variable { name, register, shared, .. } = self.innermost()[index];
        if name == Symbol::THIS {
            return;
        }
        let location = if shared { Location::Cell(register) } else { Location::Register(register) };
        let record = self.building().scopes.last().and_then(|scope| scope.record);
        if let Some(record) = record {
            self.building().chunk.scopes[record as usize].names.push((name, location, here));
        }
    }

    /// The register of a parameter or loop variable of the innermost block.
    pub(super) fn register_of(&mut self, name: Symbol) -> Reg {
        let found = self.innermost().iter().find(|variable| variable.name == name);
        found.expect("the block declares it").register
    }

    /// Shares every variable of the functions around with the one just begun, and
    /// answers where each is, the nearest first.
    pub(super) fn everything_outside(&mut self) -> Vec<(Symbol, Location, u32)> {
        let mut found = Vec::new();
        for level in (0..self.functions.len() - 1).rev() {
            for scope in (0..self.functions[level].scopes.len()).rev() {
                let variables = &self.functions[level].scopes[scope].variables;
                found.extend(variables.iter().map(|known| (known.name, level, known.register)));
            }
        }
        let shared = found.into_iter().map(|(name, level, register)| {
            (name, Location::Upvalue(self.upvalue(level, register)), 0)
        });
        shared.collect()
    }

    fn candidates(&mut self, name: Symbol) -> Candidates {
        let mut maybe = Vec::new();
        let innermost = self.functions.len() - 1;
        for level in (0..=innermost).rev() {
            for scope in (0..self.functions[level].scopes.len()).rev() {
                let variables = &self.functions[level].scopes[scope].variables;
                let Some(found) = variables.iter().find(|variable| variable.name == name) else {
                    continue;
                };
                let Variable { register, shared, state, .. } = *found;
                let access = if level == innermost {
                    if state == State::Unset {
                        continue;
                    }
                    if shared { Access::Cell(register) } else { Access::Register(register) }
                } else {
                    // A function runs later, and may find set what is not yet.
                    debug_assert!(shared, "a closure uses a variable that is not shared");
                    Access::Upvalue(self.upvalue(level, register))
                };
                if state == State::Set {
                    return Candidates { maybe, certain: Some(access) };
                }
                maybe.push(access);
            }
        }
        let place = match self.globals.find(name) {
            Some(place) => place,
            // Text that has not been read yet may give it a value.
            None if self.open => {
                self.global_states.push(State::Maybe);
                self.globals.place(name)
            }
            None => return Candidates { maybe, certain: None },
        };
        let access = Access::Global(place);
        match self.global_states[place as usize] {
            State::Set => return Candidates { maybe, certain: Some(access) },
            State::Unset if innermost == 0 => {}
            _ => maybe.push(access),
        }
        Candidates { maybe, certain: None }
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
        let Candidates { mut maybe, certain } = self.candidates(name);
        let builtin = match certain {
            None => self.around.builtins.get(&name).copied(),
            Some(_) => None,
        };
        if maybe.is_empty() {
            if let (Some(Access::Register(register)), None) = (certain, to) {
                return register;
            }
            let to = to.unwrap_or_else(|| self.temporary());
            match (certain, builtin) {
                (Some(Access::Register(register)), _) if register == to => {}
                (Some(access), _) => self.fetch(access, to, span),
                (None, Some(value)) => self.load(value, to, span),
                (None, None) => {
                    self.emit(otherwise(to), span);
                }
            }
            return to;
        }

        // A single name of the file is the common case, with its own check.
        let into = to.unwrap_or_else(|| self.temporary());
        let last = match (maybe.last(), certain, builtin) {
            (Some(&Access::Global(place)), None, None) => {
                maybe.pop();
                Some(place)
            }
            _ => None,
        };
        let mark = self.mark();
        let found = if maybe.is_empty() || to.is_none() { into } else { self.temporary() };
        let mut done = Vec::new();
        for access in maybe {
            self.fetch(access, found, span);
            done.push(self.emit(Op::JumpSet(found, 0), span));
        }
        match (last, certain, builtin) {
            (Some(place), ..) => {
                let faults = matches!(otherwise(found), Op::Undefined(_));
                let op = if faults { Op::GetGlobal } else { Op::PeekGlobal };
                self.emit(op(found, place), span);
            }
            (None, Some(access), _) => self.fetch(access, found, span),
            (None, None, Some(value)) => self.load(value, found, span),
            (None, None, None) => {
                self.emit(otherwise(found), span);
            }
        }
        self.aim_here(done);
        if found != into {
            self.emit(Op::Move(into, found), span);
        }
        self.release(mark);
        into
    }

    /// The register of the variable an assignment to a name would change, when
    /// that is settled now and the value can be worked out straight into it.
    pub(super) fn plain_target(&mut self, name: Symbol) -> Option<Reg> {
        let Candidates { maybe, certain } = self.candidates(name);
        if !maybe.is_empty() {
            return None;
        }
        match certain {
            Some(Access::Register(register)) => Some(register),
            Some(_) => None,
            None => {
                let own = self.innermost().iter().find(|variable| variable.name == name)?;
                (!own.shared).then_some(own.register)
            }
        }
    }

    /// Notes that an assignment has given a name a value here.
    pub(super) fn became_set(&mut self, name: Symbol) {
        let Candidates { maybe, certain } = self.candidates(name);
        if maybe.is_empty() && certain.is_none() {
            self.declared(name, State::Set);
        }
    }

    /// Records the state of a variable of the innermost block.
    fn declared(&mut self, name: Symbol, state: State) {
        if let Some(index) = self.innermost().iter().position(|variable| variable.name == name) {
            let variable = &mut self.innermost()[index];
            // Whether an uncertain one has been set can only be known by looking.
            if !variable.uncertain {
                let seen = variable.state != State::Unset;
                variable.state = state;
                if !seen {
                    self.see(index);
                }
            }
        } else if let Some(place) = self.globals.find(name) {
            let known = &mut self.global_states[place as usize];
            if *known == State::Unset {
                *known = state;
            }
        }
    }

    /// The innermost block's own variable of a name it declares.
    fn own(&mut self, name: Symbol) -> Access {
        match self.innermost().iter().find(|variable| variable.name == name) {
            Some(&Variable { register, shared: true, .. }) => Access::Cell(register),
            Some(&Variable { register, .. }) => Access::Register(register),
            None => Access::Global(self.globals.find(name).expect("the survey found every name")),
        }
    }

    /// `name = value`: changes the nearest variable of that name that is set,
    /// or gives the innermost block one.
    pub(super) fn assign_name(&mut self, name: Symbol, value: Reg, span: Span) {
        let Candidates { maybe, certain } = self.candidates(name);
        if let Some(access) = certain {
            return self.store_nearest(maybe, access, value, span);
        }
        let own = self.own(name);
        let elsewhere = maybe.iter().any(|access| *access != own);
        if elsewhere
            && let Access::Register(register) = own
            && !maybe.contains(&own)
        {
            self.emit(Op::Unset(register), span);
        }
        self.store_nearest(maybe, own, value, span);
        self.declared(name, if elsewhere { State::Maybe } else { State::Set });
    }

    /// Assigns to a name that has just been read, so it is set somewhere.
    pub(super) fn assign_known(&mut self, name: Symbol, value: Reg, span: Span) {
        let Candidates { mut maybe, certain } = self.candidates(name);
        if let Some(last) = certain.or_else(|| maybe.pop()) {
            self.store_nearest(maybe, last, value, span);
        }
    }

    /// Assigns to the first of several variables that is set, or to the last.
    fn store_nearest(&mut self, mut maybe: Vec<Access>, last: Access, value: Reg, span: Span) {
        if maybe.last() == Some(&last) {
            maybe.pop();
        }
        let mut done = Vec::new();
        for access in maybe {
            if let Access::Global(place) = access {
                self.emit(Op::TrySetGlobal(value, place), span);
                done.push(self.emit_jump());
                continue;
            }
            let mark = self.mark();
            let found = match access {
                Access::Register(register) => register,
                _ => {
                    let found = self.temporary();
                    self.fetch(access, found, span);
                    found
                }
            };
            let set = self.emit(Op::JumpSet(found, 0), span);
            let unset = self.emit_jump();
            self.aim_here(vec![set]);
            self.store(access, value, span);
            done.push(self.emit_jump());
            self.aim_here(vec![unset]);
            self.release(mark);
        }
        self.store(last, value, span);
        self.aim_here(done);
    }

    /// Gives the innermost block a variable, whatever is outside: a named
    /// function does not change one that happens to have its name.
    pub(super) fn declare(&mut self, name: Symbol, value: Reg, span: Span) {
        let own = self.own(name);
        self.store(own, value, span);
        self.declared(name, State::Set);
    }

    /// Fills in a parameter that no argument was given for.
    pub(super) fn default_value(&mut self, name: Symbol, value: ExprId) {
        let own = self.own(name);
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
        let value = self.value(value, None);
        self.store(own, value, Span::default());
        self.aim_here(vec![given]);
        self.release(mark);
        self.declared(name, State::Set);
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
        let mark = self.mark();
        let mut left = self.read(name, name_span, None);
        if (left as usize) < mark {
            // The variable's own register, which can be changed in place unless
            // working out the value changes it first.
            if !self.survey.assigns(value) {
                return self.binary(operator, left, value, left, span);
            }
            left = self.copy(left);
        }
        self.binary(operator, left, value, left, span);
        self.assign_known(name, left, name_span);
    }
}
