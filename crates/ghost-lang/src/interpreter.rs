//! Running programs: the way in for whoever embeds Ghost.

use crate::color::{Palette, Profile};
use crate::explain::explain_all;
use crate::fault::{Fault, Kind};
use crate::heap::STOP;
use crate::host::{self, Kept, Module};
use crate::library::random::Random;
use crate::machine::Machine;
use crate::render::Look;
use crate::source::Sources;
use crate::value::{Outcome, Value};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

/// Runs Ghost programs.
///
/// ```
/// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
/// ghost.run("main.gs", "console.log(`1 + 1 is ${1 + 1}`);").unwrap();
///
/// let faults = ghost.run("main.gs", "let x = 1 + null;").unwrap_err();
/// assert_eq!(faults[0].message, "can't add a number and null");
/// ```
pub struct Interpreter {
    machine: Machine,
}

impl Machine {
    /// Runs a program until it ends or waits. What the program fails with is in the answer.
    /// Its time passes only in turns if the host is to tell it.
    fn begin_program(
        &mut self,
        name: &str,
        text: &str,
        is_told: bool,
    ) -> Result<Outcome<()>, Vec<Fault>> {
        self.exit = None;
        (self.session, self.program) = (None, None);
        self.forget_waits();
        if is_told {
            self.stop_clock();
        }
        let (chunk, globals) = self.compile_program(name, text)?;
        (self.session, self.program) = (Some(globals), chunk.source);
        Ok(self.execute(chunk, globals))
    }

    /// What the host is told of how a program went. One that ends itself has not failed.
    fn ended(&mut self, outcome: Outcome<()>) -> Result<(), Vec<Fault>> {
        match outcome {
            Err(fault) if self.exit.is_none() => Err(vec![*fault]),
            _ => Ok(()),
        }
    }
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

