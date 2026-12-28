//! Whether values are of the types that a program asks for, and what to say if not.

use super::Machine;
use super::class::{Making, placed};
use crate::bytecode::{Chunk, Field, Nature, Op, Reg, Shape, Subject, TypePlan, Wanted};
use crate::class::{Body, By, Declared, Member, Site, Typed, What};
use crate::compiler::{Around, plan_of};
use crate::display;
use crate::fault::{Fault, Kind, Label, Origin, Part};
use crate::map::Key;
use crate::names::Symbol;
use crate::ops;
use crate::source::{Position, Span};
use crate::tree::{Name, Sort};
use crate::value::{Function, Gc, Globals, Instance, Kinds, Map, Outcome, Value};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

/// Where a type finds what its names stand for: in the function that it belongs to, and in
/// the registers of the call that is on now, if it is a type of a variable there.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub function: &'a Function,
    pub here: &'a [Value],
}

impl<'a> Place<'a> {
    /// For the types that others see, which name nothing inside of the function.
    #[inline(always)]
    pub fn of(function: &'a Function) -> Place<'a> {
        Place { function, here: &[] }
    }

    /// What a name in a type stands for now.
    #[inline(always)]
    pub fn stands_for(self, wanted: Wanted) -> Value {
        match wanted {
            // SAFETY: the compiler gave the name its place.
            Wanted::Global(place) => self.function.globals.get(place),
            Wanted::Upvalue(index) => self.function.cells[index as usize].get(),
            Wanted::Cell(register) => match self.here.get(register as usize) {
                Some(Value::Cell(cell)) => cell.get(),
                _ => Value::Unset,
            },
            Wanted::Known(value) => value,
        }
    }
}

/// The type that a name stands for, if a program has made it with `type`.
fn named_type<'a>(value: Value) -> Option<(Gc<Body>, Place<'a>, &'a TypePlan)> {
    let Value::Trait(body) = value else { return None };
    if body.sort != Sort::Type {
        return None;
    }
    // SAFETY: what the program reached a moment ago stays while a type is checked, as
    // nothing is made or run in the meantime.
    let function = unsafe { body.types.expect("a type has one").kept() };
    Some((body, Place::of(function), &function.chunk.types[0]))
}

/// Whether a value is of a type that a function names. Only what the kind of the value
/// does not say is looked at.
#[inline(never)]
fn is_fit(place: Place, plan: &TypePlan, value: Value) -> bool {
    let mut is_open = !plan.shapes.is_empty();
    for &(_, wanted) in &plan.classes {
        let known = place.stands_for(wanted);
        let is_it = match (value, known) {
            (Value::Instance(instance), Value::Class(class)) => {
                let is_it = instance.class.kinds.contains(&class.body);
                // A class of a file is what nearly every type names.
                if let (true, Wanted::Global(at)) = (is_it, wanted) {
                    plan.met.class.set(Some(instance.class));
                    plan.met.known.set(Some(class));
                    plan.met.place.set(at);
                }
                is_it
            }
            (_, Value::Trait(body)) if body.sort == Sort::Type => {
                is_open = true;
                false
            }
            (Value::Instance(instance), Value::Trait(body)) => instance.class.kinds.contains(&body),
            (Value::Object(object), Value::Maker(class)) => class == object.class,
            // One of a module of the library's.
            (_, Value::Maker(class)) => class.makes(&value),
            _ => false,
        };
        if is_it {
            return true;
        }
    }
    is_open && Look::default().holds(place, plan, value)
}

/// The same for any value.
#[inline(always)]
pub(super) fn fits(place: Place, plan: &TypePlan, value: Value) -> bool {
    if let Value::Instance(instance) = value
        && plan.met.class.get() == Some(instance.class)
        && let Value::Class(known) = place.function.globals.get(plan.met.place.get())
        && plan.met.known.get() == Some(known)
    {
        return true;
    }
    plan.kinds.has(Kinds::of(&value)) || is_fit(place, plan, value)
}

/// A shape that a value has if all that is in it is of the right types.
type Way<'a> = (Place<'a>, &'a Shape);

/// What there is left to look at.
type Waiting<'a> = Vec<(Place<'a>, &'a TypePlan, Value)>;

