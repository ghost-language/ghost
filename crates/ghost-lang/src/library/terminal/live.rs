//! A terminal that a program has taken over, for as long as an `App` runs.
//!
//! What an app does is written in Ghost, in `app.gs`. This has what it stands on: a thread
//! that listens for keys, the screen, and when it is time to draw again.

use super::super::{Args, Functions};
use super::options::{Options, listed};
use crate::color;
use crate::fault::{Fault, Kind, Part};
use crate::keyboard::{self, Input, Keyboard, Mouse};
use crate::machine::Machine;
use crate::machine::wait::{Arrival, Promise};
use crate::screen::{Manner, Screen};
use crate::styled::{self, Line};
use crate::suggest::nearest;
use crate::tty::{Raw, Reader, Typed};
use crate::value::{Arity, Gc, Key, Map, Outcome, Value};
use std::collections::{BTreeSet, VecDeque};
use std::io::{IsTerminal, Write, stdin, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What only the code of `app.gs` can call.
pub(super) const FUNCTIONS: Functions = &[
    ("expectApp", "run()", Arity(2, 2), |machine, args| {
        expect_app(machine, args)?;
        if machine.argument(args, 1).is_true() {
            let help = "make another with `new`, or wait until this one has ended";
            return Err(Box::new(
                Fault::new(Kind::Value, "this app is running already").with_help(help),
            ));
        }
        Ok(Value::Null)
    }),
    ("expectSimulated", "simulate()", Arity(1, 1), |machine, args| {
        match machine.argument(args, 0) {
            Value::Function(_) => Ok(Value::Null),
            _ => expect_app(machine, args),
        }
    }),
    ("expectKey", "screen.press()", Arity(1, 1), expect_key),
    // A text as the keys that write it.
    ("keysOf", "screen.type()", Arity(1, 1), |machine, args| {
        let text = machine.string(args, 0)?;
        let mut keyboard = Keyboard::default();
        let keys = text.chars().filter(|character| *character == '\n' || !character.is_control());
        let inputs = keyboard.take(keys.collect::<String>().as_bytes());
        let keys = inputs.into_iter().map(|input| match input {
            Input::Key(key) => machine.heap.string(key),
            _ => unreachable!("only a terminal sends anything else"),
        });
        let keys = keys.collect();
        Ok(machine.heap.list(keys))
    }),
    ("sizeOf", "simulate()", Arity(2, 2), size_of),
    ("resized", "screen.resize()", Arity(2, 2), size_of),
    // How large the terminal is taken to be, until it is given null.
    ("playIn", "simulate()", Arity(1, 1), |machine, args| {
        machine.terminal.played = match machine.argument(args, 0) {
            Value::Null => None,
            size => {
                let sides = [0, 1].map(|side| match size {
                    Value::List(size) => size.get(side),
                    _ => None,
                });
                match sides {
                    [Some(Value::Integer(width)), Some(Value::Integer(height))] => {
                        Some((width as usize, height as usize))
                    }
                    _ => unreachable!("a size is made by `size_of`"),
                }
            }
        };
        Ok(Value::Null)
    }),
    ("expectOptions", "run()", Arity(3, 3), expect_options),
    ("expectQuestion", "ask()", Arity(2, 2), |machine, args| {
        let question = machine.argument(args, 1);
        if matches!(question, Value::String(_)) {
            return Ok(Value::Null);
        }
        let name = machine.string(args, 0)?;
        let message = format!("`{}` expects a string, got {}", &**name, question.described());
        Err(Box::new(Fault::new(Kind::Argument, message).about(Part::Argument(0), question)))
    }),
    ("isInteractive", "ask()", Arity(0, 0), |machine, _| {
        Ok(Value::Bool(machine.terminal.live.is_some() || machine.is_interactive()))
    }),
    ("width", "progress()", Arity(0, 0), |machine, _| {
        Ok(Value::Integer(machine.screen().0 as i64))
    }),
    ("seconds", "progress()", Arity(0, 0), |machine, _| {
        let start = *machine.terminal.start.get_or_insert_with(Instant::now);
        Ok(Value::Decimal(start.elapsed().as_secs_f64()))
    }),
    // How many there are of something, if that is known before they have come.
    ("countOf", "progress()", Arity(1, 1), |machine, args| {
        let items = machine.argument(args, 0);
        match items {
            Value::List(list) => Ok(Value::Integer(list.len() as i64)),
            _ if machine.generator_in(items).is_some() => Ok(Value::Null),
            _ => {
                let got = items.described();
                let message = format!("`{}` expects a list or a generator, got {got}", args.name);
                let fault = Fault::new(Kind::Argument, message);
                Err(Box::new(fault.about(Part::Argument(0), items)))
            }
        }
    }),
    ("step", "progress()", Arity(2, 2), step),
    ("endSteps", "progress()", Arity(0, 0), |machine, _| {
        if machine.terminal.live.as_ref().is_some_and(|live| live.raw.is_none()) {
            machine.close_terminal(true);
        }
        Ok(Value::Null)
    }),
    ("readLine", "ask()", Arity(1, 1), super::super::console::read),
    ("choices", "choose()", Arity(1, 1), choices),
    ("pick", "choose()", Arity(2, 2), |machine, args| {
        let (text, count) = (machine.string(args, 0)?, machine.integer(args, 1)?);
        let numbers = text.split([' ', ',']).filter(|part| !part.is_empty());
        let numbers = numbers.map(|part| part.parse().ok().filter(|n| (1..=count).contains(n)));
        // In the order they are in, and once each, as when they are chosen from a list.
        let Some(places) = numbers.collect::<Option<BTreeSet<i64>>>() else {
            return Ok(Value::Null);
        };
        let places = places.into_iter().map(|number| Value::Integer(number - 1)).collect();
        Ok(machine.heap.list(places))
    }),
    ("wait", "app.every()", Arity(1, 1), super::super::os::wait),
    ("cutShort", "app.quit()", Arity(1, 1), |machine, args| {
        machine.cut_short(machine.argument(args, 0));
        Ok(Value::Null)
    }),
    ("isOpen", "run()", Arity(0, 0), |machine, _| {
        let live = machine.terminal.live.as_ref();
        Ok(Value::Bool(live.is_some_and(|live| live.raw.is_some())))
    }),
    ("open", "run()", Arity(2, 2), open),
    ("close", "run()", Arity(1, 1), |machine, args| {
        let stays = machine.argument(args, 0).is_true();
        machine.close_terminal(stays);
        Ok(Value::Null)
    }),
    ("draw", "app.view()", Arity(1, 1), draw),
    ("next", "run()", Arity(0, 0), |machine, _| {
        let (value, promise) = machine.new_promise(false);
        promise.is_heard.set(true);
        match &mut machine.terminal.live {
            Some(live) => live.waiting = Some(promise),
            None => _ = machine.settle(promise, Ok(Value::Null)),
        }
        Ok(value)
    }),
    // Whether there is nothing else to see to before drawing.
    ("isCaughtUp", "run()", Arity(0, 0), |machine, _| {
        let live = machine.terminal.live.as_ref();
        Ok(Value::Bool(live.is_none_or(|live| live.events.is_empty())))
    }),
    ("interrupt", "app.interrupt()", Arity(0, 0), |machine, _| {
        machine.close_terminal(true);
        machine.exit = Some(130);
        Err(crate::machine::stopped())
    }),
    // What is seen of a view in so much room, without styles.
    ("seen", "screen.text", Arity(3, 3), |machine, args| {
        let mut lines = machine.view(args)?;
        let (width, height) = (machine.width_at(args, 1)?, machine.width_at(args, 2)?);
        lines.truncate(height);
        for line in &mut lines {
            styled::truncate(line, width);
            styled::trim_end(line);
        }
        let text = lines.iter().map(|line| line.iter().map(|glyph| glyph.character).collect());
        machine.text(text.collect::<Vec<String>>().join("\n"))
    }),
];

/// How long a screen is shown before the next, unless somebody has pressed a key.
const FRAME: Duration = Duration::from_millis(16);

/// How long it takes at most until the size of the terminal is looked at again.
const LOOK: Duration = Duration::from_millis(100);

/// After this long an escape is a key, and not the beginning of one.
const ESCAPE: Duration = Duration::from_millis(25);

/// What an app is told about.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    Input(Input),
    Size,
    /// There are no more keys to come.
    Over,
}

