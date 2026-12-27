//! What a list is made of: a vector with room at the front too, so that taking
//! the first element does not move the rest.
//!
//! This is one of the few modules allowed `unsafe`. What makes it sound: `gap`
//! places are free before `first`, `room` begin there, the first `len` of those
//! hold values, and all of them are one allocation made by a [`Vec`].
#![allow(unsafe_code)]

use crate::value::Value;
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::ptr;

pub(crate) struct Items {
    first: *mut Value,
    len: usize,
    /// How many there are places for.
    room: usize,
    gap: usize,
}

impl From<Vec<Value>> for Items {
    fn from(items: Vec<Value>) -> Items {
        let mut items = ManuallyDrop::new(items);
        Items { first: items.as_mut_ptr(), len: items.len(), room: items.capacity(), gap: 0 }
    }
}

impl Deref for Items {
    type Target = [Value];

    #[inline(always)]
    fn deref(&self) -> &[Value] {
        // SAFETY: see the top of this file.
        unsafe { std::slice::from_raw_parts(self.first, self.len) }
    }
}

impl DerefMut for Items {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [Value] {
        // SAFETY: as above.
        unsafe { std::slice::from_raw_parts_mut(self.first, self.len) }
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: this is how the vector was, and values need no dropping.
        drop(unsafe { Vec::from_raw_parts(self.first.sub(self.gap), 0, self.gap + self.room) });
    }
}

impl Items {
    /// How far these are inside of it, for machine code.
    #[allow(dead_code)]
    pub(crate) const FIRST: usize = std::mem::offset_of!(Items, first);
    #[allow(dead_code)]
    pub(crate) const LEN: usize = std::mem::offset_of!(Items, len);
    #[allow(dead_code)]
    pub(crate) const ROOM: usize = std::mem::offset_of!(Items, room);

    /// How much memory it has, in values.
    pub fn capacity(&self) -> usize {
        self.gap + self.room
    }

    #[inline(always)]
    pub fn push(&mut self, value: Value) {
        if self.len == self.room {
            self.make_room();
        }
        // SAFETY: there is a free place after the last element.
        unsafe { self.first.add(self.len).write(value) };
        self.len += 1;
    }

    pub fn pop(&mut self) -> Option<Value> {
        let last = self.last().copied()?;
        self.len -= 1;
        Some(last)
    }

    /// Puts an element in front of another or, if the place is the length, at
    /// the end. Whichever side has fewer makes way.
    pub fn insert(&mut self, place: usize, value: Value) {
        assert!(place <= self.len, "a place past the end of a list");
        if place >= self.len.div_ceil(2) {
            self.push(value);
            self[place..].rotate_right(1);
            return;
        }
        if self.gap == 0 {
            self.remake(self.len / 2 + 4, self.len + self.len / 2 + 4);
        }
        // SAFETY: there is a free place before the first element.
        unsafe {
            self.first = self.first.sub(1);
            self.first.write(value);
        }
        (self.gap, self.len, self.room) = (self.gap - 1, self.len + 1, self.room + 1);
        self[..=place].rotate_left(1);
    }

    /// Takes an element out, if there is one there.
    pub fn remove(&mut self, place: usize) -> Option<Value> {
        let value = *self.get(place)?;
        if place < self.len / 2 {
            self.copy_within(..place, 1);
        } else {
            self.copy_within(place + 1.., place);
            self.len -= 1;
            return Some(value);
        }
        // SAFETY: there is at least one element.
        self.first = unsafe { self.first.add(1) };
        (self.gap, self.len, self.room) = (self.gap + 1, self.len - 1, self.room - 1);
        Some(value)
    }

    /// Adds nulls up to a length.
    pub fn grow(&mut self, length: usize) {
        if length > self.room {
            self.remake(0, length.max(self.len * 2));
        }
        while self.len < length {
            self.push(Value::Null);
        }
    }

    /// Makes room for at least one more at the end.
    #[cold]
    #[inline(never)]
    fn make_room(&mut self) {
        if self.gap > self.len {
            // What was taken from the front is enough.
            // SAFETY: both places are inside, and hold as many as there are.
            unsafe {
                let start = self.first.sub(self.gap);
                ptr::copy(self.first, start, self.len);
                self.first = start;
            }
            (self.room, self.gap) = (self.room + self.gap, 0);
        } else {
            self.remake(0, (self.len * 2).max(4));
        }
    }

    /// Moves everything to a new vector, with free places in front and room for
    /// some number after those.
    fn remake(&mut self, gap: usize, room: usize) {
        let mut items = Vec::with_capacity(gap + room);
        items.resize(gap, Value::Null);
        items.extend_from_slice(self);
        let mut made = Items::from(items);
        // SAFETY: the gap was just filled.
        made.first = unsafe { made.first.add(gap) };
        (made.len, made.room, made.gap) = (made.len - gap, made.room - gap, gap);
        *self = made;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Does the same to one of these and to a plain vector, and compares them.
    #[test]
    fn any_order_of_changes_leaves_what_a_vector_would_have() {
        let mut items = Items::from(Vec::new());
        let mut plain: Vec<i64> = Vec::new();
        let mut random = 7_u64;
        let mut next = |below: usize| {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (random >> 33) as usize % below
        };
        for step in 0..if cfg!(miri) { 600 } else { 60_000 } {
            let value = Value::Integer(step);
            // Grows for a while, and then shrinks for as long.
            let growing = step / 100 % 2 == 0;
            match (next(8), growing && plain.len() < 200) {
                (0..3, true) => (items.push(value), plain.push(step)).0,
                (3..5, true) => (items.insert(0, value), plain.insert(0, step)).0,
                (5..7, true) => {
                    let place = next(plain.len() + 1);
                    items.insert(place, value);
                    plain.insert(place, step);
                }
                (_, true) => {
                    items.grow(plain.len() + 3);
                    items[plain.len()..].fill(value);
                    plain.extend([step; 3]);
                }
                (0..3, false) => assert_eq!(items.remove(0).is_some(), !plain.is_empty()),
                (3..5, false) => assert_eq!(items.pop().is_some(), plain.pop().is_some()),
                (_, false) => {
                    let place = next(plain.len() + 1);
                    let removed = (place < plain.len()).then(|| plain.remove(place));
                    assert_eq!(items.remove(place).is_some(), removed.is_some());
                }
            }
            if items.len() < plain.len() {
                plain.remove(0);
            }
            assert_eq!(items.len(), plain.len());
            let same = |(item, plain): (&Value, &i64)| matches!(item, Value::Integer(item) if item == plain);
            assert!(items.iter().zip(&plain).all(same), "step {step}");
        }
    }

    #[test]
    fn a_queue_does_not_grow() {
        let mut items = Items::from(vec![Value::Null; 10]);
        for _ in 0..1000 {
            items.push(Value::Null);
            items.remove(0);
        }
        assert!(items.capacity() < 50, "{}", items.capacity());
    }
}
