//! The methods of a list.

use super::arguments::Args;
use super::number::is_nan;
use super::{Listed, range, too_long};
use crate::fault::{Fault, Kind};
use crate::machine::Machine;
use crate::ops::{self, MAX_ITEMS, fault};
use crate::tree::BinaryOp;
use crate::value::{Arity, Gc, Key, List, Map, Outcome, Value};
use std::cmp::Ordering;
use std::collections::HashSet;

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const METHODS: Listed<Gc<List>> = &[
    ("chunk", "list.chunk()", ONE, chunk),
    ("concat", "list.concat()", ONE, concat),
    ("contains", "list.contains()", ONE, |machine, list, args| {
        Ok(Value::Bool(place_of(list, machine.argument(args, 0)).is_some()))
    }),
    ("count", "list.count()", ONE, |machine, list, args| {
        let mut count = 0;
        search(machine, list, args, |_, answer| {
            count += i64::from(answer.is_true());
            None::<()>
        })?;
        Ok(Value::Integer(count))
    }),
    ("drop", "list.drop()", ONE, |machine, list, args| {
        let count = most(machine, list, args)?;
        Ok(machine.heap.list(list.slice(count..list.len())))
    }),
    ("each", "list.each()", ONE, |machine, list, args| {
        search(machine, list, args, |_, _| None::<()>)?;
        Ok(Value::List(list))
    }),
    ("every", "list.every()", ONE, |machine, list, args| {
        let odd_one = search(machine, list, args, |_, answer| (!answer.is_true()).then_some(()))?;
        Ok(Value::Bool(odd_one.is_none()))
    }),
    ("fill", "list.fill()", Arity(1, 3), fill),
    ("filter", "list.filter()", ONE, filter),
    ("find", "list.find()", ONE, |machine, list, args| {
        let found =
            search(machine, list, args, |(_, item), answer| answer.is_true().then_some(item))?;
        Ok(found.unwrap_or(Value::Null))
    }),
    ("findIndex", "list.findIndex()", ONE, |machine, list, args| {
        let found = search(machine, list, args, |(at, _), answer| answer.is_true().then_some(at))?;
        Ok(index_or_none(found))
    }),
    ("first", "list.first()", NONE, |_, list, _| Ok(list.get(0).unwrap_or(Value::Null))),
    ("flatMap", "list.flatMap()", ONE, flat_map),
    ("flatten", "list.flatten()", NONE, flatten),
    ("groupBy", "list.groupBy()", ONE, group_by),
    ("indexOf", "list.indexOf()", ONE, |machine, list, args| {
        Ok(index_or_none(place_of(list, machine.argument(args, 0))))
    }),
    ("insertAt", "list.insertAt()", Arity(2, 2), |machine, list, args| {
        // There is no wrong place to insert at, only a nearest one.
        let index = machine.integer(args, 0)?.clamp(0, list.len() as i64);
        insert(machine, list, index as usize, machine.argument(args, 1))
    }),
    ("isEmpty", "list.isEmpty()", NONE, |_, list, _| Ok(Value::Bool(list.len() == 0))),
    ("join", "list.join()", ONE, join),
    ("last", "list.last()", NONE, |_, list, _| {
        Ok(list.len().checked_sub(1).and_then(|last| list.get(last)).unwrap_or(Value::Null))
    }),
    ("length", "list.length()", NONE, |_, list, _| Ok(length(list))),
    ("map", "list.map()", ONE, map),
    ("max", "list.max()", NONE, |_, list, args| {
        let items = list.snapshot();
        furthest(args, BinaryOp::Greater, &items).map(|at| at.map_or(Value::Null, |at| items[at]))
    }),
    ("maxBy", "list.maxBy()", ONE, |machine, list, args| {
        furthest_by(machine, list, args, BinaryOp::Greater)
    }),
    ("min", "list.min()", NONE, |_, list, args| {
        let items = list.snapshot();
        furthest(args, BinaryOp::Less, &items).map(|at| at.map_or(Value::Null, |at| items[at]))
    }),
    ("minBy", "list.minBy()", ONE, |machine, list, args| {
        furthest_by(machine, list, args, BinaryOp::Less)
    }),
    ("partition", "list.partition()", ONE, |machine, list, args| {
        let (fit, rest) = (machine.hold(Vec::new()), machine.hold(Vec::new()));
        search(machine, list, args, |(_, item), answer| {
            if answer.is_true() {
                fit.push(item)
            } else {
                rest.push(item)
            }
            None::<()>
        })?;
        machine.heap.count(list.len() * size_of::<Value>());
        Ok(machine.heap.list(vec![Value::List(fit), Value::List(rest)]))
    }),
    ("pop", "list.pop()", NONE, |machine, list, _| {
        Ok(list.pop(&mut machine.heap).unwrap_or(Value::Null))
    }),
    ("push", "list.push()", ONE, |machine, list, args| {
        if list.len() >= MAX_ITEMS {
            return Err(too_long());
        }
        machine.heap.count(size_of::<Value>());
        list.push(machine.argument(args, 0));
        Ok(length(list))
    }),
    ("reduce", "list.reduce()", Arity(1, 2), reduce),
    ("removeAt", "list.removeAt()", ONE, |machine, list, args| {
        let index = usize::try_from(machine.integer(args, 0)?).ok();
        Ok(index.and_then(|index| list.remove(&mut machine.heap, index)).unwrap_or(Value::Null))
    }),
    ("reverse", "list.reverse()", NONE, |machine, list, _| {
        let mut items = list.snapshot();
        items.reverse();
        Ok(machine.heap.list(items))
    }),
    ("shift", "list.shift()", NONE, |machine, list, _| {
        Ok(list.remove(&mut machine.heap, 0).unwrap_or(Value::Null))
    }),
    ("slice", "list.slice()", Arity(1, 2), |machine, list, args| {
        let from = machine.integer(args, 0)?;
        let to = if args.count == 2 { machine.integer(args, 1)? } else { list.len() as i64 };
        let (from, to) = range(args, from, to, list.len(), "a list")?;
        Ok(machine.heap.list(list.slice(from..to)))
    }),
    ("some", "list.some()", ONE, |machine, list, args| {
        let found = search(machine, list, args, |_, answer| answer.is_true().then_some(()))?;
        Ok(Value::Bool(found.is_some()))
    }),
    ("sort", "list.sort()", Arity(0, 1), sort),
    ("sortBy", "list.sortBy()", ONE, |machine, list, args| {
        let items = copy(machine, list);
        let keys = keys_of(machine, items, args)?.snapshot();
        check_order(args, &keys)?;
        let places = (0..keys.len() as i64).map(Value::Integer).collect();
        let at = |place: Value| match place {
            Value::Integer(place) => place as usize,
            _ => unreachable!("they are places"),
        };
        let is_less = |a, b| Ok(natural_order(keys[at(a)], keys[at(b)]) == Ordering::Less);
        let sorted = merge_sort(places, is_less)?.into_iter();
        let sorted = sorted.map(|place| items.get(at(place)).unwrap_or(Value::Null)).collect();
        Ok(machine.heap.list(sorted))
    }),
    ("sum", "list.sum()", NONE, |_, list, args| {
        list.snapshot().into_iter().try_fold(Value::Integer(0), |total, item| match item {
            Value::Integer(_) | Value::Decimal(_) => {
                let sum = ops::arithmetic(BinaryOp::Add, total, item).unwrap_or(Ok(Value::Null));
                sum.map_err(|_| ops::too_large(args.name))
            }
            other => {
                let message = format!("`list.sum()` adds up numbers, got {}", other.described());
                Err(fault(Kind::Type, message))
            }
        })
    }),
    ("tail", "list.tail()", NONE, |machine, list, _| match list.len() {
        0 => Ok(Value::Null),
        length => Ok(machine.heap.list(list.slice(1..length))),
    }),
    ("take", "list.take()", ONE, |machine, list, args| {
        let count = most(machine, list, args)?;
        Ok(machine.heap.list(list.slice(0..count)))
    }),
    ("toMap", "list.toMap()", NONE, to_map),
    ("unique", "list.unique()", NONE, unique),
    ("unshift", "list.unshift()", ONE, |machine, list, args| {
        insert(machine, list, 0, machine.argument(args, 0))
    }),
    ("zip", "list.zip()", ONE, |machine, list, args| {
        let other = machine.list(args, 0)?.snapshot().into_iter();
        let pairs = list.snapshot().into_iter().zip(other);
        let pairs = pairs.map(|(a, b)| machine.heap.list(vec![a, b])).collect();
        Ok(machine.heap.list(pairs))
    }),
];

