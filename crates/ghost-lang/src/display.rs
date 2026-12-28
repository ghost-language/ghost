//! Values as text: what `console.log`, a template and `toString()` show.

use crate::library::Args;
use crate::machine::Machine;
use crate::matrix::{Matrix, Numbers};
use crate::value::{Outcome, Value};
use std::fmt::Write;

/// How deeply collections are written out before the rest is left out. Writing
/// one is recursive, and a host may run Ghost on a small stack.
const MAX_DEPTH: usize = 100;

/// Writes a value the way a program sees it. A string is its own text.
pub(crate) fn write(out: &mut String, value: Value) {
    match value {
        Value::String(text) | Value::Html(text) => out.push_str(&text),
        _ => {
            let written =
                Writer { out, open: Vec::new(), most: usize::MAX, own: None }.nested(value);
            debug_assert!(written.is_ok(), "nothing was run that could fail");
        }
    }
}

impl Machine {
    /// Writes a value the way a program sees it, with the `toString()` of the
    /// classes that have one. `args` are those of the function that wants it.
    #[inline]
    pub fn write(&mut self, args: Args, out: &mut String, value: Value) -> Outcome<()> {
        match value {
            Value::String(text) => out.push_str(&text),
            Value::Instance(_) | Value::List(_) | Value::Map(_) | Value::Set(_) => {
                return self.write_own(args, out, value);
            }
            _ => write(out, value),
        }
        Ok(())
    }

    fn write_own(&mut self, args: Args, out: &mut String, value: Value) -> Outcome<()> {
        let held = self.held.len();
        let own = Some((&mut *self, args));
        let written = Writer { out, open: Vec::new(), most: usize::MAX, own }.nested(value);
        self.held.truncate(held);
        written
    }

    /// What a program that has ended answered, as `console.log()` would show it.
    pub fn shown(&mut self, answer: Value) -> Outcome<String> {
        let mut text = String::new();
        self.held.push(answer);
        self.write(Args { name: "the prompt", start: 0, count: 0 }, &mut text, answer)?;
        Ok(text)
    }
}

/// How many of the bytes in a `Bytes` are shown.
const MOST_BYTES: usize = 32;

/// How many rows and columns of a matrix are written, for the same reason.
const MOST_ROWS: usize = 6;
const MOST_COLUMNS: usize = 8;

/// The longest a value in a report is, in characters.
const BRIEF: usize = 40;

/// A value as it could be written in a program, cut short if it is long.
pub(crate) fn brief(value: Value) -> String {
    let mut text = String::new();
    let mut writer = Writer { out: &mut text, open: Vec::new(), most: 4 * BRIEF, own: None };
    let written = writer.nested(value);
    debug_assert!(written.is_ok(), "nothing was run that could fail");
    if text.chars().count() > BRIEF {
        text = text.chars().take(BRIEF - 1).collect();
        text.push('…');
    }
    text
}

/// A string as it could be written in a program.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::new();
    Writer { out: &mut out, open: Vec::new(), most: usize::MAX, own: None }.quoted(text);
    out
}

/// A value as `toString()` answers it.
pub(crate) fn text(value: Value) -> String {
    let mut text = String::new();
    write(&mut text, value);
    text
}

