//! Whether values are of the types that a program asks for, and what to say if not.

use super::Machine;
use super::class::{Making, placed};
use crate::bytecode::{Nature, Op, Reg, Subject, TypePlan, Wanted};
use crate::class::{Body, By, Declared, Member, Site, Typed, What};
use crate::display;
use crate::fault::{Fault, Kind, Label, Origin, Part};
use crate::names::Symbol;
use crate::source::{Position, Span};
use crate::tree::Name;
use crate::value::{Function, Gc, Instance, Kinds, Outcome, Value};

/// What a name in a type of a function stands for now.
#[inline(always)]
pub(super) fn stands_for(function: &Function, wanted: Wanted) -> Value {
    match wanted {
        // SAFETY: the compiler gave the name its place.
        Wanted::Global(place) => function.globals.get(place),
        Wanted::Upvalue(index) => function.cells[index as usize].get(),
        Wanted::Known(value) => value,
    }
}

/// Whether a value is of a type that a function names. Only what the kind of the value
/// does not say is looked at.
#[inline(never)]
fn is_fit(function: &Function, plan: &TypePlan, value: Value) -> bool {
    let instance = match value {
        Value::Instance(instance) => instance,
        Value::Object(object) => {
            return plan.classes.iter().any(|(_, wanted)| {
                matches!(stands_for(function, *wanted), Value::Maker(class) if class == object.class)
            });
        }
        _ => return false,
    };
    for &(_, wanted) in &plan.classes {
        let known = stands_for(function, wanted);
        let body = match known {
            Value::Class(class) => class.body,
            Value::Trait(body) => body,
            _ => continue,
        };
        if instance.class.kinds.contains(&body) {
            // A class of a file is what nearly every type names.
            if let (Value::Class(known), Wanted::Global(place)) = (known, wanted) {
                plan.met.class.set(Some(instance.class));
                plan.met.known.set(Some(known));
                plan.met.place.set(place);
            }
            return true;
        }
    }
    false
}

/// The same for any value.
#[inline(always)]
pub(super) fn fits(function: &Function, plan: &TypePlan, value: Value) -> bool {
    if let Value::Instance(instance) = value
        && plan.met.class.get() == Some(instance.class)
        && let Value::Class(known) = function.globals.get(plan.met.place.get())
        && plan.met.known.get() == Some(known)
    {
        return true;
    }
    plan.kinds.has(Kinds::of(&value)) || is_fit(function, plan, value)
}

impl Machine {
    /// Whether every item of a list that was just made is of a type.
    #[inline(never)]
    pub(super) fn are_fit(&self, list: Reg, plan: u32) -> bool {
        let function = self.frames[self.frames.len() - 1].function;
        let plan = &function.chunk.types[plan as usize];
        let Value::List(items) = self.get(list) else { unreachable!("`...rest` is a list") };
        (0..items.len()).filter_map(|at| items.get(at)).all(|item| fits(&function, plan, item))
    }

    /// Puts a value in a field if it is of the field's type.
    #[inline(never)]
    pub(super) fn set_fitting(
        &mut self,
        instance: Gc<Instance>,
        site: &Site,
        value: Value,
    ) -> bool {
        let Some((place, wanted)) = site.typed(instance.class) else { return false };
        let is_fit = fits(&wanted.types, wanted.plan(), value);
        if is_fit {
            instance.set(&mut self.heap, place, value);
        }
        is_fit
    }

    /// Checks what is about to be put in a field that has a type.
    #[inline(always)]
    pub(super) fn check_field(&self, name: Symbol, wanted: Typed, value: Value) -> Outcome<()> {
        if fits(&wanted.types, wanted.plan(), value) {
            return Ok(());
        }
        Err(self.unfit_field(name, wanted, value))
    }

    #[cold]
    #[inline(never)]
    fn unfit_field(&self, name: Symbol, wanted: Typed, value: Value) -> Box<Fault> {
        if let Some(fault) = self.no_type(&wanted.types, wanted.plan()) {
            return fault;
        }
        let text = self.names.text(name);
        let said = wanted.plan().written.said(&self.names);
        let message = format!("`{text}` has to be {said}, got {}", value.described());
        let fault = self.unfit_fault(message, &wanted.types, wanted.plan(), text, value);
        Box::new(fault.about(Part::Assigned, value))
    }