/// The first argument as a number of elements, of which there may be fewer.
fn most(machine: &Machine, list: Gc<List>, args: Args) -> Outcome<usize> {
    Ok(machine.integer(args, 0)?.clamp(0, list.len() as i64) as usize)
}

/// What the function that is the first argument answers for each element.
fn keys_of(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome<Gc<List>> {
    let keys = machine.hold(Vec::with_capacity(list.len()));
    search(machine, list, args, |_, answer| {
        keys.push(answer);
        None::<()>
    })?;
    Ok(keys)
}

/// Checks that values can be put in order: only numbers, only strings or only dates.
fn check_order(args: Args, values: &[Value]) -> Outcome<()> {
    let Some(first) = values.first().map(|value| value.type_name()) else { return Ok(()) };
    let can_be = matches!(first, "number" | "string" | "date");
    let Some(other) = values.iter().find(|value| !can_be || value.type_name() != first) else {
        return Ok(());
    };
    let name = args.name;
    let message = match can_be {
        true => format!("`{name}` can't compare a {first} with {}", other.described()),
        false => format!("`{name}` can't put {} in order", other.described()),
    };
    let help = "what is compared has to be all numbers, all strings or all dates";
    Err(Box::new(Fault::new(Kind::Type, message).with_help(help)))
}

/// Where the least or the most of some values is, the first if there are several. `NaN` is
/// neither.
fn furthest(args: Args, way: BinaryOp, values: &[Value]) -> Outcome<Option<usize>> {
    check_order(args, values)?;
    let mut best = None;
    for (at, value) in values.iter().enumerate() {
        let is_past = match best {
            None => true,
            Some(best) => match ops::order(way, *value, values[best])? {
                Some(order) => {
                    order == if way == BinaryOp::Less { Ordering::Less } else { Ordering::Greater }
                }
                None => is_nan(values[best]) && !is_nan(*value),
            },
        };
        if is_past {
            best = Some(at);
        }
    }
    Ok(best)
}

fn furthest_by(machine: &mut Machine, list: Gc<List>, args: Args, way: BinaryOp) -> Outcome {
    let items = copy(machine, list);
    let keys = keys_of(machine, items, args)?.snapshot();
    Ok(furthest(args, way, &keys)?.and_then(|at| items.get(at)).unwrap_or(Value::Null))
}

fn group_by(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let items = copy(machine, list);
    let keys = keys_of(machine, items, args)?;
    let groups = machine.heap.add(Map::default());
    for (at, key) in keys.snapshot().into_iter().enumerate() {
        let item = items.get(at).unwrap_or(Value::Null);
        let name = Key::new(key).ok_or_else(|| {
            let message = format!("`list.groupBy()` can't use {} as a map key", key.described());
            Box::new(Fault::new(Kind::Type, message).with_help(super::KEY_HELP))
        })?;
        match groups.get(name) {
            Some(Value::List(group)) => group.push(item),
            _ => {
                let group = machine.heap.list(vec![item]);
                groups.set(&mut machine.heap, name, group);
            }
        }
    }
    machine.heap.count(items.len() * size_of::<Value>());
    Ok(Value::Map(groups))
}

/// Makes a map of pairs, as `map.entries()` answers them.
fn to_map(machine: &mut Machine, list: Gc<List>, _: Args) -> Outcome {
    let map = machine.heap.add(Map::default());
    for item in list.snapshot() {
        let pair = match item {
            Value::List(pair) if pair.len() == 2 => pair,
            other => {
                let got = match other {
                    Value::List(list) => format!("a list of {}", list.len()),
                    _ => other.described(),
                };
                let message = format!("`list.toMap()` needs lists of a key and a value, got {got}");
                return Err(fault(Kind::Type, message));
            }
        };
        let (key, value) = (pair.get(0).unwrap_or(Value::Null), pair.get(1).unwrap_or(Value::Null));
        let key = Key::new(key).ok_or_else(|| {
            let message = format!("`list.toMap()` can't use {} as a map key", key.described());
            Box::new(Fault::new(Kind::Type, message).with_help(super::KEY_HELP))
        })?;
        map.set(&mut machine.heap, key, value);
    }
    Ok(Value::Map(map))
}

fn length(list: Gc<List>) -> Value {
    Value::Integer(list.len() as i64)
}

fn index_or_none(index: Option<usize>) -> Value {
    Value::Integer(index.map_or(-1, |index| index as i64))
}

fn place_of(list: Gc<List>, wanted: Value) -> Option<usize> {
    (0..list.len()).find(|&index| list.get(index).is_some_and(|item| ops::same(item, wanted)))
}

fn insert(machine: &mut Machine, list: Gc<List>, index: usize, value: Value) -> Outcome {
    if list.len() >= MAX_ITEMS {
        return Err(too_long());
    }
    list.insert(&mut machine.heap, index, value);
    Ok(length(list))
}

/// Calls the function that is the first argument with each element and its
/// index, until `stop` has an answer. It is given both of those, then what the
/// function answered.
///
/// This walks the list as it was at the start, whatever the function does to it.
fn search<T>(
    machine: &mut Machine,
    list: Gc<List>,
    args: Args,
    mut stop: impl FnMut((usize, Value), Value) -> Option<T>,
) -> Outcome<Option<T>> {
    let function = machine.function(args, 0)?;
    let items = copy(machine, list);
    for index in 0..items.len() {
        let item = items.get(index).unwrap_or(Value::Null);
        let answer = machine.call(args, function, &[item, Value::Integer(index as i64)])?;
        if let Some(found) = stop((index, item), answer) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// A list of the same elements that lasts until the method is done.
fn copy(machine: &mut Machine, list: Gc<List>) -> Gc<List> {
    machine.hold(list.snapshot())
}

fn map(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let made = machine.hold(Vec::with_capacity(list.len()));
    search(machine, list, args, |_, answer| {
        made.push(answer);
        None::<()>
    })?;
    Ok(Value::List(made))
}

fn filter(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let made = machine.hold(Vec::new());
    search(machine, list, args, |(_, item), answer| {
        if answer.is_true() {
            made.push(item);
        }
        None::<()>
    })?;
    machine.heap.count(made.len() * size_of::<Value>());
    Ok(Value::List(made))
}

fn flat_map(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let made = machine.hold(Vec::new());
    let overflow = search(machine, list, args, |_, answer| {
        let added = if let Value::List(inner) = answer { inner.snapshot() } else { vec![answer] };
        if made.len() + added.len() > MAX_ITEMS {
            return Some(());
        }
        added.into_iter().for_each(|item| made.push(item));
        None
    })?;
    machine.heap.count(made.len() * size_of::<Value>());
    if overflow.is_some() { Err(too_long()) } else { Ok(Value::List(made)) }
}

fn reduce(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let function = machine.function(args, 0)?;
    let items = copy(machine, list);
    let (mut total, start) = match (args.count, items.get(0)) {
        (2, _) => (machine.argument(args, 1), 0),
        (_, Some(first)) => (first, 1),
        (_, None) => {
            let message = "`list.reduce()` needs an initial value to reduce an empty list";
            return Err(fault(Kind::Argument, message));
        }
    };
    for index in start..items.len() {
        let item = items.get(index).unwrap_or(Value::Null);
        total = machine.call(args, function, &[total, item, Value::Integer(index as i64)])?;
    }
    Ok(total)
}

fn chunk(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let size = machine.integer(args, 0)?;
    if size <= 0 {
        let message = format!("`list.chunk()` size has to be positive, got {size}");
        return Err(fault(Kind::Value, message));
    }
    let items = list.snapshot();
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    let chunks = items.chunks(size).map(|chunk| machine.heap.list(chunk.to_vec())).collect();
    Ok(machine.heap.list(chunks))
}

fn concat(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let other = machine.list(args, 0).map_err(|fault| {
        Box::new(fault.with_help("`concat` joins two lists; to repeat a list, multiply it"))
    })?;
    if list.len() + other.len() > MAX_ITEMS {
        return Err(too_long());
    }
    let mut items = Vec::with_capacity(list.len() + other.len());
    items.extend(list.snapshot());
    items.extend(other.snapshot());
    Ok(machine.heap.list(items))
}

fn fill(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let from = if args.count > 1 { machine.integer(args, 1)? } else { 0 };
    let to = if args.count > 2 { machine.integer(args, 2)? } else { list.len() as i64 };
    let (from, to) = range(args, from, to, list.len(), "a list")?;
    let mut items = list.snapshot();
    items[from..to].fill(machine.argument(args, 0));
    Ok(machine.heap.list(items))
}

fn join(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    let separator = machine.string(args, 0)?;
    let mut text = String::new();
    for index in 0..list.len() {
        if index > 0 {
            text.push_str(&separator);
        }
        machine.write(args, &mut text, list.get(index).unwrap_or(Value::Null))?;
        if text.len() > ops::MAX_TEXT {
            break;
        }
    }
    machine.text(text)
}

fn flatten(machine: &mut Machine, list: Gc<List>, _: Args) -> Outcome {
    let mut flat = Vec::with_capacity(list.len());
    // The lists being gone through, and how far.
    let mut open = vec![(list, 0)];
    let mut inside = HashSet::from([list.address()]);
    while let Some((list, index)) = open.last_mut() {
        match list.get(*index) {
            Some(Value::List(inner)) => {
                *index += 1;
                if !inside.insert(inner.address()) {
                    let message = "a list that contains itself can't be flattened";
                    return Err(fault(Kind::Value, message));
                }
                open.push((inner, 0));
            }
            Some(item) => {
                *index += 1;
                if flat.len() >= MAX_ITEMS {
                    return Err(too_long());
                }
                flat.push(item);
            }
            None => {
                inside.remove(&list.address());
                open.pop();
            }
        }
    }
    Ok(machine.heap.list(flat))
}

fn unique(machine: &mut Machine, list: Gc<List>, _: Args) -> Outcome {
    let mut seen = crate::map::Entries::default();
    // What cannot be the key of a map has to be compared one by one.
    let mut others: Vec<Value> = Vec::new();
    let mut kept = Vec::new();
    for item in list.snapshot() {
        let is_new = match Key::new(item) {
            Some(key) if seen.get(key).is_some() => false,
            Some(key) => {
                seen.set(key, Value::Null);
                true
            }
            None if others.iter().any(|other| ops::same(*other, item)) => false,
            None => {
                others.push(item);
                true
            }
        };
        if is_new {
            kept.push(item);
        }
    }
    Ok(machine.heap.list(kept))
}

fn sort(machine: &mut Machine, list: Gc<List>, args: Args) -> Outcome {
    // The machine keeps this copy, so the elements last however long it takes.
    let items = copy(machine, list);
    if args.count == 1 {
        let function = machine.function(args, 0)?;
        let sorted =
            merge_sort(items.snapshot(), |a, b| match machine.call(args, function, &[a, b])? {
                Value::Integer(order) => Ok(order < 0),
                Value::Decimal(order) => Ok(order < 0.0),
                other => {
                    let got = other.described();
                    let message =
                        format!("`list.sort()` comparator has to return a number, got {got}");
                    Err(fault(Kind::Type, message))
                }
            })?;
        return Ok(machine.heap.list(sorted));
    }
    let items = items.snapshot();
    let all = |kind: &str| items.iter().all(|item| item.type_name() == kind);
    if items.len() > 1 && !["number", "string", "date"].into_iter().any(all) {
        let message = "`list.sort()` needs a comparator to sort anything but a list of only \
                       numbers, only strings or only dates";
        let help = "pass a function that takes two elements and returns a negative, zero, or \
                    positive number";
        return Err(Box::new(Fault::new(Kind::Argument, message).with_help(help)));
    }
    Ok(machine.heap.list(sort_naturally(items)?))
}

/// Sorts numbers, strings or dates.
fn sort_naturally(mut items: Vec<Value>) -> Outcome<Vec<Value>> {
    if items.iter().all(|item| matches!(item, Value::Integer(_))) {
        // Nobody can tell two equal ones apart.
        items.sort_unstable_by_key(
            |item| if let Value::Integer(number) = item { *number } else { 0 },
        );
        return Ok(items);
    }
    if items.iter().all(|item| matches!(item, Value::String(_))) {
        items.sort_by(|a, b| natural_order(*a, *b));
        return Ok(items);
    }
    // Between whole numbers and others the order has gaps, which `sort_by` can't have.
    merge_sort(items, |a, b| Ok(natural_order(a, b) == Ordering::Less))
}

/// Sorts numbers either way, with `NaN` last and equal ones in the order they
/// were.
pub(super) fn sort_numbers(numbers: Vec<Value>, is_descending: bool) -> Vec<Value> {
    let is_less = |a, b| {
        let (a, b) = if is_descending && !is_nan(a) && !is_nan(b) { (b, a) } else { (a, b) };
        Ok(natural_order(a, b) == Ordering::Less)
    };
    merge_sort(numbers, is_less).unwrap_or_default()
}

/// The order of two numbers, strings or dates, with `NaN` after everything.
fn natural_order(a: Value, b: Value) -> Ordering {
    match ops::order(crate::tree::BinaryOp::Less, a, b) {
        Ok(Some(order)) => order,
        _ => is_nan(a).cmp(&is_nan(b)),
    }
}

/// Sorts, leaving equal elements in the order they were. The standard library's
/// own sort may panic when a program's comparison contradicts itself, and cannot
/// stop at one that fails.
fn merge_sort(
    mut items: Vec<Value>,
    mut is_less: impl FnMut(Value, Value) -> Outcome<bool>,
) -> Outcome<Vec<Value>> {
    /// Runs of this many are sorted by insertion first.
    const RUN: usize = 8;
    for run in items.chunks_mut(RUN) {
        for sorted in 1..run.len() {
            let item = run[sorted];
            let mut place = sorted;
            while place > 0 && is_less(item, run[place - 1])? {
                run[place] = run[place - 1];
                place -= 1;
            }
            run[place] = item;
        }
    }
    let mut merged = Vec::with_capacity(items.len());
    let mut width = RUN;
    while width < items.len() {
        for pair in items.chunks(width * 2) {
            let (mut left, mut right) = pair.split_at(width.min(pair.len()));
            while let ([a, left_rest @ ..], [b, right_rest @ ..]) = (left, right) {
                if is_less(*b, *a)? {
                    merged.push(*b);
                    right = right_rest;
                } else {
                    merged.push(*a);
                    left = left_rest;
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        std::mem::swap(&mut items, &mut merged);
        merged.clear();
        width *= 2;
    }
    Ok(items)
}
