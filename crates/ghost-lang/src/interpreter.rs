//! Running programs: the way in for whoever embeds Ghost.

use crate::color::Profile;
use crate::fault::{Fault, Kind};
use crate::library::random::Random;
use crate::machine::Machine;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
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

    /// Says which folder a program's own folder is, where the modules it imports
    /// are looked for. It is the current one by default.
    pub fn set_directory(&mut self, directory: impl AsRef<Path>) {
        self.machine.files.set_root(directory.as_ref());
    }

    /// Gives programs what `os.args()` answers. By custom the first is the name
    /// of the program's own file.
    pub fn set_arguments(&mut self, arguments: impl IntoIterator<Item = impl Into<String>>) {
        self.machine.arguments = arguments.into_iter().map(Into::into).collect();
    }

    /// Starts the random numbers of `ghost:random` and `ghost:math` from a seed,
    /// so that a program gets the same ones every time.
    pub fn seed_random(&mut self, seed: i64) {
        self.machine.random = Random::new(seed);
    }

    /// Says whether the output is a terminal, which `console.clear()` needs. It
    /// is taken not to be one by default.
    pub fn set_terminal(&mut self, on_terminal: bool) {
        self.machine.on_terminal = on_terminal;
    }

    /// Says where to report a fault that does not stop the program, which is one
    /// in a function that answers a request. It is standard error by default.
    #[cfg(feature = "http")]
    pub fn set_reports(&mut self, out: impl Write + 'static, profile: Profile) {
        self.machine.reports = (Box::new(out), profile);
    }

    /// Lets a host end `http.listen()`, which otherwise never returns. `is_over`
    /// is called again and again while a program serves requests. Once it answers
    /// true the server finishes the requests it has, and the program goes on.
    #[cfg(feature = "http")]
    pub fn stop_serving_when(&mut self, is_over: impl FnMut() -> bool + 'static) {
        self.machine.serving.stop = Some(Box::new(is_over));
    }

    /// Runs a program. `name` is what reports call it, usually its path.
    ///
    /// Either every fault is one of syntax and nothing ran, or there is one, and
    /// it stopped the program. One that ends itself with `os.exit()` has not
    /// failed: see [`Interpreter::exit_status`].
    pub fn run(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        let outcome = self.guarded(|machine| {
            machine.exit = None;
            let (chunk, globals) = machine.compile_program(name, text)?;
            match machine.execute(chunk, globals) {
                Err(fault) if machine.exit.is_none() => Err(vec![*fault]),
                _ => Ok(()),
            }
        });
        self.machine.flush();
        outcome
    }

    /// The status that the last program run gave to `os.exit()`, if it did. What
    /// that means for the process is for the host to decide.
    pub fn exit_status(&self) -> Option<i32> {
        self.machine.exit
    }

    /// Reads a program without running it, answering what [`Interpreter::run`]
    /// would find wrong before the first statement.
    pub fn check(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        self.guarded(|machine| machine.compile_program(name, text).map(drop))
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
