//! `json`: values as JSON text, and back.
//!
//! Neither direction is recursive. Text from outside a program decides how deep
//! it goes, and a host may run Ghost on a small stack.

use super::options::Options;
use super::{Args, place_in};
use crate::class::{CASE_VALUE, Member};
use crate::display;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{self, MAX_TEXT, fault};
use crate::value::{Arity, Gc, Instance, Key, List, Map, Outcome, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

pub(super) const METHODS: super::Functions = &[
    ("decode", "json.decode()", Arity(1, 1), decode),
    ("encode", "json.encode()", Arity(1, 2), encode),
];

/// How deeply lists and objects may be nested.
const MAX_DEPTH: usize = 10_000;

/// `json.decode(text)`: a list or a map.
fn decode(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let value = read(machine, args.name, &text)?;
    if matches!(value, Value::List(_) | Value::Map(_)) {
        return Ok(value);
    }
    // There is nothing wrong with the text, so this does not say that there is.
    let message = format!("`{}` expects a JSON object or array at the top level", args.name);
    let help = "wrap the value in `[` and `]` to decode it as a list";
    Err(Box::new(Fault::new(Kind::Value, message).with_help(help)))
}

/// Why some text is not JSON.
struct Wrong {
    at: usize,
    what: String,
}

type Read<T> = Result<T, Wrong>;

/// Something whose end has not been read yet.
enum Open {
    List(Vec<Value>),
    /// With the key that the next value belongs to.
    Map(Gc<Map>, Key),
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    machine: &'a mut Machine,
    /// The keys met so far. Records have the same ones over and over.
    keys: HashMap<Box<str>, Key>,
    /// The last of them in the order they came, and which would be next if a record is like
    /// the one before.
    recent: Vec<Key>,
    next: usize,
}

/// How many keys are remembered in order.
const RECENT: usize = 32;

impl<'a> Reader<'a> {
    fn document(&mut self) -> Read<Value> {
        let mut open = Vec::new();
        loop {
            self.space();
            let mut value = match self.peek() {
                Some(b'[' | b'{') if open.len() >= MAX_DEPTH => {
                    return Err(self.wrong(format!("it is nested more than {MAX_DEPTH} deep")));
                }
                Some(b'[') => {
                    self.at += 1;
                    self.space();
                    if !self.eat(b']') {
                        open.push(Open::List(Vec::new()));
                        continue;
                    }
                    self.machine.heap.list(Vec::new())
                }
                Some(b'{') => {
                    self.at += 1;
                    self.space();
                    let map = self.machine.heap.add(Map::default());
                    if !self.eat(b'}') {
                        let key = self.key()?;
                        open.push(Open::Map(map, key));
                        continue;
                    }
                    Value::Map(map)
                }
                _ => self.simple()?,
            };
            // Whatever this is the last part of is finished too.
            loop {
                self.space();
                let done = match open.last_mut() {
                    None if self.at == self.text.len() => return Ok(value),
                    None => return Err(self.expected("nothing more")),
                    Some(Open::List(items)) => {
                        items.push(value);
                        if self.eat(b',') {
                            break;
                        }
                        if !self.eat(b']') {
                            return Err(self.expected("`,` or `]`"));
                        }
                        let items = std::mem::take(items);
                        self.machine.heap.list(items)
                    }
                    Some(Open::Map(map, key)) => {
                        map.set(&mut self.machine.heap, *key, value);
                        if self.eat(b',') {
                            self.space();
                            *key = self.key()?;
                            break;
                        }
                        if !self.eat(b'}') {
                            return Err(self.expected("`,` or `}`"));
                        }
                        Value::Map(*map)
                    }
                };
                open.pop();
                value = done;
            }
        }
    }

    /// A value with nothing inside it.
    fn simple(&mut self) -> Read<Value> {
        match self.peek() {
            Some(b'"') => Ok(match self.string()? {
                Cow::Borrowed(text) => self.machine.heap.string(text),
                Cow::Owned(text) => self.machine.heap.string(text),
            }),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                let words = [
                    ("null", Value::Null),
                    ("true", Value::Bool(true)),
                    ("false", Value::Bool(false)),
                ];
                let rest = &self.text[self.at..];
                let word = words.into_iter().find(|word| rest.starts_with(word.0));
                let (word, value) = word.ok_or_else(|| self.expected("a value"))?;
                self.at += word.len();
                Ok(value)
            }
        }
    }

    /// A key and the colon after it.
    fn key(&mut self) -> Read<Key> {
        if self.peek() != Some(b'"') {
            return Err(self.expected("a key in double quotes"));
        }
        let text = self.string()?;
        let key = match self.guess(&text) {
            Some(key) => key,
            None => {
                let machine = &mut *self.machine;
                // A name that the program uses is the string it uses, which makes
                // looking it up quicker.
                let value = match machine.names.find(&text) {
                    Some(name) => machine.strings.get(name, &machine.names, &mut machine.heap),
                    None => machine.heap.string(&*text),
                };
                let key = Key::new(value).expect("a string is a key");
                self.keys.insert(text.into(), key);
                self.remember(key);
                key
            }
        };
        self.space();
        if self.eat(b':') { Ok(key) } else { Err(self.expected("`:`")) }
    }

    /// A key that was there before. In most cases it is the one that came after the last one.
    fn guess(&mut self, text: &str) -> Option<Key> {
        for next in [self.next, 0] {
            if let Some(key) = self.recent.get(next)
                && matches!(key.value(), Value::String(known) if **known == *text)
            {
                self.next = next + 1;
                return Some(*key);
            }
        }
        let key = *self.keys.get(text)?;
        let is_it = |known: &Key| match (known.value(), key.value()) {
            (Value::String(known), Value::String(key)) => known == key,
            _ => false,
        };
        let place = self.recent.iter().position(is_it);
        match place {
            Some(place) => self.next = place + 1,
            None => self.remember(key),
        }
        Some(key)
    }

    fn remember(&mut self, key: Key) {
        if self.recent.len() == RECENT {
            self.recent.clear();
        }
        self.recent.push(key);
        self.next = self.recent.len();
    }

    fn string(&mut self) -> Read<Cow<'a, str>> {
        self.at += 1;
        let mut text = String::new();
        let whole = self.text;
        loop {
            let rest = &whole[self.at..];
            let stop = rest.bytes().position(|byte| matches!(byte, b'"' | b'\\' | ..b' '));
            let Some(stop) = stop else {
                self.at = self.text.len();
                return Err(self.expected("`\"`"));
            };
            self.at += stop;
            let is_end = self.peek() == Some(b'"');
            if is_end && text.is_empty() {
                self.at += 1;
                return Ok(Cow::Borrowed(&rest[..stop]));
            }
            text.push_str(&rest[..stop]);
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(Cow::Owned(text));
                }
                Some(b'\\') => text.push(self.escape()?),
                _ => {
                    let what =
                        "a line break or other control character in a string has to be escaped";
                    return Err(self.wrong(what.into()));
                }
            }
        }
    }

    fn escape(&mut self) -> Read<char> {
        let start = self.at;
        self.at += 2;
        Ok(match self.text.as_bytes().get(start + 1) {
            Some(b'n') => '\n',
            Some(b't') => '\t',
            Some(b'r') => '\r',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(&byte @ (b'"' | b'\\' | b'/')) => byte.into(),
            Some(b'u') => {
                let first = self.unit()?;
                // Characters beyond the first 65,536 are written as two halves.
                let rest = &self.text.as_bytes()[self.at..];
                if (0xd800..0xdc00).contains(&first) && rest.starts_with(b"\\u") {
                    let back = self.at;
                    self.at += 2;
                    let second = self.unit()?;
                    if (0xdc00..0xe000).contains(&second) {
                        let code = 0x1_0000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                        return Ok(char::from_u32(code).expect("two halves make a character"));
                    }
                    self.at = back;
                }
                // One half alone is no character.
                char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            _ => {
                self.at = start;
                return Err(self.wrong("this is not an escape that JSON has".into()));
            }
        })
    }

    /// Four hexadecimal digits.
    fn unit(&mut self) -> Read<u32> {
        let digits = self.text.as_bytes().get(self.at..self.at + 4);
        let digits = digits.filter(|digits| digits.iter().all(u8::is_ascii_hexdigit));
        let Some(digits) = digits else {
            return Err(self.expected("four hexadecimal digits"));
        };
        let value = |digit: &u8| char::from(*digit).to_digit(16).expect("it was checked");
        let unit = digits.iter().fold(0, |unit, digit| unit * 16 + value(digit));
        self.at += 4;
        Ok(unit)
    }

    fn number(&mut self) -> Read<Value> {
        let start = self.at;
        self.eat(b'-');
        if !self.eat(b'0') {
            self.digits()?;
        }
        let end = self.at;
        if self.eat(b'.') {
            self.digits()?;
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            self.digits()?;
        }
        let text = &self.text[start..self.at];
        // Without a fraction or an exponent it is exact, if it fits.
        if self.at == end
            && let Ok(number) = text.parse()
        {
            return Ok(Value::Integer(number));
        }
        let number: f64 = text.parse().expect("JSON writes numbers as Rust does");
        if number.is_infinite() {
            self.at = start;
            return Err(self.wrong(format!("{text} is too large for a number")));
        }
        Ok(Value::Decimal(number))
    }

    /// At least one digit.
    fn digits(&mut self) -> Read<()> {
        let count = self.text[self.at..].bytes().take_while(u8::is_ascii_digit).count();
        if count == 0 {
            return Err(self.expected("a digit"));
        }
        self.at += count;
        Ok(())
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let is_it = self.peek() == Some(byte);
        self.at += usize::from(is_it);
        is_it
    }

    fn space(&mut self) {
        while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.peek() {
            self.at += 1;
        }
    }

    #[cold]
    fn expected(&self, what: &str) -> Wrong {
        let got = match self.text[self.at..].chars().next() {
            Some(got) => format!("`{}`", got.escape_debug()),
            None => "the end of the text".into(),
        };
        self.wrong(format!("expected {what}, got {got}"))
    }

    #[cold]
    fn wrong(&self, what: String) -> Wrong {
        Wrong { at: self.at, what }
    }
}

