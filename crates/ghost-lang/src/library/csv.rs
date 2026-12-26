//! `csv`: tables as text, with a line for each row.

use super::options::Options;
use super::{Args, place_in};
use crate::class::CASE_VALUE;
use crate::display;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{self, fault};
use crate::value::{Arity, Key, Map, Outcome, Value};

pub(super) const METHODS: super::Functions = &[
    ("decode", "csv.decode()", Arity(1, 2), decode),
    ("encode", "csv.encode()", Arity(1, 2), encode),
];

/// What stands between two values.
fn separator(machine: &mut Machine, options: &Options) -> Outcome<char> {
    let Some(value) = options.get(machine, "separator") else { return Ok(',') };
    if let Value::String(text) = value {
        let mut characters = text.chars();
        if let (Some(character), None) = (characters.next(), characters.next())
            && !matches!(character, '"' | '\n' | '\r')
        {
            return Ok(character);
        }
    }
    let is_text = matches!(value, Value::String(_));
    Err(options.refuse("separator", "one character, such as `;`", value, is_text))
}

/// `csv.decode(text, options)`: a list with a map for each row, or with lists.
fn decode(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let options = Options::new(machine, args, 1, &["hasHeader", "separator"])?;
    let separator = separator(machine, &options)?;
    let has_header = options.boolean_or(machine, "hasHeader", true)?;
    let mut rows = Rows { text: &text, at: 0, separator };
    if text.starts_with('\u{feff}') {
        rows.at = 3;
    }
    let mut keys: Option<Vec<Key>> = None;
    let mut all = Vec::new();
    loop {
        // An empty line is no row.
        while let Some(b'\n' | b'\r') = text.as_bytes().get(rows.at) {
            rows.at += 1;
        }
        let start = rows.at;
        if start == text.len() {
            return Ok(machine.heap.list(all));
        }
        let row = rows.row()?;
        if !has_header {
            let row = row.into_iter().map(|value| machine.heap.string(value)).collect();
            all.push(machine.heap.list(row));
            continue;
        }
        let Some(keys) = &keys else {
            let mut names: Vec<Key> = Vec::new();
            for name in row {
                let key = Key::new(machine.heap.string(&*name)).expect("a string is a key");
                if names.iter().any(|other| ops::same(other.value(), key.value())) {
                    let message = format!("`csv.decode()` can't tell two columns apart: `{name}`");
                    let help = "`{ hasHeader: false }` makes a list of each row";
                    return Err(Box::new(Fault::new(Kind::Value, message).with_help(help)));
                }
                names.push(key);
            }
            keys = Some(names);
            continue;
        };
        if row.len() != keys.len() {
            let (got, want) = (row.len(), keys.len());
            let place = place_in(&text, start);
            let plural = if got == 1 { "" } else { "s" };
            let message = format!(
                "`csv.decode()` can't read a row with {got} value{plural} where the first has \
                 {want}, {place}"
            );
            return Err(fault(Kind::Value, message));
        }
        let map = machine.heap.add(Map::default());
        for (key, value) in keys.iter().zip(row) {
            let value = machine.heap.string(value);
            map.set(&mut machine.heap, *key, value);
        }
        all.push(Value::Map(map));
    }
}

struct Rows<'a> {
    text: &'a str,
    at: usize,
    separator: char,
}

