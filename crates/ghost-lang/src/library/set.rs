//! `Set` and its methods. A set is a map with only keys, so it holds what can be one, finds it as
//! quickly and keeps the order in which things came.

use super::arguments::Args;
use super::{Functions, Listed};
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Gc, Key, Map, Outcome, Value};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const MAKE: Functions = &[("Set", "new Set()", Arity(0, 1), |machine, args| {
    let items = match machine.argument(args, 0) {
        Value::Null if args.count == 0 => Vec::new(),
        Value::List(list) => list.snapshot(),
        Value::Set(set) => set.keys(),
        other => return Err(args.refuse(0, "a list or a set", other)),
    };
    let items: Outcome<Vec<Key>> =
        items.into_iter().map(|item| Key::new(item).ok_or_else(|| unfit(args, 0, item))).collect();
    Ok(machine.heap.set(items?))
})];

pub(super) const METHODS: Listed<Gc<Map>> = &[
    ("add", "set.add()", ONE, |machine, set, args| {
        let item = item(machine, args)?;
        if set.find(item).is_some() {
            return Ok(Value::Bool(false));
        }
        set.set(&mut machine.heap, item, Value::Null);
        Ok(Value::Bool(true))
    }),
    ("contains", "set.contains()", ONE, |machine, set, args| {
        // What can't be in one isn't.
        let item = Key::new(machine.argument(args, 0));
        Ok(Value::Bool(item.is_some_and(|item| set.find(item).is_some())))
    }),
    ("difference", "set.difference()", ONE, |machine, set, args| {
        let other = machine.set_given(args, 0)?;
        Ok(machine.heap.set(keys(set).filter(|item| other.find(*item).is_none())))
    }),
    ("intersection", "set.intersection()", ONE, |machine, set, args| {
        let other = machine.set_given(args, 0)?;
        Ok(machine.heap.set(keys(set).filter(|item| other.find(*item).is_some())))
    }),
    ("isEmpty", "set.isEmpty()", NONE, |_, set, _| Ok(Value::Bool(set.len() == 0))),
    ("isSubsetOf", "set.isSubsetOf()", ONE, |machine, set, args| {
        let other = machine.set_given(args, 0)?;
        Ok(Value::Bool(keys(set).all(|item| other.find(item).is_some())))
    }),
    ("length", "set.length()", NONE, |_, set, _| Ok(Value::Integer(set.len() as i64))),
    ("remove", "set.remove()", ONE, |machine, set, args| {
        let item = Key::new(machine.argument(args, 0));
        let gone = item.and_then(|item| set.remove(&mut machine.heap, item));
        Ok(Value::Bool(gone.is_some()))
    }),
    ("toList", "set.toList()", NONE, |machine, set, _| Ok(machine.heap.list(set.keys()))),
    ("union", "set.union()", ONE, |machine, set, args| {
        let other = machine.set_given(args, 0)?;
        Ok(machine.heap.set(keys(set).chain(keys(other))))
    }),
];

/// What is in a set as it is now.
fn keys(set: Gc<Map>) -> impl Iterator<Item = Key> {
    set.keys().into_iter().filter_map(Key::new)
}

fn item(machine: &Machine, args: Args) -> Outcome<Key> {
    let value = machine.argument(args, 0);
    Key::new(value).ok_or_else(|| unfit(args, 0, value))
}

#[cold]
fn unfit(args: Args, index: usize, value: Value) -> Box<Fault> {
    let name = args.name;
    if let Value::Decimal(_) = value {
        return fault(Kind::Value, format!("`{name}` can't put NaN in a set"));
    }
    let message = format!("`{name}` can't put {} in a set", value.described());
    let help = "a set holds strings, numbers, booleans, dates, classes and instances";
    let fault = Fault::new(Kind::Type, message).with_help(help);
    Box::new(fault.about(Part::Argument(index), value))
}
