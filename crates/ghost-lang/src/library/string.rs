//! The methods of a string. Positions and lengths count characters.

use super::arguments::Args;
use super::{Listed, number, range};
use crate::display;
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{MAX_ITEMS, MAX_TEXT, fault};
use crate::value::{Arity, Gc, Outcome, Str, Value};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const METHODS: Listed<Gc<Str>> = &[
    ("charAt", "string.charAt()", ONE, |machine, text, args| {
        let index = usize::try_from(machine.integer(args, 0)?).ok();
        let character = index.and_then(|index| text.chars().nth(index));
        Ok(machine.heap.string(character.map(String::from).unwrap_or_default()))
    }),
    ("contains", "string.contains()", ONE, |machine, text, args| {
        Ok(Value::Bool(text.contains(&**machine.string(args, 0)?)))
    }),
    ("endsWith", "string.endsWith()", ONE, |machine, text, args| {
        Ok(Value::Bool(text.ends_with(&**machine.string(args, 0)?)))
    }),
    ("find", "string.find()", ONE, |machine, text, args| {
        let pattern = machine.pattern(args, 0)?;
        let found = pattern.find(&text).map(|found| found.as_str());
        Ok(machine.heap.string(found.unwrap_or_default()))
    }),
    ("findAll", "string.findAll()", ONE, |machine, text, args| {
        let pattern = machine.pattern(args, 0)?;
        let found = pattern.find_iter(&text).map(|found| machine.heap.string(found.as_str()));
        let found = found.collect();
        Ok(machine.heap.list(found))
    }),
    ("format", "string.format()", Arity::ANY, format_text),
    ("indexOf", "string.indexOf()", ONE, |machine, text, args| {
        Ok(place(&text, text.find(&**machine.string(args, 0)?)))
    }),
    ("isEmpty", "string.isEmpty()", NONE, |_, text, _| Ok(Value::Bool(text.is_empty()))),
    ("lastIndexOf", "string.lastIndexOf()", ONE, |machine, text, args| {
        Ok(place(&text, text.rfind(&**machine.string(args, 0)?)))
    }),
    ("length", "string.length()", NONE, |_, text, _| {
        Ok(Value::Integer(text.chars().count() as i64))
    }),
    ("matches", "string.matches()", ONE, |machine, text, args| {
        Ok(Value::Bool(machine.pattern(args, 0)?.is_match(&text)))
    }),
    ("padEnd", "string.padEnd()", Arity(1, 2), |machine, text, args| {
        let padding = padding(machine, &text, args)?;
        machine.text([&**text, &padding].concat())
    }),
    ("padStart", "string.padStart()", Arity(1, 2), |machine, text, args| {
        let padding = padding(machine, &text, args)?;
        machine.text([&*padding, &text].concat())
    }),
    ("repeat", "string.repeat()", ONE, |machine, text, args| {
        let count = machine.integer(args, 0)?;
        let Ok(times) = usize::try_from(count) else {
            let message = format!("`string.repeat()` count cannot be negative, got {count}");
            return Err(fault(Kind::Value, message));
        };
        check_length(text.len().checked_mul(times))?;
        machine.text(text.repeat(times))
    }),
    ("replace", "string.replace()", Arity(2, 2), |machine, text, args| {
        let (from, to) = (machine.string(args, 0)?, machine.string(args, 1)?);
        if to.len() > from.len() {
            let added = text.matches(&**from).count().checked_mul(to.len() - from.len());
            check_length(added.and_then(|added| added.checked_add(text.len())))?;
        }
        machine.text(text.replace(&**from, &to))
    }),
    ("reverse", "string.reverse()", NONE, |machine, text, _| {
        machine.text(text.chars().rev().collect())
    }),
    ("slice", "string.slice()", Arity(1, 2), |machine, text, args| {
        let length = text.chars().count();
        let from = machine.integer(args, 0)?;
        let to = if args.count == 2 { machine.integer(args, 1)? } else { length as i64 };
        let (from, to) = range(args, from, to, length, "a string")?;
        let rest = &text[offset(&text, from)..];
        Ok(machine.heap.string(&rest[..offset(rest, to - from)]))
    }),
    ("split", "string.split()", ONE, |machine, text, args| {
        let separator = machine.string(args, 0)?;
        let parts: Vec<Value> = if separator.is_empty() {
            text.chars().map(|c| machine.heap.string(String::from(c))).take(MAX_ITEMS).collect()
        } else {
            let parts = text.split(&**separator).map(|part| machine.heap.string(part));
            parts.take(MAX_ITEMS).collect()
        };
        Ok(machine.heap.list(parts))
    }),
    ("startsWith", "string.startsWith()", ONE, |machine, text, args| {
        Ok(Value::Bool(text.starts_with(&**machine.string(args, 0)?)))
    }),
    // One character for one, so that a string keeps its length.
    ("toLowerCase", "string.toLowerCase()", NONE, |machine, text, _| {
        machine.text(text.chars().filter_map(|c| c.to_lowercase().next()).collect())
    }),
    ("toNumber", "string.toNumber()", NONE, |_, text, _| number::parse(&text)),
    ("toString", "string.toString()", NONE, |_, text, _| Ok(Value::String(text))),
    ("toUpperCase", "string.toUpperCase()", NONE, |machine, text, _| {
        let upper = |c: char| {
            let mut upper = c.to_uppercase();
            if upper.len() == 1 { upper.next().unwrap_or(c) } else { c }
        };
        machine.text(text.chars().map(upper).collect())
    }),
    ("trim", "string.trim()", NONE, |machine, text, _| Ok(machine.heap.string(text.trim()))),
    ("trimEnd", "string.trimEnd()", NONE, |machine, text, _| {
        Ok(machine.heap.string(text.trim_end()))
    }),
    ("trimStart", "string.trimStart()", NONE, |machine, text, _| {
        Ok(machine.heap.string(text.trim_start()))
    }),
];