/// The terminal, while a program has it.
pub(crate) struct Live {
    screen: Option<Screen>,
    /// Gives the terminal back when it goes. Without it nobody asks for keys.
    raw: Option<Raw>,
    listener: Option<JoinHandle<()>>,
    is_over: Arc<AtomicBool>,
    events: VecDeque<Event>,
    /// What the app waits for until something happens.
    pub waiting: Option<Gc<Promise>>,
    /// Whether anything in the program has gone on since the app was drawn.
    is_stirred: bool,
    drawn: Instant,
    /// What the program has printed, if there is no place for it now.
    printed: String,
    is_full: bool,
}

fn listen(out: &Sender<Arrival>, is_over: &AtomicBool) {
    let (mut reader, mut keyboard) = (Reader::new(), Keyboard::default());
    let mut size = color::size(&stdout());
    while !is_over.load(Ordering::Relaxed) {
        let time = if keyboard.is_waiting() { ESCAPE } else { LOOK };
        let inputs = match reader.read(time) {
            Typed::Bytes(bytes) => keyboard.take(&bytes),
            Typed::Nothing => keyboard.settle(),
            Typed::Over => {
                let _ = out.send(Arrival::Terminal(vec![Event::Over]));
                return;
            }
        };
        let mut events: Vec<_> = inputs.into_iter().map(Event::Input).collect();
        let now = color::size(&stdout());
        if now != size {
            size = now;
            events.push(Event::Size);
        }
        if !events.is_empty() && out.send(Arrival::Terminal(events)).is_err() {
            return;
        }
    }
}

