//! Functions that wait, and what happens meanwhile.
//!
//! An `async` function runs like any other until it waits for a promise that is not
//! settled. Then its registers are set aside in a [`Paused`], whoever called it gets the
//! promise of what it will give back, and the program goes on. Nothing else runs until the
//! program has nothing more to do itself: then [`Machine::go_through`] goes on with
//! whatever can. So other code only ever runs where the program waits, and a function that
//! never does pays nothing for those that do.
//!
//! The program waits like a function does, with all the files it is importing. One with a
//! `yield` is set aside in its [`Generator`] in the same way.
//!
//! Time passes as [`Clock`] says, and work that takes long is done by threads that never
//! see a value of the program's. What they have to tell comes in through a channel.

use super::{Frame, Machine, stopped};
use crate::bytecode::{Chunk, Nature, Op, Reg};
use crate::fault::{Fault, Frame as TraceFrame, Kind};
use crate::heap::{Heap, Marker, Trace};
use crate::library::Args;
use crate::library::promise::PLACE;
use crate::library::terminal::live::Event;
use crate::machine::reload::Renewal;
use crate::names::Symbol;
use crate::ops::fault;
use crate::source::{Position, Span};
use crate::value::{Function, Gc, Instance, Outcome, Value};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

/// How long a program that waits may take to notice that it has been stopped.
const NAP: Duration = Duration::from_millis(20);

/// What a program prints, where that is kept instead of written.
pub(crate) type Page = Rc<RefCell<Vec<u8>>>;

/// Something that will be known later.
pub(crate) struct Promise {
    pub state: RefCell<State>,
    /// The `async` function that it is of, if it is of one.
    pub maker: Option<Gc<Function>>,
    /// Whether the program may settle it.
    pub is_open: bool,
    /// Whether anything has waited for it.
    pub is_heard: Cell<bool>,
    /// Whether the statement that made it has thrown it away.
    is_dropped: Cell<bool>,
    /// What there is to do when it is stopped, until it is settled: the promise that its
    /// function waits for, a list of promises, a function to call, or the number of a timer
    /// or a job.
    needs: Cell<Value>,
}

impl Promise {
    pub fn is_settled(&self) -> bool {
        !matches!(*self.state.borrow(), State::Waiting(_))
    }
}

pub(crate) enum State {
    /// The functions that wait for it, in the order they began to.
    Waiting(Vec<Gc<Paused>>),
    Done(Value),
    /// What went wrong, and how many calls it had passed through by then.
    Failed(Gc<Instance>, usize),
}

impl Trace for Promise {
    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        match &*self.state.borrow() {
            State::Waiting(paused) => marker.mark_all(paused),
            State::Done(value) => marker.value(*value),
            State::Failed(error, _) => marker.mark(*error),
        }
        marker.mark_all(&self.maker);
        marker.value(self.needs.get());
        None
    }
}

/// A call that is set aside.
struct Call {
    function: Gc<Function>,
    /// What it did when the call began, and does until it ends. The function can have been
    /// changed since then.
    chunk: Rc<Chunk>,
    /// The instruction to carry on with.
    next: usize,
    /// Where its registers begin, counted from those of the first.
    base: usize,
}

/// A function that waits, or the program with the files it is importing. It never changes.
pub(crate) struct Paused {
    /// More than one only for a program, the file that waits being the last.
    calls: Vec<Call>,
    registers: Box<[Value]>,
    /// Where in the last of them the value goes.
    to: Reg,
    /// The imports that are going on.
    imports: Vec<(usize, Symbol)>,
    is_program: bool,
    page: Option<Page>,
}

impl Paused {
    /// The promise of a function that waits.
    fn own(&self) -> Option<Value> {
        let call = self.calls.last().filter(|_| !self.is_program)?;
        self.registers.get(call.base + call.chunk.own as usize).copied()
    }
}

impl Trace for Paused {
    fn extra(&self) -> usize {
        size_of_val(&*self.registers) + size_of_val(&*self.calls)
    }

    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.values(&self.registers);
        for call in &self.calls {
            marker.mark(call.function);
            marker.chunk(&call.chunk);
        }
        None
    }

    fn renewed(&self, _: Gc<Paused>, renewal: &mut Renewal) -> Option<Paused> {
        self.calls.iter().for_each(|call| renewal.forget(&call.chunk));
        None
    }
}

/// What a function with a `yield` has got to.
pub(crate) struct Generator {
    function: Gc<Function>,
    /// As for a [`Call`].
    chunk: Rc<Chunk>,
    pub progress: Cell<Progress>,
    next: Cell<usize>,
    registers: Box<[Cell<Value>]>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Progress {
    Paused,
    Running,
    Over,
}

impl Trace for Generator {
    fn extra(&self) -> usize {
        size_of_val(&*self.registers)
    }

    fn trace(&self, _: usize, marker: &mut Marker) -> Option<usize> {
        marker.mark(self.function);
        marker.chunk(&self.chunk);
        self.registers.iter().for_each(|register| marker.value(register.get()));
        None
    }