impl Rows<'_> {
    /// The values up to the end of a line, and past it.
    fn row(&mut self) -> Outcome<Vec<String>> {
        let mut row = Vec::new();
        loop {
            row.push(self.value()?);
            let rest = &self.text[self.at..];
            if let Some(more) = rest.strip_prefix(self.separator) {
                self.at = self.text.len() - more.len();
                continue;
            }
            self.at += match rest.as_bytes() {
                [b'\r', b'\n', ..] => 2,
                [] => 0,
                _ => 1,
            };
            return Ok(row);
        }
    }

    fn value(&mut self) -> Outcome<String> {
        let ends = |letter: char| letter == self.separator || matches!(letter, '\n' | '\r');
        let start = self.at;
        let Some(mut rest) = self.text[start..].strip_prefix('"') else {
            let rest = &self.text[start..];
            let end = rest.find(ends).unwrap_or(rest.len());
            self.at += end;
            return Ok(rest[..end].to_owned());
        };
        let mut value = String::new();
        loop {
            let Some((part, after)) = rest.split_once('"') else {
                let place = place_in(self.text, start);
                let message =
                    format!("`csv.decode()` can't find the `\"` that ends the one {place}");
                return Err(fault(Kind::Value, message));
            };
            value.push_str(part);
            // Two of them are one that belongs to the value.
            if let Some(after) = after.strip_prefix('"') {
                value.push('"');
                rest = after;
                continue;
            }
            self.at = self.text.len() - after.len();
            if !after.is_empty() && !after.starts_with(ends) {
                let place = place_in(self.text, self.at);
                let message =
                    format!("`csv.decode()` expects a value to end after its `\"`, {place}");
                return Err(fault(Kind::Value, message));
            }
            return Ok(value);
        }
    }
}

/// `csv.encode(rows, options)`: of maps, whose keys are the first line, or of lists.
fn encode(machine: &mut Machine, args: Args) -> Outcome {
    let rows = machine.list(args, 0)?.snapshot();
    let options = Options::new(machine, args, 1, &["separator"])?;
    let separator = separator(machine, &options)?;
    let mut keys: Vec<Value> = Vec::new();
    let known = machine.heap.add(Map::default());
    for row in &rows {
        match row {
            Value::Map(map) => {
                for (key, _) in map.snapshot() {
                    let key = Key::new(key).expect("it is one");
                    if known.get(key).is_none() {
                        known.set(&mut machine.heap, key, Value::Null);
                        keys.push(key.value());
                    }
                }
            }
            Value::List(_) => {}
            other => {
                let message = format!(
                    "`csv.encode()` expects every row to be a map or a list, got {}",
                    other.described()
                );
                return Err(fault(Kind::Type, message));
            }
        }
    }
    let mut out = String::new();
    if let Some(Value::Map(_)) = rows.first() {
        line(&mut out, &keys, separator)?;
    }
    for row in &rows {
        match (row, rows[0]) {
            (Value::Map(map), Value::Map(_)) => {
                let value = |key: &Value| map.get(Key::new(*key)?);
                let values: Vec<_> =
                    keys.iter().map(|key| value(key).unwrap_or(Value::Null)).collect();
                line(&mut out, &values, separator)?;
            }
            (Value::List(list), Value::List(_)) => line(&mut out, &list.snapshot(), separator)?,
            _ => {
                let message = "`csv.encode()` can't put maps and lists in one table";
                return Err(fault(Kind::Type, message));
            }
        }
        if out.len() > ops::MAX_TEXT {
            return Err(super::string::too_long());
        }
    }
    machine.text(out)
}

fn line(out: &mut String, values: &[Value], separator: char) -> Outcome<()> {
    let start = out.len();
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(separator);
        }
        let value = match value {
            Value::Instance(case) if case.class.is_enum() => case.get(CASE_VALUE),
            other => *other,
        };
        let text = match value {
            Value::Null => continue,
            Value::String(text) => text.to_string(),
            Value::Bool(_)
            | Value::Integer(_)
            | Value::Decimal(_)
            | Value::Date(_)
            | Value::Duration(_) => display::text(value),
            _ => {
                let message = format!("`csv.encode()` can't put {} in a table", value.described());
                let help = "a table has strings, numbers, booleans and dates";
                return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
            }
        };
        let is_plain = !text.contains([separator, '"', '\n', '\r']) && text.trim() == text;
        if is_plain {
            out.push_str(&text);
        } else {
            out.push('"');
            out.push_str(&text.replace('"', "\"\""));
            out.push('"');
        }
    }
    // An empty line would be no row.
    if out.len() == start {
        out.push_str("\"\"");
    }
    out.push('\n');
    Ok(())
}
