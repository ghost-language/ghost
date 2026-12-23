//! Values as text: what `console.log`, a template and `toString()` show.

use crate::value::Value;
use std::fmt::Write;

/// How deeply collections are written out before the rest is left out. Writing
/// one is recursive, and a host may run Ghost on a small stack.
const MAX_DEPTH: usize = 100;

/// Writes a value the way a program sees it. A string is its own text.
pub(crate) fn write(out: &mut String, value: Value) {
    match value {
        Value::String(text) => out.push_str(&text),
        _ => Writer { out, open: Vec::new(), most: usize::MAX }.nested(value),
    }
}

/// The longest a value in a report is, in characters.
const BRIEF: usize = 40;

/// A value as it could be written in a program, cut short if it is long.
pub(crate) fn brief(value: Value) -> String {
    let mut text = String::new();
    Writer { out: &mut text, open: Vec::new(), most: 4 * BRIEF }.nested(value);
    if text.chars().count() > BRIEF {
        text = text.chars().take(BRIEF - 1).collect();
        text.push('…');
    }
    text
}

/// A value as `toString()` answers it.
pub(crate) fn text(value: Value) -> String {
    let mut text = String::new();
    write(&mut text, value);
    text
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
}

impl Writer<'_> {
    /// Writes a value inside a collection, where a string is quoted so that
    /// `"1"` and `1` can be told apart.
    fn nested(&mut self, value: Value) {
        match value {
            Value::Unset | Value::Null | Value::Cell(_) => self.out.push_str("null"),
            Value::Bool(value) => self.out.push_str(if value { "true" } else { "false" }),
            Value::Integer(value) => {
                write!(self.out, "{value}").expect("writing to a string does not fail");
            }
            Value::Decimal(value) => number(self.out, value),
            Value::String(text) => self.quoted(&text),
            Value::Function(_) | Value::Native(_) => self.out.push_str("function"),
            Value::Module(module) => {
                self.out.push_str("module ");
                self.out.push_str(module.name);
            }
            Value::Class(_) => self.out.push_str("class"),
            Value::Trait(_) => self.out.push_str("trait"),
            Value::Date(date) => {
                write!(self.out, "{}", *date).expect("writing to a string does not fail");
            }
            Value::Duration(duration) => {
                write!(self.out, "{}", *duration).expect("writing to a string does not fail");
            }
            Value::Instance(instance) => {
                self.out.push_str("class instance ");
                self.out.push_str(&instance.class.body.name);
            }
            Value::List(list) => {
                if !self.enter(list.address()) {
                    return self.out.push_str("[...]");
                }
                self.out.push('[');
                for index in 0..list.len() {
                    if self.out.len() >= self.most {
                        break;
                    }
                    self.separate(index);
                    self.nested(list.get(index).unwrap_or(Value::Null));
                }
                self.out.push(']');
                self.open.pop();
            }
            Value::Map(map) => {
                if !self.enter(map.address()) {
                    return self.out.push_str("{...}");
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
                        _ => self.nested(key),
                    }
                    self.out.push_str(": ");
                    self.nested(value);
                }
                self.out.push('}');
                self.open.pop();
            }
        }
    }

    fn enter(&mut self, address: usize) -> bool {
        if self.open.len() >= MAX_DEPTH || self.open.contains(&address) {
            return false;
        }
        self.open.push(address);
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