/// Checks the options of a function that is written in Ghost: its name, the options, and a map
/// that says what type each of them is.
fn expect_options(machine: &mut Machine, args: Args) -> Outcome {
    let (name, known) = (machine.string(args, 0)?, machine.map(args, 2)?.snapshot());
    let wrong = |message: String, help: Option<String>, value| {
        let mut fault = Fault::new(Kind::Argument, message);
        fault.help = help;
        Err(Box::new(fault.about(Part::Argument(1), value)))
    };
    let given = machine.argument(args, 1);
    let Value::Map(options) = given else {
        let message =
            format!("`{}` expects its options as a map, got {}", &**name, given.described());
        return wrong(message, None, given);
    };
    for (key, value) in options.snapshot() {
        let option = crate::display::text(key);
        let wanted = known.iter().find(|(known, _)| crate::display::text(*known) == option);
        let Some((_, Value::String(wanted))) = wanted else {
            let names: Vec<_> = known.iter().map(|(name, _)| crate::display::text(*name)).collect();
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            let help = match nearest(&option, names.iter().copied()) {
                Some(meant) => format!("did you mean `{meant}`?"),
                None => format!("it has {}", listed(&names, "and")),
            };
            return wrong(format!("`{}` has no option `{option}`", &**name), Some(help), given);
        };
        if !matches!(value, Value::Null) && value.type_name() != &***wanted {
            let got = value.described();
            let message =
                format!("`{}` expects `{option}` to be a {}, got {got}", &**name, &***wanted);
            return wrong(message, None, value);
        }
    }
    Ok(Value::Null)
}

