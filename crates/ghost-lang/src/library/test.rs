//! `ghost:test`, and what `ghost test` finds out with it.
//!
//! A test runs where it is written, like any other call. In a program that is run by
//! itself a failure ends it, as failures do. In one that is tested it is noted, and the
//! program goes on with the next test.

use super::{Args, Functions};
use crate::fault::{Fault, Kind};
use crate::interpreter::{Test, Tested};
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Outcome, Value};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::Instant;

pub(super) const METHODS: Functions =
    &[("test", "test()", Arity(2, 2), test), ("fails", "fails()", Arity(1, 1), fails)];

/// What the machine knows about tests.
#[derive(Default)]
pub(crate) struct Tests {
    /// The test that is going on.
    current: Option<Current>,
    /// What came of the others, if somebody wants to know.
    found: Option<Tested>,
    /// Only tests with this in their name are run.
    only: Option<String>,
}

impl Tests {
    /// Whether somebody wants to know what comes of the tests.
    pub fn are_wanted(&self) -> bool {
        self.found.is_some()
    }
}

struct Current {
    name: String,
    started: Instant,
    /// Where the program prints when no test is going on, and what this one has printed.
    printed: Option<(Box<dyn Write>, Printed)>,
}

/// Output that is kept.
#[derive(Clone, Default)]
struct Printed(Rc<RefCell<Vec<u8>>>);

impl Write for Printed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `test("what is so", () => { … })`
fn test(machine: &mut Machine, args: Args) -> Outcome {
    let name = machine.string(args, 0)?.to_string();
    let body = machine.function(args, 1)?;
    if let Some(outer) = &machine.tests.current {
        let message = format!("a test can't be inside another, which is {:?} here", outer.name);
        let help = "write them one after the other";
        return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
    }
    let only = machine.tests.only.as_ref();
    if only.is_some_and(|only| !name.to_lowercase().contains(only)) {
        machine.tests.found.iter_mut().for_each(|found| found.skipped += 1);
        return Ok(Value::Null);
    }

    let printed = machine.tests.found.is_some().then(|| {
        let printed = Printed::default();
        (std::mem::replace(&mut machine.out, Box::new(printed.clone())), printed)
    });
    machine.tests.current = Some(Current { name, started: Instant::now(), printed });
    let answer = machine.call(args, body, &[]);
    let answer = answer.and_then(|answer| machine.wait_here(args, answer));
    // What fails in something that it began and did not wait for is its fault as well.
    match answer.and_then(|_| machine.go_on_with_rest(args)) {
        // What ends the program ends this test as well, once it has got to the end.
        Err(fault) if fault.is_final => return Err(fault),
        Err(fault) if machine.tests.found.is_none() => {
            machine.tests.current = None;
            return Err(fault);
        }
        Err(mut fault) => {
            fault.position = fault.position.or_else(|| machine.position());
            machine.thrown = None;
            machine.end_test(Some(*fault))
        }
        Ok(_) => machine.end_test(None),
    };
    Ok(Value::Null)
}

/// `fails(() => { … })` answers the error that a function fails with.
fn fails(machine: &mut Machine, args: Args) -> Outcome {
    let body = machine.function(args, 0)?;
    let answer = machine.call(args, body, &[]);
    match answer.and_then(|answer| machine.wait_here(args, answer)) {
        Err(fault) if fault.is_final => Err(fault),
        Err(mut fault) => {
            fault.position = fault.position.or_else(|| machine.position());
            Ok(machine.caught(fault))
        }
        Ok(_) => Err(fault(Kind::Assertion, "nothing failed in the function given to `fails()`")),
    }
}

impl Machine {
    /// Begins to note what comes of tests.
    pub fn begin_tests(&mut self, only: Option<&str>) {
        let only = only.map(str::to_lowercase);
        self.tests = Tests { current: None, found: Some(Tested::default()), only };
    }

    /// Ends the test that is going on, if there is one, and answers whether there was.
    fn end_test(&mut self, fault: Option<Fault>) -> bool {
        let Some(Current { name, started, printed }) = self.tests.current.take() else {
            return false;
        };
        let time = started.elapsed();
        let mut text = String::new();
        if let Some((out, printed)) = printed {
            self.out = out;
            text = String::from_utf8_lossy(&printed.0.borrow()).into_owned();
        }
        if let Some(found) = &mut self.tests.found {
            found.tests.push(Test { name, printed: text, time, fault });
        }
        true
    }

    /// What came of all tests, now that the program has ended. A fault that ended it is
    /// that of the test it was in.
    pub fn end_tests(&mut self, outcome: Result<(), Vec<Fault>>) -> Tested {
        let mut faults = outcome.err().unwrap_or_default();
        if self.exit.is_some() && faults.is_empty() {
            let fault = Fault::new(Kind::System, "the program ended itself with `os.exit()`");
            faults.push(fault.with_help("no test after this one has run"));
        }
        let mut last = faults.pop();
        if self.tests.current.is_some() && self.end_test(last.clone()) {
            last = None;
        }
        faults.extend(last);
        let found = std::mem::take(&mut self.tests).found.unwrap_or_default();
        Tested { faults, ..found }
    }
}