/// `json.encode(value, options)`, of a list, a map, a set or what has a `toJson()`.
fn encode(machine: &mut Machine, args: Args) -> Outcome {
    let value = machine.argument(args, 0);
    let is_fine = match value {
        Value::List(_) | Value::Map(_) | Value::Set(_) => true,
        Value::Instance(instance) => !instance.class.is_enum(),
        _ => false,
    };
    if !is_fine {
        return Err(args.refuse(0, "a list or a map", value));
    }
    let options = Options::new(machine, args, 1, &["indent"])?;
    let indent = options.number(machine, "indent", 0)?.unwrap_or(0);
    let text = written(machine, args, value, indent)?;
    machine.text(text)
}

/// Any value as JSON.
pub(crate) fn text(machine: &mut Machine, args: Args, value: Value) -> Outcome<String> {
    written(machine, args, value, 0)
}

/// Any value that some text is as JSON. `name` is what reports say read it.
pub(crate) fn read(machine: &mut Machine, name: &str, text: &str) -> Outcome {
    let mut reader =
        Reader { text, at: 0, machine, keys: HashMap::new(), recent: Vec::new(), next: 0 };
    reader.document().map_err(|wrong| {
        let (what, place) = (wrong.what, place_in(text, wrong.at));
        fault(Kind::Value, format!("`{name}` can't read this as JSON: {what}, {place}"))
    })
}

