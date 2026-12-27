//! The strings of a program, which never change.
//!
//! - **A short one is where the object is,** so that a name or a letter needs no memory beside it.
//! - **One that is put together piece by piece shares its memory.** `text += "more"` in a loop
//!   would otherwise copy everything each time. The longer string begins with the bytes of the
//!   shorter one, and what is added goes behind them, where the shorter one never looks.
//! - **Each knows whether it is plain ASCII** once somebody has asked. Then a place in it is
//!   found without counting.
#![allow(unsafe_code)]

use crate::heap::{Marker, Trace};
use crate::ops::MAX_TEXT;
use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::OnceLock;

/// The longest that is kept in the object. It takes as much memory as one that is not.
const SHORT: usize = 24;
/// From here on, a string that grows gets room to grow further.
const GROWS: usize = 64;

/// A string.
pub(crate) struct Str {
    len: u32,
    /// How much memory it takes that nothing else has been counted for.
    own: u32,
    /// Worked out the first time it is needed. Nought until then.
    hash: Cell<u32>,
    plain: Cell<Plain>,
    /// Whether it was put together from others, and so may well go on growing.
    is_joined: bool,
    /// `short` if it is no longer than [`SHORT`], and `long` otherwise.
    bytes: Bytes,
}

/// Whether there is nothing but ASCII in a string.
#[derive(Clone, Copy, PartialEq)]
enum Plain {
    Unknown,
    Yes,
    No,
}

union Bytes {
    short: [u8; SHORT],
    long: ManuallyDrop<Long>,
}

struct Long {
    start: NonNull<u8>,
    /// What `start` leads into if that is shared. Otherwise the string has it to itself.
    room: Option<Rc<Room>>,
}

/// Memory for a string that grows. What has been written to it never changes and never moves.
struct Room {
    start: NonNull<u8>,
    size: usize,
    /// How much of it is written.
    used: Cell<usize>,
}

impl Room {
    fn new(size: usize) -> Rc<Room> {
        let start = Box::into_raw(Box::<[u8]>::new_uninit_slice(size)).cast();
        let start = NonNull::new(start).expect("a box is somewhere");
        Rc::new(Room { start, size, used: Cell::new(0) })
    }

    /// Writes something behind what is there, if there is enough room.
    fn add(&self, text: &str) -> bool {
        let used = self.used.get();
        if self.size - used < text.len() {
            return false;
        }
        // SAFETY: it fits, and nobody reads what is behind `used`.
        unsafe {
            ptr::copy_nonoverlapping(text.as_ptr(), self.start.as_ptr().add(used), text.len())
        };
        self.used.set(used + text.len());
        true
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let all = ptr::slice_from_raw_parts_mut(self.start.as_ptr().cast(), self.size);
        // SAFETY: this is the box that `new` has made, and no string leads here any more.
        drop(unsafe { Box::<[std::mem::MaybeUninit<u8>]>::from_raw(all) });
    }
}

impl Str {
    pub fn new(text: impl AsRef<str> + Into<Box<str>>) -> Str {
        let len = text.as_ref().len();
        if len <= SHORT {
            return Str::short([text.as_ref(), ""]);
        }
        let start = Box::into_raw(text.into()).cast();
        let start = NonNull::new(start).expect("a box is somewhere");
        Str::with(len, len, Bytes { long: ManuallyDrop::new(Long { start, room: None }) })
    }

    fn with(len: usize, own: usize, bytes: Bytes) -> Str {
        // Programs can't make one that is longer than a quarter of this.
        let small = |size| u32::try_from(size).expect("a string has less than four gigabytes");
        Str {
            len: small(len),
            own: small(own),
            hash: Cell::new(0),
            plain: Cell::new(Plain::Unknown),
            is_joined: false,
            bytes,
        }
    }

    fn short([a, b]: [&str; 2]) -> Str {
        let mut short = [0; SHORT];
        let (first, rest) = short.split_at_mut(a.len());
        copy_few(first, a.as_bytes());
        copy_few(&mut rest[..b.len()], b.as_bytes());
        Str::with(a.len() + b.len(), 0, Bytes { short })
    }

    /// This one and another behind it. Both together must not be longer than a string can be.
    pub fn join(&self, other: &str) -> Str {
        let is_short = self.len() + other.len() <= SHORT;
        let mut joined = if is_short { Str::short([self, other]) } else { self.grown(other) };
        joined.is_joined = true;
        joined.plain.set(match self.plain.get() {
            Plain::Yes if other.is_ascii() => Plain::Yes,
            Plain::Yes => Plain::No,
            known => known,
        });
        joined
    }