    /// Reports a value that is not of the type that an instruction checks it for. The
    /// call that gave a wrong argument is where the program has got to then.
    #[cold]
    #[inline(never)]
    pub(super) fn unfit(&mut self, at: *const Op, floor: usize) -> Box<Fault> {
        let frame = self.frames.last_mut().expect("something is running");
        // SAFETY: something always follows an instruction that checks.
        frame.pc = unsafe { at.add(1) };
        let function = frame.function;
        let chunk = &function.chunk;
        let index = self.reached();
        let check = chunk.check_at(index).expect("the verifier checked");
        let plan = &chunk.types[check.plan as usize];
        if let Some(fault) = self.no_type(&function, plan) {
            return fault;
        }
        let (Op::Expect(register, _)
        | Op::ExpectType(register, _)
        | Op::ExpectAll(register, _)
        | Op::ReturnKind(register, _)
        | Op::ReturnType(register, _)) = chunk.code[index as usize]
        else {
            unreachable!("only these check a type")
        };
        let value = self.get(register);
        let said = plan.written.said(&self.names);
        let name = self.names.text(check.name).to_string();
        let name = if check.name == Symbol::ARGUMENT { String::new() } else { name };
        let (number, value, name_said) = match (check.subject, value) {
            (Subject::Argument(number), value) => (number, value, format!("`{name}`")),
            (Subject::Rest(first), Value::List(items)) => {
                let is_wrong = |found: &(usize, Value)| !fits(&function, plan, found.1);
                let each = (0..items.len()).filter_map(|at| Some((at, items.get(at)?)));
                let found = each.into_iter().find(is_wrong);
                let (index, item) = found.expect("one of them is wrong");
                (first + index as u16, item, format!("each of `{name}`"))
            }
            (Subject::Default(_), value) => {
                let got = value.described();
                let message = format!("`{name}` has to be {said}, but its default is {got}");
                return Box::new(self.unfit_fault(message, &function, plan, &name, value));
            }
            (subject, value) => {
                let own = self.own_name(&function);
                let called = own.as_ref().map(|name| format!("`{name}`"));
                let called = called.unwrap_or_else(|| "this function".into());
                let yields = function.chunk.nature == Nature::Generator;
                let verb = if yields { "yield" } else { "give back" };
                let got = match subject {
                    Subject::End if yields => "got null".into(),
                    Subject::End => "but gives nothing back".into(),
                    _ => format!("got {}", value.described()),
                };
                let message = format!("{called} has to {verb} {said}, {got}");
                let own = own.unwrap_or_default();
                return Box::new(self.unfit_fault(message, &function, plan, &own, value));
            }
        };

        // Whoever called it is at fault, and not the function.
        self.frames.pop();
        let is_callback = self.frames.len() == floor && self.callbacks > 0;
        let called = match self.frames.is_empty() {
            true => self.own_name(&function).unwrap_or_else(|| "the function".into()),
            false => self.call_name(),
        };
        let called = match is_callback {
            true => format!("the function given to `{called}`"),
            false => format!("`{called}`"),
        };
        let got = value.described();
        let name_shown = if name.is_empty() { "its argument".into() } else { name_said };
        let message = format!("{called} expects {name_shown} to be {said}, got {got}");
        let mut fault = self.unfit_fault(message, &function, plan, &name, value);
        fault.position = self.position();
        // What a function written in Rust gives to the program is nowhere in it.
        if !is_callback {
            fault = fault.about(Part::Argument(number.into()), value);
        }
        Box::new(fault)
    }

    /// Adds to a fault where the type is written, and what would make the value fit.
    fn unfit_fault(
        &self,
        message: String,
        function: &Function,
        plan: &TypePlan,
        name: &str,
        value: Value,
    ) -> Fault {
        let mut fault = Fault::new(Kind::Type, message);
        let wants = |name: Symbol| plan.written.names.iter().any(|known| known.symbol == name);
        let wants_class = |class: &str| {
            plan.written.names.iter().any(|known| self.names.text(known.symbol) == class)
        };
        fault.help = match value {
            Value::String(text) if wants(Symbol::NUMBER) && text.trim().parse::<f64>().is_ok() => {
                Some(format!("`toNumber()` makes a number of {}", display::brief(value)))
            }
            Value::Integer(_) | Value::Decimal(_) if wants(Symbol::STRING) => {
                Some("`toString()` makes a string of it".into())
            }
            Value::Class(class) if !class.is_enum() && wants_class(&class.body.name) => {
                Some(format!("`new {}()` makes one", class.body.name))
            }
            _ => None,
        };
        if matches!(value, Value::Null) && plan.written.names.len() == 1 && fault.help.is_none() {
            let written = self.names.text(plan.written.names[0].symbol);
            fault.help = Some(format!("if it can be null, write `{written}?` as its type"));
        }
        // What has no name is shown without this.
        let place = self.type_place(function, plan.written.span).filter(|_| !name.is_empty());
        fault.origin = place.map(|position| self.typed_at(name, position));
        fault
    }