    fn renewed(&self, _: Gc<Generator>, renewal: &mut Renewal) -> Option<Generator> {
        renewal.forget(&self.chunk);
        None
    }
}

impl Generator {
    /// Lets go of everything it used.
    fn end(&self, heap: &mut Heap) {
        self.progress.set(Progress::Over);
        self.registers.iter().for_each(|register| heap.assign(register, Value::Unset));
    }
}

/// What came of waiting for a value.
pub(super) enum Waited {
    /// It was there already.
    No,
    Function,
    Program,
}

/// What a thread tells the machine.
pub(crate) enum Arrival {
    /// The work of a number is done, or has panicked.
    Done(u64, thread::Result<Box<dyn Any + Send>>),
    /// Something has happened at the terminal that an app has taken.
    Terminal(Vec<Event>),
    #[cfg(feature = "http")]
    Request(crate::library::http::Job),
}

/// Settles a promise from another thread, with what a [`Finish`] makes of the answer. If it is
/// dropped without one, that gets `()`.
pub(crate) struct Ticket {
    number: u64,
    to: Option<Sender<Arrival>>,
}

impl Ticket {
    #[cfg(feature = "http")]
    pub fn answer(mut self, found: impl Any + Send) {
        self.send(Ok(Box::new(found)));
    }

    fn send(&mut self, outcome: thread::Result<Box<dyn Any + Send>>) {
        if let Some(to) = self.to.take() {
            // The program may have ended.
            let _ = to.send(Arrival::Done(self.number, outcome));
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.send(Ok(Box::new(())));
    }
}

/// Makes something of the program's out of what a thread has found.
type Finish = Box<dyn FnOnce(&mut Machine, Box<dyn Any + Send>) -> Outcome>;

/// Where the time of a program comes from.
enum Clock {
    /// It is as late as this was, and as long as it has been since.
    Real(Duration, Instant),
    /// The host says how much passes.
    Told(Duration),
}

impl Clock {
    fn now(&self) -> Duration {
        match self {
            Clock::Real(then, since) => *then + since.elapsed(),
            Clock::Told(now) => *now,
        }
    }
}

/// When a promise is to be settled. Those of one moment go in the order they were made.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Moment {
    at: Duration,
    number: u64,
}

/// Everything that a machine waits for.
pub(crate) struct Waits {
    /// What can go on, now that a promise is settled.
    ready: VecDeque<(Gc<Paused>, Gc<Promise>)>,
    clock: Clock,
    timers: BinaryHeap<Reverse<Moment>>,
    /// Those that are only looked at in the next turn, or a turn might never end.
    later: Vec<Moment>,
    timed: HashMap<u64, Gc<Promise>>,
    /// What is being worked on, and what to do with what comes of it.
    jobs: HashMap<u64, (Gc<Promise>, Finish)>,
    /// Whether any function was ever stopped while it ran.
    has_stopped_running: bool,
    /// What has to be called because something was stopped.
    calls: Vec<Value>,
    /// How many timers and jobs there have been.
    count: u64,
    channel: Option<(Sender<Arrival>, Receiver<Arrival>)>,
    /// What the program itself waits for.
    program: Option<Gc<Promise>>,
    /// The last value of the program, once it has got to its end.
    answer: Option<Value>,
    /// How many calls were in progress below the program where it runs now, if it does, and
    /// how many imports.
    pub(super) floor: Option<(usize, usize)>,
    /// The time of a turn that a failure has cut short.
    owed: Duration,
}

impl Default for Waits {
    fn default() -> Waits {
        Waits {
            ready: VecDeque::new(),
            clock: Clock::Real(Duration::ZERO, Instant::now()),
            timers: BinaryHeap::new(),
            later: Vec::new(),
            timed: HashMap::new(),
            jobs: HashMap::new(),
            has_stopped_running: false,
            calls: Vec::new(),
            count: 0,
            channel: None,
            program: None,
            answer: None,
            floor: None,
            owed: Duration::ZERO,
        }
    }
}

impl Waits {
    pub fn trace(&self, marker: &mut Marker) {
        for (paused, promise) in &self.ready {
            marker.mark(*paused);
            marker.mark(*promise);
        }
        marker.mark_all(self.timed.values());
        marker.mark_all(self.jobs.values().map(|job| &job.0));
        marker.mark_all(&self.program);
        marker.values(&self.calls);
        self.answer.iter().for_each(|answer| marker.value(*answer));
    }

    fn channel(&mut self) -> &(Sender<Arrival>, Receiver<Arrival>) {
        self.channel.get_or_insert_with(channel)
    }

    /// Where a thread sends what it has to tell.
    pub fn sender(&mut self) -> Sender<Arrival> {
        self.channel().0.clone()
    }

    /// Lets go of a timer or a job. A thread that is at work is not stopped, but nobody
    /// hears of what it finds.
    fn forget(&mut self, number: u64) {
        self.jobs.remove(&number);
        self.timed.remove(&number);
        // Most of the moments may be of timers that were stopped.
        if self.timers.len() > 64 + 2 * self.timed.len() {
            self.timers.retain(|moment| self.timed.contains_key(&moment.0.number));
        }
    }

    pub fn number(&mut self) -> u64 {
        self.count += 1;
        self.count
    }
}

// Promises

impl Machine {
    /// Gives an instance of `Promise` what it needs to be one.
    pub fn prepare_promise(
        &mut self,
        instance: Gc<Instance>,
        maker: Option<Gc<Function>>,
        is_open: bool,
    ) -> Gc<Promise> {
        let promise = self.heap.add(Promise {
            state: RefCell::new(State::Waiting(Vec::new())),
            maker,
            is_open,
            is_heard: Cell::new(false),
            is_dropped: Cell::new(false),
            needs: Cell::new(Value::Null),
        });
        instance.set(&mut self.heap, PLACE, Value::Promise(promise));
        promise
    }

