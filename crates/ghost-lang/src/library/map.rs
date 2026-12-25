//! The methods of a map.

use super::Listed;
use crate::machine::Machine;
use crate::value::{Arity, Gc, Key, Map, Value};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const METHODS: Listed<Gc<Map>> = &[
    ("entries", "map.entries()", NONE, |machine, map, _| {
        let pairs = map.snapshot().into_iter();
        let pairs = pairs.map(|(key, value)| machine.heap.list(vec![key, value])).collect();
        Ok(machine.heap.list(pairs))
    }),
    ("get", "map.get()", Arity(1, 2), |machine, map, args| {
        let found = map.get(machine.key(args, 0)?);
        Ok(found.unwrap_or_else(|| machine.argument(args, 1)))
    }),
    ("has", "map.has()", ONE, |machine, map, args| {
        Ok(Value::Bool(map.get(machine.key(args, 0)?).is_some()))
    }),
    ("isEmpty", "map.isEmpty()", NONE, |_, map, _| Ok(Value::Bool(map.len() == 0))),
    ("keys", "map.keys()", NONE, |machine, map, _| {
        let keys = map.snapshot().into_iter().map(|pair| pair.0).collect();
        Ok(machine.heap.list(keys))
    }),
    ("length", "map.length()", NONE, |_, map, _| Ok(Value::Integer(map.len() as i64))),
    ("merge", "map.merge()", ONE, |machine, map, args| {
        let other = machine.map(args, 0)?;
        let merged = new(machine);
        for (key, value) in map.snapshot().into_iter().chain(other.snapshot()) {
            if let Some(key) = Key::new(key) {
                merged.set(&mut machine.heap, key, value);
            }
        }
        Ok(Value::Map(merged))
    }),
    ("remove", "map.remove()", ONE, |machine, map, args| {
        let key = machine.key(args, 0)?;
        Ok(map.remove(&mut machine.heap, key).unwrap_or(Value::Null))
    }),
    ("set", "map.set()", Arity(2, 2), |machine, map, args| {
        let (key, value) = (machine.key(args, 0)?, machine.argument(args, 1));
        map.set(&mut machine.heap, key, value);
        Ok(Value::Map(map))
    }),
    ("values", "map.values()", NONE, |machine, map, _| {
        let values = map.snapshot().into_iter().map(|pair| pair.1).collect();
        Ok(machine.heap.list(values))
    }),
];

fn new(machine: &mut Machine) -> Gc<Map> {
    machine.heap.add(Map::default())
}
