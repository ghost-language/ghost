//! Regular expressions, as Go and everyone who learned Ghost from it know them.
//!
//! The `regex` crate matches in the same way and with the same promise about
//! time. What it reads differently is translated first.

use super::Functions;
use super::arguments::Args;
use crate::fault::{Fault, Kind};
use crate::heap::{Marker, Trace};
use crate::machine::Machine;
use crate::value::{Arity, Key, Map, Outcome, Value};
use regex::{Captures, Error, Regex};
use std::collections::HashMap;
use std::rc::Rc;

/// The patterns used so far. A program usually has a few, and uses them often.
pub(crate) type Patterns = HashMap<Box<str>, Rc<Regex>>;

/// What `new Pattern()` makes.
pub(crate) struct Pattern {
    pub text: Box<str>,
    regex: Rc<Regex>,
}

impl Pattern {
    /// One that finds nothing but the place where it starts.
    pub fn empty() -> Pattern {
        let regex = Rc::new(Regex::new("").expect("there is nothing wrong in it"));
        Pattern { text: "".into(), regex }
    }
}

impl Trace for Pattern {
    const IS_LEAF: bool = true;

    fn extra(&self) -> usize {
        // What the engine has made of it is much larger, and shared.
        self.text.len()
    }

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

pub(super) const MAKE: Functions = &[("Pattern", "new Pattern()", Arity(1, 1), |machine, args| {
    if let made @ Value::Pattern(_) = machine.argument(args, 0) {
        return Ok(made);
    }
    let text = (&**machine.string(args, 0)?).into();
    let regex = machine.pattern(args, 0)?;
    Ok(Value::Pattern(machine.heap.add(Pattern { text, regex })))
})];

/// How many to keep before starting again.
const MAX_KEPT: usize = 256;

impl Machine {
    /// A pattern, or a string that has to be one.
    pub fn pattern(&mut self, args: Args, index: usize) -> Outcome<Rc<Regex>> {
        let text = match self.argument(args, index) {
            Value::Pattern(pattern) => return Ok(pattern.regex.clone()),
            Value::String(text) => text,
            other => return Err(args.refuse(index, "a string or a pattern", other)),
        };
        if let Some(pattern) = self.patterns.get(&**text) {
            return Ok(pattern.clone());
        }
        let pattern = Rc::new(Regex::new(&translate(&text)).map_err(|error| {
            let (name, reason) = (args.name, reason(&error));
            let message = format!("`{name}` can't use `{}` as a pattern: {reason}", &**text);
            let fault = Fault::new(Kind::Value, message);
            Box::new(match args.name {
                "new Pattern()" => fault,
                _ => fault.with_help(
                    "the argument to a pattern method is the pattern; call it on the string you \
                     want to search",
                ),
            })
        })?);
        if self.patterns.len() >= MAX_KEPT {
            self.patterns.clear();
        }
        self.patterns.insert((&**text).into(), pattern.clone());
        Ok(pattern)
    }