    /// Makes one that the program can't settle, unless it is open.
    pub fn new_promise(&mut self, is_open: bool) -> (Value, Gc<Promise>) {
        let class = self.promise.expect("it was made at the start");
        let instance = self.heap.add(Instance::new(class));
        (Value::Instance(instance), self.prepare_promise(instance, None, is_open))
    }

    /// Settles a promise, unless something has. It answers whether it did.
    pub fn settle(&mut self, promise: Gc<Promise>, outcome: Result<Value, Gc<Instance>>) -> bool {
        if promise.is_settled() {
            return false;
        }
        self.heap.assign(&promise.needs, Value::Null);
        let state = match outcome {
            Ok(value) => State::Done(value),
            Err(error) => {
                let passed = self.raised(error).fault.borrow().trace.len();
                State::Failed(error, passed)
            }
        };
        let has_failed = outcome.is_err();
        let State::Waiting(waiting) = promise.state.replace(state) else {
            unreachable!("that was just seen")
        };
        for paused in waiting {
            self.heap.lose_object(paused);
            self.waits.ready.push_back((paused, promise));
        }
        if has_failed && !promise.is_heard.get() {
            if promise.is_dropped.get() {
                self.heap.lost.push(promise);
            } else {
                self.heap.failed.push(promise);
            }
        }
        true
    }

    /// Says what there is to do when a promise is stopped.
    pub fn need(&mut self, promise: Gc<Promise>, needs: Value) {
        if !promise.is_settled() {
            self.heap.assign(&promise.needs, needs);
        }
    }

    /// Settles a promise with null and ends what would have settled it: the function it is
    /// of stays where it waits, and what it waits for is stopped as well, unless anything
    /// else waits for that, too. What the program settles itself is left alone, and so is a
    /// function that is running. It answers whether the promise was still open.
    pub fn stop(&mut self, first: Gc<Promise>) -> bool {
        let is_open = !first.is_settled();
        self.waits.has_stopped_running |= self.is_running(first);
        let mut left = vec![first];
        while let Some(promise) = left.pop() {
            let needs = promise.needs.get();
            if !self.settle(promise, Ok(Value::Null)) {
                continue;
            }
            match needs {
                Value::Integer(number) => self.waits.forget(number as u64),
                Value::Function(_) => self.waits.calls.push(needs),
                Value::List(list) => {
                    let parts = list.snapshot().into_iter().filter_map(|it| self.promise_in(it));
                    left.extend(parts);
                }
                Value::Promise(other) => {
                    self.stop_waiting(promise, other);
                    if self.is_only_for_that(other) {
                        left.push(other);
                    }
                }
                _ => {}
            }
        }
        is_open
    }

    /// Takes the function that a promise is of off those that wait for another one.
    fn stop_waiting(&mut self, promise: Gc<Promise>, other: Gc<Promise>) {
        if let State::Waiting(waiting) = &mut *other.state.borrow_mut() {
            let own = |paused: &Gc<Paused>| self.promise_in(paused.own()?);
            let Some(place) = waiting.iter().position(|it| own(it) == Some(promise)) else {
                return;
            };
            let paused = waiting.remove(place);
            self.heap.lose_object(paused);
        }
    }

    /// Whether a promise can be stopped now that something no longer waits for it.
    fn is_only_for_that(&self, promise: Gc<Promise>) -> bool {
        let is_ours = !promise.is_open || !matches!(promise.needs.get(), Value::Null);
        let is_wanted = match &*promise.state.borrow() {
            State::Waiting(waiting) => !waiting.is_empty(),
            _ => true,
        };
        is_ours && !is_wanted && !self.is_running(promise)
    }

    /// Whether the function that a promise is of is among the calls in progress.
    fn is_running(&self, promise: Gc<Promise>) -> bool {
        (0..self.frames.len()).any(|place| self.promise_of(place) == Some(promise))
    }

    /// Notes that nobody will ever look at a value, which only matters for a promise.
    pub fn drop_answer(&mut self, answer: Value) {
        if let Some(promise) = self.promise_in(answer) {
            self.drop_promise(promise);
        }
    }

    fn drop_promise(&mut self, promise: Gc<Promise>) {
        promise.is_dropped.set(true);
        let has_failed = matches!(*promise.state.borrow(), State::Failed(..));
        if has_failed && !promise.is_heard.get() {
            self.heap.failed.retain(|failed| *failed != promise);
            self.heap.lost.push(promise);
        }
    }

    /// The fault of a promise that failed, for whoever has waited for it.
    fn failure(&mut self, promise: Gc<Promise>) -> Box<Fault> {
        let State::Failed(error, passed) = *promise.state.borrow() else {
            unreachable!("only one that failed is asked")
        };
        let mut fault = self.throw(Value::Instance(error));
        // It may have been waited for by others, and been through more calls there.
        fault.trace.truncate(passed);
        if let Some(maker) = promise.maker {
            let position = self.position();
            // How the library waits for itself is nothing to see.
            if maker.chunk.source.is_some() || position.is_some() {
                let frame = TraceFrame::awaited(self.called(maker), position);
                *fault = fault.with_frame(frame);
            }
        }
        fault
    }