/// What in a value would have to be of which types for it to fit a type. It fits already
/// if there is no answer, and never does if there are no ways.
fn ways<'a>(place: Place<'a>, plan: &'a TypePlan, value: Value) -> Option<Vec<Way<'a>>> {
    let kind = Kinds::of(&value);
    let mut ways = Vec::new();
    // The types of the program that are named, each of which is opened once.
    let mut named: Vec<Gc<Body>> = Vec::new();
    let mut opened = 0;
    let (mut place, mut plan) = (place, plan);
    loop {
        if plan.kinds.has(kind) {
            return None;
        }
        for &(_, wanted) in &plan.classes {
            let is_it = match (value, place.stands_for(wanted)) {
                (_, Value::Trait(body)) if body.sort == Sort::Type => {
                    if !named.contains(&body) {
                        named.push(body);
                    }
                    false
                }
                (Value::Instance(instance), Value::Class(class)) => {
                    instance.class.kinds.contains(&class.body)
                }
                (Value::Instance(instance), Value::Trait(body)) => {
                    instance.class.kinds.contains(&body)
                }
                (Value::Object(object), Value::Maker(class)) => class == object.class,
                // One of a module of the library's.
                (_, Value::Maker(class)) => class.makes(&value),
                _ => false,
            };
            if is_it {
                return None;
            }
        }
        for shape in &plan.shapes {
            match shape {
                Shape::Exact(known) if ops::same(*known, value) => return None,
                Shape::Exact(_) => {}
                shape if shape.kinds().has(kind) => ways.push((place, shape)),
                _ => {}
            }
        }
        let Some(body) = named.get(opened) else { return Some(ways) };
        opened += 1;
        (_, place, plan) = named_type(Value::Trait(*body)).expect("only these are noted");
    }
}

/// How many lists, sets and maps are looked into before it is worth remembering which.
const FEW: usize = 64;

/// How far unions of types with parts are followed inside of each other. What is deeper is
/// taken to be right, as this uses the native stack.
const MOST_NESTED: usize = 400;

/// A shape, whose type it is a part of, and a value.
type Pair = (*const Shape, *const Function, usize);

/// A look at whether a value and all in it is of a type. A value can be in itself, and a
/// type as well, so what is being looked at is taken to be right until something is not.
#[derive(Default)]
struct Look {
    count: usize,
    depth: usize,
    /// What has been looked at, or is, in the order that it was begun.
    begun: Vec<Pair>,
    is_begun: HashSet<Pair>,
    failed: HashSet<Pair>,
}

impl Look {
    fn holds(&mut self, place: Place, plan: &TypePlan, value: Value) -> bool {
        self.all_hold(vec![(place, plan, value)])
    }

    fn all_hold<'a>(&mut self, mut waiting: Waiting<'a>) -> bool {
        while let Some((place, plan, value)) = waiting.pop() {
            let Some(ways) = ways(place, plan, value) else { continue };
            let is_right = match ways[..] {
                [] => false,
                [way] => self.open(way, value, &mut waiting),
                _ => ways.iter().any(|way| self.holds_by(*way, value)),
            };
            if !is_right {
                return false;
            }
        }
        true
    }

    /// Whether a value has one of the shapes that it could have.
    fn holds_by(&mut self, way: Way, value: Value) -> bool {
        if self.depth >= MOST_NESTED {
            return true;
        }
        let begun = self.begun.len();
        let mut waiting = Vec::new();
        self.depth += 1;
        let holds = self.open(way, value, &mut waiting) && self.all_hold(waiting);
        self.depth -= 1;
        if !holds {
            // What was right may only have been so because this was taken to be.
            for pair in self.begun.drain(begun..) {
                self.is_begun.remove(&pair);
            }
            if self.count > FEW {
                self.failed.insert(pair(way, value));
            }
        }
        holds
    }

    /// Puts what is in a value with what is waiting, unless that can be told at once.
    fn open<'a>(&mut self, way: Way<'a>, value: Value, waiting: &mut Waiting<'a>) -> bool {
        self.count += 1;
        if self.count > FEW {
            let pair = pair(way, value);
            if self.failed.contains(&pair) {
                return false;
            }
            if !self.is_begun.insert(pair) {
                return true;
            }
            self.begun.push(pair);
        }
        let (place, shape) = way;
        let mut check = |plan: &'a TypePlan, value: Value| {
            if plan.kinds.has(Kinds::of(&value)) {
                return true;
            }
            if matches!(value, Value::List(_) | Value::Map(_) | Value::Set(_)) {
                waiting.push((place, plan, value));
                return true;
            }
            ways(place, plan, value).is_none()
        };
        match (shape, value) {
            (Shape::List(inner), Value::List(items)) => {
                (0..items.len()).all(|at| items.get(at).is_none_or(|item| check(inner, item)))
            }
            (Shape::Set(inner), Value::Set(items)) => {
                pairs(items).all(|(key, _)| check(inner, key))
            }
            (Shape::Map(both), Value::Map(map)) => {
                pairs(map).all(|(key, value)| check(&both[0], key) && check(&both[1], value))
            }
            (Shape::Fields(fields), Value::Map(map)) => {
                fields.iter().all(|field| check(&field.wanted, in_field(map, field)))
            }
            _ => unreachable!("only shapes of the kind of the value are ways"),
        }
    }
}

