//! The methods of a string. Positions and lengths count characters.

use super::arguments::Args;
use super::{Listed, number, range};
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{MAX_ITEMS, MAX_TEXT, fault};
use crate::value::{Arity, Gc, Outcome, Str, Value};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const METHODS: Listed<Gc<Str>> = &[
    ("allGroups", "string.allGroups()", ONE, |machine, text, args| {
        let pattern = machine.pattern(args, 0)?;
        let found = pattern.captures_iter(&text).take(MAX_ITEMS);
        let found = found.map(|found| machine.groups(&pattern, &found)).collect();
        Ok(machine.heap.list(found))
    }),
    ("charAt", "string.charAt()", ONE, |machine, text, args| {
        let index = usize::try_from(machine.integer(args, 0)?).ok();
        let character = index.and_then(|index| text.character(index));
        Ok(match character {
            Some(character) => machine.heap.character(character),
            None => machine.heap.string(""),
        })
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
    ("groups", "string.groups()", ONE, |machine, text, args| {
        let pattern = machine.pattern(args, 0)?;
        let found = pattern.captures(&text);
        Ok(found.map_or(Value::Null, |found| machine.groups(&pattern, &found)))
    }),
    ("indexOf", "string.indexOf()", ONE, |machine, text, args| {
        let found = match machine.argument(args, 0) {
            Value::Pattern(_) => machine.pattern(args, 0)?.find(&text).map(|found| found.start()),
            Value::String(wanted) => text.find(&**wanted),
            other => return Err(args.refuse(0, "a string or a pattern", other)),
        };
        Ok(place(&text, found))
    }),
    ("isEmpty", "string.isEmpty()", NONE, |_, text, _| Ok(Value::Bool(text.is_empty()))),
    ("lastIndexOf", "string.lastIndexOf()", ONE, |machine, text, args| {
        Ok(place(&text, text.rfind(&**machine.string(args, 0)?)))
    }),
    ("length", "string.length()", NONE, |_, text, _| Ok(Value::Integer(text.length() as i64))),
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
            let message = format!("`string.repeat()` count can't be negative, got {count}");
            return Err(fault(Kind::Value, message));
        };
        check_length(text.len().checked_mul(times))?;
        machine.text(text.repeat(times))
    }),
    ("replace", "string.replace()", Arity(2, 2), |machine, text, args| {
        let is_plain = matches!(machine.argument(args, 0), Value::String(_));
        if !is_plain || !matches!(machine.argument(args, 1), Value::String(_)) {
            return replace(machine, text, args);
        }
        let (from, to) = (machine.string(args, 0)?, machine.string(args, 1)?);
        if from.is_empty() {
            // It is between all characters.
            let added = text.matches(&**from).count().checked_mul(to.len());
            check_length(added.and_then(|added| added.checked_add(text.len())))?;
            return machine.text(text.replace(&**from, &to));
        }
        let (mut made, mut done) = (String::with_capacity(text.len()), 0);
        for (at, _) in text.match_indices(&**from) {
            made.push_str(&text[done..at]);
            made.push_str(&to);
            done = at + from.len();
            check_length(Some(made.len()))?;
        }
        made.push_str(&text[done..]);
        machine.text(made)
    }),
    ("reverse", "string.reverse()", NONE, |machine, text, _| {
        machine.text(text.chars().rev().collect())
    }),
    ("slice", "string.slice()", Arity(1, 2), |machine, text, args| {
        let length = text.length();
        let from = machine.integer(args, 0)?;
        let to = if args.count == 2 { machine.integer(args, 1)? } else { length as i64 };
        let (from, to) = range(args, from, to, length, "a string")?;
        Ok(machine.heap.string(&text[text.offset(from)..text.offset(to)]))
    }),
    ("split", "string.split()", ONE, |machine, text, args| {
        if let Value::Pattern(_) = machine.argument(args, 0) {
            let pattern = machine.pattern(args, 0)?;
            let parts = pattern.split(&text).take(MAX_ITEMS);
            let parts = parts.map(|part| machine.heap.string(part)).collect();
            return Ok(machine.heap.list(parts));
        }
        if !matches!(machine.argument(args, 0), Value::String(_)) {
            return Err(args.refuse(0, "a string or a pattern", machine.argument(args, 0)));
        }
        let separator = machine.string(args, 0)?;
        let parts: Vec<Value> = if separator.is_empty() {
            text.chars().map(|c| machine.heap.character(c)).take(MAX_ITEMS).collect()
        } else if let &[single] = separator.as_bytes() {
            // One letter is much quicker to look for than a text.
            let parts = text.split(char::from(single)).map(|part| machine.heap.string(part));
            parts.take(MAX_ITEMS).collect()
        } else {
            let parts = text.split(&**separator).map(|part| machine.heap.string(part));
            parts.take(MAX_ITEMS).collect()
        };
        Ok(machine.heap.list(parts))
    }),
    ("startsWith", "string.startsWith()", ONE, |machine, text, args| {
        Ok(Value::Bool(text.starts_with(&**machine.string(args, 0)?)))
    }),
    ("toBytes", "string.toBytes()", NONE, |machine, text, _| {
        Ok(machine.heap.bytes(text.as_bytes().to_vec()))
    }),
    // One character for one, so that a string keeps its length.
    ("toLowerCase", "string.toLowerCase()", NONE, |machine, text, _| {
        if text.is_plain() {
            return machine.text(text.to_ascii_lowercase());
        }
        machine.text(text.chars().filter_map(|c| c.to_lowercase().next()).collect())
    }),
    ("toNumber", "string.toNumber()", NONE, |_, text, _| number::parse(&text)),
    ("toString", "string.toString()", NONE, |_, text, _| Ok(Value::String(text))),
    ("toUpperCase", "string.toUpperCase()", NONE, |machine, text, _| {
        let upper = |c: char| {
            let mut upper = c.to_uppercase();
            if upper.len() == 1 { upper.next().unwrap_or(c) } else { c }
        };
        if text.is_plain() {
            return machine.text(text.to_ascii_uppercase());
        }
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

/// `text.replace()` with a pattern, or with a function that says what comes in place of what
/// was found. It is given that, and then what each group matched.
fn replace(machine: &mut Machine, text: Gc<Str>, args: Args) -> Outcome {
    let pattern = match machine.argument(args, 0) {
        Value::Pattern(_) => machine.pattern(args, 0)?,
        Value::String(wanted) => {
            let quoted = regex::escape(&wanted);
            std::rc::Rc::new(regex::Regex::new(&quoted).map_err(|_| too_long())?)
        }
        other => return Err(args.refuse(0, "a string or a pattern", other)),
    };
    let to = machine.argument(args, 1);
    if !matches!(to, Value::String(_) | Value::Function(_) | Value::Native(_)) {
        return Err(args.refuse(1, "a string or a function", to));
    }
    let mut made = String::new();
    let mut from = 0;
    for found in pattern.captures_iter(&text) {
        let all = found.get(0).expect("the first is all that was found");
        made.push_str(&text[from..all.start()]);
        from = all.end();
        if let Value::String(to) = to {
            made.push_str(&to);
        } else {
            let mut groups = Vec::with_capacity(found.len());
            for group in found.iter() {
                groups.push(match group {
                    Some(group) => machine.heap.string(group.as_str()),
                    None => Value::Null,
                });
            }
            let groups = machine.hold(groups);
            let answer = machine.call(args, to, &groups.snapshot())?;
            machine.write(args, &mut made, answer)?;
            machine.held.pop();
        }
        check_length(Some(made.len()))?;
    }
    made.push_str(&text[from..]);
    machine.text(made)
}

/// How many characters come before a byte, or -1 for none.
fn place(text: &Str, byte: Option<usize>) -> Value {
    let before = |byte| if text.is_plain() { byte } else { text[..byte].chars().count() };
    Value::Integer(byte.map_or(-1, |byte| before(byte) as i64))
}

/// Checks how many bytes a string will take before it is made.
fn check_length(length: Option<usize>) -> Outcome<()> {
    if length.is_some_and(|length| length <= MAX_TEXT) { Ok(()) } else { Err(too_long()) }
}

#[cold]
pub(crate) fn too_long() -> Box<Fault> {
    fault(Kind::Value, format!("a string can't be longer than {MAX_TEXT} bytes"))
}

/// What brings a string up to the length that is the first argument.
fn padding(machine: &mut Machine, text: &Str, args: Args) -> Outcome<String> {
    let wanted = usize::try_from(machine.integer(args, 0)?).unwrap_or(0);
    let given = if args.count == 2 { Some(machine.string(args, 1)?) } else { None };
    let filler = given.as_ref().map_or(" ", |text| text);
    let missing = wanted.saturating_sub(text.length());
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
                    machine.write(args, &mut made, machine.argument(args, used))?;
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
