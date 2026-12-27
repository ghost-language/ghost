//! What a map is made of.
//!
//! Pairs are kept in the order their keys were first set. A map with only a few
//! is searched from the front, which for the maps programs use as records is a
//! handful of pointers to compare. A larger one also has a hash table.

use crate::value::{Gc, Str, Value, whole};

/// A value as the key of a map. Equal numbers are one key, however they are
/// written: a decimal with no fraction becomes the whole number.
#[derive(Clone, Copy)]
pub(crate) struct Key(Value);

impl Key {
    /// The value as a key, or `None` if it cannot be one.
    #[inline(always)]
    pub fn new(value: Value) -> Option<Key> {
        match value {
            Value::String(_) | Value::Integer(_) | Value::Bool(_) => Some(Key(value)),
            Value::Decimal(number) => match whole(number) {
                Some(number) => Some(Key(Value::Integer(number))),
                None => (!number.is_nan()).then_some(Key(value)),
            },
            Value::Date(_) => Some(Key(value)),
            Value::Instance(_) | Value::Class(_) | Value::Trait(_) | Value::Maker(_) => {
                Some(Key(value))
            }
            _ => None,
        }
    }

    /// The value that it is.
    pub fn value(self) -> Value {
        self.0
    }

    fn is(self, value: Value) -> bool {
        match (self.0, value) {
            (Value::String(a), Value::String(b)) => same_text(a, b),
            (Value::Integer(a), Value::Integer(b)) => a == b,
            (Value::Decimal(a), Value::Decimal(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Date(a), Value::Date(b)) => *a == *b,
            (Value::Instance(a), Value::Instance(b)) => a == b,
            (Value::Class(a), Value::Class(b)) => a == b,
            (Value::Trait(a), Value::Trait(b)) => a == b,
            (Value::Maker(a), Value::Maker(b)) => a == b,
            _ => false,
        }
    }

    fn hash(self) -> usize {
        let bits = match self.0 {
            Value::String(text) => return text.hash() as usize,
            Value::Integer(value) => value as u64,
            Value::Decimal(value) => value.to_bits(),
            Value::Bool(value) => value.into(),
            Value::Date(date) => date.nanoseconds() as u64,
            Value::Instance(instance) => instance.address() as u64,
            Value::Class(class) => class.address() as u64,
            Value::Trait(body) => body.address() as u64,
            Value::Maker(class) => class.address() as u64,
            _ => unreachable!("`new` lets nothing else in"),
        };
        // Spreads numbers that are close together, and mixes in the high bits.
        let spread = u128::from(bits ^ 0x9e37_79b9_7f4a_7c15) * 0xd6e8_feb8_6659_fd93;
        ((spread >> 64) ^ spread) as usize
    }
}

#[inline(always)]
fn same_text(a: Gc<Str>, b: Gc<Str>) -> bool {
    a == b || (a.hash() == b.hash() && **a == **b)
}

/// The most pairs that are found by looking at each.
pub(crate) const FEW: usize = 8;

/// The pairs of a map.
#[derive(Default)]
pub(crate) struct Entries {
    /// A pair that was removed has [`Value::Unset`] for its key until the rest
    /// are moved up.
    pairs: Vec<(Value, Value)>,
    removed: usize,
    /// For more than a few pairs, where each is, plus one. Nought is a free slot.
    /// There are a power of two, and always some that are free.
    slots: Vec<u32>,
}

impl Entries {
    /// How far the pairs are inside of it, for machine code.
    #[allow(dead_code)]
    pub const PAIRS: usize = std::mem::offset_of!(Entries, pairs);

    /// Those of at most [`FEW`] pairs, whose keys are all different.
    pub fn of_few(pairs: Vec<(Value, Value)>) -> Entries {
        debug_assert!(pairs.len() <= FEW);
        Entries { pairs, ..Entries::default() }
    }

    pub fn len(&self) -> usize {
        self.pairs.len() - self.removed
    }

