//! `ghost:reflect`: what functions and classes say about themselves.

use super::{Args, Functions};
use crate::bytecode::{Nature, Shape, TypePlan};
use crate::class::{Body, Declared, What};
use crate::fault::Fault;
use crate::machine::Machine;
use crate::names::Symbol;
use crate::tree::{Sort, TypePart};
use crate::value::{Arity, Function, Gc, Key, Kinds, Map, Outcome, Value};

pub(super) const METHODS: Functions = &[
    ("members", "reflect.members()", Arity(1, 1), members),
    ("parameters", "reflect.parameters()", Arity(1, 1), parameters),
    ("result", "reflect.result()", Arity(1, 1), result),
    ("type", "reflect.type()", Arity(1, 1), named_type),
];

fn refuse(args: Args, wanted: &str, value: Value) -> Box<Fault> {
    match value {
        // The type alone does not say what is wrong with it.
        Value::Native(_) => args.refuse_for(0, wanted, "one that is part of Ghost", value),
        _ => args.refuse(0, wanted, value),
    }
}

/// `reflect.parameters(what)`: what a function takes, or `new` with a class.
fn parameters(machine: &mut Machine, args: Args) -> Outcome {
    match machine.argument(args, 0) {
        Value::Function(function) => machine.parameters_of(function),
        Value::Class(class) => match class.constructor {
            Some(constructor) => machine.parameters_of(constructor),
            None => Ok(machine.heap.list(Vec::new())),
        },
        other => Err(refuse(args, "a class or a function of the program", other)),
    }
}

/// `reflect.result(function)`: what a function gives back.
fn result(machine: &mut Machine, args: Args) -> Outcome {
    let Value::Function(function) = machine.argument(args, 0) else {
        let other = machine.argument(args, 0);
        return Err(refuse(args, "a function of the program", other));
    };
    let entry = machine.heap.add(Map::default());
    machine.put_type(entry, function.chunk.gives.map(|plan| (function, plan)))?;
    Ok(Value::Map(entry))
}

/// `reflect.type(what)`: what a type stands for that the program has made.
fn named_type(machine: &mut Machine, args: Args) -> Outcome {
    let found = machine.argument(args, 0);
    let types = match found {
        Value::Trait(body) if body.sort == Sort::Type => body.types,
        _ => None,
    };
    let Some(types) = types else { return Err(args.refuse(0, "a type of the program", found)) };
    let entry = machine.heap.add(Map::default());
    machine.put_type(entry, Some((types, 0)))?;
    Ok(Value::Map(entry))
}

/// `reflect.members(what)`: what a class and everything it is built on declare, or a
/// trait, an interface or an enum.
fn members(machine: &mut Machine, args: Args) -> Outcome {
    let bodies = match machine.argument(args, 0) {
        Value::Class(class) => {
            let mut line = vec![class];
            while let Some(parent) = line[line.len() - 1].parent {
                line.push(parent);
            }
            let mut bodies: Vec<Gc<Body>> = Vec::new();
            for class in line.into_iter().rev() {
                // What a class is built on comes after itself.
                for body in class.kinds.iter().rev() {
                    if !bodies.contains(body) {
                        bodies.push(*body);
                    }
                }
            }
            bodies
        }
        Value::Trait(body) if body.sort != Sort::Type => vec![body],
        other => {
            return Err(args.refuse(0, "a class, a trait, an interface or an enum", other));
        }
    };

    // The last to declare something decides what it is, in the place of the first.
    let mut found: Vec<(Gc<Body>, &Declared)> = Vec::new();
    for body in &bodies {
        for declared in &body.members {
            if declared.name == Symbol::CONSTRUCTOR {
                continue;
            }
            let same = found.iter().position(|(_, known)| {
                known.name == declared.name
                    && known.is_static == declared.is_static
                    && !matches!((known.what, declared.what), (What::Get(_), What::Set(_)))
                    && !matches!((known.what, declared.what), (What::Set(_), What::Get(_)))
            });
            match (same, declared.what) {
                (None, _) => found.push((*body, declared)),
                // Neither says anything about one that is there.
                (Some(_), What::Required(_) | What::Assigned) => {}
                (Some(place), _) => found[place] = (*body, declared),
            }
        }
    }
    let mut entries = Vec::with_capacity(found.len());
    for (index, (body, declared)) in found.iter().enumerate() {
        let half = |other: &&(Gc<Body>, &Declared)| {
            other.1.name == declared.name && other.1.is_static == declared.is_static
        };
        let others = || found.iter().enumerate().filter(|other| other.0 != index).map(|o| o.1);
        let has_other = others().any(|other| half(&other));
        // A getter speaks for its setter.
        if has_other && matches!(declared.what, What::Set(_)) {
            continue;
        }
        let kind = declared.what.sort();
        let entry = machine.heap.add(Map::default());
        let name = machine.name_of(declared.name);
        machine.put_entry(entry, "name", name);
        let kind = machine.heap.string(kind);
        machine.put_entry(entry, "kind", kind);
        machine.put_entry(entry, "static", Value::Bool(declared.is_static));
        machine.put_entry(entry, "private", Value::Bool(declared.private));
        let is_constant = declared.readonly
            || matches!(declared.what, What::Get(_)) && !has_other
            || matches!(declared.what, What::Case(_));
        machine.put_entry(entry, "readonly", Value::Bool(is_constant));
        let is_promised = matches!(declared.what, What::Required(_));
        machine.put_entry(entry, "abstract", Value::Bool(is_promised));
        match declared.what {
            What::Method(function) | What::Required(function) => {
                let is_async = function.chunk.nature == Nature::Async;
                machine.put_entry(entry, "async", Value::Bool(is_async));
                let gives = function.chunk.gives.map(|plan| (function, plan));
                machine.put_type(entry, gives)?;
                let parameters = machine.parameters_of(function)?;
                machine.put_entry(entry, "parameters", parameters);
            }
            What::Get(function) => {
                machine.put_type(entry, function.chunk.gives.map(|plan| (function, plan)))?;
            }
            What::Set(function) => {
                let first = function.chunk.given.first().and_then(|given| given.wanted);
                machine.put_type(entry, first.map(|plan| (function, plan)))?;
            }
            _ => {
                let own = body.types.zip(declared.wanted);
                // One that is declared again keeps the type it had.
                let own = own.or_else(|| {
                    let same =
                        |other: &&Declared| other.name == declared.name && other.wanted.is_some();
                    bodies
                        .iter()
                        .rev()
                        .find_map(|body| body.types.zip(body.members.iter().find(same)?.wanted))
                });
                machine.put_type(entry, own)?;
            }
        }
        entries.push(Value::Map(entry));
    }
    Ok(machine.heap.list(entries))
}