/// How many characters come before a byte, or -1 for none.
fn place(text: &str, byte: Option<usize>) -> Value {
    Value::Integer(byte.map_or(-1, |byte| text[..byte].chars().count() as i64))
}

/// Where a character starts, or the end of the text for one just past it.
fn offset(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(byte, _)| byte)
}

/// Checks how many bytes a string will take before it is made.
fn check_length(length: Option<usize>) -> Outcome<()> {
    if length.is_some_and(|length| length <= MAX_TEXT) { Ok(()) } else { Err(too_long()) }
}

#[cold]
pub(crate) fn too_long() -> Box<Fault> {
    fault(Kind::Value, format!("a string cannot be longer than {MAX_TEXT} bytes"))
}

/// What brings a string up to the length that is the first argument.
fn padding(machine: &mut Machine, text: &str, args: Args) -> Outcome<String> {
    let wanted = usize::try_from(machine.integer(args, 0)?).unwrap_or(0);
    let given = if args.count == 2 { Some(machine.string(args, 1)?) } else { None };
    let filler = given.as_ref().map_or(" ", |text| text);
    let missing = wanted.saturating_sub(text.chars().count());
    if filler.is_empty() {
        return Ok(String::new());
    }
    check_length(Some(missing))?;
    Ok(filler.chars().cycle().take(missing).collect())
}

/// `"%s of %s".format(1, 2)`: each `%s` is the next argument, and `%%` is `%`.
fn format_text(machine: &mut Machine, text: Gc<Str>, args: Args) -> Outcome {
    let problem = |message: String, help: &str| {
        Err(Box::new(Fault::new(Kind::Argument, message).with_help(help)))
    };
    let mut made = String::new();
    let mut used = 0;
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            made.push(character);
            continue;
        }
        match characters.next() {
            Some('%') => made.push('%'),
            Some('s') => {
                if used < args.count {
                    display::write(&mut made, machine.argument(args, used));
                }
                used += 1;
            }
            other => {
                let found = format!("%{}", other.map(String::from).unwrap_or_default());
                let message = format!("`string.format()` does not know `{found}`");
                return problem(message, "`%s` stands for a value, and `%%` for a percent sign");
            }
        }
        if made.len() > MAX_TEXT {
            return Err(too_long());
        }
    }
    if used != args.count {
        let plural = if used == 1 { "" } else { "s" };
        let count = args.count;
        let message = format!(
            "`string.format()` has {used} `%s` and needs {used} value{plural}, got {count}"
        );
        return problem(message, "each `%s` takes the next argument");
    }
    machine.text(made)
}