    #[inline(always)]
    pub fn find(&self, key: Key) -> Option<usize> {
        if !self.slots.is_empty() {
            return self.look_up(key).ok();
        }
        if let Value::String(text) = key.0 {
            // The same name in a program is nearly always the same string.
            let is_it = |pair: &(Value, Value)| matches!(pair.0, Value::String(at) if at == text);
            if let Some(place) = self.pairs.iter().position(is_it) {
                return Some(place);
            }
        }
        self.pairs.iter().position(|pair| key.is(pair.0))
    }

    /// The place of a key's pair, or the free slot where it would go.
    fn look_up(&self, key: Key) -> Result<usize, usize> {
        let last = self.slots.len() - 1;
        let mut slot = key.hash() & last;
        loop {
            match self.slots[slot] {
                0 => return Err(slot),
                place if key.is(self.pairs[place as usize - 1].0) => {
                    return Ok(place as usize - 1);
                }
                _ => slot = (slot + 1) & last,
            }
        }
    }

    /// The value at a place where a string is expected to be the key.
    #[inline(always)]
    pub fn at(&self, place: usize, name: Gc<Str>) -> Option<Value> {
        match self.pairs.get(place) {
            Some((Value::String(key), value)) if *key == name => Some(*value),
            _ => None,
        }
    }

    /// The same, to change it.
    #[inline(always)]
    pub fn at_mut(&mut self, place: usize, name: Gc<Str>) -> Option<&mut Value> {
        match self.pairs.get_mut(place) {
            Some((Value::String(key), value)) if *key == name => Some(value),
            _ => None,
        }
    }

    /// Every pair, and those that were removed.
    pub fn pairs(&self) -> &[(Value, Value)] {
        &self.pairs
    }

    /// How many of those were removed. When this gets lower the rest have moved.
    pub fn gaps(&self) -> usize {
        self.removed
    }

    /// About how much memory it has, in bytes.
    pub fn size(&self) -> usize {
        self.pairs.capacity() * size_of::<(Value, Value)>()
            + self.slots.capacity() * size_of::<u32>()
    }

    pub fn get(&self, key: Key) -> Option<Value> {
        self.find(key).map(|place| self.pairs[place].1)
    }

    /// Adds a pair, or answers the one it replaces.
    pub fn set(&mut self, key: Key, value: Value) -> Option<(Value, Value)> {
        if let Some(place) = self.find(key) {
            // Equal dates can be in different zones, and the last one is shown.
            return Some(std::mem::replace(&mut self.pairs[place], (key.0, value)));
        }
        self.pairs.push((key.0, value));
        if self.slots.is_empty() && self.pairs.len() <= FEW {
            return None;
        }
        // At least a quarter of the slots stay free.
        if self.pairs.len() * 4 > self.slots.len() * 3 {
            self.rebuild();
        } else {
            self.index(self.pairs.len() - 1);
        }
        None
    }

    /// Takes a pair out, if there is one.
    pub fn remove(&mut self, key: Key) -> Option<(Value, Value)> {
        let place = self.find(key)?;
        if self.slots.is_empty() {
            return Some(self.pairs.remove(place));
        }
        let pair = std::mem::replace(&mut self.pairs[place], (Value::Unset, Value::Null));
        self.removed += 1;
        if self.removed * 2 > self.pairs.len() {
            self.rebuild();
        }
        Some(pair)
    }

    /// The first pair at or after a place, which moves past it.
    pub fn next(&self, place: &mut usize) -> Option<(Value, Value)> {
        while let Some(&pair) = self.pairs.get(*place) {
            *place += 1;
            if !pair.0.is_unset() {
                return Some(pair);
            }
        }
        None
    }

    /// Closes the gaps and finds a slot for every pair again.
    #[cold]
    fn rebuild(&mut self) {
        self.pairs.retain(|pair| !pair.0.is_unset());
        self.removed = 0;
        self.slots.clear();
        if self.pairs.len() > FEW {
            self.slots.resize((self.pairs.len() * 2).next_power_of_two(), 0);
            for place in 0..self.pairs.len() {
                self.index(place);
            }
        }
    }