    /// The fault of a promise that failed and that nobody has waited for, if there is one.
    pub fn unheard(&mut self) -> Option<Box<Fault>> {
        while !self.heap.lost.is_empty() {
            let promise = self.heap.lost.remove(0);
            if !promise.is_heard.replace(true) {
                let mut fault = self.failure(promise);
                fault.is_thrown = false;
                if let Some(maker) = promise.maker
                    && fault.help.is_none()
                {
                    let called = self.called(maker);
                    let called = called.map_or("this function".into(), |name| format!("`{name}`"));
                    let help = format!("nothing waits for {called}; with `await` it can be caught");
                    fault.help = Some(help);
                }
                self.thrown = None;
                return Some(fault);
            }
        }
        None
    }

    /// What reports call a function, from the way it was declared.
    pub(super) fn called(&self, function: Gc<Function>) -> Option<String> {
        let name = self.names.text(function.chunk.name?);
        Some(match function.home.get() {
            Some(class) if function.chunk.is_method => format!("{}.{name}()", class.body.name),
            _ => format!("{name}()"),
        })
    }

    /// The promise of the call on top, once it has made it.
    fn own_promise(&self) -> Option<Gc<Promise>> {
        self.promise_of(self.frames.len().checked_sub(1)?)
    }

    /// The promise of one of the calls in progress.
    fn promise_of(&self, place: usize) -> Option<Gc<Promise>> {
        self.promise_in(self.own_of(place, Nature::Async)?)
    }

    /// What the call on top answers, if it is of a function of that nature and has begun.
    fn own(&self, nature: Nature) -> Option<Value> {
        self.own_of(self.frames.len().checked_sub(1)?, nature)
    }

    fn own_of(&self, place: usize, nature: Nature) -> Option<Value> {
        let frame = &self.frames[place];
        let chunk = &frame.function.chunk;
        (chunk.nature == nature).then(|| self.stack[frame.base + chunk.own as usize])
    }
}

// Pausing and going on

impl Machine {
    /// Makes what a call of an `async` function answers.
    #[inline(never)]
    pub(super) fn begin_waiting(&mut self, own: Reg) {
        let maker = self.frames.last().map(|frame| frame.function);
        let class = self.promise.expect("it was made at the start");
        let instance = self.heap.add(Instance::new(class));
        self.prepare_promise(instance, maker, false);
        self.set(own, Value::Instance(instance));
    }

    /// Settles the promise of the call on top, which answers it if it is still being called.
    #[inline(never)]
    pub(super) fn settle_own(&mut self, value: Value) {
        let promise = self.own_promise().expect("it was made when the call began");
        self.settle(promise, Ok(value));
        self.answer_own();
    }

    fn answer_own(&mut self) {
        let own = self.own(Nature::Async).expect("it is an `async` function");
        self.set(0, own);
    }

    /// Waits for a value, if it is a promise. What comes of it goes to a register, unless
    /// the function or the program was set aside.
    #[inline(never)]
    pub(super) fn wait(&mut self, to: Reg, value: Value) -> Outcome<Waited> {
        let Some(promise) = self.promise_in(value) else {
            self.set(to, value);
            return Ok(Waited::No);
        };
        // Whether it was stopped while it ran.
        if self.waits.has_stopped_running && self.own_promise().is_some_and(|own| own.is_settled())
        {
            if self.is_only_for_that(promise) {
                self.stop(promise);
            }
            self.answer_own();
            return Ok(Waited::Function);
        }
        let known = match *promise.state.borrow() {
            State::Done(value) => Some(Ok(value)),
            State::Failed(..) => Some(Err(())),
            State::Waiting(_) => None,
        };
        match known {
            Some(Ok(value)) => {
                self.set(to, value);
                return Ok(Waited::No);
            }
            Some(Err(())) => {
                promise.is_heard.set(true);
                return Err(self.failure(promise));
            }
            None => {}
        }
        let is_program = self.own(Nature::Async).is_none();
        let (first, imports) = if is_program { self.program_calls(self.floor)? } else { (0, 0) };
        let first = if is_program { first } else { self.frames.len() - 1 };
        promise.is_heard.set(true);

        let start = self.frames[first].base;
        let calls = self.frames[first..].iter().map(|frame| Call {
            function: frame.function,
            chunk: frame.function.chunk.clone(),
            next: frame.next(),
            base: frame.base - start,
        });
        let calls = calls.collect();
        let imports = if is_program { self.files.set_aside(imports) } else { Vec::new() };
        let paused = Paused {
            calls,
            registers: self.stack[start..self.above()].into(),
            to,
            imports,
            is_program,
            page: self.page.clone(),
        };
        let paused = self.heap.add(paused);
        if let State::Waiting(waiting) = &mut *promise.state.borrow_mut() {
            waiting.push(paused);
        }
        if let Some(own) = self.own_promise() {
            self.heap.assign(&own.needs, Value::Promise(promise));
        }
        if is_program {
            self.frames.truncate(first);
            self.waits.program = Some(promise);
            return Ok(Waited::Program);
        }
        self.note_dropped();
        self.answer_own();
        Ok(Waited::Function)
    }

