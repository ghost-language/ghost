//! Running programs: the way in for whoever embeds Ghost.

use crate::bytecode::Chunk;
use crate::color::Profile;
use crate::compiler::{self, Surroundings};
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::parser;
use crate::value::{Gc, Globals};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Runs Ghost programs.
///
/// ```
/// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
/// ghost.run("main.gs", "console.log(`1 + 1 is ${1 + 1}`)").unwrap();
///
/// let faults = ghost.run("main.gs", "x = 1 + null").unwrap_err();
/// assert_eq!(faults[0].message, "cannot use `+` between number and null");
/// ```
pub struct Interpreter {
    machine: Machine,
}

impl Interpreter {
    /// An interpreter whose programs print to `out`.
    pub fn new(out: impl Write + 'static) -> Self {
        Interpreter { machine: Machine::new(Box::new(out)) }
    }

    /// Chooses whether `console` styles what it prints. It does not by default.
    pub fn set_profile(&mut self, profile: Profile) {
        self.machine.profile = profile;
    }

    /// Says whether the output is a terminal, which `console.clear()` needs. It
    /// is taken not to be one by default.
    pub fn set_terminal(&mut self, on_terminal: bool) {
        self.machine.on_terminal = on_terminal;
    }

    /// Runs a program. `name` is what reports call it, usually its path.
    ///
    /// Either every fault is one of syntax and nothing ran, or there is one, and
    /// it stopped the program.
    pub fn run(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        let outcome = self.guarded(|machine| {
            let (chunk, globals) = compile(machine, name, text)?;
            machine.execute(chunk, globals).map_err(|fault| vec![*fault])
        });
        self.machine.flush();
        outcome
    }

    /// Reads a program without running it, answering what [`Interpreter::run`]
    /// would find wrong before the first statement.
    pub fn check(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        self.guarded(|machine| compile(machine, name, text).map(drop))
    }

    /// Nothing should panic. If something does, it is a bug in Ghost, and a host
    /// should not go down with it.
    fn guarded(
        &mut self,
        work: impl FnOnce(&mut Machine) -> Result<(), Vec<Fault>>,
    ) -> Result<(), Vec<Fault>> {
        let machine = &mut self.machine;
        catch_unwind(AssertUnwindSafe(|| work(machine))).unwrap_or_else(|_| {
            let help = "this is a bug in Ghost, not in your program; please report it";
            Err(vec![Fault::new(Kind::Internal, "Ghost stopped unexpectedly").with_help(help)])
        })
    }

    /// A fault as a terminal shows it. There is no newline at the end.
    pub fn render(&self, fault: &Fault, profile: Profile) -> String {
        fault.render(&self.machine.sources, profile)
    }

    /// A handle that stops the running program from another thread.
    pub fn stopper(&self) -> Stopper {
        Stopper(self.machine.interrupt.clone())
    }
}

fn compile(
    machine: &mut Machine,
    name: &str,
    text: &str,
) -> Result<(Rc<Chunk>, Gc<Globals>), Vec<Fault>> {
    let source = machine.sources.add(name, text);
    let tree = parser::parse(&machine.sources, source, &mut machine.names)?;
    let globals = machine.heap.add(Globals::default());
    let around = Surroundings {
        names: &machine.names,
        heap: &mut machine.heap,
        builtins: &machine.builtins,
        strings: &mut machine.strings,
    };
    match compiler::compile(&tree, &globals, around) {
        Ok(chunk) => Ok((chunk, globals)),
        Err(fault) => Err(vec![*fault]),
    }
}

/// Stops a program that is running, however busy it is.
#[derive(Clone, Debug)]
pub struct Stopper(Arc<AtomicBool>);

impl Stopper {
    /// Stops the program, which then ends with a fault. Any run after this ends
    /// the same way until [`Stopper::reset`].
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Lets programs run again.
    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
    }
}