fn pair((place, shape): Way, value: Value) -> Pair {
    let address = match value {
        Value::List(list) => list.address(),
        Value::Map(map) | Value::Set(map) => map.address(),
        _ => unreachable!("nothing else has something in it"),
    };
    (shape, place.function, address)
}

/// Every pair of a map.
fn pairs(map: Gc<Map>) -> impl Iterator<Item = (Value, Value)> {
    let mut place = 0;
    std::iter::from_fn(move || map.next(&mut place))
}

/// What a map has for a key that a type names.
fn in_field(map: Gc<Map>, field: &Field) -> Value {
    let key = Key::new(field.key).expect("a string is one");
    map.get(key).unwrap_or(Value::Null)
}

/// What in a value is not of its type, and how to get there from the value.
struct Misfit<'a> {
    path: String,
    place: Place<'a>,
    plan: &'a TypePlan,
    value: Value,
    what: Wrong,
}

/// What is wrong at the end of the way there.
enum Wrong {
    /// The value itself.
    Itself,
    /// It has no such key.
    Missing(Symbol),
    /// The value is a key of the map that the path leads to.
    Key,
    /// It is in the set that the path leads to.
    Item,
}

/// How many steps into a value a report goes.
const MOST_STEPS: usize = 8;

/// Finds what is wrong in a value that does not fit.
fn misfit<'a>(place: Place<'a>, plan: &'a TypePlan, value: Value) -> Misfit<'a> {
    let mut found = Misfit { path: String::new(), place, plan, value, what: Wrong::Itself };
    for _ in 0..MOST_STEPS {
        let Some(ways) = ways(found.place, found.plan, found.value) else { break };
        // Of several maps it can only be meant to be the one whose exact values it has.
        let is_meant = |way: &&Way| {
            let (Shape::Fields(fields), Value::Map(map)) = (way.1, found.value) else {
                return false;
            };
            let is_exact = |field: &&Field| {
                let shapes = &field.wanted.shapes;
                !shapes.is_empty() && shapes.iter().all(|shape| matches!(shape, Shape::Exact(_)))
            };
            let mut exact = fields.iter().filter(is_exact).peekable();
            exact.peek().is_some()
                && exact.all(|field| fits(way.0, &field.wanted, in_field(map, field)))
        };
        let way = match ways[..] {
            [way] => way,
            _ => {
                let mut meant = ways.iter().filter(is_meant);
                match (meant.next(), meant.next()) {
                    (Some(way), None) => *way,
                    _ => break,
                }
            }
        };
        let place = way.0;
        let is_wrong = |plan: &TypePlan, value: Value| !fits(place, plan, value);
        let next = match (way.1, found.value) {
            (Shape::List(inner), Value::List(items)) => (0..items.len())
                .filter_map(|at| Some((at, items.get(at)?)))
                .find(|(_, item)| is_wrong(inner, *item))
                .map(|(at, item)| (format!("[{at}]"), inner, item, Wrong::Itself)),
            (Shape::Set(inner), Value::Set(items)) => pairs(items)
                .find(|(item, _)| is_wrong(inner, *item))
                .map(|(item, _)| (String::new(), inner, item, Wrong::Item)),
            (Shape::Map(both), Value::Map(map)) => pairs(map).find_map(|(key, value)| {
                if is_wrong(&both[0], key) {
                    return Some((String::new(), &both[0], key, Wrong::Key));
                }
                is_wrong(&both[1], value).then(|| (step(key), &both[1], value, Wrong::Itself))
            }),
            (Shape::Fields(fields), Value::Map(map)) => {
                let wrong = |field: &&Field| is_wrong(&field.wanted, in_field(map, field));
                fields.iter().find(wrong).map(|field| {
                    let key = Key::new(field.key).expect("a string is one");
                    match map.get(key) {
                        Some(value) => (step(field.key), &field.wanted, value, Wrong::Itself),
                        None => {
                            (String::new(), &field.wanted, Value::Null, Wrong::Missing(field.name))
                        }
                    }
                })
            }
            _ => None,
        };
        let Some((step, plan, value, what)) = next else { break };
        found.path += &step;
        found = Misfit { place, plan, value, what, ..found };
        if !matches!(found.what, Wrong::Itself) {
            break;
        }
    }
    found
}