    /// Where the calls of the program begin and how many imports there were before it, if
    /// all that is in progress can be set aside with it.
    fn program_calls(&self, floor: usize) -> Outcome<(usize, usize)> {
        let refuse = |message: &str, help: &str| {
            Err(Box::new(Fault::new(Kind::Value, message).with_help(help)))
        };
        let all_files = self.frames[floor..].iter().all(|frame| frame.function.chunk.is_file);
        match self.waits.floor {
            Some((first, imports)) if first == floor && all_files => Ok((first, imports)),
            _ if self.files.is_importing() => refuse(
                "a file that is imported inside a function can't `await`",
                "import it at the top of a file, where the program can wait for it",
            ),
            _ => refuse(
                "text that `ghost.execute()` runs can't `await`",
                "have it call an `async` function, and wait for what it answers",
            ),
        }
    }

    /// Notes it if whatever calls the function in Rust that is running does nothing with
    /// its answer.
    pub fn note_answered(&mut self, answer: Value) {
        let reached = self.reached();
        let is_dropped = self
            .frames
            .last()
            .is_some_and(|frame| frame.function.chunk.dropped.binary_search(&reached).is_ok());
        if is_dropped {
            self.drop_answer(answer);
        }
    }

    /// Notes it if whatever called the function on top does nothing with the answer.
    fn note_dropped(&mut self) {
        let count = self.frames.len();
        if count < self.floor + 2 {
            return;
        }
        let caller = &self.frames[count - 2];
        let reached = (caller.next() as u32).wrapping_sub(1);
        if caller.function.chunk.dropped.binary_search(&reached).is_ok()
            && let Some(promise) = self.own_promise()
        {
            self.drop_promise(promise);
        }
    }

    /// Ends the call on top, if it is of an `async` function, by handing a fault to whoever
    /// waits for it. It answers whether it did.
    pub(super) fn fail_own(&mut self, fault: Box<Fault>) -> Result<(), Box<Fault>> {
        let Some(promise) = self.own_promise().filter(|own| !fault.is_final && !own.is_settled())
        else {
            // What fails after it was stopped is nobody else's to hear of.

            return Err(fault);
        };
        let Value::Instance(error) = self.caught(fault) else {
            unreachable!("an error is an instance")
        };
        self.settle(promise, Err(error));
        self.note_dropped();
        self.answer_own();
        self.frames.pop();
        Ok(())
    }

    /// The function of a call that goes on, which does what it did when the call began.
    fn as_begun(&mut self, function: Gc<Function>, chunk: &Rc<Chunk>) -> Gc<Function> {
        if Rc::ptr_eq(&function.chunk, chunk) {
            return function;
        }
        let before = Function { chunk: chunk.clone(), ..(*function).clone() };
        self.heap.add(before)
    }

    /// Goes on with what was set aside, now that its promise is settled. `above` is the
    /// first place on the stack that nothing in progress uses.
    fn resume(&mut self, paused: Gc<Paused>, promise: Gc<Promise>, above: usize) -> Outcome<()> {
        if let Some(own) = paused.own().and_then(|own| self.promise_in(own)) {
            if own.is_settled() {
                return Ok(());
            }
            self.heap.assign(&own.needs, Value::Null);
        }
        let floor = self.frames.len();
        let start = self.above().max(above);
        let end = start + paused.registers.len();
        if end > self.stack.len() {
            self.grow(end);
        }
        self.stack[start..end].copy_from_slice(&paused.registers);
        for call in &paused.calls {
            let function = self.as_begun(call.function, &call.chunk);
            let pc = place_in(function, call.next);
            self.frames.push(Frame { function, pc, base: start + call.base });
        }
        let page = std::mem::replace(&mut self.page, paused.page.clone());
        let outer = self.waits.floor;
        // Nothing holds what was set aside any more, so it is gone once the program goes on.
        let is_program = paused.is_program;
        if is_program {
            self.waits.program = None;
            self.waits.floor = Some((floor, self.files.go_on(&paused.imports)));
        }

        let known = match *promise.state.borrow() {
            State::Done(value) => Ok(value),
            _ => Err(()),
        };
        let failed = match known {
            Ok(value) => {
                self.set(paused.to, value);
                None
            }
            Err(()) => Some(self.failure(promise)),
        };
        let outcome = self.run_from(floor, failed);

        self.page = page;
        self.waits.floor = outer;
        match outcome {
            Ok(answer) => {
                if is_program && !answer.is_unset() {
                    self.waits.answer = Some(answer);
                }
                Ok(())
            }
            // Whatever called what runs this can't do anything about the program.
            Err(fault) if floor > 0 => Err(fault.finally()),
            Err(fault) => Err(fault),
        }
    }
}

// Generators

impl Machine {
    /// Makes what a call of a function with a `yield` answers, with the call set aside in it.
    #[inline(never)]
    pub(super) fn begin_generator(&mut self, own: Reg) {
        let class = self.generator.expect("it was made at the start");
        let instance = self.heap.add(Instance::new(class));
        self.set(own, Value::Instance(instance));
        let frame = self.frames.last().expect("something is running");
        let registers = &self.stack[frame.base..frame.base + frame.function.chunk.registers];
        let generator = Generator {
            function: frame.function,
            chunk: frame.function.chunk.clone(),
            progress: Cell::new(Progress::Paused),
            next: Cell::new(frame.next()),
            registers: registers.iter().map(|value| Cell::new(*value)).collect(),
        };
        let generator = self.heap.add(generator);
        instance.set(&mut self.heap, PLACE, Value::Generator(generator));
        self.set(0, Value::Instance(instance));
    }

    fn own_generator(&self) -> Option<Gc<Generator>> {
        self.generator_in(self.own(Nature::Generator)?)
    }