    /// Shows where the type of something is.
    pub(super) fn typed_at(&self, name: &str, position: Position) -> Origin {
        let label = Label { position, what: String::new(), value: String::new() };
        Origin { name: name.into(), what: "is declared", label }
    }

    fn type_place(&self, function: &Function, span: Span) -> Option<Position> {
        function.chunk.source.map(|source| Position { source, span })
    }

    /// What a name in a type of a function stands for.
    pub(crate) fn type_named(&self, function: &Function, plan: &TypePlan, name: Symbol) -> Outcome {
        if let Some(fault) = self.no_type(function, plan) {
            return Err(fault);
        }
        Ok(match plan.classes.iter().find(|known| known.0 == name) {
            Some(known) => stands_for(function, known.1),
            // One of the library's, which are kinds of their own.
            None => self.builtins.get(&name).copied().unwrap_or(Value::Null),
        })
    }

    /// Reports a name in a type that does not stand for one.
    fn no_type(&self, function: &Function, plan: &TypePlan) -> Option<Box<Fault>> {
        for (name, wanted) in &plan.classes {
            let found = stands_for(function, *wanted);
            if matches!(found, Value::Class(_) | Value::Trait(_) | Value::Maker(_)) {
                continue;
            }
            let text = self.names.text(*name);
            let mut fault = if found.is_unset() {
                Fault::new(Kind::Name, format!("`{text}` is used before it is declared"))
                    .with_help("a type has to be there by the time the function is called")
            } else {
                let got = found.described();
                Fault::new(Kind::Type, format!("`{text}` is {got}, so it can't be a type"))
                    .with_help("a type is a class, a trait, an interface or an enum")
            };
            let place = plan.written.names.iter().find(|written| written.symbol == *name)?;
            fault.position = self.type_place(function, place.span);
            return Some(Box::new(fault));
        }
        None
    }

    /// What a function is called where it is declared.
    fn own_name(&self, function: &Gc<Function>) -> Option<String> {
        let name = function.chunk.name?;
        let text = self.names.text(name);
        Some(match function.home.get().filter(|_| function.chunk.is_method) {
            Some(class) => {
                let table = [&class.members, &class.statics].map(|table| table.get(&name));
                let is_read = table.iter().flatten().any(|m| matches!(m, Member::Accessor { .. }));
                let brackets = if is_read { "" } else { "()" };
                match name {
                    Symbol::CONSTRUCTOR => format!("{}()", class.body.name),
                    _ => format!("{}.{text}{brackets}", class.body.name),
                }
            }
            None => format!("{text}()"),
        })
    }
}

/// A type and the function that names it.
type Named<'a> = (&'a Function, &'a TypePlan);

impl Making {
    /// Whether everything that is of one type is of another, too. It is not known while a
    /// class that they name is still to be declared.
    fn is_within(&self, narrow: Named, wide: Named) -> Option<bool> {
        if !wide.1.kinds.has(narrow.1.kinds) {
            return Some(false);
        }
        let mut is_known = true;
        for (name, wanted) in &narrow.1.classes {
            let found = stands_for(narrow.0, *wanted);
            let mut fits = false;
            for (other, wanted) in &wide.1.classes {
                fits |= match (found, stands_for(wide.0, *wanted)) {
                    (Value::Class(class), Value::Class(other)) => class.kinds.contains(&other.body),
                    (Value::Class(class), Value::Trait(body)) => class.kinds.contains(&body),
                    (Value::Trait(body), Value::Trait(other)) if body == other => true,
                    (Value::Maker(class), Value::Maker(other)) if class == other => true,
                    // The class that is being made has no value yet.
                    (Value::Unset, Value::Class(other)) if *name == self.name.symbol => {
                        self.kinds.contains(&other.body)
                    }
                    (Value::Unset, Value::Trait(body)) if *name == self.name.symbol => {
                        self.kinds.contains(&body)
                    }
                    (Value::Unset, Value::Unset) if name == other => true,
                    (Value::Class(_), _) => false,
                    _ => {
                        is_known = false;
                        false
                    }
                };
            }
            if !fits && (is_known || wide.1.classes.is_empty()) {
                return Some(false);
            }
        }
        is_known.then_some(true)
    }