/// What can be chosen, as maps with a `label`, a `value` and a `place`. The keys of a map are
/// answers, and what they stand for is what is shown.
fn choices(machine: &mut Machine, args: Args) -> Outcome {
    let given = machine.argument(args, 0);
    let items = match given {
        Value::List(list) => list.snapshot().into_iter().map(|item| (item, item)).collect(),
        Value::Map(map) => map.snapshot(),
        other => {
            let message =
                format!("`{}` expects a list or a map, got {}", args.name, other.described());
            return Err(Box::new(
                Fault::new(Kind::Argument, message).about(Part::Argument(1), other),
            ));
        }
    };
    if items.is_empty() {
        let fault = Fault::new(Kind::Value, format!("`{}` has nothing to choose from", args.name));
        return Err(Box::new(fault.about(Part::Argument(1), given)));
    }
    // Showing them can run code that takes them out of where they are from.
    machine.held.extend(items.iter().flat_map(|(value, label)| [*value, *label]));
    let mut choices = Vec::new();
    for (place, (value, label)) in items.into_iter().enumerate() {
        let mut text = String::new();
        machine.write(args, &mut text, label)?;
        let label = machine.heap.string(text.replace('\n', " "));
        let choice = machine.entries([
            ("label", label),
            ("value", value),
            ("place", Value::Integer(place as i64)),
        ]);
        machine.held.push(choice);
        choices.push(choice);
    }
    Ok(machine.heap.list(choices))
}

fn size_of(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["width", "height"])?;
    let width = options.number(machine, "width", 1)?.unwrap_or(super::SCREEN.0);
    let height = options.number(machine, "height", 1)?.unwrap_or(super::SCREEN.1);
    let size = [width, height].map(|size| Value::Integer(size as i64));
    Ok(machine.heap.list(size.to_vec()))
}

fn expect_key(machine: &mut Machine, args: Args) -> Outcome {
    let name = machine.string(args, 0)?;
    if keyboard::is_key(&name) {
        return Ok(Value::Null);
    }
    let message = format!("there is no key called {:?}", &**name);
    let help = match nearest(&name, keyboard::NAMES) {
        _ if &**name == "space" => "that one is called what it writes, `\" \"`".into(),
        Some(meant) => format!("did you mean {meant:?}?"),
        None => "a key is called what it writes, or something like `enter`, `up` or `ctrl+s`; \
                 `type()` presses the keys that write a text"
            .into(),
    };
    let fault = Fault::new(Kind::Value, message).with_help(help);
    Err(Box::new(fault.about(Part::Argument(0), Value::String(name))))
}

fn expect_app(machine: &mut Machine, args: Args) -> Outcome {
    let value = machine.argument(args, 0);
    let is_app = match (value, machine.terminal.app()) {
        (Value::Instance(instance), Some(app)) => instance.class.kinds.contains(&app.body),
        _ => false,
    };
    if is_app {
        return Ok(Value::Null);
    }
    let message = format!("`{}` expects an app, got {}", args.name, value.described());
    let help = match value {
        Value::Class(_) => "make one of it with `new`",
        _ => "an app is an instance of a class that extends `App`",
    };
    let fault = Fault::new(Kind::Argument, message).with_help(help);
    Err(Box::new(fault.about(Part::Argument(0), value)))
}

fn open(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 1, &["fullScreen", "mouse", "keep"])?;
    let manner = Manner {
        is_full: options.boolean(machine, "fullScreen")?,
        has_mouse: options.boolean(machine, "mouse")?,
        is_passive: false,
    };
    let keeps = options.get(machine, "keep").is_none() || options.boolean(machine, "keep")?;
    // A loop that shows how far it has got makes room.
    machine.close_terminal(true);
    let raw = if machine.is_interactive() { Raw::new() } else { None };
    let Some(raw) = raw else {
        let help = "run the program in a terminal, without sending its input or output elsewhere; \
                    a test can use `simulate()`";
        let message = "an app can't run without a terminal";
        return Err(Box::new(Fault::new(Kind::System, message).with_help(help)));
    };
    let is_over = Arc::new(AtomicBool::new(false));
    let (out, stop) = (machine.waits.sender(), is_over.clone());
    machine.take_terminal(manner, Some(raw));
    if let Some(live) = &mut machine.terminal.live {
        live.is_over = is_over;
        live.events = std::mem::take(&mut machine.terminal.early);
        live.listener = Some(thread::spawn(move || listen(&out, &stop)));
    }
    Ok(Value::Bool(keeps))
}