    /// Gives a pair a slot. No other has its key.
    fn index(&mut self, place: usize) {
        let last = self.slots.len() - 1;
        let mut slot = Key(self.pairs[place].0).hash() & last;
        while self.slots[slot] != 0 {
            slot = (slot + 1) & last;
        }
        self.slots[slot] = u32::try_from(place + 1).expect("memory runs out long before this");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Heap;

    fn key(value: Value) -> Key {
        Key::new(value).unwrap()
    }

    fn number(value: Option<Value>) -> Option<i64> {
        match value {
            Some(Value::Integer(value)) => Some(value),
            _ => None,
        }
    }

    #[test]
    fn equal_numbers_are_one_key() {
        let mut entries = Entries::default();
        for (at, value) in [
            (Value::Integer(2), 1),
            (Value::Decimal(2.0), 2),
            (Value::Decimal(-0.0), 3),
            (Value::Integer(0), 4),
            (Value::Decimal(0.5), 5),
            (Value::Bool(true), 6),
        ] {
            entries.set(key(at), Value::Integer(value));
        }
        assert_eq!(entries.len(), 4);
        assert_eq!(number(entries.get(key(Value::Integer(2)))), Some(2));
        assert_eq!(number(entries.get(key(Value::Integer(0)))), Some(4));
        assert!(Key::new(Value::Decimal(f64::NAN)).is_none());
        assert!(Key::new(Value::Null).is_none());
    }

    #[test]
    fn a_string_is_found_by_what_it_says() {
        let mut heap = Heap::default();
        let mut entries = Entries::default();
        entries.set(key(heap.string("size")), Value::Integer(1));
        assert_eq!(number(entries.get(key(heap.string("size")))), Some(1));
        assert_eq!(number(entries.get(key(heap.string("sizes")))), None);

        // A place is only good for the very string that is there.
        let name = heap.string("name");
        let Value::String(text) = name else { unreachable!() };
        assert_eq!(number(entries.at(0, text)), None);
        entries.set(key(name), Value::Integer(2));
        assert_eq!(number(entries.at(1, text)), Some(2));
        *entries.at_mut(1, text).unwrap() = Value::Integer(3);
        assert!(entries.at_mut(2, text).is_none());
        entries.remove(key(heap.string("size")));
        assert_eq!(number(entries.at(1, text)), None);
        assert_eq!(number(entries.get(key(name))), Some(3));
    }

    /// Does the same to a map and to a list of pairs, and compares them.
    #[test]
    fn any_order_of_changes_leaves_what_a_plain_list_would_have() {
        let mut heap = Heap::default();
        let mut entries = Entries::default();
        let mut plain: Vec<(i64, i64)> = Vec::new();
        let mut random = 7_u64;
        for step in 0..if cfg!(miri) { 400 } else { 40_000 } {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            // Grows to a few hundred keys and shrinks back to none, many times.
            let name = (random >> 33) as i64 % 300;
            let shrinking = step / 1000 % 2 == 1;
            // Half the keys are strings.
            let at = |heap: &mut Heap| match name % 2 {
                0 => key(Value::Integer(name)),
                _ => key(heap.string(name.to_string())),
            };
            let known = plain.iter().position(|pair| pair.0 == name);
            if shrinking && !(random >> 20).is_multiple_of(4) {
                let removed = entries.remove(at(&mut heap));
                assert_eq!(
                    number(removed.map(|pair| pair.1)),
                    known.map(|place| plain.remove(place).1)
                );
            } else {
                entries.set(at(&mut heap), Value::Integer(step));
                match known {
                    Some(place) => plain[place].1 = step,
                    None => plain.push((name, step)),
                }
            }
            assert_eq!(entries.len(), plain.len());
            if step % 50 == 0 {
                let mut place = 0;
                let values = std::iter::from_fn(|| entries.next(&mut place));
                let values: Vec<_> = values.map(|pair| number(Some(pair.1)).unwrap()).collect();
                let wanted: Vec<_> = plain.iter().map(|pair| pair.1).collect();
                assert_eq!(values, wanted);
            }
        }
    }
}
