//! Reading the map that says how something is done, as in `{ padding: 1 }`.

use super::Args;
use super::terminal::color_of;
use crate::color::Color;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::suggest::nearest;
use crate::value::{Gc, Key, Map, Outcome, Value};

/// The largest width, height or gap.
pub(super) const LARGEST: usize = 10_000;

/// The options of one call.
pub(super) struct Options {
    args: Args,
    index: usize,
    map: Option<Gc<Map>>,
    /// The option that these are inside of, with a dot after it.
    before: &'static str,
}

impl Options {
    /// Reads an argument, which may be left out. `known` has the name of every option.
    pub fn new(machine: &Machine, args: Args, index: usize, known: &[&str]) -> Outcome<Options> {
        if index >= args.count {
            return Ok(Options { args, index, map: None, before: "" });
        }
        let options = Options { args, index, map: Some(machine.map(args, index)?), before: "" };
        options.check(known)?;
        Ok(options)
    }

    /// The options in a map that is one of these.
    pub fn inside(
        &self,
        machine: &mut Machine,
        name: &'static str,
        known: &[&str],
    ) -> Outcome<Options> {
        let map = match self.get(machine, name) {
            Some(Value::Map(map)) => Some(map),
            _ => None,
        };
        let options = Options { args: self.args, index: self.index, map, before: name };
        options.check(known)?;
        Ok(options)
    }

    /// The options in a map that something has answered. `before` is what they are called.
    pub fn answered(
        args: Args,
        index: usize,
        value: Value,
        before: &'static str,
        known: &[&str],
    ) -> Outcome<Options> {
        let mut options = Options { args, index, map: None, before: "" };
        options.map = match value {
            Value::Map(map) => Some(map),
            Value::Null => None,
            other => {
                return Err(options.refuse(before, "a function that answers a map", other, false));
            }
        };
        options.before = before;
        options.check(known)?;
        Ok(options)
    }

    /// The arguments that these are among.
    #[cfg(feature = "http")]
    pub fn args(&self) -> Args {
        self.args
    }

    /// The name of an option, with that of the one it is in.
    fn full(&self, name: &str) -> String {
        if self.before.is_empty() { name.into() } else { format!("{}.{name}", self.before) }
    }

    /// Reports an option that there is not.
    fn check(&self, known: &[&str]) -> Outcome<()> {
        let Some(map) = self.map else { return Ok(()) };
        for (key, _) in map.snapshot() {
            let name = match key {
                Value::String(name) if known.contains(&&**name) => continue,
                Value::String(name) => name.to_string(),
                other => crate::display::text(other),
            };
            let sort = if self.args.is_tag() { "attribute" } else { "option" };
            let mut fault = unknown(self.args.name, sort, &self.full(&name), known);
            fault.option = Some(name);
            return Err(Box::new(fault.about(Part::Argument(self.index), Value::Map(map))));
        }
        Ok(())
    }

    /// One of them, unless it is left out or null.
    pub fn get(&self, machine: &mut Machine, name: &str) -> Option<Value> {
        let name = machine.heap.string(name);
        let value = self.map?.get(Key::new(name)?)?;
        (!matches!(value, Value::Null)).then_some(value)
    }

    /// Reports a value that an option can't have. `is_kind` says whether it is at least of
    /// the right type.
    pub fn refuse(&self, name: &str, wanted: &str, value: Value, is_kind: bool) -> Box<Fault> {
        let kind = if is_kind { Kind::Value } else { Kind::Argument };
        let got = match value {
            Value::Integer(_) | Value::Decimal(_) => crate::display::text(value),
            Value::String(text) if text.len() < 40 => format!("{:?}", &**text),
            other => other.described(),
        };
        let whole = self.full(name);
        let message = format!("`{}` expects `{whole}` to be {wanted}, got {got}", self.args.name);
        let mut fault = Fault::new(kind, message);
        fault.option = Some(whole.split('.').next().unwrap_or(name).to_string());
        Box::new(fault.about(Part::Argument(self.index), value))
    }

    /// A whole number that is not less than another.
    pub fn number(&self, machine: &mut Machine, name: &str, low: usize) -> Outcome<Option<usize>> {
        let Some(value) = self.get(machine, name) else { return Ok(None) };
        match whole(value) {
            Some(number) if (low..=LARGEST).contains(&number) => Ok(Some(number)),
            _ => {
                let wanted = format!("a whole number from {low} to {LARGEST}");
                Err(self.refuse(name, &wanted, value, is_number(value)))
            }
        }
    }

    /// An option that is there, even if it is null, which takes something back.
    pub fn given(&self, machine: &mut Machine, name: &str) -> Option<Value> {
        let name = Key::new(machine.heap.string(name)).expect("a string can be a key");
        self.map.and_then(|map| map.get(name))
    }

    pub fn boolean(&self, machine: &mut Machine, name: &str) -> Outcome<bool> {
        self.boolean_or(machine, name, false)
    }

    /// A boolean, or what it is if it is left out.
    pub fn boolean_or(&self, machine: &mut Machine, name: &str, default: bool) -> Outcome<bool> {
        match self.get(machine, name) {
            None => Ok(default),
            Some(Value::Bool(value)) => Ok(value),
            Some(other) => Err(self.refuse(name, "a boolean", other, false)),
        }
    }

