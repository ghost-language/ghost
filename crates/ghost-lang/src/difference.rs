//! What two values that should have been equal do not have in common.

use crate::display::{self, brief};
use crate::fault::{Difference, Differences};
use crate::matrix::Matrix;
use crate::ops::same;
use crate::value::{Gc, Key, List, Map, Value};

/// How many are described. The others are only counted.
const SHOWN: usize = 5;

/// How far into collections it looks. What differs further in is shown as a whole.
const DEPTH: usize = 20;

/// The longest a line of text is when all of it is shown.
const LINE: usize = 40;

/// How much of a longer one comes before the first character that differs.
const BEFORE: usize = 12;

/// What differs between two lists, maps, texts or matrices of one size, from the first to the last. There is
/// nothing to say about any other two values.
pub(crate) fn between(left: Value, right: Value) -> Differences {
    let mut found = Differences::default();
    let has_parts = |value| matches!(value, Value::List(_) | Value::Map(_) | Value::String(_));
    let are_matrices = |left, right| match (left, right) {
        (Value::Matrix(a), Value::Matrix(b)) => (a.rows, a.columns) == (b.rows, b.columns),
        _ => false,
    };
    if !(has_parts(left) && has_parts(right) || are_matrices(left, right)) {
        return found;
    }
    let mut waiting = vec![(String::new(), Some(left), Some(right), 0)];
    while let Some((path, left, right, depth)) = waiting.pop() {
        let (Some(left), Some(right)) = (left, right) else {
            let (is, should) = (left.map(written), right.map(written));
            found.note(Difference { path, line: None, is, should });
            continue;
        };
        if let (Value::Matrix(a), Value::Matrix(b)) = (left, right)
            && are_matrices(left, right)
        {
            found.note_numbers(&path, a, b);
            continue;
        }
        let inside = match (left, right) {
            _ if depth == DEPTH => None,
            (Value::List(a), Value::List(b)) => Some(in_lists(&path, a, b)),
            (Value::Map(a), Value::Map(b)) => Some(in_maps(&path, a, b)),
            _ => None,
        };
        if let Some(inside) = inside {
            let inside = inside.into_iter().rev();
            waiting.extend(inside.map(|(path, left, right)| (path, left, right, depth + 1)));
            continue;
        }
        let (line, is, should) = match (left, right) {
            (Value::String(a), Value::String(b)) => in_texts(&a, &b),
            _ => {
                let (is, should) = (written(left), written(right));
                let should = if is == should { "another one".into() } else { should };
                (None, Some(is), Some(should))
            }
        };
        found.note(Difference { path, line, is, should });
    }
    found
}

impl Differences {
    fn note(&mut self, difference: Difference) {
        self.count += 1;
        if self.shown.len() < SHOWN {
            self.shown.push(difference);
        }
    }

    /// The numbers that differ in two matrices of one size, which can be very many.
    fn note_numbers(&mut self, path: &str, left: Gc<Matrix>, right: Gc<Matrix>) {
        let (a, b) = (left.read(), right.read());
        for index in 0..a.len() {
            let (is, should) = (a.get(index), b.get(index));
            if is == should {
                continue;
            }
            if self.shown.len() == SHOWN {
                self.count += 1;
                continue;
            }
            let path = format!("{path}.read({}, {})", index / left.columns, index % left.columns);
            let [is, should] = [is, should].map(|it| Some(brief(Value::Decimal(it))));
            self.note(Difference { path, line: None, is, should });
        }
    }
}

/// Where two values are in what they are in, and both of them. One can be missing.
type Pairs = Vec<(String, Option<Value>, Option<Value>)>;

/// The elements that differ.
fn in_lists(path: &str, left: Gc<List>, right: Gc<List>) -> Pairs {
    let (a, b) = (left.snapshot(), right.snapshot());
    let shorter = a.len().min(b.len());
    let mut start = 0;
    let mut end = 0;
    // One more in the middle does not make all that follow it different.
    if a.len() != b.len() {
        while start < shorter && same(a[start], b[start]) {
            start += 1;
        }
        while end < shorter - start && same(a[a.len() - 1 - end], b[b.len() - 1 - end]) {
            end += 1;
        }
    }
    let longer = a.len().max(b.len()) - end;
    let one = |items: &[Value], index| items[..items.len() - end].get(index).copied();
    let pairs = (start..longer).map(|index| (one(&a, index), one(&b, index)));
    let pairs = pairs.enumerate().filter(|(_, pair)| !are_same(*pair));
    pairs.map(|(index, (a, b))| (format!("{path}[{}]", start + index), a, b)).collect()
}

/// The same for the values of maps.
fn in_maps(path: &str, left: Gc<Map>, right: Gc<Map>) -> Pairs {
    let one = |map: Gc<Map>, key: Value| Key::new(key).and_then(|key| map.get(key));
    let missing = right.snapshot().into_iter().filter(|(key, _)| one(left, *key).is_none());
    let keys = left.snapshot().into_iter().chain(missing).map(|(key, _)| key);
    let pairs = keys.map(|key| (key, (one(left, key), one(right, key))));
    let place = |key: Value| match key {
        Value::String(name) if display::is_name(&name) => format!("{path}.{}", &**name),
        _ => format!("{path}[{}]", brief(key)),
    };
    pairs.filter(|(_, pair)| !are_same(*pair)).map(|(key, (a, b))| (place(key), a, b)).collect()
}

fn are_same(pair: (Option<Value>, Option<Value>)) -> bool {
    matches!(pair, (Some(a), Some(b)) if same(a, b))
}

/// The number of the first line that differs, if there are several, and what both have
/// there.
fn in_texts(left: &str, right: &str) -> (Option<usize>, Option<String>, Option<String>) {
    let several = left.contains('\n') || right.contains('\n');
    let mut number = 0;
    let (mut a, mut b) = (left.split('\n'), right.split('\n'));
    let (a, b) = loop {
        number += 1;
        match (a.next(), b.next()) {
            (Some(a), Some(b)) if a == b => {}
            other => break other,
        }
    };
    let common = match (a, b) {
        (Some(a), Some(b)) => a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count(),
        _ => 0,
    };
    let show = |line: Option<&str>| line.map(|line| part_of(line, common));
    (several.then_some(number), show(a), show(b))
}

/// A line of text in quotes, or as much of it as fits around the first character that
/// differs.
fn part_of(line: &str, at: usize) -> String {
    let count = line.chars().count();
    if count <= LINE {
        return format!("{line:?}");
    }
    let start = at.saturating_sub(BEFORE).min(count - LINE);
    let shown: String = line.chars().skip(start).take(LINE).collect();
    let before = if start > 0 { "…" } else { "" };
    let after = if start + LINE < count { "…" } else { "" };
    format!("{before}{shown:?}{after}")
}

/// A value as a sentence says it.
fn written(value: Value) -> String {
    match value {
        Value::Function(_)
        | Value::Native(_)
        | Value::Class(_)
        | Value::Maker(_)
        | Value::Trait(_)
        | Value::Module(_)
        | Value::Object(_)
        | Value::Instance(_) => value.described(),
        _ => brief(value),
    }
}
