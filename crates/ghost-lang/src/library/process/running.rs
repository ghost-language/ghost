//! A program that has been started, and the threads that listen to it. Nothing here knows of
//! the program in Ghost.

use crate::ops::MAX_TEXT;
use std::io::{self, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How much is kept that nobody has asked for yet. Then the program has to wait with what it
/// prints, and of its errors only the last are kept.
const KEPT: usize = 16 << 20;
/// How long a program has to end by itself once it is asked to.
const GRACE: Duration = Duration::from_secs(5);

/// How a program has ended.
#[derive(Clone, Debug)]
pub(super) enum End {
    Code(i32),
    /// Because it was stopped, for which it has a code as well.
    Stopped,
    /// It took longer than it was given.
    Late,
    /// It has printed more than there is room for.
    TooMuch,
}

pub(super) struct Running {
    pub id: u32,
    child: Mutex<Child>,
    input: Mutex<Option<Sender<Vec<u8>>>>,
    state: Mutex<State>,
    /// Told whenever anything in the state is different.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    output: Printed,
    errors: Printed,
    /// How many of its two outputs may still bring something.
    open: usize,
    /// Whether everything it prints is asked for.
    is_wanted: bool,
    /// Why it is to end, before it has.
    reason: Option<End>,
    end: Option<End>,
}

/// What has been printed and not been read.
#[derive(Default)]
struct Printed {
    bytes: Vec<u8>,
    /// Where what has not been read begins, and up to where there is no end of a line.
    start: usize,
    seen: usize,
}

impl Printed {
    fn len(&self) -> usize {
        self.bytes.len() - self.start
    }

    /// Whether somebody has asked for a line and all that is there is the beginning of it. Then
    /// nothing is read before more of it comes, however much there is.
    fn is_unfinished(&self) -> bool {
        self.seen == self.bytes.len()
    }

    /// The next line, if all of it is there. `is_over` says that there is nothing to come.
    fn line(&mut self, is_over: bool) -> Option<Vec<u8>> {
        let end = self.bytes[self.seen..].iter().position(|byte| *byte == b'\n');
        let (end, next) = match end {
            Some(end) => (self.seen + end, self.seen + end + 1),
            None if is_over && self.len() > 0 => (self.bytes.len(), self.bytes.len()),
            None => {
                self.seen = self.bytes.len();
                return None;
            }
        };
        let line = &self.bytes[self.start..end];
        let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
        (self.start, self.seen) = (next, next);
        // Moving the rest costs something, so it has to be worth it.
        if self.start > self.bytes.len() / 2 {
            self.bytes.drain(..self.start);
            (self.start, self.seen) = (0, 0);
        }
        Some(line)
    }

    fn take(&mut self) -> Vec<u8> {
        let mut bytes = std::mem::take(&mut self.bytes);
        bytes.drain(..self.start);
        bytes.shrink_to_fit();
        (self.start, self.seen) = (0, 0);
        bytes
    }
}

/// Goes on where another thread has failed, because whatever is in there is whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    /// Starts a program. Unless it `has_terminal`, what it prints is kept here.
    pub fn start(mut command: Command, has_terminal: bool) -> io::Result<Arc<Running>> {
        if !has_terminal {
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        }
        let mut child = command.spawn()?;
        let (input, output, errors) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let open = usize::from(output.is_some()) + usize::from(errors.is_some());
        let running = Arc::new(Running {
            id: child.id(),
            child: Mutex::new(child),
            input: Mutex::new(input.map(writer)),
            state: Mutex::new(State { open, ..State::default() }),
            changed: Condvar::new(),
        });
        if let Some(output) = output {
            let running = running.clone();
            thread::spawn(move || running.listen(output, false));
        }
        if let Some(errors) = errors {
            let running = running.clone();
            thread::spawn(move || running.listen(errors, true));
        }
        let watched = running.clone();
        thread::spawn(move || watched.watch());
        Ok(running)
    }

    /// Takes in what is printed, as long as anything comes.
    fn listen(&self, mut from: impl Read, is_errors: bool) {
        let mut part = vec![0; 1 << 16];
        loop {
            let count = match from.read(&mut part) {
                Ok(0) => break,
                Ok(count) => count,
                Err(why) if why.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let mut state = lock(&self.state);
            while !is_errors
                && !state.is_wanted
                && state.reason.is_none()
                && state.output.len() >= KEPT
                && !state.output.is_unfinished()
            {
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
            let is_wanted = state.is_wanted;
            let printed = if is_errors { &mut state.errors } else { &mut state.output };
            printed.bytes.extend_from_slice(&part[..count]);
            if is_errors && !is_wanted && printed.len() > 2 * KEPT {
                printed.bytes.drain(..KEPT);
            }
            if printed.len() > MAX_TEXT {
                drop(state);
                self.stop(End::TooMuch);
                break;
            }
            drop(state);
            self.changed.notify_all();
        }
        lock(&self.state).open -= 1;
        self.changed.notify_all();
    }

    /// Finds out how the program ends.
    fn watch(&self) {
        let mut pause = Duration::from_micros(50);
        let mut asked: Option<Instant> = None;
        let status = loop {
            let found = lock(&self.child).try_wait();
            match found {
                Ok(Some(status)) => break Ok(status),
                Err(why) => break Err(why),
                Ok(None) => {}
            }
            let state = lock(&self.state);
            if state.reason.is_some() {
                let asked = *asked.get_or_insert_with(Instant::now);
                if asked.elapsed() > GRACE {
                    let _ = lock(&self.child).kill();
                }
            }
            if state.open > 0 && state.reason.is_none() {
                // Hardly any program closes what it prints to before it ends.
                let rest = Duration::from_millis(200);
                drop(self.changed.wait_timeout(state, rest));
            } else {
                drop(state);
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(20));
            }
        };
        let mut state = lock(&self.state);
        // Something else that it has started may still hold what it printed to.
        while state.open > 0 && state.reason.is_none() {
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        // What it printed at last may still be on its way.
        let late = Instant::now() + Duration::from_millis(100);
        while state.open > 0
            && let Some(rest) = late.checked_duration_since(Instant::now())
        {
            let waited = self.changed.wait_timeout(state, rest);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        let code = End::Code(status.map_or(-1, code_of));
        state.end = Some(match state.reason.take() {
            Some(reason @ (End::Late | End::TooMuch)) => reason,
            _ => code,
        });
        drop(state);
        *lock(&self.input) = None;
        self.changed.notify_all();
    }

    /// Asks the program to end, and sees to it that it does.
    pub fn stop(&self, reason: End) {
        let mut state = lock(&self.state);
        if state.end.is_some() || state.reason.is_some() {
            return;
        }
        state.reason = Some(reason);
        drop(state);
        {
            let mut child = lock(&self.child);
            // Its number may be that of another program once it has ended.
            if matches!(child.try_wait(), Ok(None)) && !crate::tty::ask_to_end(self.id) {
                let _ = child.kill();
            }
        }
        self.changed.notify_all();
    }

    /// Waits until the program has ended, and ends it if that takes too long.
    pub fn end_by(&self, late: Instant) {
        let mut state = lock(&self.state);
        while state.end.is_none() {
            let Some(rest) = late.checked_duration_since(Instant::now()) else {
                drop(state);
                let _ = lock(&self.child).kill();
                return;
            };
            let waited = self.changed.wait_timeout(state, rest);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    pub fn is_running(&self) -> bool {
        lock(&self.state).end.is_none() && matches!(lock(&self.child).try_wait(), Ok(None))
    }

    /// Sends something to the program. If it has ended or doesn't listen, nobody gets it.
    pub fn write(&self, bytes: Vec<u8>) {
        if let Some(input) = &*lock(&self.input) {
            let _ = input.send(bytes);
        }
    }

    /// Says that there is nothing more to come.
    pub fn close(&self) {
        *lock(&self.input) = None;
    }

    /// The next line, if it is known already what that is: `Some(None)` is that there is none.
    pub fn line_now(&self) -> Option<Option<Vec<u8>>> {
        let mut state = lock(&self.state);
        let is_over = state.end.is_some() || state.open == 0;
        let line = state.output.line(is_over);
        // Either there is room again, or the rest of a long line is needed.
        let goes_on = line.is_some() || state.output.len() >= KEPT;
        drop(state);
        if goes_on {
            self.changed.notify_all();
        }
        if line.is_some() || is_over { Some(line) } else { None }
    }

    /// The next line, once there is one, unless `is_wanted` says that nobody waits for it.
    pub fn line(&self, is_wanted: impl Fn() -> bool) -> Option<Vec<u8>> {
        loop {
            if let Some(line) = self.line_now() {
                return line;
            }
            if !is_wanted() {
                return None;
            }
            let state = lock(&self.state);
            if state.output.is_unfinished() && state.open > 0 {
                drop(self.changed.wait_timeout(state, Duration::from_millis(100)));
            }
        }
    }

    /// Waits until the program has ended, and stops it if that takes too long. The answer is
    /// how it ended, with everything it printed that has not been read.
    pub fn finish(&self, time: Option<Duration>) -> (End, Vec<u8>, Vec<u8>) {
        let late = time.and_then(|time| Instant::now().checked_add(time));
        let mut state = lock(&self.state);
        state.is_wanted = true;
        self.changed.notify_all();
        loop {
            if let Some(end) = state.end.clone() {
                return (end, state.output.take(), state.errors.take());
            }
            let rest = match late {
                Some(late) if state.reason.is_none() => {
                    match late.checked_duration_since(Instant::now()) {
                        Some(rest) => rest,
                        None => {
                            drop(state);
                            self.stop(End::Late);
                            state = lock(&self.state);
                            continue;
                        }
                    }
                }
                _ => Duration::from_secs(60),
            };
            let waited = self.changed.wait_timeout(state, rest);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

/// Writes to a program from a thread of its own, as that takes until the program has read it.
fn writer(mut to: impl Write + Send + 'static) -> Sender<Vec<u8>> {
    let (sender, receiver) = channel::<Vec<u8>>();
    thread::spawn(move || {
        while let Ok(bytes) = receiver.recv() {
            if to.write_all(&bytes).and_then(|()| to.flush()).is_err() {
                return;
            }
        }
    });
    sender
}

/// The number a program ends with. A shell adds 128 to that of a signal, and so does this.
fn code_of(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(-1)
}