    /// Chooses how many colours programs are shown with, if any. By default the
    /// environment says, as `Palette::detect` reads it.
    pub fn set_palette(&mut self, palette: Palette) {
        self.machine.set_palette(palette);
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

    /// Starts the random numbers of `ghost:random` from a seed,
    /// so that a program gets the same ones every time.
    pub fn seed_random(&mut self, seed: i64) {
        self.machine.random = Random::new(seed);
    }

    /// Says whether the output is a terminal, which `console.clear()` needs. It
    /// is taken not to be one by default.
    pub fn set_terminal(&mut self, on_terminal: bool) {
        self.machine.on_terminal = on_terminal;
    }

    /// Says where problems go that do not stop the program: what it writes with
    /// `console.error()` and `console.warn()`, and faults in what answers a request. Unless
    /// this is called, the first go where everything else is printed, and faults to standard
    /// error.
    pub fn set_reports(&mut self, out: impl Write + 'static, look: impl Into<Look>) {
        self.machine.reports = Some((Box::new(out), look.into()));
    }

    /// Lets a host end a program that serves requests, which otherwise goes on for ever.
    /// `is_over` is called again and again while it does. Once it answers true, those that
    /// have asked for something get their answer, and the program ends as with `os.exit(0)`.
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
            let outcome = machine.begin_program(name, text, false)?;
            let outcome = outcome.and_then(|()| machine.finish());
            machine.forget_waits();
            machine.ended(outcome)
        });
        self.machine.flush();
        outcome
    }

    /// Begins a program whose time the host keeps, as a game does with each frame it draws.
    /// It runs until it has to wait, for which no time passes. From then on it only goes on in
    /// [`Interpreter::turn`], however long that takes.
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
    /// let program = r#"
    ///     import { wait } from "ghost:timer";
    ///     let isOpen = false;
    ///     async function openDoor() { await wait(100); isOpen = true; }
    ///     openDoor();
    /// "#;
    /// ghost.begin("main.gs", program).unwrap();
    /// assert!(ghost.turn(Duration::from_millis(60)).unwrap());
    /// assert_eq!(ghost.evaluate("prompt", "isOpen").unwrap().unwrap(), "false");
    /// assert!(!ghost.turn(Duration::from_millis(60)).unwrap());
    /// assert_eq!(ghost.evaluate("prompt", "isOpen").unwrap().unwrap(), "true");
    /// ```
    pub fn begin(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        let outcome = self.guarded(|machine| {
            let outcome = machine.begin_program(name, text, true)?;
            machine.ended(outcome)
        });
        self.machine.flush();
        outcome
    }

    /// Lets some time pass for a program that waits, and goes on with whatever that is the
    /// time for. It answers whether something else is going to happen by itself, which is
    /// so while there is a time to wait for, or work that is not done.
    ///
    /// The fault is that of the program, or of an `async` function whose promise nobody
    /// waited for. The host can go on after it if it likes.
    pub fn turn(&mut self, time: Duration) -> Result<bool, Vec<Fault>> {
        let outcome = self.guarded(|machine| match machine.turn(time) {
            Ok(goes_on) => Ok(goes_on),
            Err(fault) => machine.ended(Err(fault)).map(|()| false),
        });
        self.machine.flush();
        outcome
    }

    /// Settles a promise that the host has made with
    /// [`Call::promise`](host::Call::promise), or one that a program has made with
    /// `new Promise()`. Whoever waits for it goes on in the next turn. It answers false if
    /// it was settled already.
    pub fn settle(&mut self, promise: &Kept, outcome: host::Answer) -> Result<bool, Box<Fault>> {
        self.machine.settle_kept(promise, outcome)
    }

    /// Stops a promise as `promise.stop()` does, with the function that it is of and what
    /// that waits for. It answers false if the promise was settled already.
    pub fn stop(&mut self, promise: &Kept) -> Result<bool, Box<Fault>> {
        self.machine.stop_kept(promise)
    }

    /// What a promise has come to, or `None` while that is not known. Anything else is what
    /// it is. The host has then taken note of what went wrong, if something did.
    pub fn outcome(&mut self, promise: &Kept) -> Option<host::Answer> {
        self.machine.outcome_of(promise)
    }

    /// Runs a program with tests, which it makes with `ghost:test`, and answers what came
    /// of them. A test that fails does not end the program. `name` is its path from the
    /// folder given to [`Interpreter::set_directory`]. With `only` those tests are run
    /// that have it in their name.
    ///
    /// ```
    /// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
    /// let program = r#"
    ///     import { test } from "ghost:test";
    ///     test("one and one is two", () => { assert 1 + 1 == 2; });
    ///     test("one and one is three", () => { assert 1 + 1 == 3; });
    /// "#;
    /// let found = ghost.test("sum.test.gs", program, None);
    /// assert!(found.tests[0].fault.is_none());
    /// let fault = found.tests[1].fault.as_ref().unwrap();
    /// assert_eq!(fault.message, "`1 + 1` is 2, not 3");
    /// ```
    pub fn test(&mut self, name: &str, text: &str, only: Option<&str>) -> Tested {
        self.machine.files.set_tested(Some(name));
        self.machine.begin_tests(only);
        let outcome = self.run(name, text);
        let mut found = self.machine.end_tests(outcome);
        self.machine.files.set_tested(None);
        for fault in found.tests.iter_mut().filter_map(|test| test.fault.as_mut()) {
            crate::explain::explain(fault, &self.machine.sources);
        }
        found
    }

    /// What came of the tests in a file, for other programs to read.
    pub fn tests_to_json(&self, file: &str, found: &Tested) -> String {
        crate::render::tests_to_json(file, found, &self.machine.sources)
    }

    /// Runs some text where the last program or text left off, with everything it
    /// declared, as a prompt does. It answers how `console.log()` would show the
    /// last value of the text, or `None` if that is `null` or there is none.
    ///
    /// ```
    /// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
    /// ghost.run("main.gs", "let x = 41;").unwrap();
    /// assert_eq!(ghost.evaluate("prompt", "x += 1;"), Ok(None));
    /// assert_eq!(ghost.evaluate("prompt", "x"), Ok(Some("42".to_owned())));
    /// ```
    pub fn evaluate(&mut self, name: &str, text: &str) -> Result<Option<String>, Vec<Fault>> {
        let outcome = self.guarded(|machine| {
            machine.exit = None;
            let (chunk, globals) = machine.compile_text(name, text)?;
            let outcome = machine.execute(chunk, globals);
            match outcome.and_then(|()| machine.finish_program()) {
                Ok(Value::Null) => Ok(None),
                Ok(answer) if machine.promise_in(answer).is_some() => {
                    // Nobody but the host has it, and the host gets only its text.
                    let shown = machine.shown(answer).map(Some);
                    machine.drop_answer(answer);
                    let failure = machine.unheard().map_or(Ok(()), Err);
                    failure.and(shown).map_err(|fault| vec![*fault])
                }
                Ok(answer) => machine.shown(answer).map(Some).map_err(|fault| vec![*fault]),
                Err(_) if machine.exit.is_some() => Ok(None),
                Err(fault) => Err(vec![*fault]),
            }
        });
        self.machine.flush();
        outcome
    }

    /// Changes the program while it runs: `name` is one of its files, as reports call it,
    /// and `text` is what it says now.
    ///
    /// What was changed is run again, and everything else keeps what it has. Functions and
    /// classes do what the new ones say, wherever they are used, and an instance that is
    /// there already gets the fields that are new. A variable begins again if what it was
    /// given is written differently now. The files that import this one are given what it
    /// offers now.
    ///
    /// It answers `None` if the program doesn't use that file. If the file can't be read,
    /// the faults say why and nothing has changed, which is also so while the program still
    /// waits for something outside of its functions. A fault of running it stops only the
    /// statement that it is in.
    ///
    /// A call that waits ends as it began, with the code it had.
    ///
    /// ```
    /// use ghost_lang::{Interpreter, host::Value};
    ///
    /// let mut ghost = Interpreter::new(std::io::stdout());
    /// ghost.run("main.gs", "let x = 0; function move() { x += 1; return x; }").unwrap();
    /// ghost.call("move", &[]).unwrap();
    /// ghost.reload("main.gs", "let x = 0; function move() { x += 10; return x; }").unwrap();
    /// assert_eq!(ghost.call("move", &[]).unwrap(), Value::Integer(11));
    /// ```
    pub fn reload(&mut self, name: &str, text: &str) -> Result<Option<Reloaded>, Vec<Fault>> {
        let outcome = self.guarded(|machine| {
            machine.exit = None;
            machine.reload(name, text)
        });
        // It is still there if something panicked.
        self.machine.renewal = None;
        self.machine.flush();
        outcome
    }

    /// The names of the files of the program that have run, its own first.
    pub fn files(&self) -> Vec<String> {
        self.machine.file_names()
    }

    /// The variables that a file declares outside of any function, as they are now. With a
    /// path, the parts of one of them: the fields of an instance or a class, private ones
    /// too, the items of a list, or what a map has. There are none if it leads nowhere.
    ///
    /// ```
    /// let mut ghost = ghost_lang::Interpreter::new(std::io::stdout());
    /// ghost.run("main.gs", "let player = {name: \"Fido\", at: [1, 2]};").unwrap();
    /// let parts = ghost.variables("main.gs", &["player"]);
    /// assert_eq!((&*parts[1].name, &*parts[1].text), ("at", "[1, 2]"));
    /// ghost.set_variable("main.gs", &["player", "at", "0"], 5.into()).unwrap();
    /// assert_eq!(ghost.variables("main.gs", &["player"])[1].text, "[5, 2]");
    /// ```
    pub fn variables(&mut self, file: &str, path: &[&str]) -> Vec<Variable> {
        self.machine.variables(file, path)
    }

    /// Changes what a path leads to, as for [`Interpreter::variables`], and answers whether
    /// it leads anywhere. A constant can't be changed, and a field with a type takes only
    /// values of that.
    pub fn set_variable(
        &mut self,
        file: &str,
        path: &[&str],
        value: host::Value,
    ) -> host::Answer<bool> {
        self.machine.change(file, path, value)
    }

    /// Where a program says what something is at first, if it is a value that is written
    /// out: that of a variable, of a field in its class, or a part of a list or a map.
    pub fn written(&mut self, file: &str, path: &[&str]) -> Option<Written> {
        self.machine.written(file, path)
    }

    /// The status that the last program run gave to `os.exit()`, if it did. What
    /// that means for the process is for the host to decide.
    pub fn exit_status(&self) -> Option<i32> {
        self.machine.exit
    }

    /// Spends up to some time on reclaiming memory that programs no longer use, and
    /// answers whether that is done for now.
    ///
    /// Programs do this as they go, in steps of a fraction of a millisecond, so
    /// nobody has to call it. A game can, when it has drawn a frame and has some
    /// time left, and then the steps in its programs get fewer.
    pub fn collect_for(&mut self, time: Duration) -> bool {
        self.machine.collect_for(time)
    }

    /// Adds a module that programs import as `scheme:name`. It has to be added before
    /// the first program that imports it is run.
    ///
    /// # Panics
    ///
    /// If there is one of that name, if a type has a class already, or if the scheme
    /// is Ghost's own.
    pub fn add_module(&mut self, scheme: &'static str, module: Module) {
        self.machine.add_module(scheme, module);
    }

    /// Whether the last program declared a function by a name, outside any other.
    pub fn declares(&self, name: &str) -> bool {
        self.machine.declared(name).is_some()
    }

    /// A function that the last program declared, to be called whenever the host
    /// likes, even once another program has run.
    pub fn function(&self, name: &str) -> Option<Kept> {
        self.machine.keep_declared(name)
    }

    /// Calls a function that the last program declared. The program's variables are
    /// as it left them.
    ///
    /// ```
    /// use ghost_lang::{Interpreter, host::Value};
    ///
    /// let mut ghost = Interpreter::new(std::io::stdout());
    /// ghost.run("main.gs", "let x = 0; function move(by) { x += by; return x; }").unwrap();
    /// ghost.call("move", &[2.into()]).unwrap();
    /// assert_eq!(ghost.call("move", &[3.into()]).unwrap(), Value::Integer(5));
    /// ```
    ///
    /// As with [`Interpreter::run`], a program that ends itself has not failed. The
    /// answer is then null.
    pub fn call(&mut self, name: &str, given: &[host::Value]) -> host::Answer {
        self.calling(|machine| machine.call_declared(name, given))
    }

    /// Calls a function that the host keeps.
    pub fn call_kept(&mut self, function: &Kept, given: &[host::Value]) -> host::Answer {
        self.calling(|machine| machine.call_kept(function, given))
    }

    fn calling(&mut self, work: impl FnOnce(&mut Machine) -> host::Answer) -> host::Answer {
        let answer = self.guarded(|machine| {
            machine.exit = None;
            match work(machine) {
                Err(_) if machine.exit.is_some() => Ok(host::Value::Null),
                answer => answer.map_err(|fault| vec![*fault]),
            }
        });
        self.machine.flush();
        answer.map_err(|mut faults| Box::new(faults.swap_remove(0)))
    }

    /// The text of every file read so far, which is what the positions in faults
    /// refer to.
    pub fn sources(&self) -> &Sources {
        &self.machine.sources
    }

    /// Reads a program without running it, answering what [`Interpreter::run`]
    /// would find wrong before the first statement.
    pub fn check(&mut self, name: &str, text: &str) -> Result<(), Vec<Fault>> {
        self.guarded(|machine| machine.compile_program(name, text).map(drop))
    }

    /// Nothing should panic. If something does, it is a bug in Ghost, and a host
    /// should not go down with it.
    fn guarded<T>(
        &mut self,
        work: impl FnOnce(&mut Machine) -> Result<T, Vec<Fault>>,
    ) -> Result<T, Vec<Fault>> {
        let machine = &mut self.machine;
        catch_unwind(AssertUnwindSafe(|| {
            work(machine).map_err(|mut faults| {
                explain_all(&mut faults, &machine.sources);
                faults
            })
        }))
        .unwrap_or_else(|_| Err(vec![broken()]))
    }

    /// A fault as its reader sees it. There is no newline at the end.
    pub fn render(&self, fault: &Fault, look: impl Into<Look>) -> String {
        fault.render(&self.machine.sources, look)
    }

    /// What a report says of a fault, for a host that draws it itself.
    pub fn parts(&self, fault: &Fault) -> crate::render::Parts {
        crate::render::Parts::new(fault, &self.machine.sources)
    }

    /// Everything that is wrong with a program, in one report.
    pub fn render_all(&self, faults: &[Fault], look: impl Into<Look>) -> String {
        crate::render::reports(faults, &self.machine.sources, look.into())
    }

    /// A handle that stops the running program from another thread.
    pub fn stopper(&self) -> Stopper {
        Stopper(self.machine.heap.signal.clone())
    }
}

