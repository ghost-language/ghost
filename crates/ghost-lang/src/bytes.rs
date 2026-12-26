//! What `Bytes` is: numbers from 0 to 255 in a row, a byte of memory for each.
//!
//! Files, networks and pictures are made of these. A string can't hold them, because it is
//! always text.

use crate::heap::{Gc, Heap, Marker, Trace};
use std::cell::{Ref, RefCell};

/// The most there can be, which is also the most that a string takes.
pub(crate) const MAX_BYTES: usize = crate::ops::MAX_TEXT;

pub(crate) struct Bytes(RefCell<Vec<u8>>);

impl Bytes {
    pub fn new(bytes: Vec<u8>) -> Bytes {
        Bytes(RefCell::new(bytes))
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.0.borrow().len()
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> Option<u8> {
        self.0.borrow().get(index).copied()
    }

    /// Replaces one, answering false when there is none to replace.
    #[inline(always)]
    pub fn set(&self, index: usize, byte: u8) -> bool {
        self.0.borrow_mut().get_mut(index).map(|place| *place = byte).is_some()
    }

    /// All of them. Nothing may change them until it is done with.
    pub fn read(&self) -> Ref<'_, Vec<u8>> {
        self.0.borrow()
    }
}

impl Gc<Bytes> {
    /// Writes some over what is there from a place on. Past the end it makes room, with zeros
    /// up to that place. They have to fit in [`MAX_BYTES`].
    pub fn write(self, heap: &mut Heap, at: usize, bytes: &[u8]) {
        let mut all = self.0.borrow_mut();
        let end = at + bytes.len();
        if end > all.len() {
            heap.count(end - all.len());
            all.resize(end, 0);
        }
        all[at..end].copy_from_slice(bytes);
    }
}

impl Trace for Bytes {
    const IS_LEAF: bool = true;

    fn extra(&self) -> usize {
        self.0.borrow().capacity()
    }

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Bytes) -> bool {
        *self.0.borrow() == *other.0.borrow()
    }
}