fn written(machine: &mut Machine, args: Args, value: Value, indent: usize) -> Outcome<String> {
    let name = args.name;
    // What instances answer is only in here until it is written.
    let held = machine.held.len();
    let mut writer = Writer { machine, args, name, out: String::new(), open: Vec::new(), indent };
    let outcome = writer.whole(value);
    let out = std::mem::take(&mut writer.out);
    machine.held.truncate(held);
    outcome.map(|()| out)
}

impl Writer<'_> {
    fn whole(&mut self, value: Value) -> Outcome<()> {
        let writer = self;
        writer.value(value)?;
        while let Some(part) = writer.open.last_mut() {
            let (next, first) = part.next();
            let Some((key, value)) = next else {
                let end = part.end();
                writer.open.pop();
                if !first {
                    writer.next_line();
                }
                writer.out.push(end);
                continue;
            };
            if !first {
                writer.out.push(',');
            }
            writer.next_line();
            if let Some((map, key)) = key {
                writer.key(map, key)?;
            }
            writer.value(value)?;
            if writer.out.len() > MAX_TEXT {
                break;
            }
        }
        Ok(())
    }
}

/// A list or map that is being written, and how far that is.
enum Part {
    List(Gc<List>, usize),
    Map(Gc<Map>, usize),
    Set(Gc<Map>, usize),
}