/// A whole number. Labels are full of them, and this is less work than Rust's own
/// way, which can also pad and align.
pub(crate) fn integer(out: &mut String, value: i64) {
    let mut digits = [b'0'; 20];
    let mut start = digits.len();
    let mut rest = value.unsigned_abs();
    loop {
        start -= 1;
        digits[start] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if value < 0 {
        start -= 1;
        digits[start] = b'-';
    }
    out.extend(digits[start..].iter().map(|digit| char::from(*digit)));
}

/// A whole number exactly, and a decimal in the fewest digits that read back as
/// the same number.
fn number(out: &mut String, value: f64) {
    let size = value.abs();
    let result = if value.is_nan() {
        write!(out, "NaN")
    } else if value.is_infinite() {
        write!(out, "{}Infinity", if value < 0.0 { "-" } else { "" })
    } else if size >= 1e21 {
        // Rust leaves out the `+`.
        write!(out, "{}", format!("{value:e}").replace('e', "e+"))
    } else if size < 1e-21 && size != 0.0 {
        write!(out, "{value:e}")
    } else {
        write!(out, "{value}")
    };
    result.expect("writing to a string does not fail");
}

struct Writer<'a> {
    out: &'a mut String,
    /// The collections being written, to notice one inside itself.
    open: Vec<usize>,
    /// How many bytes are enough. What comes after may be left out.
    most: usize,
    /// What runs the program's own `toString()`, and for whom, if anything does.
    own: Option<(&'a mut Machine, Args)>,
}

impl Writer<'_> {
    /// Its size, and the numbers or the first few of them.
    fn matrix(&mut self, matrix: &Matrix) {
        self.out.push_str("Matrix ");
        self.out.push_str(&matrix.size());
        self.out.push_str(" [");
        let numbers = matrix.read();
        for row in 0..matrix.rows.min(MOST_ROWS) {
            self.separate(row);
            self.out.push('[');
            for column in 0..matrix.columns.min(MOST_COLUMNS) {
                self.separate(column);
                match &*numbers {
                    Numbers::Double(numbers) => {
                        number(self.out, numbers[row * matrix.columns + column]);
                    }
                    // As few digits as it takes to tell it from others of its form.
                    Numbers::Single(numbers) => {
                        let single = numbers[row * matrix.columns + column];
                        let short = single.to_string().parse().unwrap_or(f64::from(single));
                        number(self.out, short);
                    }
                }
            }
            self.out.push_str(if matrix.columns > MOST_COLUMNS { ", …]" } else { "]" });
        }
        self.out.push_str(if matrix.rows > MOST_ROWS { ", …]" } else { "]" });
    }

    /// Writes a value inside a collection, where a string is quoted so that
    /// `"1"` and `1` can be told apart.
    fn nested(&mut self, value: Value) -> Outcome<()> {
        match value {
            Value::Unset
            | Value::Null
            | Value::Cell(_)
            | Value::Raised(_)
            | Value::Promise(_)
            | Value::Generator(_) => {
                self.out.push_str("null");
            }
            Value::Bool(value) => self.out.push_str(if value { "true" } else { "false" }),
            Value::Integer(value) => integer(self.out, value),
            Value::Decimal(value) => number(self.out, value),
            Value::String(text) => self.quoted(&text),
            Value::Function(_) | Value::Native(_) => self.out.push_str("function"),
            Value::Module(module) => {
                self.out.push_str("module ");
                self.out.push_str(module.name);
            }
            Value::Class(_) | Value::Trait(_) | Value::Maker(_) => {
                self.out.push_str(value.type_name());
                self.out.push(' ');
                match value {
                    Value::Class(class) => self.out.push_str(&class.body.name),
                    Value::Trait(body) => self.out.push_str(&body.name),
                    Value::Maker(class) => self.out.push_str(class.name),
                    _ => unreachable!("it is one of these"),
                }
            }
            Value::Object(object) => self.out.push_str(&object.text()),
            Value::Date(date) => {
                write!(self.out, "{}", *date).expect("writing to a string does not fail");
            }
            Value::Duration(duration) => {
                write!(self.out, "{}", *duration).expect("writing to a string does not fail");
            }
            Value::Pattern(pattern) => self.out.push_str(&pattern.text),
            Value::Html(page) => self.out.push_str(&page),
            Value::Bytes(bytes) => {
                self.out.push_str("Bytes [");
                let bytes = bytes.read();
                for (index, byte) in bytes.iter().take(MOST_BYTES).enumerate() {
                    let space = if index > 0 { " " } else { "" };
                    write!(self.out, "{space}{byte:02x}").expect("a string takes anything");
                }
                if bytes.len() > MOST_BYTES {
                    let more = bytes.len() - MOST_BYTES;
                    write!(self.out, " … and {more} more").expect("a string takes anything");
                }
                self.out.push(']');
            }
            Value::Matrix(matrix) => self.matrix(&matrix),
            Value::Set(set) => {
                if !self.enter(value, set.address()) {
                    self.out.push_str("Set [...]");
                    return Ok(());
                }
                self.out.push_str("Set [");
                for (index, item) in set.keys().into_iter().enumerate() {
                    if self.out.len() >= self.most {
                        break;
                    }
                    self.separate(index);
                    self.nested(item)?;
                }
                self.out.push(']');
                self.open.pop();
            }
            Value::Instance(instance) => {
                if let Some((machine, args)) = &mut self.own
                    && let Some(Value::String(text)) = machine.own_text(*args, instance)?
                {
                    self.out.push_str(&text);
                    return Ok(());
                }
                if let Some(case) = instance.case() {
                    self.out.push_str(&case);
                    return Ok(());
                }
                self.out.push_str("class instance ");
                self.out.push_str(&instance.class.body.name);
            }
            Value::List(list) => {
                if !self.enter(value, list.address()) {
                    self.out.push_str("[...]");
                    return Ok(());
                }
                self.out.push('[');
                for index in 0..list.len() {
                    if self.out.len() >= self.most {
                        break;
                    }
                    self.separate(index);
                    self.nested(list.get(index).unwrap_or(Value::Null))?;
                }
                self.out.push(']');
                self.open.pop();
            }
            Value::Map(map) => {
                if !self.enter(value, map.address()) {
                    self.out.push_str("{...}");
                    return Ok(());
                }
                self.out.push('{');
                let mut place = 0;
                let pairs = std::iter::from_fn(|| map.next(&mut place));
                for (index, (key, value)) in pairs.enumerate() {
                    if self.out.len() >= self.most {
                        break;
                    }
                    self.separate(index);
                    match key {
                        // As it could be written in a program.
                        Value::String(text) if is_name(&text) => self.out.push_str(&text),
                        _ => self.nested(key)?,
                    }
                    self.out.push_str(": ");
                    self.nested(value)?;
                }
                self.out.push('}');
                self.open.pop();
            }
        }
        Ok(())
    }

    fn enter(&mut self, value: Value, address: usize) -> bool {
        if self.open.len() >= MAX_DEPTH || self.open.contains(&address) {
            return false;
        }
        self.open.push(address);
        if let Some((machine, _)) = &mut self.own {
            // What runs meanwhile may take it out of where it was.
            machine.held.push(value);
        }
        true
    }

    fn separate(&mut self, index: usize) {
        if index > 0 {
            self.out.push_str(", ");
        }
    }

    fn quoted(&mut self, text: &str) {
        self.out.push('"');
        for character in text.chars() {
            if self.out.len() >= self.most {
                break;
            }
            match character {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                _ => self.out.push(character),
            }
        }
        self.out.push('"');
    }
}

pub(crate) fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_are_written_in_full() {
        for value in [0, 7, -7, 10, 99, 100, -120, 1 << 40, i64::MAX, i64::MIN, i64::MIN + 1] {
            let mut out = String::from("a");
            integer(&mut out, value);
            assert_eq!(out, format!("a{value}"));
        }
    }

    #[test]
    fn numbers_are_written_as_short_as_they_can_be() {
        for (value, want) in [
            (0.1 + 0.2, "0.30000000000000004"),
            (2.0, "2"),
            (-0.0, "-0"),
            (1e20, "100000000000000000000"),
            (1e21, "1e+21"),
            (-1.5e300, "-1.5e+300"),
            (1e-7, "0.0000001"),
            (5e-324, "5e-324"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            let mut out = String::new();
            number(&mut out, value);
            assert_eq!(out, want);
        }
    }
}
