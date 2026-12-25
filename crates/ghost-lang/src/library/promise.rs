//! `Promise` and `Generator`: what calls of `async` functions and of functions with a
//! `yield` answer.
//!
//! As with `Error`, the classes are written in Ghost and each instance has one field, in
//! which Rust keeps what it knows. How functions pause and go on is in `machine/wait.rs`.

use super::Args;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::machine::wait::{Generator, Progress, Promise, State};
use crate::ops::fault;
use crate::value::{Arity, Gc, Instance, Outcome, Value};

/// Where an instance of either keeps what Rust knows. It is the first of its fields.
pub(crate) const PLACE: u32 = 0;

pub(crate) const PROMISE: &str = include_str!("promise.gs");
pub(crate) const GENERATOR: &str = include_str!("generator.gs");

/// What only `Promise` can call.
pub(crate) const PROMISE_FUNCTIONS: super::Functions = &[
    ("prepare", "new Promise()", Arity(2, 2), prepare),
    ("resolve", "promise.resolve()", Arity(2, 2), |machine, args| {
        let value = machine.argument(args, 1);
        let promise = open(machine, args)?;
        if machine.promise_in(value).is_some() {
            let message = format!("`{}` can't be given another promise", args.name);
            let help = "wait for that one first, as in `promise.resolve(await other)`";
            return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
        }
        Ok(Value::Bool(machine.settle(promise, Ok(value))))
    }),
    ("reject", "promise.reject()", Arity(2, 2), |machine, args| {
        let promise = open(machine, args)?;
        match machine.argument(args, 1) {
            Value::Instance(error) if machine.is_error(&error) => {
                Ok(Value::Bool(machine.settle(promise, Err(error))))
            }
            other => {
                let message =
                    format!("`{}` expects an error, got {}", args.name, other.described());
                let help = "write `promise.reject(new Error(\"…\"))`";
                let fault = Fault::new(Kind::Argument, message).with_help(help);
                Err(Box::new(fault.about(Part::Argument(0), other)))
            }
        }
    }),
    ("stop", "promise.stop()", Arity(1, 1), |machine, args| {
        let was_open = machine.stop(made(machine, args)?);
        machine.tidy(args)?;
        Ok(Value::Bool(was_open))
    }),
    ("isDone", "promise.isDone", Arity(1, 1), |machine, args| {
        let promise = machine.promise_in(machine.argument(args, 0));
        Ok(Value::Bool(promise.is_some_and(|promise| promise.is_settled())))
    }),
    // What `Promise.all()` and `Promise.race()` stop when they are stopped.
    ("need", "Promise.all()", Arity(2, 2), |machine, args| {
        let promise = made(machine, args)?;
        machine.need(promise, machine.argument(args, 1));
        Ok(Value::Null)
    }),
    ("text", "promise.toString()", Arity(1, 1), |machine, args| {
        let state = machine.promise_in(machine.argument(args, 0)).map(|promise| {
            match &*promise.state.borrow() {
                State::Waiting(_) => "Promise (waiting)",
                State::Done(_) => "Promise (done)",
                State::Failed(..) => "Promise (failed)",
            }
        });
        Ok(machine.heap.string(state.unwrap_or("Promise")))
    }),
    ("gather", "Promise.all()", Arity(2, 2), gather),
];

/// What only `Generator` can call.
pub(crate) const GENERATOR_FUNCTIONS: super::Functions = &[
    ("prepare", "new Generator()", Arity(1, 1), |_, _| {
        let help = "call a function that has a `yield` in it, which answers one";
        let fault = Fault::new(Kind::Type, "a generator can't be made with `new`");
        Err(Box::new(fault.with_help(help)))
    }),
    ("next", "generator.next()", Arity(1, 1), |machine, args| {
        let generator = generator(machine, args);
        Ok(machine.next_of(args, generator)?.unwrap_or(Value::Null))
    }),
    ("isDone", "generator.isDone", Arity(1, 1), |machine, args| {
        Ok(Value::Bool(generator(machine, args).progress.get() == Progress::Over))
    }),
    ("text", "generator.toString()", Arity(1, 1), |machine, args| {
        let is_over = generator(machine, args).progress.get() == Progress::Over;
        Ok(machine.heap.string(if is_over { "Generator (done)" } else { "Generator" }))
    }),
];