/// How a program gets to what a map has for a key.
fn step(key: Value) -> String {
    match key {
        Value::String(text) if display::is_name(&text) => format!(".{}", &**text),
        _ => format!("[{}]", display::brief(key)),
    }
}

/// A value in a sentence, which says more if there are values of its kind that fit.
fn told(place: Place, plan: &TypePlan, value: Value) -> String {
    let mut waiting = vec![(place, plan)];
    let mut named = Vec::new();
    while let Some((place, plan)) = waiting.pop() {
        let is_close = |shape: &Shape| matches!(shape, Shape::Exact(known) if Kinds::of(known) == Kinds::of(&value));
        if plan.shapes.iter().any(is_close) {
            return display::brief(value);
        }
        for (_, wanted) in &plan.classes {
            if let Some((body, place, plan)) = named_type(place.stands_for(*wanted))
                && !named.contains(&body)
            {
                named.push(body);
                waiting.push((place, plan));
            }
        }
    }
    value.described()
}

impl Machine {
    /// Checks what something outside of the program is about to put in a variable of a file.
    pub(super) fn check_variable(
        &mut self,
        globals: Gc<Globals>,
        at: u32,
        value: Value,
    ) -> Outcome<()> {
        /// The top of a file, where the names in the type of a variable there are found.
        struct Top<'m>(&'m mut Machine, Gc<Globals>);
        impl Around for Top<'_> {
            fn text(&mut self, text: Symbol) -> Value {
                self.0.strings.get(text, &self.0.names, &mut self.0.heap)
            }

