//! `toml`: files with settings, which people write and programs read (TOML 1.0).

use super::{Args, place_in};
use crate::class::CASE_VALUE;
use crate::display;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Gc, Key, List, Map, Outcome, Value};
use std::collections::HashMap;

pub(super) const METHODS: super::Functions = &[
    ("decode", "toml.decode()", Arity(1, 1), decode),
    ("encode", "toml.encode()", Arity(1, 1), encode),
];

/// How deeply values may be nested, and how many names a key may have.
const MAX_DEPTH: usize = 100;

/// `toml.decode(text)`: a map.
fn decode(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let root = machine.heap.add(Map::default());
    let tables = HashMap::from([(root.address(), Table::Named)]);
    let at = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut reader = Reader { text: &text, at, machine, tables };
    reader.document(root).map_err(|wrong| {
        let place = place_in(&text, wrong.at);
        fault(
            Kind::Value,
            format!("`toml.decode()` can't read this as TOML: {}, {place}", wrong.what),
        )
    })?;
    Ok(Value::Map(root))
}

/// How a table came to be, which decides what may still be added to it.
#[derive(Clone, Copy, PartialEq)]
enum Table {
    /// Only because of one that is inside it: `[a.b]` makes `a`.
    Implied,
    /// With a line of its own: `[a]`.
    Named,
    /// By keys with a dot: `a.b = 1` makes `a`.
    Dotted,
}

/// Why some text is not TOML.
struct Wrong {
    at: usize,
    what: String,
}

type Read<T> = Result<T, Wrong>;

struct Reader<'a> {
    text: &'a str,
    at: usize,
    machine: &'a mut Machine,
    /// By the address of its map, and lists of tables by theirs. A table or list that is
    /// written as a value is not among them, because nothing may be added to it. Nothing
    /// is collected while this runs, so no address is used twice.
    tables: HashMap<usize, Table>,
}