/// Shows how far a loop has got, if it is time to. `args` are a function that answers what
/// that looks like, and whether it matters more than the time does.
fn step(machine: &mut Machine, args: Args) -> Outcome {
    let is_now = machine.argument(args, 1).is_true();
    if !machine.is_shown() || !machine.has_styles() {
        return Ok(Value::Null);
    }
    match &machine.terminal.live {
        // An app has the terminal, and says itself what is seen.
        Some(live) if live.raw.is_some() => return Ok(Value::Null),
        Some(live) if !is_now && live.drawn.elapsed() < FRAME => return Ok(Value::Null),
        Some(_) => {}
        None => machine.take_terminal(Manner { is_passive: true, ..Manner::default() }, None),
    }
    let view = machine.call(args, machine.argument(args, 0), &[])?;
    let lines = machine.block(args, view)?;
    machine.show_lines(lines);
    Ok(Value::Null)
}

fn draw(machine: &mut Machine, args: Args) -> Outcome {
    let lines = machine.view(args)?;
    machine.show_lines(lines);
    Ok(Value::Null)
}

impl Machine {
    /// Whether somebody is there to look and to press keys.
    pub(super) fn is_interactive(&self) -> bool {
        self.is_shown()
            && !self.tests.are_wanted()
            && stdin().is_terminal()
            && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
    }

    /// What an app answers for how it looks.
    fn view(&mut self, args: Args) -> Outcome<Vec<Line>> {
        let value = self.argument(args, 0);
        if matches!(value, Value::Null) {
            let help = "end it with `return` and what is to be seen";
            let fault = Fault::new(Kind::Type, "the `view()` of an app has answered null");
            return Err(Box::new(fault.with_help(help)));
        }
        self.block(args, value)
    }

    /// Gives a program the terminal, or some of it.
    fn take_terminal(&mut self, manner: Manner, raw: Option<Raw>) {
        let palette = self.palette();
        let mut text = String::new();
        let screen = Screen::new(manner, palette, &mut text);
        self.terminal.live = Some(Live {
            screen: Some(screen),
            raw,
            listener: None,
            is_over: Arc::default(),
            events: VecDeque::new(),
            waiting: None,
            is_stirred: false,
            drawn: Instant::now(),
            printed: String::new(),
            is_full: manner.is_full,
        });
        self.show_now(&text);
    }

    fn show_lines(&mut self, lines: Vec<Line>) {
        let size = self.screen();
        let mut text = String::new();
        if let Some(live) = &mut self.terminal.live {
            live.drawn = Instant::now();
            live.is_stirred = false;
            if let Some(screen) = &mut live.screen {
                screen.show(lines, size, &mut text);
            }
        }
        self.show_now(&text);
    }

    /// Writes to the terminal at once, past whatever is on it.
    fn show_now(&mut self, text: &str) {
        if !text.is_empty() {
            // If nobody can see it there is nobody to tell.
            let _ = self.out.write_all(text.as_bytes());
            let _ = self.out.flush();
        }
    }

    /// Prints something while an app has the terminal. It answers false if none has.
    pub(crate) fn print_above(&mut self, text: &str) -> bool {
        let Some(live) = &mut self.terminal.live else { return false };
        live.printed.push_str(text);
        // What has no line of its own yet waits for the rest of it.
        let end = live.printed.rfind('\n').map_or(0, |end| end + 1);
        if live.is_full || end == 0 {
            return true;
        }
        let lines: String = live.printed.drain(..end).collect();
        let mut out = String::new();
        if let Some(screen) = &mut live.screen {
            screen.print(&lines, &mut out);
        }
        self.show_now(&out);
        true
    }