/// `new Promise()`, with the instance and all that was given.
fn prepare(machine: &mut Machine, args: Args) -> Outcome {
    let Value::Instance(instance) = machine.argument(args, 0) else {
        unreachable!("the class passes itself")
    };
    let given = machine.list(args, 1)?;
    if let Some(first) = given.get(0) {
        let mut refused = fault(Kind::Argument, format!("`{}` takes no arguments", args.name));
        if let Value::Function(_) | Value::Native(_) = first {
            refused.help = Some(
                "make it first and settle it later, with `promise.resolve(value)` or \
                 `promise.reject(error)`"
                    .into(),
            );
        }
        return Err(refused);
    }
    machine.prepare_promise(instance, None, true);
    Ok(Value::Null)
}

/// The promise that a method was called on.
fn made(machine: &Machine, args: Args) -> Outcome<Gc<Promise>> {
    machine.promise_in(machine.argument(args, 0)).ok_or_else(|| {
        let help = "write `super();` in the constructor of its class";
        Box::new(Fault::new(Kind::Value, "this promise was never made ready").with_help(help))
    })
}

/// The promise that a program is about to settle, which has to be one of its own.
fn open(machine: &mut Machine, args: Args) -> Outcome<Gc<Promise>> {
    let promise = made(machine, args)?;
    if !promise.is_open {
        let whose = match promise.maker {
            Some(_) => "it belongs to an `async` function, which settles it when it ends",
            None => "it belongs to Ghost, which settles it",
        };
        let message = format!("`{}` can't be used on this promise", args.name);
        let help = format!("{whose}; only what `new Promise()` makes is yours to settle");
        return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
    }
    Ok(promise)
}

/// Checks what `Promise.all()` or `Promise.race()` was given, and answers a copy of it for
/// what comes of each.
fn gather(machine: &mut Machine, args: Args) -> Outcome {
    let name = machine.string(args, 0)?;
    match machine.argument(args, 1) {
        Value::List(list) => Ok(machine.heap.list(list.snapshot())),
        Value::Map(map) => {
            let copy = machine.heap.add(crate::value::Map::default());
            for (key, value) in map.snapshot() {
                let key = crate::value::Key::new(key).expect("it was a key already");
                copy.set(&mut machine.heap, key, value);
            }
            Ok(Value::Map(copy))
        }
        other => {
            let message =
                format!("`{}` expects a list or a map, got {}", &**name, other.described());
            let help = format!("write `{}[…])`", name.trim_end_matches(')'));
            let fault = Fault::new(Kind::Argument, message).with_help(help);
            Err(Box::new(fault.about(Part::Argument(0), other)))
        }
    }
}

fn generator(machine: &Machine, args: Args) -> Gc<Generator> {
    let generator = machine.generator_in(machine.argument(args, 0));
    generator.expect("the class passes itself")
}

impl Machine {
    /// Makes both classes, once `Error` is there.
    pub fn make_waiting_classes(&mut self) {
        self.promise = Some(self.make_own_class("Promise", PROMISE, PROMISE_FUNCTIONS));
        self.generator = Some(self.make_own_class("Generator", GENERATOR, GENERATOR_FUNCTIONS));
    }

    /// The promise in a value, if it is one.
    #[inline]
    pub fn promise_in(&self, value: Value) -> Option<Gc<Promise>> {
        match value {
            Value::Instance(instance) => match instance.first() {
                Value::Promise(promise) => Some(promise),
                _ => None,
            },
            _ => None,
        }
    }

    /// The generator in a value, if it is one.
    #[inline]
    pub fn generator_in(&self, value: Value) -> Option<Gc<Generator>> {
        match value {
            Value::Instance(instance) => match instance.first() {
                Value::Generator(generator) => Some(generator),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Instance {
    /// What it is called in a sentence, if it is a promise or a generator.
    pub fn waits(&self) -> Option<&'static str> {
        match self.first() {
            Value::Promise(_) => Some("a promise"),
            Value::Generator(_) => Some("a generator"),
            _ => None,
        }
    }
}