            fn find(&mut self, name: Name) -> Option<Wanted> {
                match self.1.find(name.symbol) {
                    Some(place) => Some(Wanted::Global(place)),
                    None => self.0.builtins.get(&name.symbol).copied().map(Wanted::Known),
                }
            }
        }
        let Some(written) = globals.wanted(at) else { return Ok(()) };
        let plan = plan_of(&written.wanted, &mut Top(self, globals));
        // The type has to be in a function to be looked at.
        let chunk = Rc::new(Chunk { source: Some(written.source), ..Chunk::default() });
        let (cells, home) = (Box::default(), Cell::default());
        let function = Function { chunk, cells, globals, home, receiver: Value::Null };
        let place = Place::of(&function);
        if fits(place, &plan, value) {
            return Ok(());
        }
        Err(self.unfit_assigned(globals.name(at), place, &plan, value))
    }

    /// Whether every item of a list that was just made is of a type.
    #[inline(never)]
    pub(super) fn are_fit(&self, list: Reg, plan: u32) -> bool {
        let function = self.frames[self.frames.len() - 1].function;
        let plan = &function.chunk.types[plan as usize];
        let Value::List(items) = self.get(list) else { unreachable!("`...rest` is a list") };
        (0..items.len())
            .filter_map(|at| items.get(at))
            .all(|item| fits(Place::of(&function), plan, item))
    }

    /// Whether a value is of a type that the program has made, if it is one.
    pub(super) fn is_named(&self, value: Value, wanted: Value) -> Outcome<Option<bool>> {
        let Some((_, place, plan)) = named_type(wanted) else { return Ok(None) };
        let holds = fits(place, plan, value);
        match self.no_type(place, plan).filter(|_| !holds) {
            Some(fault) => Err(fault),
            None => Ok(Some(holds)),
        }
    }

    /// Whether a register has a value of a type that names something in another.
    #[inline(never)]
    pub(super) fn fits_here(&self, register: Reg, plan: u32) -> bool {
        let frame = &self.frames[self.frames.len() - 1];
        let place = Place { function: &frame.function, here: &self.stack[frame.base..] };
        fits(place, &frame.function.chunk.types[plan as usize], self.get(register))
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
        let is_fit = fits(Place::of(&wanted.types), wanted.plan(), value);
        if is_fit {
            instance.set(&mut self.heap, place, value);
        }
        is_fit
    }

    /// Checks what is about to be put in a field that has a type.
    #[inline(always)]
    pub(super) fn check_field(&self, name: Symbol, wanted: Typed, value: Value) -> Outcome<()> {
        if fits(Place::of(&wanted.types), wanted.plan(), value) {
            return Ok(());
        }
        Err(self.unfit_field(name, wanted, value))
    }

    #[cold]
    #[inline(never)]
    fn unfit_field(&self, name: Symbol, wanted: Typed, value: Value) -> Box<Fault> {
        self.unfit_assigned(name, Place::of(&wanted.types), wanted.plan(), value)
    }

    /// Reports what is about to be put in a variable or a field, and is not of its type.
    #[cold]
    #[inline(never)]
    pub(super) fn unfit_assigned(
        &self,
        name: Symbol,
        place: Place,
        plan: &TypePlan,
        value: Value,
    ) -> Box<Fault> {
        if let Some(fault) = self.no_type(place, plan) {
            return fault;
        }
        let text = if name == Symbol::ARGUMENT { "" } else { self.names.text(name) };
        let shown = match text {
            "" => "what is taken apart".into(),
            _ => format!("`{text}`"),
        };
        let said = plan.written.said(&self.names);
        let message = format!("{shown} has to be {said}, {}", self.wrong(place, plan, text, value));
        let fault = self.unfit_fault(message, place, plan, text, value);
        Box::new(fault.about(Part::Assigned, value))
    }

    /// What is wrong with a value that does not fit, for the end of a sentence.
    fn wrong(&self, place: Place, plan: &TypePlan, name: &str, value: Value) -> String {
        let found = misfit(place, plan, value);
        let at = match (name, &*found.path) {
            ("", "") => "it".into(),
            ("", path) => format!("`{path}` of it"),
            (name, path) => format!("`{name}{path}`"),
        };
        match found.what {
            Wrong::Missing(key) => format!("but {at} has no `{}`", self.names.text(key)),
            Wrong::Key => format!("but {at} has the key {}", display::brief(found.value)),
            Wrong::Item => format!("but {at} has {} in it", display::brief(found.value)),
            Wrong::Itself if found.path.is_empty() => format!("got {}", told(place, plan, value)),
            Wrong::Itself => {
                let said = found.plan.written.said(&self.names);
                let told = told(found.place, found.plan, found.value);
                format!("but {at} is {told}, not {said}")
            }
        }
    }

    /// Reports a value that is not of the type that an instruction checks it for. The
    /// call that gave a wrong argument is where the program has got to then.
    #[cold]
    #[inline(never)]
    pub(super) fn unfit(&mut self, at: *const Op) -> Box<Fault> {
        let frame = self.frames.last_mut().expect("something is running");
        // SAFETY: something always follows an instruction that checks.
        frame.pc = unsafe { at.add(1) };
        let (function, base) = (frame.function, frame.base);
        let chunk = &function.chunk;
        let index = self.reached();
        let check = chunk.check_at(index).expect("the verifier checked");
        let plan = &chunk.types[check.plan as usize];
        let here = &self.stack[base..];
        let place = Place { function: &function, here };
        if let Some(fault) = self.no_type(place, plan) {
            return fault;
        }
        let (Op::Expect(register, _)
        | Op::ExpectType(register, _)
        | Op::ExpectHere(register, _)
        | Op::ExpectAll(register, _)
        | Op::ReturnKind(register, _)
        | Op::ReturnType(register, _)) = chunk.code[index as usize]
        else {
            unreachable!("only these check a type")
        };
        let value = self.get(register);
        if check.subject == Subject::Variable {
            return self.unfit_assigned(check.name, place, plan, value);
        }
        let place = Place::of(&function);
        let said = plan.written.said(&self.names);
        let name = self.names.text(check.name).to_string();
        let name = if check.name == Symbol::ARGUMENT { String::new() } else { name };
        let number_is_rest = matches!(check.subject, Subject::Rest(_));
        let (number, value, name_said) = match (check.subject, value) {
            (Subject::Argument(number), value) => (number, value, format!("`{name}`")),
            (Subject::Rest(first), Value::List(items)) => {
                let is_wrong = |found: &(usize, Value)| !fits(place, plan, found.1);
                let each = (0..items.len()).filter_map(|at| Some((at, items.get(at)?)));
                let found = each.into_iter().find(is_wrong);
                let (index, item) = found.expect("one of them is wrong");
                (first + index as u16, item, format!("each of `{name}`"))
            }
            (Subject::Default(_), value) => {
                let got = value.described();
                let message = format!("`{name}` has to be {said}, but its default is {got}");
                return Box::new(self.unfit_fault(message, place, plan, &name, value));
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
                    _ => self.wrong(place, plan, "", value),
                };
                let message = format!("{called} has to {verb} {said}, {got}");
                let own = own.unwrap_or_default();
                return Box::new(self.unfit_fault(message, place, plan, &own, value));
            }
        };

        // Whoever called it is at fault, and not the function.
        self.frames.pop();
        let is_callback = self.frames.len() == self.floor && self.callbacks > 0;
        let called = match self.frames.is_empty() {
            true => self.own_name(&function).unwrap_or_else(|| "the function".into()),
            false => self.call_name(),
        };
        let called = match is_callback {
            true => format!("the function given to `{called}`"),
            false => format!("`{called}`"),
        };
        let wrong = self.wrong(place, plan, if number_is_rest { "" } else { &name }, value);
        let name_shown = if name.is_empty() { "its argument".into() } else { name_said };
        let message = format!("{called} expects {name_shown} to be {said}, {wrong}");
        let mut fault = self.unfit_fault(message, place, plan, &name, value);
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
        place: Place,
        plan: &TypePlan,
        name: &str,
        value: Value,
    ) -> Fault {
        let mut fault = Fault::new(Kind::Type, message);
        let wants = |name: Symbol| plan.written.names().any(|known| known.symbol == name);
        let wants_class =
            |class: &str| plan.written.names().any(|known| self.names.text(known.symbol) == class);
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
        if matches!(value, Value::Null) && plan.written.parts.len() == 1 && fault.help.is_none() {
            let written = plan.written.written(&self.names);
            fault.help = Some(format!("if it can be null, write `{written}?` as its type"));
        }
        if fault.help.is_none() {
            // What stands behind a name that the program has made.
            let found = misfit(place, plan, value);
            let is_missing = matches!(found.what, Wrong::Missing(_));
            let mut named = found.plan.classes.iter().filter(|_| !is_missing);
            fault.help = named.find_map(|(name, wanted)| {
                let (_, _, plan) = named_type(found.place.stands_for(*wanted))?;
                let text = self.names.text(*name);
                Some(format!("`{text}` is `{}`", plan.written.written(&self.names)))
            });
        }
        // What has no name is shown without this.
        let at = type_place(place.function, plan, plan.written.span);
        fault.origin =
            at.filter(|_| !name.is_empty()).map(|position| self.typed_at(name, position));
        fault
    }

    /// Shows where the type of something is.
    pub(super) fn typed_at(&self, name: &str, position: Position) -> Origin {
        let label = Label { position, what: String::new(), value: String::new() };
        Origin { name: name.into(), what: "is declared", label }
    }

    /// What a name in a type of a function stands for.
    pub(crate) fn type_named(&self, function: &Function, plan: &TypePlan, name: Symbol) -> Outcome {
        let place = Place::of(function);
        if let Some(fault) = self.no_type(place, plan) {
            return Err(fault);
        }
        Ok(match plan.classes.iter().find(|known| known.0 == name) {
            Some(known) => place.stands_for(known.1),
            // One of the library's, which are kinds of their own.
            None => self.builtins.get(&name).copied().unwrap_or(Value::Null),
        })
    }

    /// Reports a name in a type, or in one that it names, that does not stand for one.
    pub(super) fn no_type(&self, place: Place, plan: &TypePlan) -> Option<Box<Fault>> {
        let mut waiting = vec![(place, plan)];
        let mut named = HashSet::new();
        while let Some((place, plan)) = waiting.pop() {
            for (name, wanted) in &plan.classes {
                let found = place.stands_for(*wanted);
                if let Some((body, place, plan)) = named_type(found) {
                    if named.insert(body.address()) {
                        waiting.push((place, plan));
                    }
                    continue;
                }
                if matches!(found, Value::Class(_) | Value::Trait(_) | Value::Maker(_)) {
                    continue;
                }
                let text = self.names.text(*name);
                let mut fault = if found.is_unset() {
                    Fault::new(Kind::Name, format!("`{text}` is used before it is declared"))
                        .with_help("a type has to be there by the time a value is checked for it")
                } else {
                    let got = found.described();
                    Fault::new(Kind::Type, format!("`{text}` is {got}, so it can't be a type"))
                        .with_help("a type is a class, a trait, an interface, an enum or a `type`")
                };
                let mut written = plan.written.names();
                let span = written.find(|written| written.symbol == *name)?.span;
                fault.position = type_place(place.function, plan, span);
                return Some(Box::new(fault));
            }
            let parts = plan.shapes.iter().flat_map(Shape::parts);
            waiting.extend(parts.map(|part| (place, part)));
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

/// Where some of a type is written.
fn type_place(function: &Function, plan: &TypePlan, span: Span) -> Option<Position> {
    let source = plan.elsewhere.or(function.chunk.source);
    source.map(|source| Position { source, span })
}

/// Whether what is of a type depends on more than its kind and its class.
fn is_open((function, plan): Named) -> bool {
    let place = Place::of(function);
    let is_named = |wanted: &(Symbol, Wanted)| named_type(place.stands_for(wanted.1)).is_some();
    !plan.shapes.is_empty() || plan.classes.iter().any(is_named)
}

/// A type and the function that names it.
type Named<'a> = (&'a Function, &'a TypePlan);

impl Making {
    /// Whether everything that is of one type is of another, too. It is not known while a
    /// class that they name is still to be declared, and with most types that have parts.
    fn is_within(&self, narrow: Named, wide: Named) -> Option<bool> {
        if wide.1.kinds == Kinds::ALL {
            return Some(true);
        }
        if is_open(wide) {
            return None;
        }
        if !wide.1.kinds.has(narrow.1.kinds)
            || narrow.1.shapes.iter().any(|shape| !wide.1.kinds.has(shape.kinds()))
        {
            return Some(false);
        }
        if is_open(narrow) {
            return None;
        }
        let mut is_known = true;
        for (name, wanted) in &narrow.1.classes {
            let found = Place::of(narrow.0).stands_for(*wanted);
            let mut fits = false;
            for (other, wanted) in &wide.1.classes {
                fits |= match (found, Place::of(wide.0).stands_for(*wanted)) {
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
        let (place, plan) = (Place::of(&wanted.types), wanted.plan());
        if fits(place, plan, value) || machine.no_type(place, plan).is_some() {
            return Ok(());
        }
        let text = machine.names.text(declared.name);
        let said = wanted.plan().written.said(&machine.names);
        let message = format!("`{text}` has to be {said}, but it begins as {}", value.described());
        let fault = machine.unfit_fault(message, place, plan, text, value);
        Err(placed(fault, self.source, used_as.map_or(declared.span, |name| name.span)))
    }
}