    /// Goes on with a generator, whose next value the call on top wants. It answers false
    /// if there are no more.
    #[inline(never)]
    pub(super) fn resume_generator(
        &mut self,
        generator: Gc<Generator>,
        above: usize,
    ) -> Outcome<bool> {
        match generator.progress.get() {
            Progress::Paused => {}
            Progress::Over => return Ok(false),
            Progress::Running => {
                let help = "something it called has asked it for its next value";
                let fault = Fault::new(Kind::Value, "this generator is running already");
                return Err(Box::new(fault.with_help(help)));
            }
        }
        if self.frames.len() > super::MAX_CALLS {
            return Err(super::too_deep());
        }
        generator.progress.set(Progress::Running);
        let start = self.above().max(above);
        let end = start + generator.registers.len();
        if end > self.stack.len() {
            self.grow(end);
        }
        for (place, register) in self.stack[start..end].iter_mut().zip(&generator.registers) {
            *place = register.get();
        }
        let function = self.as_begun(generator.function, &generator.chunk);
        let pc = place_in(function, generator.next.get());
        self.frames.push(Frame { function, pc, base: start });
        Ok(true)
    }

    /// Sets the generator that is on top aside again.
    #[inline(never)]
    pub(super) fn pause_generator(&mut self) {
        let generator = self.own_generator().expect("it was made when the call began");
        let frame = self.frames.pop().expect("it is running");
        for (place, register) in self.stack[frame.base..].iter().zip(&generator.registers) {
            self.heap.assign(register, *place);
        }
        generator.next.set(frame.next());
        generator.progress.set(Progress::Paused);
    }

    /// Ends the generator that is on top, if there is one. It is still a call in progress.
    pub(super) fn end_generator(&mut self) -> bool {
        let generator = self.own_generator();
        generator.inspect(|generator| generator.end(&mut self.heap)).is_some()
    }

    /// The next value of a generator, for a function written in Rust.
    pub fn next_of(&mut self, caller: Args, generator: Gc<Generator>) -> Outcome<Option<Value>> {
        self.check_callbacks(caller)?;
        let floor = self.frames.len();
        if !self.resume_generator(generator, caller.start + caller.count)? {
            return Ok(None);
        }
        self.callbacks += 1;
        let outcome = self.run(floor);
        self.callbacks -= 1;
        let value = outcome?;
        Ok((generator.progress.get() != Progress::Over).then_some(value))
    }
}

#[cfg(feature = "http")]
impl Generator {
    /// Where it has stopped, which is after a `yield`.
    pub fn position(&self) -> Option<Position> {
        place(&self.chunk, self.next.get())
    }
}

/// The instruction that far into a function. It comes from all of its code, because a loop
/// goes back from there.
fn place_in(function: Gc<Function>, next: usize) -> *const Op {
    let code = &function.chunk.code;
    debug_assert!(next < code.len());
    code.as_ptr().wrapping_add(next)
}

impl Frame {
    /// How far into its code the next instruction is.
    pub(super) fn next(&self) -> usize {
        // SAFETY: `pc` is inside the code of its own function, or just past it.
        unsafe { self.pc.offset_from(self.function.chunk.code.as_ptr()) as usize }
    }
}

// Time and work

impl Machine {
    /// Forgets everything that another program was waiting for.
    pub fn forget_waits(&mut self) {
        self.close_terminal(true);
        #[cfg(feature = "http")]
        self.serving.close();
        self.programs.stop();
        let clock = Clock::Real(Duration::ZERO, Instant::now());
        self.waits = Waits { clock, count: self.waits.count, ..Waits::default() };
        self.heap.failed.clear();
        self.heap.lost.clear();
    }

    /// A promise that is settled with null after some time.
    pub fn timer(&mut self, time: Duration) -> Value {
        let (value, promise) = self.new_promise(false);
        let number = self.waits.number();
        promise.needs.set(Value::Integer(number as i64));
        let moment = Moment { at: self.waits.clock.now().saturating_add(time), number };
        self.waits.timed.insert(number, promise);
        if time.is_zero() && matches!(self.waits.clock, Clock::Told(_)) {
            self.waits.later.push(moment);
        } else {
            self.waits.timers.push(Reverse(moment));
        }
        value
    }