    fn grown(&self, other: &str) -> Str {
        let len = self.len() + other.len();
        let long = |start, own, room| {
            let room = Some(room);
            Str::with(len, own, Bytes { long: ManuallyDrop::new(Long { start, room }) })
        };
        if self.len() > SHORT {
            // SAFETY: that is what a string of this length has.
            let Long { start, room } = unsafe { &*self.bytes.long };
            // Behind another string that was made from this one there is no room.
            if let Some(room) = room
                && room.used.get() == self.len()
                && room.add(other)
            {
                return long(*start, other.len(), room.clone());
            }
        }
        if !self.is_joined || len < GROWS {
            return Str::new([self, other].concat());
        }
        let room = Room::new((2 * len).min(len.max(MAX_TEXT)));
        let fits = room.add(self) && room.add(other);
        debug_assert!(fits, "there is as much as both need, or more");
        long(room.start, room.size, room)
    }

    /// Whether there is nothing but ASCII in it, so that each byte is a character.
    pub fn is_plain(&self) -> bool {
        if self.plain.get() == Plain::Unknown {
            self.plain.set(if self.is_ascii() { Plain::Yes } else { Plain::No });
        }
        self.plain.get() == Plain::Yes
    }

    /// How many characters it has.
    pub fn length(&self) -> usize {
        if self.is_plain() { self.len() } else { self.chars().count() }
    }

    /// The character at a place.
    pub fn character(&self, index: usize) -> Option<char> {
        if self.is_plain() {
            self.as_bytes().get(index).map(|byte| char::from(*byte))
        } else {
            self.chars().nth(index)
        }
    }

    /// Where in the bytes the character at a place begins, or the end if there is none.
    pub fn offset(&self, index: usize) -> usize {
        if self.is_plain() {
            index.min(self.len())
        } else {
            self.char_indices().nth(index).map_or(self.len(), |(offset, _)| offset)
        }
    }

    #[inline(always)]
    pub fn hash(&self) -> u32 {
        match self.hash.get() {
            0 => self.work_out_hash(),
            hash => hash,
        }
    }

    #[cold]
    fn work_out_hash(&self) -> u32 {
        // Different in every process, so that nobody can send a server a
        // thousand names that all land in one place.
        static KEYS: OnceLock<[u64; 3]> = OnceLock::new();
        let keys = KEYS.get_or_init(|| {
            let random = RandomState::new();
            [1, 2, 3].map(|number| random.hash_one(number))
        });
        let hash = hash_of(self.as_bytes(), keys);
        self.hash.set(hash.max(1));
        self.hash.get()
    }
}

/// A number for some bytes, which nobody can foresee who doesn't know the keys. Every step
/// multiplies to twice as many bits and folds the halves over each other, so that each bit of
/// both has its part in all of the result.
fn hash_of(bytes: &[u8], keys: &[u64; 3]) -> u32 {
    let fold = |a: u64, b: u64| {
        let product = u128::from(a) * u128::from(b);
        product as u64 ^ (product >> 64) as u64
    };
    let eight = |bytes: &[u8]| u64::from_le_bytes(bytes.try_into().expect("there are eight"));
    let len = bytes.len();
    let mut state = keys[0] ^ len as u64;
    let last = if len > 16 {
        let (sixteens, _) = bytes.as_chunks::<16>();
        for part in sixteens {
            state = fold(eight(&part[..8]) ^ keys[1], eight(&part[8..]) ^ state);
        }
        // Some of these were in the last ones, which does no harm.
        (eight(&bytes[len - 16..len - 8]), eight(&bytes[len - 8..]))
    } else if len >= 8 {
        (eight(&bytes[..8]), eight(&bytes[len - 8..]))
    } else {
        let mut few = [0; 8];
        copy_few(&mut few, bytes);
        (u64::from_le_bytes(few), 0)
    };
    let mixed = fold(last.0 ^ keys[1], last.1 ^ state);
    let mixed = fold(mixed ^ keys[2], keys[1] | 1);
    (mixed ^ (mixed >> 32)) as u32
}

/// Copies no more than fit into a short string, which takes less time than getting ready to
/// copy many.
#[inline(always)]
fn copy_few(to: &mut [u8], from: &[u8]) {
    let len = from.len();
    debug_assert!(len <= SHORT);
    if len >= 8 && to.len() == len {
        // Two of these can lie over each other.
        for at in [0, (len - 8).min(8), len - 8] {
            let eight: [u8; 8] = from[at..at + 8].try_into().expect("there are eight");
            to[at..at + 8].copy_from_slice(&eight);
        }
        return;
    }
    for (to, from) in to.iter_mut().zip(from) {
        *to = *from;
    }
}