/// What came of changing a program while it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reloaded {
    /// The lines of statements that are new or were changed and have not been run, because
    /// they do something only when the program begins, such as calling a function.
    pub later: Vec<usize>,
}

/// A variable of a program, or a part of one, for a tool that shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Variable {
    /// What it is called: the name of a variable or a field, the key in a map, or the place
    /// in a list.
    pub name: String,
    /// What it is now, if that is a number, a string, a boolean or null.
    pub value: Option<host::Value>,
    /// The same as it could be written in a program, cut short if it is long. For an instance
    /// it is the name of its class.
    pub text: String,
    /// Whether [`Interpreter::variables`] finds more in there.
    pub has_parts: bool,
    /// Whether it can be changed.
    pub can_change: bool,
}

/// A value that is written out in a program.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    /// The file it is in, as reports call it.
    pub file: String,
    /// Where it is there, in bytes.
    pub range: std::ops::Range<usize>,
    /// How it is written.
    pub text: String,
    /// What it is.
    pub value: host::Value,
}

/// What came of a program with tests.
#[derive(Clone, Debug, Default)]
pub struct Tested {
    /// The tests that ran, in order.
    pub tests: Vec<Test>,
    /// How many did not, because of their names.
    pub skipped: usize,
    /// What is wrong outside of any test. The program ended there.
    pub faults: Vec<Fault>,
}

/// What came of a test.
#[derive(Clone, Debug)]
pub struct Test {
    /// What it is called.
    pub name: String,
    /// What the program printed while it ran.
    pub printed: String,
    /// How long it took.
    pub time: Duration,
    /// Why it failed, if it did.
    pub fault: Option<Fault>,
}

/// For a bug in Ghost.
pub(crate) fn broken() -> Fault {
    let help = "this is a bug in Ghost, not in your program; please report it";
    Fault::new(Kind::Internal, "Ghost stopped unexpectedly").with_help(help)
}

/// Stops a program that is running, however busy it is.
#[derive(Clone, Debug)]
pub struct Stopper(Arc<AtomicU8>);

impl Stopper {
    /// Stops the program, which then ends with a fault. Any run after this ends
    /// the same way until [`Stopper::reset`].
    pub fn stop(&self) {
        self.0.fetch_or(STOP, Ordering::Relaxed);
    }

    /// Lets programs run again.
    pub fn reset(&self) {
        self.0.fetch_and(!STOP, Ordering::Relaxed);
    }
}
