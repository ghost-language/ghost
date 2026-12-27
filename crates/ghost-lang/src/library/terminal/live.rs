//! A terminal that a program has taken over, for as long as an `App` runs.
//!
//! What an app does is written in Ghost, in `app.gs`. This has what it stands on: a thread
//! that listens for keys, the screen, and when it is time to draw again.

use super::super::{Args, Functions};
use crate::color;
use crate::fault::{Fault, Kind, Part};
use crate::keyboard::{self, Input, Keyboard, Mouse};
use crate::library::options::{Options, joined, listed};
use crate::machine::Machine;
use crate::machine::wait::{Arrival, Promise};
use crate::screen::{Manner, Screen};
use crate::styled::{self, Line};
use crate::suggest::nearest;
use crate::tty::{self, Raw, Reader, Typed};
use crate::value::{Arity, Gc, Key, Map, Outcome, Value};
use std::collections::{BTreeSet, VecDeque};
use std::io::{IsTerminal, Write, stdin, stdout};
use std::path::{Path, PathBuf};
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
    // Reports a value that is not what its function wants: `expect(name, value, type)`.
    ("expect", "run()", Arity(3, 3), |machine, args| {
        let (name, value) = (machine.string(args, 0)?, machine.argument(args, 1));
        match misfit(args, value, machine.argument(args, 2)) {
            None => Ok(Value::Null),
            Some((kind, wanted)) => {
                let message = format!("`{}` expects {wanted}, got {}", &**name, got(kind, value));
                Err(Box::new(Fault::new(kind, message).about(Part::Argument(0), value)))
            }
        }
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
    ("choices", "choose()", Arity(2, 3), choices),
    ("borders", "new Tabs()", Arity(0, 0), |machine, _| super::look::borders(machine)),
    ("tableParts", "new Table()", Arity(2, 2), super::table::parts),
    ("breaks", "TextArea", Arity(2, 2), breaks),
    ("windowOf", "TextField", Arity(4, 4), window_of),
    ("folderAt", "FilePicker", Arity(2, 2), folder_at),
    // Has the app drawn again after so many milliseconds, because it moves.
    ("later", "app.view()", Arity(1, 1), |machine, args| {
        let time = machine.integer(args, 0)?.max(0) as u64;
        if let Some(live) = &mut machine.terminal.live {
            let next = Instant::now() + Duration::from_millis(time).max(FRAME);
            live.moves = Some(live.moves.map_or(next, |other| other.min(next)));
        }
        Ok(Value::Null)
    }),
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
    ("wait", "app.every()", Arity(1, 1), super::super::timer::wait),
    // Has something called when a promise that an app settles is stopped.
    ("whenStopped", "run()", Arity(2, 2), |machine, args| {
        let promise = machine.promise_in(machine.argument(args, 0));
        machine.need(promise.expect("it is one"), machine.argument(args, 1));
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
    ("change", "app.window()", Arity(1, 1), change),
    ("suspend", "app.suspend()", Arity(0, 0), |machine, _| {
        machine.suspend();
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
        let Some(live) = &mut machine.terminal.live else { return Ok(Value::Bool(true)) };
        // Whatever moves says so again while it is drawn.
        live.moves = None;
        Ok(Value::Bool(live.events.is_empty()))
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

/// How long a terminal has to say what its colours are.
const ANSWER: Duration = Duration::from_millis(300);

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
    /// When something in the app looks different by itself.
    moves: Option<Instant>,
    drawn: Instant,
    /// What the program has printed, if there is no place for it now.
    printed: String,
    is_full: bool,
}

impl Live {
    /// How long until it is time to draw, if there is any reason to.
    fn rest(&self) -> Option<Duration> {
        let stirred = self.is_stirred.then(|| FRAME.saturating_sub(self.drawn.elapsed()));
        let moves = self.moves.map(|moves| moves.saturating_duration_since(Instant::now()));
        stirred.into_iter().chain(moves).min()
    }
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
        let Some((_, wanted)) = wanted else {
            let names: Vec<_> = known.iter().map(|(name, _)| crate::display::text(*name)).collect();
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            let help = match nearest(&option, names.iter().copied()) {
                Some(meant) => format!("did you mean `{meant}`?"),
                None => format!("it has {}", listed(&names, "and")),
            };
            return wrong(format!("`{}` has no option `{option}`", &**name), Some(help), given);
        };
        if matches!(value, Value::Null) {
            continue;
        }
        if matches!(wanted, Value::String(wanted) if &***wanted == "color") {
            super::color_of(Args { name: "terminal", ..args }, Part::Argument(1), value)?;
        } else if let Some((kind, wanted)) = misfit(args, value, *wanted) {
            let got = got(kind, value);
            let message = format!("`{}` expects `{option}` to be {wanted}, got {got}", &**name);
            let fault = Fault::new(kind, message);
            return Err(Box::new(fault.about(Part::Argument(1), value)));
        }
    }
    Ok(Value::Null)
}

/// What there was instead: the value, if there is nothing wrong with its type.
fn got(kind: Kind, value: Value) -> String {
    if kind == Kind::Value { crate::display::brief(value) } else { value.described() }
}

/// What is wrong with a value, if anything is: whether that is its type, and what was wanted
/// instead. That can be a type, a `size` or `amount`, or a list of names.
fn misfit(args: Args, value: Value, wanted: Value) -> Option<(Kind, String)> {
    let kind = |is_type: bool| if is_type { Kind::Value } else { Kind::Argument };
    let is_number = matches!(value, Value::Integer(_) | Value::Decimal(_));
    let number = match value {
        Value::Integer(number) => number as f64,
        Value::Decimal(number) => number,
        _ => f64::NAN,
    };
    let wanted = match wanted {
        Value::List(names) => {
            let names: Vec<_> = names.snapshot().into_iter().map(crate::display::text).collect();
            let is_one =
                matches!(value, Value::String(name) if names.iter().any(|n| **n == **name));
            let is_text = matches!(value, Value::String(_));
            let names = names.iter().map(|name| format!("{name:?}")).collect();
            return (!is_one).then(|| (kind(is_text), joined(names, "or")));
        }
        Value::String(wanted) => wanted,
        _ => unreachable!("`{}` is not asked for anything else", args.name),
    };
    match &**wanted {
        "size" if number.fract() == 0.0 && (1.0..=super::LARGEST as f64).contains(&number) => None,
        "size" => Some((kind(is_number), "a whole number of at least 1".into())),
        "amount" if number >= 0.0 && number.is_finite() => None,
        "amount" => Some((kind(is_number), "a number that is not below 0".into())),
        "some" => match value {
            Value::List(list) if list.len() > 0 => None,
            Value::List(_) => Some((Kind::Value, "a list with something in it".into())),
            _ => Some((Kind::Argument, "a list".into())),
        },
        wanted if value.type_name() == wanted => None,
        wanted => Some((Kind::Argument, format!("a {wanted}"))),
    }
}

/// `breaks(line, room)`: at which characters the lines begin that a line is seen as.
fn breaks(machine: &mut Machine, args: Args) -> Outcome {
    let (line, room) = (machine.string(args, 0)?, machine.width_at(args, 1)?);
    let (mut starts, mut start, mut taken, mut place) = (vec![0], 0, 0, None);
    let characters: Vec<char> = line.chars().collect();
    let mut at = 0;
    while let Some(&character) = characters.get(at) {
        let width = crate::render::columns(character);
        if taken + width > room && at > start {
            // The line that is full ends where its last word does.
            start = place.take().unwrap_or(at);
            starts.push(start);
            (taken, at) = (0, start);
            continue;
        }
        taken += width;
        at += 1;
        if character == ' ' {
            place = Some(at);
        }
    }
    let starts = starts.into_iter().map(|start| Value::Integer(start as i64)).collect();
    Ok(machine.heap.list(starts))
}

/// `windowOf(text, first, cursor, width)`: from which to which character a text is seen that
/// has too little room, so that its cursor is.
fn window_of(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let widths: Vec<usize> = text.chars().map(crate::render::columns).collect();
    let at = |machine: &mut Machine, index| {
        Ok::<_, Box<Fault>>(machine.integer(args, index)?.max(0) as usize)
    };
    let (first, cursor) = (at(machine, 1)?, at(machine, 2)?.min(widths.len()));
    let width = machine.width_at(args, 3)?;
    // The cursor takes up a place of its own at the end.
    let under = widths.get(cursor).map_or(1, |width| (*width).max(1));
    let (mut start, mut taken) = (cursor, under);
    while start > 0 && taken + widths[start - 1] <= width {
        start -= 1;
        taken += widths[start];
    }
    let mut start = start.max(first.min(cursor));
    // After something was taken out there may be room for what comes before.
    let mut all: usize =
        widths[start..].iter().sum::<usize>() + usize::from(cursor == widths.len());
    while start > 0 && all + widths[start - 1] <= width {
        start -= 1;
        all += widths[start];
    }
    let (mut end, mut taken) = (start, 0);
    while end < widths.len() && taken + widths[end] <= width {
        taken += widths[end];
        end += 1;
    }
    Ok(machine.heap.list(vec![Value::Integer(start as i64), Value::Integer(end as i64)]))
}

/// A path with all that leads to it, as people write it.
fn whole(path: &Path) -> std::io::Result<PathBuf> {
    let whole = path.canonicalize()?;
    // Windows answers in a form of its own that few programs take.
    let plain = whole.to_str().and_then(|text| text.strip_prefix(r"\\?\"));
    Ok(plain.filter(|text| !text.starts_with("UNC")).map(PathBuf::from).unwrap_or(whole))
}

/// `folderAt(folder, inside)`: the whole path of a folder, or of one inside of it, and what is
/// there, folders first.
fn folder_at(machine: &mut Machine, args: Args) -> Outcome {
    let (mut path, inside) = (machine.path(args, 0)?, machine.string(args, 1)?);
    match &**inside {
        "" => {}
        // Even if the folder is gone by now, the one around it is there.
        ".." => _ = path.pop(),
        inside => path.push(inside),
    }
    let failed = |why: std::io::Error| {
        let message =
            format!("can't open {}: {}", path.display(), crate::machine::import::reason(&why));
        Box::new(Fault::new(Kind::System, message))
    };
    let whole = whole(&path).map_err(failed)?;
    let mut items = Vec::new();
    for entry in std::fs::read_dir(&whole).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        items.push((!path.is_dir(), name.to_lowercase(), name, path));
    }
    items.sort_unstable();
    let mut list = Vec::new();
    for (is_file, _, name, path) in items {
        let name = machine.heap.string(name);
        let path = machine.heap.string(path.to_string_lossy());
        let entries = [("name", name), ("isFolder", Value::Bool(!is_file)), ("path", path)];
        let item = machine.entries(entries);
        list.push(item);
    }
    let items = machine.heap.list(list);
    let path = machine.heap.string(whole.to_string_lossy());
    Ok(machine.entries([("path", path), ("items", items)]))
}

/// What can be chosen, as maps with a `label`, a `value` and a `place`. The keys of a map are
/// answers, and what they stand for is what is shown.
fn choices(machine: &mut Machine, args: Args) -> Outcome {
    let (name, given) = (machine.string(args, 0)?, machine.argument(args, 1));
    let may_be_empty = args.count > 2;
    let items = match given {
        Value::List(list) => list.snapshot().into_iter().map(|item| (item, item)).collect(),
        Value::Map(map) => map.snapshot(),
        other => {
            let message =
                format!("`{}` expects a list or a map, got {}", &**name, other.described());
            return Err(Box::new(
                Fault::new(Kind::Argument, message).about(Part::Argument(1), other),
            ));
        }
    };
    if items.is_empty() && !may_be_empty {
        let fault = Fault::new(Kind::Value, format!("`{}` has nothing to choose from", &**name));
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

/// What `run()` and `app.window()` can say.
const WINDOW: [&str; 7] =
    ["background", "color", "fullScreen", "mouse", "progress", "releases", "title"];

/// Reads how an app wants the terminal to be. What it says nothing about stays as it is.
fn window(machine: &mut Machine, options: &Options, mut manner: Manner) -> Outcome<Manner> {
    let given = |machine: &mut Machine, name| options.given(machine, name).is_some();
    if given(machine, "fullScreen") {
        manner.is_full = options.boolean(machine, "fullScreen")?;
    }
    if given(machine, "mouse") {
        manner.has_mouse = options.boolean(machine, "mouse")?;
    }
    if given(machine, "releases") {
        manner.has_releases = options.boolean(machine, "releases")?;
    }
    if given(machine, "title") {
        manner.title = match options.get(machine, "title") {
            None => None,
            Some(Value::String(title)) => Some(title.to_string()),
            Some(other) => return Err(options.refuse("title", "a string", other, false)),
        };
    }
    for (index, name) in ["color", "background"].into_iter().enumerate() {
        if given(machine, name) {
            manner.colors[index] = options.color(machine, name)?;
        }
    }
    if given(machine, "progress") {
        manner.progress = match options.get(machine, "progress") {
            // It goes on, and nobody knows for how long.
            Some(Value::Bool(true)) => Some((3, 0)),
            None | Some(Value::Bool(false)) => None,
            Some(value) => match options.decimal(machine, "progress")? {
                Some(share) if (0.0..=1.0).contains(&share) => {
                    Some((1, (share * 100.0).round() as u8))
                }
                _ => return Err(options.refuse("progress", "a number from 0 to 1", value, true)),
            },
        };
    }
    Ok(manner)
}

/// `app.window(options)`: changes what `run()` was told, while the app runs.
fn change(machine: &mut Machine, args: Args) -> Outcome {
    let options = Options::new(machine, args, 0, &WINDOW)?;
    let manner = match &machine.terminal.live {
        Some(Live { screen: Some(screen), raw: Some(_), .. }) => screen.manner().clone(),
        // A test plays it, and has nothing to change.
        _ => Manner::default(),
    };
    let manner = window(machine, &options, manner)?;
    let Some(live) = &mut machine.terminal.live else { return Ok(Value::Null) };
    if live.raw.is_none() {
        return Ok(Value::Null);
    }
    let was_full = std::mem::replace(&mut live.is_full, manner.is_full);
    let mut out = String::new();
    if let Some(screen) = &mut live.screen {
        screen.change(manner, &mut out);
    }
    live.is_stirred = true;
    let is_open = was_full && !live.is_full && !live.printed.is_empty();
    machine.show_now(&out);
    if is_open {
        // What was printed meanwhile has a place now.
        machine.print_above("");
    }
    Ok(Value::Null)
}

/// `isDark`: whether what is behind the letters is dark.
pub(super) fn is_dark(machine: &mut Machine) -> Outcome {
    if let Some(is_dark) = machine.terminal.is_dark {
        return Ok(Value::Bool(is_dark));
    }
    // Some terminals tell every program, as the numbers of two colours.
    let told = std::env::var("COLORFGBG").ok();
    let told = told.and_then(|told| told.rsplit(';').next()?.parse::<u8>().ok());
    if let Some(number) = told {
        machine.terminal.is_dark = Some(number != 7 && number < 9);
    } else if machine.is_playable() && machine.has_styles() {
        machine.ask_background();
    }
    Ok(Value::Bool(machine.terminal.is_dark.unwrap_or(true)))
}

fn open(machine: &mut Machine, args: Args) -> Outcome {
    let mut known = vec!["keep"];
    known.extend(WINDOW);
    let options = Options::new(machine, args, 1, &known)?;
    let manner = window(machine, &options, Manner::default())?;
    let keeps = options.get(machine, "keep").is_none() || options.boolean(machine, "keep")?;
    // A loop that shows how far it has got makes room.
    machine.close_terminal(true);
    let raw = if machine.is_playable() { Raw::new() } else { None };
    let Some(raw) = raw else {
        let help = "run the program in a terminal, without sending its output elsewhere; \
                    a test can use `simulate()`";
        let message = "an app can't run without a terminal";
        return Err(Box::new(Fault::new(Kind::System, message).with_help(help)));
    };
    machine.take_terminal(manner, Some(raw));
    if let Some(live) = &mut machine.terminal.live {
        live.events = std::mem::take(&mut machine.terminal.early);
    }
    machine.listen_for_keys();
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

/// `notify(text)`: has the desktop show a text, if the terminal can.
pub(super) fn notify(machine: &mut Machine, args: Args) -> Outcome {
    let value = machine.argument(args, 0);
    let mut text = String::new();
    machine.write(args, &mut text, value)?;
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if machine.is_playable() && machine.has_styles() {
        // A number at the beginning would mean something else.
        let gap = if text.starts_with(|c: char| c.is_ascii_digit()) { " " } else { "" };
        machine.show_now(&format!("\x1b]9;{gap}{text}\x07"));
    }
    Ok(Value::Null)
}

fn draw(machine: &mut Machine, args: Args) -> Outcome {
    let lines = machine.view(args)?;
    machine.show_lines(lines);
    Ok(Value::Null)
}

impl Machine {
    /// Whether somebody is there to look and to answer questions.
    pub(super) fn is_interactive(&self) -> bool {
        self.is_playable() && stdin().is_terminal()
    }

    /// Whether an app could run. Its keys come from the terminal, whatever the input is.
    fn is_playable(&self) -> bool {
        self.is_shown()
            && !self.tests.are_wanted()
            && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
    }

    /// Asks the terminal which colour is behind the letters.
    fn ask_background(&mut self) {
        const QUESTION: &str = "\x1b]11;?\x07";
        if self.terminal.live.is_some() {
            // The answer comes in like a key, and then the app is drawn again.
            self.terminal.is_dark = Some(true);
            self.show_now(QUESTION);
            return;
        }
        let Some(raw) = Raw::new() else { return };
        // Every terminal answers the second question, so nobody waits for the first in vain.
        self.show_now(&format!("{QUESTION}\x1b[c"));
        let (mut reader, mut keyboard) = (Reader::new(), Keyboard::default());
        let (end, mut is_answered) = (Instant::now() + ANSWER, false);
        while !is_answered && Instant::now() < end {
            let Typed::Bytes(bytes) = reader.read(end - Instant::now()) else { break };
            is_answered = bytes.windows(3).any(|part| part == b"\x1b[?") && bytes.contains(&b'c');
            for input in keyboard.take(&bytes) {
                match input {
                    Input::Dark(is_dark) => self.terminal.is_dark = Some(is_dark),
                    // Somebody who types ahead means the next question.
                    other => self.terminal.early.push_back(Event::Input(other)),
                }
            }
        }
        drop(raw);
        self.terminal.is_dark.get_or_insert(true);
    }

    /// Lets the shell go on until somebody wants this program again.
    fn suspend(&mut self) {
        self.without_terminal(tty::suspend);
    }

    /// Has a thread listen to the terminal, until `is_over` says that it is.
    fn listen_for_keys(&mut self) {
        let out = self.waits.sender();
        if let Some(live) = &mut self.terminal.live {
            live.is_over = Arc::default();
            let is_over = live.is_over.clone();
            live.listener = Some(thread::spawn(move || listen(&out, &is_over)));
        }
    }

    /// Whether what is on the screen is drawn again and again.
    pub(crate) fn is_drawing(&self) -> bool {
        self.terminal.live.is_some()
    }

    /// Whether an app has the terminal.
    pub(crate) fn has_app(&self) -> bool {
        self.terminal.live.as_ref().is_some_and(|live| live.raw.is_some())
    }

    /// Lets another program have the terminal that an app runs in. It answers null if none does.
    pub(crate) fn lend_terminal<T>(&mut self, work: impl FnOnce() -> T) -> Option<T> {
        let live = self.terminal.live.as_mut().filter(|live| live.raw.is_some())?;
        live.is_over.store(true, Ordering::Relaxed);
        if let Some(listener) = live.listener.take() {
            let _ = listener.join();
        }
        let answer = self.without_terminal(|| tty::not_interrupted(work));
        self.listen_for_keys();
        answer
    }

    /// Does something while the terminal is as it was before an app has taken it.
    fn without_terminal<T>(&mut self, work: impl FnOnce() -> T) -> Option<T> {
        let mut out = String::new();
        let live = self.terminal.live.as_mut().filter(|live| live.raw.is_some())?;
        if let Some(screen) = &mut live.screen {
            screen.leave(true, &mut out);
        }
        self.show_now(&out);
        if let Some(live) = &mut self.terminal.live {
            // This sets the terminal as it was.
            live.raw = None;
        }
        let answer = work();
        let raw = Raw::new();
        out.clear();
        if let Some(live) = &mut self.terminal.live {
            live.raw = raw;
            live.is_stirred = true;
            if let Some(screen) = &mut live.screen {
                screen.return_to(&mut out);
            }
        }
        self.show_now(&out);
        Some(answer)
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
        let is_full = manner.is_full;
        let screen = Screen::new(manner, palette, &mut text);
        self.terminal.live = Some(Live {
            screen: Some(screen),
            raw,
            listener: None,
            is_over: Arc::default(),
            events: VecDeque::new(),
            waiting: None,
            is_stirred: false,
            moves: None,
            drawn: Instant::now(),
            printed: String::new(),
            is_full,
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
        if let Some(mut screen) = live.screen.take() {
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
        while let Some(Event::Input(Input::Dark(is_dark))) = live.events.front() {
            self.terminal.is_dark = Some(*is_dark);
            live.events.pop_front();
            live.is_stirred = true;
        }
        let event = live.events.pop_front();
        if event.is_none() && live.rest().is_none_or(|rest| !rest.is_zero()) {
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
        live.waiting.as_ref()?;
        live.rest()
    }

    /// An event as the code in `app.gs` gets it: the method it is for and what that is given.
    fn told(&mut self, event: Event) -> Value {
        let (name, given) = match event {
            Event::Input(Input::Key(key)) => ("key", vec![self.heap.string(key)]),
            Event::Input(Input::Paste(text)) => ("paste", vec![self.heap.string(text)]),
            Event::Input(Input::Released(key)) => ("release", vec![self.heap.string(key)]),
            Event::Input(Input::Focus(is_focused)) => ("focused", vec![Value::Bool(is_focused)]),
            Event::Input(Input::Dark(_)) => unreachable!("that is heard before"),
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

    pub(super) fn entries<const COUNT: usize>(&mut self, entries: [(&str, Value); COUNT]) -> Value {
        let map = self.heap.add(Map::default());
        for (name, value) in entries {
            let name = Key::new(self.heap.string(name)).expect("a string can be a key");
            map.set(&mut self.heap, name, value);
        }
        Value::Map(map)
    }
}