impl Deref for Str {
    type Target = str;

    #[inline(always)]
    fn deref(&self) -> &str {
        // SAFETY: the length says which of the two it is. The bytes are those of one or two
        // whole strings, there are as many, and they stay as they are while this is there.
        unsafe {
            let start = if self.len as usize <= SHORT {
                (&raw const self.bytes.short).cast()
            } else {
                self.bytes.long.start.as_ptr().cast_const()
            };
            str::from_utf8_unchecked(std::slice::from_raw_parts(start, self.len as usize))
        }
    }
}

impl Drop for Str {
    fn drop(&mut self) {
        let len = self.len as usize;
        if len <= SHORT {
            return;
        }
        // SAFETY: that is what a string of this length has, and nobody uses it after this.
        let Long { start, room } = unsafe { ManuallyDrop::take(&mut self.bytes.long) };
        if room.is_none() {
            let all = ptr::slice_from_raw_parts_mut(start.as_ptr(), len);
            // SAFETY: this is the box that `new` was given.
            drop(unsafe { Box::<[u8]>::from_raw(all) });
        }
    }
}

impl Trace for Str {
    const IS_LEAF: bool = true;

    fn extra(&self) -> usize {
        self.own as usize
    }

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_what_they_were_made_of() {
        for len in [0, 1, 23, 24, 25, 100] {
            let text = "é".repeat(len / 2) + &"x".repeat(len % 2);
            for string in [Str::new(&*text), Str::new(text.clone())] {
                assert_eq!(&*string, text);
                assert_eq!(string.length(), text.chars().count());
                assert_eq!(string.character(len / 2), text.chars().nth(len / 2));
            }
        }
    }

    #[test]
    fn different_strings_have_different_hashes() {
        let texts: Vec<String> = (0..4000_usize)
            .map(|number| match number % 4 {
                0 => format!("{number}"),
                1 => format!("name{number:09}"),
                2 => "x".repeat(number / 4),
                _ => format!("{number}{}", "a longer string ".repeat(3)),
            })
            .collect();
        let mut hashes: Vec<u32> = texts.iter().map(|text| Str::new(&**text).hash()).collect();
        assert!(texts.iter().zip(&hashes).all(|(text, hash)| Str::new(&**text).hash() == *hash));
        hashes.sort_unstable();
        hashes.dedup();
        // By chance, two of so many would be the same once in five hundred times.
        assert!(hashes.len() >= texts.len() - 2);
        // Those of a table are found by their lowest bits.
        let mut places = [0; 64];
        hashes.iter().for_each(|hash| places[*hash as usize % 64] += 1);
        assert!(places.iter().all(|count| (20..120).contains(count)), "{places:?}");
    }

    #[test]
    fn a_string_that_grows_leaves_those_before_it_alone() {
        let mut all = vec![Str::new("")];
        let mut text = String::new();
        for part in ["a", "bc", "", "ü", "0123456789"].iter().cycle().take(300) {
            let next = all.last().expect("there is one").join(part);
            text += part;
            assert_eq!(&*next, text);
            assert_eq!(next.is_plain(), text.is_ascii());
            all.push(next);
        }
        // Two that go on from the same one, and one that is put behind itself.
        let (one, two) = (all[200].join("one"), all[200].join("two"));
        let twice = all[300].join(&all[300]);
        for (string, len) in all.iter().zip([0, 1, 3, 3, 5, 15]) {
            assert_eq!(&**string, &text[..len]);
        }
        assert_eq!(&*one, format!("{}one", &*all[200]));
        assert_eq!(&*two, format!("{}two", &*all[200]));
        all.truncate(1);
        assert_eq!(&*twice, text.repeat(2));
    }

    #[test]
    fn places_are_found_with_and_without_ascii() {
        for text in ["", "abc", "aé€𝄞b", &"long and plain ".repeat(5), &"löng ".repeat(9)] {
            let string = Str::new(text);
            for index in 0..text.len() + 2 {
                let offset = text.char_indices().nth(index).map_or(text.len(), |(at, _)| at);
                assert_eq!(string.offset(index), offset);
                assert_eq!(string.character(index), text.chars().nth(index));
            }
        }
    }
}