impl Machine {
    fn put_entry(&mut self, entry: Gc<Map>, name: &str, value: Value) {
        let name = self.names.intern(name);
        let name = self.name_of(name);
        entry.set(&mut self.heap, Key::new(name).expect("a string is a key"), value);
    }

    fn name_of(&mut self, name: Symbol) -> Value {
        self.strings.get(name, &self.names, &mut self.heap)
    }

    fn parameters_of(&mut self, function: Gc<Function>) -> Outcome {
        let chunk = &function.chunk;
        let mut entries = Vec::with_capacity(chunk.given.len());
        for (index, given) in chunk.given.iter().enumerate() {
            let entry = self.heap.add(Map::default());
            // One that is taken apart has no name.
            let name = match given.name {
                Symbol::ARGUMENT => Value::Null,
                name => self.name_of(name),
            };
            self.put_entry(entry, "name", name);
            self.put_type(entry, given.wanted.map(|plan| (function, plan)))?;
            self.put_entry(entry, "optional", Value::Bool(given.is_optional));
            if let Some(default) = given.default {
                self.put_entry(entry, "default", default);
            }
            self.put_entry(entry, "rest", Value::Bool(chunk.rest && index == chunk.parameters));
            entries.push(Value::Map(entry));
        }
        Ok(self.heap.list(entries))
    }

    /// Says what a type takes: the classes themselves, and the names of everything else.
    fn put_type(&mut self, entry: Gc<Map>, wanted: Option<(Gc<Function>, u32)>) -> Outcome<()> {
        match wanted {
            Some((function, plan)) => {
                self.put_plan(entry, &function, &function.chunk.types[plan as usize])
            }
            None => {
                let types = self.heap.list(Vec::new());
                self.put_entry(entry, "types", types);
                self.put_entry(entry, "nullable", Value::Bool(true));
                Ok(())
            }
        }
    }

    fn put_plan(&mut self, entry: Gc<Map>, function: &Function, plan: &TypePlan) -> Outcome<()> {
        let mut types = Vec::new();
        // The shapes are in the order that their parts are written in.
        let mut shapes = plan.shapes.iter();
        for part in &plan.written.parts {
            if let TypePart::Name(name) = part {
                types.push(match Kinds::named(name.symbol) {
                    Some(_) => self.name_of(name.symbol),
                    None => self.type_named(function, plan, name.symbol)?,
                });
                continue;
            }
            let made = self.heap.add(Map::default());
            let kind = |shape: &Shape| match shape {
                Shape::Exact(_) => "exact",
                Shape::List(_) => "list",
                Shape::Set(_) => "Set",
                Shape::Map(_) | Shape::Fields(_) => "map",
            };
            let shape = shapes.next().expect("each other part has a shape");
            let name = self.names.intern(kind(shape));
            let name = self.name_of(name);
            self.put_entry(made, "kind", name);
            let mut inner = |key: &str, plan: &TypePlan| -> Outcome<()> {
                let inside = self.heap.add(Map::default());
                self.put_plan(inside, function, plan)?;
                self.put_entry(made, key, Value::Map(inside));
                Ok(())
            };
            match shape {
                Shape::Exact(value) => self.put_entry(made, "value", *value),
                Shape::List(items) | Shape::Set(items) => inner("items", items)?,
                Shape::Map(both) => {
                    inner("keys", &both[0])?;
                    inner("values", &both[1])?;
                }
                Shape::Fields(fields) => {
                    let all = self.heap.add(Map::default());
                    for field in fields {
                        let inside = self.heap.add(Map::default());
                        self.put_plan(inside, function, &field.wanted)?;
                        let key = Key::new(field.key).expect("a string is a key");
                        all.set(&mut self.heap, key, Value::Map(inside));
                    }
                    self.put_entry(made, "fields", Value::Map(all));
                }
            }
            types.push(Value::Map(made));
        }
        let or_null = plan.kinds.has(Kinds::NULL);
        let types = self.heap.list(types);
        self.put_entry(entry, "types", types);
        self.put_entry(entry, "nullable", Value::Bool(or_null));
        Ok(())
    }
}