    /// What each group of a pattern matched: a map if they have names, or else a list.
    pub(super) fn groups(&mut self, regex: &Regex, found: &Captures) -> Value {
        let mut text = |group: Option<regex::Match>| match group {
            Some(group) => self.heap.string(group.as_str()),
            None => Value::Null,
        };
        let names: Vec<&str> = regex.capture_names().flatten().collect();
        if names.is_empty() {
            let groups = found.iter().skip(1).map(text).collect();
            return self.heap.list(groups);
        }
        let groups: Vec<Value> = names.iter().map(|name| text(found.name(name))).collect();
        let map = self.heap.add(Map::default());
        for (name, group) in names.into_iter().zip(groups) {
            let name = Key::new(self.heap.string(name)).expect("it is a string");
            map.set(&mut self.heap, name, group);
        }
        Value::Map(map)
    }
}

/// What is wrong, without the drawing that `regex` puts it under.
fn reason(error: &Error) -> String {
    match error {
        Error::CompiledTooBig(_) => "it is too large".into(),
        _ => {
            let text = error.to_string();
            let reason = text.lines().last().unwrap_or_default();
            reason.strip_prefix("error: ").unwrap_or(reason).into()
        }
    }
}

/// Rewrites what Go and `regex` read differently:
///
/// - `\d`, `\w`, `\s` and `\b` are about ASCII.
/// - `{` is itself unless it begins a count.
/// - Inside `[…]`, a `[` is itself, as are doubled `&`, `-` and `~`.
/// - `\Q…\E` quotes everything between, and `\<` is only a `<`.
fn translate(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    let mut in_class = false;
    while let Some(character) = rest.chars().next() {
        let before = rest;
        rest = &rest[character.len_utf8()..];
        if character == '\\' {
            let Some(escaped) = rest.chars().next() else {
                out.push('\\');
                break;
            };
            rest = &rest[escaped.len_utf8()..];
            match escaped {
                'd' if in_class => out.push_str("0-9"),
                'w' if in_class => out.push_str("0-9A-Za-z_"),
                's' if in_class => out.push_str(r"\t\n\f\r "),
                'd' => out.push_str("[0-9]"),
                'w' => out.push_str("[0-9A-Za-z_]"),
                's' => out.push_str(r"[\t\n\f\r ]"),
                'D' => out.push_str("[^0-9]"),
                'W' => out.push_str("[^0-9A-Za-z_]"),
                'S' => out.push_str(r"[^\t\n\f\r ]"),
                'b' if !in_class => out.push_str(r"(?-u:\b)"),
                '<' | '>' => out.push(escaped),
                'Q' if !in_class => {
                    let (quoted, after) = rest.split_once(r"\E").unwrap_or((rest, ""));
                    out.push_str(&regex::escape(quoted));
                    rest = after;
                }
                _ => {
                    out.push('\\');
                    out.push(escaped);
                    // `\p{Greek}` and `\x{3bb}` have braces of their own.
                    if "pPx".contains(escaped)
                        && rest.starts_with('{')
                        && let Some(end) = rest.find('}')
                    {
                        out.push_str(&rest[..=end]);
                        rest = &rest[end + 1..];
                    }
                }
            }
            continue;
        }
        if in_class {
            match character {
                ']' => in_class = false,
                '[' if rest.starts_with(':') => {
                    // A named class, such as `[:alpha:]`.
                    if let Some(end) = rest.find(":]") {
                        out.push_str(&before[..end + 3]);
                        rest = &rest[end + 2..];
                        continue;
                    }
                    out.push('\\');
                }
                '[' => out.push('\\'),
                '&' | '~' if rest.starts_with(character) => out.push('\\'),
                '-' if rest.starts_with('-') => {
                    // One of the two is the end of a range.
                    if out.ends_with(['[', '^']) {
                        out.push_str(r"\-");
                    } else {
                        out.push_str(r"-\-");
                        rest = &rest[1..];
                    }
                    continue;
                }
                _ => {}
            }
            out.push(character);
            continue;
        }
        match character {
            '[' => {
                in_class = true;
                out.push('[');
                if let Some(after) = rest.strip_prefix('^') {
                    out.push('^');
                    rest = after;
                }
                // The first one is not the end.
                if let Some(after) = rest.strip_prefix(']') {
                    out.push_str(r"\]");
                    rest = after;
                }
            }
            '{' if !is_count(rest) => out.push_str(r"\{"),
            _ => out.push(character),
        }
    }
    out
}

/// Whether what follows a `{` makes it a count, as in `{2}`, `{2,}` and `{2,3}`.
fn is_count(rest: &str) -> bool {
    let Some((inside, _)) = rest.split_once('}') else { return false };
    let (low, high) = inside.split_once(',').unwrap_or((inside, ""));
    let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    !low.is_empty() && is_number(low) && is_number(high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_mean_what_they_do_in_go() {
        for (pattern, text, want) in [
            (r"^\w$", "é", None),
            (r"\d+", "٣ 42", Some("42")),
            (r"[\w.]+", "é a.b_1 ", Some("a.b_1")),
            (r"[^\d]+", "12ab3", Some("ab")),
            (r"[\D]+", "12ab3", Some("ab")),
            (r"\S+", "\u{a0}x y", Some("\u{a0}x")),
            (r"\bcat\b", "a cat", Some("cat")),
            (r"\bcat", "écat", Some("cat")),
            ("[[a]+", "x[a]", Some("[a")),
            ("[]a]+", "x]a", Some("]a")),
            ("[^]a]+", "]xa", Some("x")),
            ("[a&&b]+", "x&b", Some("&b")),
            ("[+--]+", "x,-", Some(",-")),
            ("[--/]+", "x./", Some("./")),
            ("[[:alpha:]_]+", "1a_b", Some("a_b")),
            ("a{2}", "aaa", Some("aa")),
            ("a{2,}", "aaa", Some("aaa")),
            ("a{,2}", "a{,2}", Some("a{,2}")),
            ("{x}", "{x}", Some("{x}")),
            (r"\Qa.b\E.", "axb a.bc", Some("a.bc")),
            (r"\<b\>", "<b>", Some("<b>")),
            (r"\p{Greek}+", "ab λμ", Some("λμ")),
            (r"[\x{3bb}-\x{3bd}]+", "ab λμ", Some("λμ")),
            (r"(?i)É", "é", Some("é")),
        ] {
            let found = Regex::new(&translate(pattern)).expect(pattern);
            assert_eq!(found.find(text).map(|found| found.as_str()), want, "{pattern}");
        }
    }

    #[test]
    fn a_reason_is_one_line() {
        let error = Regex::new(&translate("(")).unwrap_err();
        assert_eq!(reason(&error), "unclosed group");
    }
}