    /// Gives the terminal back, if a program has it. Then comes what was printed meanwhile.
    pub(crate) fn close_terminal(&mut self, stays: bool) {
        let Some(mut live) = self.terminal.live.take() else { return };
        let mut out = String::new();
        if let Some(screen) = live.screen.take() {
            screen.leave(stays, &mut out);
        }
        // Somebody who types ahead means the next question.
        live.events.retain(|event| *event != Event::Size);
        self.terminal.early = live.events;
        out.push_str(&live.printed.replace('\n', "\r\n"));
        self.show_now(&out);
        live.is_over.store(true, Ordering::Relaxed);
        if let Some(listener) = live.listener.take() {
            // It looks up many times in a second. Until then it could take a key that is
            // meant for whoever reads next.
            let _ = listener.join();
        }
        if let Some(waiting) = live.waiting.take() {
            self.settle(waiting, Ok(Value::Null));
        }
    }

    /// Whether an app waits for something to happen.
    pub(crate) fn is_listening(&self) -> bool {
        self.terminal.live.as_ref().is_some_and(|live| live.waiting.is_some())
    }

    /// Notes what has happened at the terminal.
    pub(crate) fn hear(&mut self, events: Vec<Event>) {
        match &mut self.terminal.live {
            Some(live) => live.events.extend(events),
            None => self.terminal.early.extend(events),
        }
    }

    /// Notes that something in the program has gone on, which may have changed what an app
    /// looks like.
    pub(crate) fn stir(&mut self) {
        if let Some(live) = &mut self.terminal.live
            && live.waiting.is_some()
        {
            live.is_stirred = true;
        }
    }

    /// Tells an app what has happened, or that it is time to draw. It answers whether
    /// there was anything to tell.
    pub(crate) fn tell_app(&mut self) -> bool {
        let Some(live) = &mut self.terminal.live else { return false };
        if live.waiting.is_none() {
            return false;
        }
        let event = live.events.pop_front();
        if event.is_none() && !(live.is_stirred && live.drawn.elapsed() >= FRAME) {
            return false;
        }
        live.is_stirred = false;
        let waiting = live.waiting.take().expect("that was just seen");
        let told = match event {
            Some(event) => self.told(event),
            None => Value::Null,
        };
        self.settle(waiting, Ok(told));
        true
    }

    /// How long the machine may rest before an app has to be drawn.
    pub(crate) fn time_to_draw(&self) -> Option<Duration> {
        let live = self.terminal.live.as_ref()?;
        live.is_stirred.then(|| FRAME.saturating_sub(live.drawn.elapsed()))
    }

    /// An event as the code in `app.gs` gets it: the method it is for and what that is given.
    fn told(&mut self, event: Event) -> Value {
        let (name, given) = match event {
            Event::Input(Input::Key(key)) => ("key", vec![self.heap.string(key)]),
            Event::Input(Input::Paste(text)) => ("paste", vec![self.heap.string(text)]),
            Event::Input(Input::Mouse(mouse)) => ("mouse", vec![self.mouse(&mouse)]),
            Event::Size => {
                let (width, height) = self.screen();
                ("resize", vec![Value::Integer(width as i64), Value::Integer(height as i64)])
            }
            Event::Over => ("over", Vec::new()),
        };
        let name = self.heap.string(name);
        self.heap.list(std::iter::once(name).chain(given).collect())
    }

    fn mouse(&mut self, mouse: &Mouse) -> Value {
        let button = mouse.button.map_or(Value::Null, |button| self.heap.string(button));
        let entries = [
            ("action", self.heap.string(mouse.action)),
            ("button", button),
            ("column", Value::Integer(mouse.column as i64)),
            ("row", Value::Integer(mouse.row as i64)),
        ];
        self.entries(entries)
    }

    fn entries<const COUNT: usize>(&mut self, entries: [(&str, Value); COUNT]) -> Value {
        let map = self.heap.add(Map::default());
        for (name, value) in entries {
            let name = Key::new(self.heap.string(name)).expect("a string can be a key");
            map.set(&mut self.heap, name, value);
        }
        Value::Map(map)
    }
}