impl Reader<'_> {
    fn document(&mut self, root: Gc<Map>) -> Read<()> {
        let mut table = root;
        loop {
            self.blank(true)?;
            if self.at == self.text.len() {
                return Ok(());
            }
            if self.eat("[[") {
                table = self.header(root, true)?;
            } else if self.eat("[") {
                table = self.header(root, false)?;
            } else {
                self.pair(table)?;
            }
            self.blank(false)?;
            if self.at < self.text.len() && !self.line_end() {
                return Err(self.expected("the end of the line"));
            }
        }
    }

    /// The table that `[a.b]` or `[[a.b]]` begins.
    fn header(&mut self, root: Gc<Map>, is_list: bool) -> Read<Gc<Map>> {
        let start = self.at;
        let names = self.names()?;
        let end = if is_list { "]]" } else { "]" };
        if !self.eat(end) {
            return Err(self.expected(&format!("`{end}`")));
        }
        let (last, before) = names.split_last().expect("there is always one");
        let taken = |name: &str| Wrong { at: start, what: format!("`{name}` is there already") };
        let mut table = root;
        for name in before {
            table = match table.get(self.key(name)) {
                None => self.add(table, name, Table::Implied),
                Some(Value::Map(inner)) if self.tables.contains_key(&inner.address()) => inner,
                // The last one that `[[a]]` has made.
                Some(Value::List(list)) if self.tables.contains_key(&list.address()) => {
                    let Some(Value::Map(inner)) = list.get(list.len() - 1) else {
                        unreachable!("such a list has tables")
                    };
                    inner
                }
                Some(_) => return Err(taken(name)),
            };
        }
        let there = table.get(self.key(last));
        if is_list {
            let map = self.machine.heap.add(Map::default());
            self.tables.insert(map.address(), Table::Named);
            match there {
                None => {
                    let list = self.machine.heap.list(vec![Value::Map(map)]);
                    if let Value::List(list) = list {
                        self.tables.insert(list.address(), Table::Named);
                    }
                    let key = self.key(last);
                    table.set(&mut self.machine.heap, key, list);
                }
                Some(Value::List(list)) if self.tables.contains_key(&list.address()) => {
                    list.push(Value::Map(map));
                }
                Some(_) => return Err(taken(last)),
            }
            return Ok(map);
        }
        match there {
            None => Ok(self.add(table, last, Table::Named)),
            Some(Value::Map(map)) if self.tables.get(&map.address()) == Some(&Table::Implied) => {
                self.tables.insert(map.address(), Table::Named);
                Ok(map)
            }
            Some(_) => Err(taken(last)),
        }
    }

    /// An empty table in another.
    fn add(&mut self, table: Gc<Map>, name: &str, how: Table) -> Gc<Map> {
        let map = self.machine.heap.add(Map::default());
        self.tables.insert(map.address(), how);
        let key = self.key(name);
        table.set(&mut self.machine.heap, key, Value::Map(map));
        map
    }

    fn key(&mut self, name: &str) -> Key {
        Key::new(self.machine.heap.string(name)).expect("a string is a key")
    }

    /// `a.b = value`
    fn pair(&mut self, mut table: Gc<Map>) -> Read<()> {
        self.pair_at(&mut table, 0)
    }

    fn pair_at(&mut self, table: &mut Gc<Map>, depth: usize) -> Read<()> {
        let start = self.at;
        let names = self.names()?;
        if !self.eat("=") {
            return Err(self.expected("`=`"));
        }
        self.spaces();
        let (last, before) = names.split_last().expect("there is always one");
        let taken = |name: &str| Wrong { at: start, what: format!("`{name}` is there already") };
        for name in before {
            *table = match table.get(self.key(name)) {
                None => self.add(*table, name, Table::Dotted),
                Some(Value::Map(map))
                    if self.tables.get(&map.address()) == Some(&Table::Dotted) =>
                {
                    map
                }
                Some(_) => return Err(taken(name)),
            };
        }
        let key = self.key(last);
        if table.get(key).is_some() {
            return Err(taken(last));
        }
        let value = self.value(depth)?;
        table.set(&mut self.machine.heap, key, value);
        Ok(())
    }

    /// Names with dots between them.
    fn names(&mut self) -> Read<Vec<String>> {
        let mut names = Vec::new();
        loop {
            self.spaces();
            let start = self.at;
            names.push(match self.peek() {
                Some(b'"') => self.text_value(false)?,
                Some(b'\'') => self.literal(false)?,
                _ => {
                    let rest = &self.text[start..];
                    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
                    let length = rest.bytes().take_while(|byte| is_name(*byte)).count();
                    if length == 0 {
                        return Err(self.expected("a name"));
                    }
                    self.at += length;
                    rest[..length].to_owned()
                }
            });
            if names.len() > MAX_DEPTH {
                let what = format!("a key can't have more than {MAX_DEPTH} names");
                return Err(Wrong { at: start, what });
            }
            self.spaces();
            if !self.eat(".") {
                return Ok(names);
            }
        }
    }

    fn value(&mut self, depth: usize) -> Read<Value> {
        if depth > MAX_DEPTH {
            return Err(self.wrong(format!("it is nested more than {MAX_DEPTH} deep")));
        }
        match self.peek() {
            Some(b'"') => {
                let text = self.text_value(true)?;
                Ok(self.machine.heap.string(text))
            }
            Some(b'\'') => {
                let text = self.literal(true)?;
                Ok(self.machine.heap.string(text))
            }
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.blank(true)?;
                    if self.eat("]") {
                        return Ok(self.machine.heap.list(items));
                    }
                    items.push(self.value(depth + 1)?);
                    self.blank(true)?;
                    if !self.eat(",") && self.peek() != Some(b']') {
                        return Err(self.expected("`,` or `]`"));
                    }
                }
            }
            Some(b'{') => {
                self.at += 1;
                let map = self.machine.heap.add(Map::default());
                self.spaces();
                if self.eat("}") {
                    return Ok(Value::Map(map));
                }
                let first = self.tables.len();
                loop {
                    self.pair_at(&mut { map }, depth + 1)?;
                    self.spaces();
                    if self.eat("}") {
                        break;
                    }
                    if !self.eat(",") {
                        return Err(self.expected("`,` or `}`"));
                    }
                }
                // What dots have made in here is finished, too.
                if self.tables.len() > first {
                    self.finish(map);
                }
                Ok(Value::Map(map))
            }
            _ => self.word(),
        }
    }

    fn finish(&mut self, map: Gc<Map>) {
        for (_, value) in map.snapshot() {
            if let Value::Map(inner) = value
                && self.tables.remove(&inner.address()).is_some()
            {
                self.finish(inner);
            }
        }
    }

    /// A boolean, a number or a date.
    fn word(&mut self) -> Read<Value> {
        let rest = &self.text[self.at..];
        let is_part = |byte: u8| byte.is_ascii_alphanumeric() || b"+-_.:".contains(&byte);
        let mut length = rest.bytes().take_while(|byte| is_part(*byte)).count();
        if length == 0 {
            return Err(self.expected("a value"));
        }
        // The time may stand apart from its day.
        let is_day = length == 10 && rest.as_bytes()[4] == b'-';
        let after = &rest.as_bytes()[length..];
        if is_day && after.first() == Some(&b' ') && after.get(1).is_some_and(u8::is_ascii_digit) {
            length += 1 + after[1..].iter().take_while(|byte| is_part(**byte)).count();
        }
        let word = &rest[..length];
        let value = match word {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => self.number(word)?.or_else(|| self.date(word)),
        };
        let Some(value) = value else {
            let mut what = format!("`{word}` is no value");
            if word.starts_with(|first: char| first.is_ascii_alphabetic()) {
                what.push_str("; a text needs quotes");
            }
            return Err(self.wrong(what));
        };
        self.at += length;
        Ok(value)
    }

    fn number(&self, word: &str) -> Read<Option<Value>> {
        let (sign, digits) = match word.as_bytes()[0] {
            b'+' => (1.0, &word[1..]),
            b'-' => (-1.0, &word[1..]),
            _ => (1.0, word),
        };
        match digits {
            "inf" => return Ok(Some(Value::Decimal(sign * f64::INFINITY))),
            "nan" => return Ok(Some(Value::Decimal(f64::NAN))),
            _ => {}
        }
        // Only a whole number without a sign has another base than ten.
        let prefixes = [("0x", 16), ("0o", 8), ("0b", 2)];
        let other =
            prefixes.into_iter().find_map(|(start, base)| Some((word.strip_prefix(start)?, base)));
        let (digits, base) = other.unwrap_or((digits, 10));
        let is_digit =
            |byte: Option<&u8>| byte.is_some_and(|byte| char::from(*byte).is_digit(base));
        let bytes = digits.as_bytes();
        // A `_` only stands between two digits.
        let is_apart = |(at, byte): (usize, &u8)| {
            *byte != b'_' || at > 0 && is_digit(bytes.get(at - 1)) && is_digit(bytes.get(at + 1))
        };
        if !bytes.iter().enumerate().all(is_apart) {
            return Ok(None);
        }
        let plain = digits.replace('_', "");
        let too_large = || self.wrong(format!("{word} is too large for a number"));
        if other.is_some() {
            if plain.is_empty() || !plain.chars().all(|digit| digit.is_digit(base)) {
                return Ok(None);
            }
            let number = i64::from_str_radix(&plain, base).map_err(|_| too_large())?;
            return Ok(Some(Value::Integer(number)));
        }
        let count = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let whole = count(&plain);
        if whole == 0 || whole > 1 && plain.starts_with('0') {
            return Ok(None);
        }
        let mut rest = &plain[whole..];
        let signed = if sign < 0.0 { format!("-{plain}") } else { plain.clone() };
        if rest.is_empty() {
            return signed.parse().map(|it| Some(Value::Integer(it))).map_err(|_| too_large());
        }
        if let Some(fraction) = rest.strip_prefix('.') {
            let length = count(fraction);
            if length == 0 {
                return Ok(None);
            }
            rest = &fraction[length..];
        }
        if let Some(power) = rest.strip_prefix(['e', 'E']) {
            let power = power.strip_prefix(['+', '-']).unwrap_or(power);
            if power.is_empty() || count(power) != power.len() {
                return Ok(None);
            }
            rest = "";
        }
        if !rest.is_empty() {
            return Ok(None);
        }
        let number: f64 = signed.parse().expect("Rust reads these, too");
        if number.is_infinite() { Err(too_large()) } else { Ok(Some(Value::Decimal(number))) }
    }

    /// A date, or a time of day, which Ghost has only as text.
    fn date(&mut self, word: &str) -> Option<Value> {
        let is_time = word.as_bytes().get(2) == Some(&b':');
        let full = if is_time { format!("2000-01-01T{word}") } else { word.to_ascii_uppercase() };
        let is_local = !full.contains('Z') && full.len() > 10 && !full[10..].contains(['+', '-']);
        if is_time && !is_local || full.contains(',') {
            return None;
        }
        let date = super::date::parse(&full.replacen(' ', "T", 1))?;
        Some(if is_time {
            self.machine.heap.string(word)
        } else {
            Value::Date(self.machine.heap.add(date))
        })
    }

    /// A text in `"`, or in three of them if that `may` be.
    fn text_value(&mut self, may: bool) -> Read<String> {
        let start = self.at;
        let is_long = may && self.eat("\"\"\"");
        if is_long {
            self.line_end();
        } else {
            self.at += 1;
        }
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let is_stop =
                |byte: u8| matches!(byte, b'"' | b'\\' | 0x7f) || byte < b' ' && byte != b'\t';
            let stop = rest.bytes().position(is_stop);
            let Some(stop) = stop else {
                return Err(Wrong { at: start, what: "this text has no end".into() });
            };
            out.push_str(&rest[..stop]);
            self.at += stop;
            if is_long && self.line_end() {
                out.push('\n');
                continue;
            }
            match self.peek() {
                Some(b'"') if is_long => {
                    let count = self.text[self.at..].bytes().take_while(|it| *it == b'"').count();
                    // The last three end it, and up to two before them belong to it.
                    let count = count.min(5);
                    self.at += count;
                    if count < 3 {
                        out.push_str(&"\""[..1].repeat(count));
                        continue;
                    }
                    out.push_str(&"\"".repeat(count - 3));
                    return Ok(out);
                }
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => self.escape(&mut out, is_long)?,
                _ => return Err(self.control(start)),
            }
        }
    }

    /// What is after a `\`.
    fn escape(&mut self, out: &mut String, is_long: bool) -> Read<()> {
        let start = self.at;
        self.at += 1;
        // At the end of a line, everything up to the next letter is left out.
        if is_long {
            let rest = &self.text[self.at..];
            let space = rest.len() - rest.trim_start_matches([' ', '\t', '\r', '\n']).len();
            if let Some(line) = rest[..space].find('\n')
                && rest[..line].trim_matches([' ', '\t', '\r']).is_empty()
            {
                self.at += space;
                return Ok(());
            }
        }
        let wrong = Wrong { at: start, what: "this is not an escape that TOML has".into() };
        let Some(letter) = self.peek() else { return Err(wrong) };
        self.at += 1;
        out.push(match letter {
            b'b' => '\u{8}',
            b't' => '\t',
            b'n' => '\n',
            b'f' => '\u{c}',
            b'r' => '\r',
            b'"' => '"',
            b'\\' => '\\',
            b'u' | b'U' => {
                let length = if letter == b'u' { 4 } else { 8 };
                let digits = self.text.get(self.at..self.at + length);
                let digits = digits.filter(|it| it.bytes().all(|digit| digit.is_ascii_hexdigit()));
                let code = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
                let Some(character) = code.and_then(char::from_u32) else { return Err(wrong) };
                self.at += length;
                character
            }
            _ => return Err(wrong),
        });
        Ok(())
    }

    /// A text in `'`, in which nothing has a meaning.
    fn literal(&mut self, may: bool) -> Read<String> {
        let start = self.at;
        let is_long = may && self.eat("'''");
        if is_long {
            self.line_end();
        } else {
            self.at += 1;
        }
        let rest = &self.text[self.at..];
        let Some(mut length) = rest.find(if is_long { "'''" } else { "'" }) else {
            return Err(Wrong { at: start, what: "this text has no end".into() });
        };
        if is_long {
            let more = rest[length + 3..].bytes().take(2).take_while(|it| *it == b'\'').count();
            length += more;
        }
        let text = &rest[..length];
        let is_wrong = |letter: char| {
            letter.is_ascii_control() && letter != '\t' && !(is_long && "\r\n".contains(letter))
        };
        if let Some(at) = text.find(is_wrong) {
            self.at += at;
            return Err(self.control(start));
        }
        self.at += length + if is_long { 3 } else { 1 };
        Ok(text.replace("\r\n", "\n"))
    }

    #[cold]
    fn control(&self, start: usize) -> Wrong {
        if let Some(b'\n' | b'\r') = self.peek() {
            let what = "this text does not end on its line; `\"\"\"` begins one with several";
            return Wrong { at: start, what: what.into() };
        }
        self.wrong("a control character in a text has to be escaped".into())
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, text: &str) -> bool {
        let is_it = self.text[self.at..].starts_with(text);
        self.at += if is_it { text.len() } else { 0 };
        is_it
    }

    fn line_end(&mut self) -> bool {
        self.eat("\n") || self.eat("\r\n")
    }

    fn spaces(&mut self) {
        while let Some(b' ' | b'\t') = self.peek() {
            self.at += 1;
        }
    }

    /// Spaces and a comment, and any number of lines with only these.
    fn blank(&mut self, has_lines: bool) -> Read<()> {
        loop {
            self.spaces();
            if self.eat("#") {
                let rest = &self.text[self.at..];
                let length = rest.find('\n').unwrap_or(rest.len());
                let comment = rest[..length].strip_suffix('\r').unwrap_or(&rest[..length]);
                if let Some(at) = comment.find(|it: char| it.is_ascii_control() && it != '\t') {
                    self.at += at;
                    return Err(self.wrong("a comment can't have control characters".into()));
                }
                self.at += comment.len();
            }
            if !has_lines || !self.line_end() {
                return Ok(());
            }
        }
    }

    #[cold]
    fn expected(&self, what: &str) -> Wrong {
        let got = match self.text[self.at..].chars().next() {
            Some('\n' | '\r') => "the end of the line".into(),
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

/// `toml.encode(value)`, of a map.
fn encode(machine: &mut Machine, args: Args) -> Outcome {
    let map = machine.map(args, 0)?;
    let mut writer = Writer { out: String::new(), open: Vec::new(), path: Vec::new() };
    writer.table(map)?;
    machine.text(writer.out)
}

struct Writer {
    out: String,
    /// The maps and lists that this is in the middle of.
    open: Vec<usize>,
    /// The names of the tables that this is in.
    path: Vec<String>,
}

impl Writer {
    /// The keys of a table, and then the tables in it. Those have to come last, because a
    /// key belongs to the table above it.
    fn table(&mut self, map: Gc<Map>) -> Outcome<()> {
        self.enter(map.address())?;
        let mut tables = Vec::new();
        for (key, value) in map.snapshot() {
            let name = self.name(key)?;
            match value {
                Value::Map(inner) => tables.push((name, vec![inner], false)),
                Value::List(list) if let Some(maps) = all_maps(list) => {
                    self.enter(list.address())?;
                    self.open.pop();
                    tables.push((name, maps, true));
                }
                value => {
                    self.out.push_str(&name);
                    self.out.push_str(" = ");
                    self.value(value)?;
                    self.out.push('\n');
                }
            }
        }
        for (name, maps, is_list) in tables {
            self.path.push(name);
            for map in maps {
                // One with nothing but tables in it needs no line.
                let is_only_tables = map.len() > 0
                    && map.snapshot().iter().all(|(_, value)| matches!(value, Value::Map(_)));
                if is_list || !is_only_tables {
                    if !self.out.is_empty() {
                        self.out.push('\n');
                    }
                    let (start, end) = if is_list { ("[[", "]]\n") } else { ("[", "]\n") };
                    self.out.push_str(start);
                    self.out.push_str(&self.path.join("."));
                    self.out.push_str(end);
                }
                self.table(map)?;
            }
            self.path.pop();
        }
        self.open.pop();
        Ok(())
    }

    fn enter(&mut self, address: usize) -> Outcome<()> {
        if self.open.contains(&address) {
            return Err(fault(
                Kind::Value,
                "`toml.encode()` can't encode a value that contains itself",
            ));
        }
        if self.open.len() >= MAX_DEPTH {
            let message =
                format!("`toml.encode()` can't encode values nested more than {MAX_DEPTH} deep");
            return Err(fault(Kind::Value, message));
        }
        if self.out.len() > MAX_TEXT {
            return Err(super::string::too_long());
        }
        self.open.push(address);
        Ok(())
    }

    fn name(&self, key: Value) -> Outcome<String> {
        let text = match plain(key) {
            Value::String(text) => text.to_string(),
            key @ (Value::Bool(_) | Value::Integer(_) | Value::Decimal(_) | Value::Date(_)) => {
                display::text(key)
            }
            _ => {
                let key = key.described();
                let message = format!("`toml.encode()` can't encode a map with {key} as a key");
                return Err(fault(Kind::Type, message));
            }
        };
        let is_name = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
        if !text.is_empty() && text.bytes().all(is_name) {
            return Ok(text);
        }
        let mut quoted = String::new();
        quote(&mut quoted, &text, false);
        Ok(quoted)
    }

    /// A value on the line of its key.
    fn value(&mut self, value: Value) -> Outcome<()> {
        match plain(value) {
            Value::String(text) => quote(&mut self.out, &text, text.contains('\n')),
            Value::Decimal(number) if number.is_nan() => self.out.push_str("nan"),
            Value::Decimal(number) if number.is_infinite() => {
                self.out.push_str(if number > 0.0 { "inf" } else { "-inf" });
            }
            value @ (Value::Bool(_) | Value::Integer(_) | Value::Decimal(_) | Value::Date(_)) => {
                display::write(&mut self.out, value);
            }
            value @ Value::Duration(_) => quote(&mut self.out, &display::text(value), false),
            Value::List(list) => self.items(list.address(), list.snapshot())?,
            Value::Set(set) => {
                let items = set.snapshot().into_iter().map(|(item, _)| item).collect();
                self.items(set.address(), items)?;
            }
            Value::Map(map) => {
                self.enter(map.address())?;
                self.out.push('{');
                for (index, (key, value)) in map.snapshot().into_iter().enumerate() {
                    let name = self.name(key)?;
                    self.out.push_str(if index > 0 { ", " } else { " " });
                    self.out.push_str(&name);
                    self.out.push_str(" = ");
                    self.value(value)?;
                }
                self.out.push_str(if map.len() > 0 { " }" } else { "}" });
                self.open.pop();
            }
            other => {
                let message = format!("`toml.encode()` can't encode {}", other.described());
                let help = match other {
                    Value::Null => "TOML has no null; leave the key out instead",
                    _ => "TOML has maps, lists, strings, numbers, booleans and dates",
                };
                return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
            }
        }
        Ok(())
    }

    fn items(&mut self, address: usize, items: Vec<Value>) -> Outcome<()> {
        self.enter(address)?;
        self.out.push('[');
        for (index, item) in items.into_iter().enumerate() {
            if index > 0 {
                self.out.push_str(", ");
            }
            self.value(item)?;
        }
        self.out.push(']');
        self.open.pop();
        Ok(())
    }
}

/// A case of an enum is its value.
fn plain(value: Value) -> Value {
    match value {
        Value::Instance(case) if case.class.is_enum() => case.get(CASE_VALUE),
        other => other,
    }
}

/// What is in a list that has maps and nothing else.
fn all_maps(list: Gc<List>) -> Option<Vec<Gc<Map>>> {
    let map = |value| if let Value::Map(map) = value { Some(map) } else { None };
    list.snapshot().into_iter().map(map).collect::<Option<Vec<_>>>().filter(|maps| !maps.is_empty())
}

/// Writes a text in quotes. One with several lines keeps them.
fn quote(out: &mut String, text: &str, is_long: bool) {
    let mark = if is_long { "\"\"\"" } else { "\"" };
    out.push_str(mark);
    if is_long {
        out.push('\n');
    }
    for letter in text.chars() {
        match letter {
            '\n' if is_long => out.push('\n'),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ if letter.is_ascii_control() => out.push_str(&format!("\\u{:04x}", letter as u32)),
            _ => out.push(letter),
        }
    }
    out.push_str(mark);
}
