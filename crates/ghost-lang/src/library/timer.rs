//! `timer`: waiting, and doing something later or again and again.

use super::Args;
use crate::display::text;
use crate::fault::{Fault, Kind};
use crate::heap::Marker;
use crate::machine::Machine;
use crate::ops::decimal;
use crate::value::{Arity, Gc, List, Native, Outcome, Run, Value};
use std::time::{Duration, Instant};

pub(super) const METHODS: super::Functions = &[
    ("wait", "timer.wait()", Arity(1, 1), wait),
    ("after", "timer.after()", Arity(2, 2), |machine, args| {
        milliseconds(machine, args)?;
        machine.repeat(args, AFTER)
    }),
    ("every", "timer.every()", Arity(2, 2), |machine, args| {
        if milliseconds(machine, args)?.is_zero() {
            let message = format!("`{}` expects a time greater than zero, got 0", args.name);
            return Err(Box::new(Fault::new(Kind::Value, message)));
        }
        let answer = machine.repeat(args, EVERY)?;
        // It is kept to be stopped, so what goes wrong has to be told whoever has it.
        machine.drop_answer(answer);
        Ok(answer)
    }),
    ("now", "timer.now()", Arity(0, 0), |machine, _| {
        Ok(in_milliseconds(machine.timing.start.elapsed()))
    }),
];

/// What only the code of `timer.gs` can call.
const FUNCTIONS: super::Functions = &[
    ("wait", "timer.wait()", Arity(1, 1), wait),
    ("until", "timer.every()", Arity(1, 1), |machine, args| {
        let left = decimal(machine.number(args, 0)?) / 1000.0 - machine.time().as_secs_f64();
        Ok(machine.timer(Duration::try_from_secs_f64(left).unwrap_or_default()))
    }),
    ("clock", "timer.every()", Arity(0, 0), |machine, _| Ok(in_milliseconds(machine.time()))),
    ("latest", "timer.every()", Arity(2, 2), |machine, args| {
        let [first, second] = [0, 1].map(|index| machine.number(args, index));
        Ok(Value::Decimal(decimal(first?).max(decimal(second?))))
    }),
];

/// Where each function is in what `timer.gs` makes.
const EVERY: usize = 0;
const AFTER: usize = 1;

/// What the module keeps while a program runs.
pub(crate) struct Timing {
    /// When this machine was made.
    start: Instant,
    /// What is written in Ghost, once a program has asked for any of it.
    parts: Option<Gc<List>>,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing { start: Instant::now(), parts: None }
    }
}

impl Timing {
    pub fn trace(&self, marker: &mut Marker) {
        marker.mark_all(&self.parts);
    }
}

/// `timer.wait(milliseconds)`: a promise that is settled after that time.
pub(super) fn wait(machine: &mut Machine, args: Args) -> Outcome {
    let time = milliseconds(machine, args)?;
    Ok(machine.timer(time))
}

/// How long something is to take, as the first argument says.
pub(super) fn milliseconds(machine: &Machine, args: Args) -> Outcome<Duration> {
    let time = machine.number(args, 0)?;
    let seconds = decimal(time) / 1000.0;
    Duration::try_from_secs_f64(seconds).map_err(|_| {
        let got = text(time);
        let message = format!("`{}` expects a time of zero or more, got {got}", args.name);
        Box::new(Fault::new(Kind::Value, message))
    })
}

fn in_milliseconds(time: Duration) -> Value {
    Value::Decimal(time.as_secs_f64() * 1000.0)
}

impl Machine {
    /// Calls one of the functions that are written in Ghost with what this one was given.
    fn repeat(&mut self, args: Args, which: usize) -> Outcome {
        if let Value::Function(function) = self.function(args, 1)?
            && function.chunk.required > 0
        {
            let name = format!("the function given to `{}`", args.name);
            return Err(super::arguments::too_few(&name, 0, function.chunk.required));
        }
        if self.timing.parts.is_none() {
            let mut helpers = self.builtins.clone();
            for &(name, full, arity, run) in FUNCTIONS {
                let native = Native { name: full, arity, run: Run::Own(run) };
                let native = Value::Native(self.heap.add_permanent(native));
                helpers.insert(self.names.intern(name), native);
            }
            let parts = include_str!("timer.gs");
            let Value::List(parts) = self.run_hidden_inside("parts", parts, &helpers)? else {
                unreachable!("it is a list")
            };
            self.timing.parts = Some(parts);
        }
        let parts = self.timing.parts.expect("they were just made");
        let function = parts.get(which).expect("it has both");
        let given = [0, 1].map(|index| self.argument(args, index));
        let answer = self.call(args, function, &given)?;
        self.note_answered(answer);
        Ok(answer)
    }
}