/// The next thing to write, with the map and the key it has there.
type Next = Option<(Option<(Gc<Map>, Value)>, Value)>;

impl Part {
    /// The next thing in it, and whether that is the first.
    fn next(&mut self) -> (Next, bool) {
        match self {
            Part::List(list, place) => {
                *place += 1;
                (list.get(*place - 1).map(|value| (None, value)), *place == 1)
            }
            Part::Map(map, place) => {
                let first = *place == 0;
                (map.next(place).map(|(key, value)| (Some((*map, key)), value)), first)
            }
            Part::Set(set, place) => {
                let first = *place == 0;
                (set.next(place).map(|(item, _)| (None, item)), first)
            }
        }
    }

    fn end(&self) -> char {
        if matches!(self, Part::Map(..)) { '}' } else { ']' }
    }

    fn address(&self) -> usize {
        match self {
            Part::List(list, _) => list.address(),
            Part::Map(map, _) | Part::Set(map, _) => map.address(),
        }
    }
}

struct Writer<'a> {
    machine: &'a mut Machine,
    args: Args,
    name: &'static str,
    out: String,
    open: Vec<Part>,
    /// How many spaces what is inside another value begins with. With none, everything is
    /// on one line.
    indent: usize,
}

impl Writer<'_> {
    fn next_line(&mut self) {
        if self.indent > 0 {
            self.out.push('\n');
            self.out.extend(std::iter::repeat_n(' ', self.indent * self.open.len()));
        }
    }

    /// Writes a value, or the start of one that has others inside.
    fn value(&mut self, value: Value) -> Outcome<()> {
        match value {
            Value::Null => self.out.push_str("null"),
            Value::Bool(_) | Value::Integer(_) => display::write(&mut self.out, value),
            Value::Decimal(value) => self.number(value)?,
            Value::String(text) | Value::Html(text) => self.string(&text),
            Value::Date(_) | Value::Duration(_) => self.string(&display::text(value)),
            Value::List(list) => {
                self.out.push('[');
                self.go_deeper(Part::List(list, 0))?;
            }
            Value::Map(map) => {
                self.out.push('{');
                self.go_deeper(Part::Map(map, 0))?;
            }
            // JSON has no other name for one.
            Value::Set(set) => {
                self.out.push('[');
                self.go_deeper(Part::Set(set, 0))?;
            }
            Value::Instance(case) if case.class.is_enum() => {
                return self.value(case.get(CASE_VALUE));
            }
            Value::Instance(instance) if let Some(method) = self.method_of(instance) => {
                if self.open.len() >= MAX_DEPTH {
                    return Err(self.too_deep());
                }
                let args = Args { name: "toJson()", ..self.args };
                let value = self.machine.call(args, method, &[])?;
                self.machine.held.push(value);
                if matches!(value, Value::Instance(it) if !it.class.is_enum()) {
                    let (name, got) = (&instance.class.body.name, value.described());
                    let message = format!("`{name}.toJson()` can't answer {got}");
                    let help = "answer a map, a list, text, a number, a boolean or null";
                    return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
                }
                return self.value(value);
            }
            _ => {
                let message = format!("`{}` can't encode {}", self.name, value.described());
                let help = match value {
                    Value::Bytes(_) => "JSON is text; `bytes.toList()` makes a list of them",
                    Value::Matrix(_) => "`matrix.toList()` makes a list of its rows",
                    Value::Instance(_) => "give its class a method `toJson()` that answers a map",
                    _ => "JSON has lists, maps, strings, numbers, booleans and null",
                };
                return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
            }
        }
        Ok(())
    }

    fn go_deeper(&mut self, part: Part) -> Outcome<()> {
        let name = self.name;
        if self.open.iter().any(|open| open.address() == part.address()) {
            let what = if matches!(part, Part::List(..)) { "list" } else { "map" };
            let message = format!("`{name}` can't encode a {what} that contains itself");
            return Err(fault(Kind::Value, message));
        }
        if self.open.len() >= MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.open.push(part);
        Ok(())
    }

    #[cold]
    fn too_deep(&self) -> Box<Fault> {
        let name = self.name;
        let message = format!("`{name}` can't encode values nested more than {MAX_DEPTH} deep");
        fault(Kind::Value, message)
    }

    /// What an instance has to say how it is written.
    fn method_of(&mut self, instance: Gc<Instance>) -> Option<Value> {
        let name = self.machine.names.find("toJson")?;
        match instance.class.members.get(&name) {
            Some(&Member::Method { function, by }) if !by.private => {
                Some(self.machine.bind(function, Value::Instance(instance)))
            }
            _ => None,
        }
    }

    /// Writes a key and its colon. JSON only has strings for keys, so anything else
    /// is written as one.
    fn key(&mut self, map: Gc<Map>, key: Value) -> Outcome<()> {
        if let Value::String(text) = key {
            self.string(&text);
        } else if matches!(key, Value::Class(_) | Value::Trait(_) | Value::Maker(_))
            || matches!(key, Value::Instance(instance) if !instance.class.is_enum())
        {
            let message =
                format!("`{}` can't encode a map with {} as a key", self.name, key.described());
            let help = "a JSON object has only strings for keys";
            return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
        } else {
            let written = |key: Value| match key {
                Value::Instance(case) => display::text(case.get(CASE_VALUE)),
                _ => display::text(key),
            };
            // Without a case of an enum, only a string can look like something else.
            let is_case = matches!(key, Value::Instance(_));
            let text = written(key);
            let mut place = 0;
            let mut keys = std::iter::from_fn(|| map.next(&mut place)).map(|pair| pair.0);
            let other = keys.find(|other| match other {
                Value::String(other) => *text == ***other,
                _ => is_case && !ops::same(key, *other) && *text == *written(*other),
            });
            if let Some(other) = other {
                let name = self.name;
                let shown = |key: Value| match key {
                    Value::String(text) => format!("\"{}\"", &**text),
                    _ => display::text(key).to_string(),
                };
                let (key, other) = (shown(key), shown(other));
                let message = format!("`{name}` can't tell the keys `{key}` and `{other}` apart");
                let help = "a JSON object has only strings for keys";
                return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
            }
            self.string(&text);
        }
        self.out.push_str(if self.indent > 0 { ": " } else { ":" });
        Ok(())
    }

    fn number(&mut self, value: f64) -> Outcome<()> {
        if !value.is_finite() {
            let value = display::text(Value::Decimal(value));
            return Err(fault(Kind::Value, format!("`{}` can't encode {value}", self.name)));
        }
        if value != 0.0 && value.abs() < 1e-6 {
            write!(self.out, "{value:e}").expect("writing to a string does not fail");
        } else {
            display::write(&mut self.out, Value::Decimal(value));
        }
        Ok(())
    }

    fn string(&mut self, text: &str) {
        self.out.push('"');
        let mut done = 0;
        for (at, byte) in text.bytes().enumerate() {
            let short = match byte {
                b'"' => "\\\"",
                b'\\' => "\\\\",
                b'\n' => "\\n",
                b'\r' => "\\r",
                b'\t' => "\\t",
                0x8 => "\\b",
                0xc => "\\f",
                ..b' ' => "",
                _ => continue,
            };
            self.out.push_str(&text[done..at]);
            done = at + 1;
            if short.is_empty() {
                write!(self.out, "\\u{byte:04x}").expect("writing to a string does not fail");
            } else {
                self.out.push_str(short);
            }
        }
        self.out.push_str(&text[done..]);
        self.out.push('"');
    }
}
