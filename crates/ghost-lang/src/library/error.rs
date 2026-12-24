//! `Error`: what a program throws, and what it catches.
//!
//! The class itself is written in Ghost, so that everything classes can do works
//! with it. What happened is kept in Rust, in a [`Raised`], which is all that an
//! instance has.

use super::Args;
use crate::class::Class;
use crate::fault::{Fault, Kind};
use crate::heap::{Marker, Trace};
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Gc, Instance, Native, Outcome, Run, Value};
use std::cell::RefCell;

/// The class, whose functions use the ones below.
pub(crate) const CLASS: &str = include_str!("error.gs");

/// Where an instance keeps its [`Raised`]. It is the first of its fields, since
/// nothing is declared before `Error`.
const PLACE: u32 = 0;

/// What an instance of `Error` knows.
pub(crate) struct Raised {
    /// Where it was thrown and what it passed through is noted in here.
    pub fault: RefCell<Fault>,
    /// The error that led to it, or null.
    pub cause: Value,
}

impl Trace for Raised {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.value(self.cause);
        None
    }
}

/// What only the class can call.
pub(crate) const FUNCTIONS: super::Functions = &[
    ("prepare", "Error()", Arity(3, 3), prepare),
    ("message", "error.message", Arity(1, 1), |machine, args| {
        let raised = raised(machine, args);
        machine.explain(&raised);
        let message = raised.fault.borrow().message.clone();
        machine.text(message)
    }),
    ("cause", "error.cause", Arity(1, 1), |machine, args| Ok(raised(machine, args).cause)),
    ("kind", "error.kind", Arity(1, 1), |machine, args| {
        let kind = raised(machine, args).fault.borrow().label().to_string();
        machine.text(kind)
    }),
    ("report", "error.report()", Arity(1, 1), |machine, args| {
        let raised = raised(machine, args);
        machine.explain(&raised);
        let report = raised.fault.borrow().render(&machine.sources, crate::color::Profile::Plain);
        machine.text(report)
    }),
    ("text", "error.toString()", Arity(1, 1), |machine, args| {
        let raised = raised(machine, args);
        machine.explain(&raised);
        let text = raised.fault.borrow().to_string();
        machine.text(text)
    }),
];

/// `new Error(message, cause)`, with the new instance after them.
fn prepare(machine: &mut Machine, args: Args) -> Outcome {
    let message = match machine.argument(args, 0) {
        Value::String(text) => text.to_string(),
        other => return Err(args.refuse(0, "a string", other)),
    };
    let Value::Instance(instance) = machine.argument(args, 2) else {
        unreachable!("the class passes itself")
    };
    let mut made = machine.blank(&instance);
    made.message = message;
    let cause = machine.argument(args, 1);
    match cause {
        Value::Null => {}
        Value::Instance(first) if machine.is_error(&first) => {
            let first = machine.raised(first);
            machine.explain(&first);
            made.cause = Some(Box::new(first.fault.borrow().clone()));
        }
        other => return Err(args.refuse(1, "an error or null", other)),
    }
    machine.keep(&instance, made, cause);
    Ok(Value::Null)
}

fn raised(machine: &mut Machine, args: Args) -> Gc<Raised> {
    let Value::Instance(instance) = machine.argument(args, 0) else {
        unreachable!("the class passes itself")
    };
    machine.raised(instance)
}

impl Machine {
    /// Makes the class, once everything else is there.
    pub fn make_error_class(&mut self) {
        self.error = Some(self.make_own_class("Error", CLASS, FUNCTIONS));
    }

    /// Makes a class that is written in Ghost and there without an import, whose code can
    /// call some functions that nothing else can.
    pub fn make_own_class(
        &mut self,
        name: &'static str,
        text: &str,
        functions: super::Functions,
    ) -> Gc<Class> {
        // It can use those that were made before it as well.
        let mut helpers = self.builtins.clone();
        for &(name, full, arity, run) in functions {
            let native = Native { name: full, arity, run: Run::Own(run) };
            helpers.insert(self.names.intern(name), Value::Native(self.heap.add_permanent(native)));
        }
        let class = self.run_hidden(name, text, &helpers);
        let Value::Class(class) = class else { unreachable!("it is a class") };
        let name = self.names.intern(name);
        self.builtins.insert(name, Value::Class(class));
        class
    }

    /// Whether an instance is one of `Error` or of a class that extends it.
    pub fn is_error(&self, instance: &Instance) -> bool {
        let error = self.error.expect("it was made at the start").body;
        instance.class.kinds.contains(&error)
    }

    /// What an error knows. One whose constructor has not called `super()` knows
    /// nothing yet.
    pub fn raised(&mut self, instance: Gc<Instance>) -> Gc<Raised> {
        if let Value::Raised(raised) = instance.get(PLACE) {
            return raised;
        }
        let mut blank = self.blank(&instance);
        blank.help =
            Some("write `super(\"what went wrong\")` in the constructor of its class".into());
        self.keep(&instance, blank, Value::Null)
    }

    /// The fault of an error that has not been told what went wrong.
    fn blank(&self, instance: &Instance) -> Fault {
        let class = instance.class;
        let mut fault = Fault::new(Kind::Thrown, "something went wrong");
        if Some(class) != self.error {
            fault.class = Some(class.body.name.to_string());
        }
        fault
    }

    fn keep(&mut self, instance: &Instance, fault: Fault, cause: Value) -> Gc<Raised> {
        let raised = self.heap.add(Raised { fault: RefCell::new(fault), cause });
        instance.set(&mut self.heap, PLACE, Value::Raised(raised));
        raised
    }

    /// Works out the whole of what is said about an error, which waits until
    /// somebody asks.
    fn explain(&self, raised: &Raised) {
        crate::explain::explain(&mut raised.fault.borrow_mut(), &self.sources);
    }

    /// Begins to throw a value. The fault that comes of it stands for the value
    /// until something catches it.
    #[cold]
    pub fn throw(&mut self, value: Value) -> Box<Fault> {
        match value {
            Value::Instance(instance) if self.is_error(&instance) => {
                let raised = self.raised(instance);
                self.thrown = Some(instance);
                let mut fault = Box::new(raised.fault.borrow().clone());
                fault.is_thrown = true;
                fault
            }
            other => {
                let message = format!("can't throw {}, only an error", other.described());
                let mut refused = fault(Kind::Type, message);
                refused.help = Some(match other {
                    Value::Class(class) => format!("write `throw new {}(…)`", class.body.name),
                    Value::Instance(instance) => {
                        format!("write `class {} extends Error`", instance.class.body.name)
                    }
                    _ => "write `throw new Error(\"what went wrong\")`".into(),
                });
                refused
            }
        }
    }

    /// The value that a `catch` gets for a fault.
    #[cold]
    pub fn caught(&mut self, mut fault: Box<Fault>) -> Value {
        if std::mem::take(&mut fault.is_thrown) {
            let instance = self.thrown.take().expect("it was noted when it was thrown");
            // It has come further since.
            *self.raised(instance).fault.borrow_mut() = *fault;
            return Value::Instance(instance);
        }
        let class = self.error.expect("it was made at the start");
        let instance = self.heap.add(Instance::new(class));
        self.keep(&instance, *fault, Value::Null);
        Value::Instance(instance)
    }
}