    /// Any number.
    pub fn decimal(&self, machine: &mut Machine, name: &str) -> Outcome<Option<f64>> {
        match self.get(machine, name) {
            None => Ok(None),
            Some(Value::Integer(number)) => Ok(Some(number as f64)),
            Some(Value::Decimal(number)) if number.is_finite() => Ok(Some(number)),
            Some(other) => Err(self.refuse(name, "a number", other, is_number(other))),
        }
    }

    /// One of a few words.
    pub fn choice<T: Copy>(
        &self,
        machine: &mut Machine,
        name: &str,
        choices: &[(&str, T)],
    ) -> Outcome<Option<T>> {
        let Some(value) = self.get(machine, name) else { return Ok(None) };
        if let Value::String(text) = value
            && let Some((_, choice)) = choices.iter().find(|(word, _)| *word == &**text)
        {
            return Ok(Some(*choice));
        }
        let words: Vec<_> = choices.iter().map(|(word, _)| format!("{word:?}")).collect();
        let wanted = joined(words, "or");
        Err(self.refuse(name, &wanted, value, matches!(value, Value::String(_))))
    }

    pub fn color(&self, machine: &mut Machine, name: &str) -> Outcome<Option<Color>> {
        let value = self.get(machine, name);
        value.map(|value| self.read_color(name, value)).transpose()
    }

    /// One colour, or several in a list.
    pub fn colors(&self, machine: &mut Machine, name: &str) -> Outcome<Vec<Color>> {
        let colors = match self.get(machine, name) {
            Some(Value::List(colors)) => colors.snapshot(),
            color => color.into_iter().collect(),
        };
        colors.into_iter().map(|color| self.read_color(name, color)).collect()
    }

    fn read_color(&self, name: &str, value: Value) -> Outcome<Color> {
        color_of(self.args, Part::Argument(self.index), value).map_err(|mut fault| {
            fault.option = Some(name.to_string());
            fault
        })
    }

    /// One character that takes up one column.
    pub fn character(&self, machine: &mut Machine, name: &str) -> Outcome<Option<char>> {
        let Some(value) = self.get(machine, name) else { return Ok(None) };
        if let Value::String(text) = value {
            let mut characters = text.chars();
            if let (Some(character), None) = (characters.next(), characters.next())
                && !character.is_control()
                && crate::render::columns(character) == 1
            {
                return Ok(Some(character));
            }
        }
        let wanted = "one character that is as wide as a letter";
        Err(self.refuse(name, wanted, value, matches!(value, Value::String(_))))
    }

    /// How much room something has at the top, right, bottom and left.
    pub fn room(&self, machine: &mut Machine, name: &'static str) -> Outcome<Option<[usize; 4]>> {
        let Some(value) = self.get(machine, name) else { return Ok(None) };
        let amount = |value| whole(value).filter(|amount| *amount <= LARGEST);
        let both = match value {
            Value::Map(_) => {
                let sides = ["top", "right", "bottom", "left"];
                let room = self.inside(machine, name, &sides)?;
                let mut amounts = [0; 4];
                for (amount, side) in amounts.iter_mut().zip(sides) {
                    *amount = room.number(machine, side, 0)?.unwrap_or(0);
                }
                return Ok(Some(amounts));
            }
            Value::List(list) => match list.snapshot()[..] {
                [above, beside] => amount(above).zip(amount(beside)),
                _ => None,
            },
            // A character is about twice as high as it is wide, so this looks the same.
            _ => amount(value).map(|amount| (amount, 2 * amount)),
        };
        let wanted = "a whole number, a list of two as in `[1, 2]`, or a map as in `{ left: 2 }`";
        let is_kind = is_number(value) || matches!(value, Value::List(_));
        match both {
            Some((above, beside)) => Ok(Some([above, beside, above, beside])),
            None => Err(self.refuse(name, wanted, value, is_kind)),
        }
    }
}

fn is_number(value: Value) -> bool {
    matches!(value, Value::Integer(_) | Value::Decimal(_))
}

fn whole(value: Value) -> Option<usize> {
    match value {
        Value::Integer(number) => usize::try_from(number).ok(),
        Value::Decimal(number) => {
            crate::value::whole(number).and_then(|number| usize::try_from(number).ok())
        }
        _ => None,
    }
}

/// Some names in a sentence.
/// The fault of an option that there is not.
pub(crate) fn unknown(of: &str, sort: &str, name: &str, known: &[&str]) -> Fault {
    let message = format!("`{of}` has no {sort} `{name}`");
    // What is inside another option has the name of that before it.
    let last = name.rsplit('.').next().unwrap_or(name);
    let help = match nearest(last, known.iter().copied()) {
        Some(meant) => format!("did you mean `{meant}`?"),
        None => format!("it has {}", listed(known, "and")),
    };
    Fault::new(Kind::Argument, message).with_help(help)
}

pub(crate) fn listed(names: &[&str], and: &str) -> String {
    joined(names.iter().map(|name| format!("`{name}`")).collect(), and)
}

pub(super) fn joined(names: Vec<String>, and: &str) -> String {
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} {and} {last}", others.join(", ")),
        None => String::new(),
    }
}