    /// What to say of a member with a type that cannot take the place of the one that
    /// is there, and where that type is.
    pub(super) fn changed_type(
        &self,
        machine: &Machine,
        declared: &Declared,
        known: &Member,
        body: Gc<Body>,
        by: By,
        text: &str,
    ) -> Option<(String, Span)> {
        let owner = &by.body.name;
        match (known, declared.what) {
            (Member::Method { function, .. }, What::Method(own) | What::Required(own)) => {
                self.changed_types(machine, own, *function, owner, &format!("{text}()"))
            }
            (Member::Accessor { get: Some((function, _)), .. }, What::Get(own)) => {
                self.changed_types(machine, own, *function, owner, text)
            }
            (
                Member::Field { wanted: Some(other), readonly, .. }
                | Member::Static { wanted: Some(other), readonly, .. },
                What::Field(_),
            ) => {
                let own = Typed { types: body.types?, plan: declared.wanted? };
                let (one, two) = ((&*own.types, own.plan()), (&*other.types, other.plan()));
                // What nobody can assign to can be of a smaller type.
                let is_constant = *readonly && declared.readonly;
                let is_fine = self.is_within(one, two) != Some(false)
                    && (is_constant || self.is_within(two, one) != Some(false));
                if is_fine {
                    return None;
                }
                let is = own.plan().written.said(&machine.names);
                let was = other.plan().written.said(&machine.names);
                let message = format!("`{text}` is {was} on `{owner}`, so it can't be {is} here");
                Some((message, own.plan().written.span))
            }
            _ => None,
        }
    }

    /// The same for a method. It may take more than the other one and give back less.
    pub(super) fn changed_types(
        &self,
        machine: &Machine,
        own: Gc<Function>,
        other: Gc<Function>,
        owner: &str,
        text: &str,
    ) -> Option<(String, Span)> {
        for (_, check) in &other.chunk.checks {
            let Subject::Argument(_) = check.subject else { continue };
            let mut same = own.chunk.checks.iter().map(|known| known.1);
            let Some(mine) = same.find(|known| known.subject == check.subject) else { continue };
            let (takes, promised) =
                (&own.chunk.types[mine.plan as usize], &other.chunk.types[check.plan as usize]);
            if self.is_within((&other, promised), (&own, takes)) == Some(false) {
                let name = machine.names.text(mine.name);
                let is = takes.written.said(&machine.names);
                let was = promised.written.said(&machine.names);
                let message = format!(
                    "`{name}` has to be {is} here, but `{owner}` promises that `{text}` takes \
                     {was}"
                );
                return Some((message, takes.written.span));
            }
        }
        if own.chunk.nature != other.chunk.nature {
            return None;
        }
        let gives = own.chunk.gives.map(|plan| &own.chunk.types[plan as usize])?;
        let promised = other.chunk.gives.map(|plan| &other.chunk.types[plan as usize])?;
        if self.is_within((&own, gives), (&other, promised)) != Some(false) {
            return None;
        }
        let is = gives.written.said(&machine.names);
        let was = promised.written.said(&machine.names);
        let message = format!("`{text}` gives back {is} here, but `{owner}` promises {was}");
        Some((message, gives.written.span))
    }

    /// Checks the first value of a field whose type is that of the class above.
    pub(super) fn check_first(
        &self,
        machine: &Machine,
        declared: &Declared,
        value: Value,
        used_as: Option<Name>,
    ) -> Outcome<()> {
        let Some(Member::Field { wanted: Some(wanted), .. }) = self.members.get(&declared.name)
        else {
            return Ok(());
        };
        if wanted.plan().kinds.has(Kinds::of(&value)) {
            return Ok(());
        }
        let text = machine.names.text(declared.name);
        let said = wanted.plan().written.said(&machine.names);
        let message = format!("`{text}` has to be {said}, but it begins as {}", value.described());
        let fault = machine.unfit_fault(message, &wanted.types, wanted.plan(), text, value);
        Err(placed(fault, self.source, used_as.map_or(declared.span, |name| name.span)))
    }
}