    /// A promise of what a thread finds out. Only `finish` sees anything of the program.
    pub fn work(
        &mut self,
        job: impl FnOnce() -> Box<dyn Any + Send> + Send + 'static,
        finish: impl FnOnce(&mut Machine, Box<dyn Any + Send>) -> Outcome + 'static,
    ) -> Value {
        let (value, mut ticket) = self.ticket(finish);
        thread::spawn(move || {
            ticket.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)));
        });
        value
    }

    /// A promise that whoever has the ticket settles, on any thread.
    pub fn ticket(
        &mut self,
        finish: impl FnOnce(&mut Machine, Box<dyn Any + Send>) -> Outcome + 'static,
    ) -> (Value, Ticket) {
        let (value, promise) = self.new_promise(false);
        let number = self.waits.number();
        promise.needs.set(Value::Integer(number as i64));
        let to = Some(self.waits.sender());
        self.waits.jobs.insert(number, (promise, Box::new(finish)));
        (value, Ticket { number, to })
    }

    /// Whether nothing is going to happen by itself.
    fn is_idle(&self) -> bool {
        #[cfg(feature = "http")]
        if self.serving.is_open() {
            return false;
        }
        self.waits.timed.is_empty() && self.waits.jobs.is_empty() && !self.is_listening()
    }

    /// How late it is by the clock that timers go by.
    pub fn time(&self) -> Duration {
        self.waits.clock.now()
    }

    /// Settles the timer that is due first, if one is.
    fn ring(&mut self) -> bool {
        let now = self.waits.clock.now();
        let Some(Reverse(moment)) = self.waits.timers.pop_if_due(now) else { return false };
        if let Some(promise) = self.waits.timed.remove(&moment.number) {
            self.settle(promise, Ok(Value::Null));
        }
        true
    }

    /// Takes in one thing from a thread, waiting for it up to some time.
    fn receive(&mut self, time: Duration) -> bool {
        let Some((_, receiver)) = &self.waits.channel else {
            thread::sleep(time);
            return false;
        };
        let arrival = match receiver.recv_timeout(time) {
            Ok(arrival) => arrival,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
        };
        match arrival {
            Arrival::Done(number, outcome) => {
                let Some((promise, finish)) = self.waits.jobs.remove(&number) else { return true };
                let outcome = match outcome {
                    Ok(found) => finish(self, found),
                    Err(_) => Err(Box::new(crate::interpreter::broken())),
                };
                self.settle_with(promise, outcome);
            }
            Arrival::Terminal(events) => self.hear(events),
            #[cfg(feature = "http")]
            Arrival::Request(job) => self.serving.waiting.push_back(job),
        }
        true
    }

    /// Settles a promise with what came of something written in Rust.
    pub fn settle_with(&mut self, promise: Gc<Promise>, outcome: Outcome) -> bool {
        let outcome = outcome.map_err(|fault| match self.caught(fault) {
            Value::Instance(error) => error,
            _ => unreachable!("an error is an instance"),
        });
        self.settle(promise, outcome)
    }

    /// Calls what has to be called because something was stopped.
    pub fn tidy(&mut self, caller: Args) -> Outcome<()> {
        while let Some(call) = self.waits.calls.pop() {
            let answer = self.call(caller, call, &[])?;
            self.drop_answer(answer);
        }
        Ok(())
    }

    /// Goes on with everything that can, until there is nothing that does.
    fn go_through(&mut self, above: usize) -> Outcome<()> {
        loop {
            #[cfg_attr(not(feature = "http"), expect(clippy::never_loop))]
            while let Some(fault) = self.unheard() {
                // One mistake shouldn't take a server away from everybody else.
                #[cfg(feature = "http")]
                if self.serving.is_open() && !fault.is_final {
                    self.report(*fault);
                    continue;
                }
                return Err(fault);
            }
            if self.is_signalled() && self.attend() {
                return Err(stopped());
            }
            self.tidy(Args { name: "promise.stop()", start: above, count: 0 })?;
            #[cfg(feature = "http")]
            {
                if self.serving.is_watched() && self.is_told_to_end() {
                    self.exit = Some(0);
                    return Err(fault(Kind::System, "the program was ended").finally());
                }
                self.serve(above)?;
            }
            let Some((paused, promise)) = self.waits.ready.pop_front() else { return Ok(()) };
            self.resume(paused, promise, above)?;
            self.stir();
        }
    }

    /// Lets time pass, by the clock of this machine, until something is so. It answers false
    /// if nothing is left that could make it so.
    fn pass(&mut self, above: usize, is_so: impl Fn(&Machine) -> bool) -> Outcome<bool> {
        loop {
            self.go_through(above)?;
            if is_so(self) {
                return Ok(true);
            }
            if self.receive(Duration::ZERO) | self.ring() | self.tell_app() {
                continue;
            }
            if self.is_idle() {
                return Ok(false);
            }
            self.rest(NAP);
        }
    }

    /// Does nothing until something happens, or some time has passed.
    fn rest(&mut self, most: Duration) {
        // What has been printed should be seen by now.
        self.flush();
        let now = self.waits.clock.now();
        let due = self.waits.timers.peek().map(|first| first.0.at.saturating_sub(now));
        let most = self.time_to_draw().map_or(most, |time| time.min(most));
        self.receive(due.map_or(most, |due| due.min(most)));
    }

    /// The same as [`Machine::pass`], even where the host says how late it is.
    fn pass_really(&mut self, above: usize, is_so: impl Fn(&Machine) -> bool) -> Outcome<bool> {
        let was_told = matches!(self.waits.clock, Clock::Told(_));
        if was_told {
            self.waits.clock = Clock::Real(self.waits.clock.now(), Instant::now());
            self.look_at_later();
        }
        let outcome = self.pass(above, is_so);
        if was_told {
            self.waits.clock = Clock::Told(self.waits.clock.now());
        }
        outcome
    }

    fn look_at_later(&mut self) {
        let later = std::mem::take(&mut self.waits.later);
        self.waits.timers.extend(later.into_iter().map(Reverse));
    }

    /// Goes on with what can by now, for a function written in Rust.
    pub fn go_on_with_rest(&mut self, caller: Args) -> Outcome<()> {
        self.check_callbacks(caller)?;
        self.callbacks += 1;
        let outcome = self.go_through(caller.start + caller.count);
        self.callbacks -= 1;
        outcome
    }

    /// What a value comes to, if it is a promise. Everything else goes on meanwhile, but not
    /// the function written in Rust that wants to know.
    pub fn wait_here(&mut self, caller: Args, value: Value) -> Outcome {
        let Some(promise) = self.promise_in(value) else { return Ok(value) };
        promise.is_heard.set(true);
        self.check_callbacks(caller)?;
        self.held.push(value);
        self.callbacks += 1;
        let is_settled = |_: &Machine| !matches!(*promise.state.borrow(), State::Waiting(_));
        let outcome = self.pass_really(caller.start + caller.count, is_settled);
        self.callbacks -= 1;
        match outcome? {
            true => self.come_to(promise).expect("it is settled"),
            false => Err(stuck()),
        }
    }

    /// What a promise has come to, if it is settled. Whoever asks has waited for it.
    pub fn come_to(&mut self, promise: Gc<Promise>) -> Option<Outcome> {
        let value = match *promise.state.borrow() {
            State::Waiting(_) => return None,
            State::Done(value) => Some(value),
            State::Failed(..) => None,
        };
        promise.is_heard.set(true);
        Some(value.ok_or_else(|| self.failure(promise)))
    }

    /// Goes on with the program until nothing is left to do, and answers its last value.
    pub fn finish(&mut self) -> Outcome<()> {
        self.pass_really(0, |_| false)?;
        if let Some(fault) = self.stuck_program() {
            return Err(fault);
        }
        // Nobody is going to wait for these any more.
        let failed = std::mem::take(&mut self.heap.failed);
        self.heap.lost.extend(failed);
        self.unheard().map_or(Ok(()), Err)
    }

    /// Goes on until the program has got to its end, which is all that is wanted of it, and
    /// answers its last value.
    pub fn finish_program(&mut self) -> Outcome {
        self.pass_really(0, |machine| machine.waits.program.is_none())?;
        match self.waits.answer.take() {
            Some(answer) => Ok(answer),
            None => Err(self.stuck_program().unwrap_or_else(stuck)),
        }
    }

    /// Waits for what a statement waits for that was run while the program is being changed.
    /// If that fails, nobody asks for it again.
    pub(super) fn finish_statement(&mut self) -> Outcome<()> {
        if !self.program_waits() {
            return Ok(());
        }
        let outcome = self.finish_program();
        self.waits.program = None;
        outcome.map(drop)
    }

    /// Lets some time pass, and goes on with whatever that is the time for. It answers
    /// whether anything else is going to happen by itself.
    pub fn turn(&mut self, time: Duration) -> Outcome<bool> {
        self.frames.clear();
        self.stack_start = super::stack_address();
        self.code.begins_at(self.stack_start);
        self.floor = 0;
        // What a failure has cut off is made up for.
        let end = self.waits.clock.now() + time + std::mem::take(&mut self.waits.owed);
        self.look_at_later();
        for answer in self.host.take_dropped() {
            self.drop_answer(answer);
        }
        loop {
            if let Err(fault) = self.go_through(0) {
                self.waits.owed = end - self.waits.clock.now();
                return Err(fault);
            }
            if self.receive_now() | self.tell_app() {
                continue;
            }
            // Each timer finds the clock at its own time, so that a program does the same
            // however long the turns are.
            let at = self.waits.timers.peek().map(|first| first.0.at).filter(|at| *at <= end);
            self.waits.clock = Clock::Told(at.unwrap_or(end).max(self.waits.clock.now().min(end)));
            if !self.ring() {
                return Ok(!self.is_idle());
            }
        }
    }

    fn receive_now(&mut self) -> bool {
        self.waits.channel.is_some() && self.receive(Duration::ZERO)
    }

    /// Says that time only passes in turns.
    pub fn stop_clock(&mut self) {
        self.waits.clock = Clock::Told(self.waits.clock.now());
    }

    /// Whether the program itself waits, outside of any function.
    pub fn program_waits(&self) -> bool {
        self.waits.program.is_some()
    }

    /// Notes what the program answered, if it has got to its end.
    pub(super) fn note_answer(&mut self, answer: Value) {
        self.waits.answer = (!answer.is_unset()).then_some(answer);
    }

    /// What is wrong if the program waits for something that is never going to happen.
    fn stuck_program(&mut self) -> Option<Box<Fault>> {
        let promise = self.waits.program.take()?;
        let mut fault = stuck();
        if let State::Waiting(waiting) = &*promise.state.borrow() {
            let program = waiting.iter().find(|paused| paused.is_program);
            let call = program.and_then(|program| program.calls.last());
            fault.position = call.and_then(|call| place(&call.chunk, call.next));
        }
        Some(fault)
    }
}

/// Where the instruction before one is.
fn place(chunk: &Chunk, next: usize) -> Option<Position> {
    let span = *chunk.spans.get(next.checked_sub(1)?)?;
    (span != Span::default()).then_some(Position { source: chunk.source?, span })
}

fn stuck() -> Box<Fault> {
    let mut stuck = fault(Kind::Value, "this promise is never going to be settled");
    stuck.help = Some("nothing is left in the program that could settle it".into());
    stuck
}

/// Taking the first moment there is, if it has come.
trait Due {
    fn pop_if_due(&mut self, now: Duration) -> Option<Reverse<Moment>>;
}

impl Due for BinaryHeap<Reverse<Moment>> {
    fn pop_if_due(&mut self, now: Duration) -> Option<Reverse<Moment>> {
        if self.peek()?.0.at <= now { self.pop() } else { None }
    }
}
