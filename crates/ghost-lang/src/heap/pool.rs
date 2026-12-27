//! Where the memory for objects comes from.
//!
//! Programs make many small objects that do not last. So memory for those is cut from large
//! blocks, and what is given back waits on a list for the next one of the same size. That takes a
//! few instructions, where asking the system takes a hundred. The blocks themselves are
//! kept until the end.
//!
//! This is one of the few modules allowed `unsafe`. What makes it sound: every piece is cut from a
//! block once, is as long as its size says, and is on one list or in use but never both.
#![allow(unsafe_code)]

use std::alloc::{self, Layout};
use std::ptr::{self, NonNull};

/// Everything here is a multiple of this, and begins at one.
pub(super) const UNIT: usize = 8;

/// The largest piece that is cut from a block, in bytes.
const MOST: usize = 512;

/// How large a block is.
const BLOCK: usize = 64 << 10;

/// A piece that nobody uses.
struct Free {
    next: *mut Free,
}

pub(super) struct Pool {
    /// The free pieces of each size.
    free: [*mut Free; MOST / UNIT + 1],
    /// What is left of the last block.
    rest: *mut u8,
    left: usize,
    blocks: Vec<NonNull<u8>>,
}

impl Default for Pool {
    fn default() -> Pool {
        let free = [ptr::null_mut(); MOST / UNIT + 1];
        Pool { free, rest: ptr::null_mut(), left: 0, blocks: Vec::new() }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for block in &self.blocks {
            // SAFETY: this is how `cut` got it, and whoever owns this gave all of it back.
            unsafe { alloc::dealloc(block.as_ptr(), layout(BLOCK)) };
        }
    }
}

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size, UNIT).expect("an object is not that large")
}

/// Whether one of a size is cut from a block. Miri finds more if none is.
#[inline(always)]
const fn is_small(size: usize) -> bool {
    size <= MOST && !cfg!(miri)
}

impl Pool {
    /// Memory for an object, with nothing in it.
    #[inline(always)]
    pub fn take(&mut self, size: usize) -> NonNull<u8> {
        if !is_small(size) {
            return ask(size);
        }
        let place = size.div_ceil(UNIT);
        let first = self.free[place];
        match NonNull::new(first) {
            Some(piece) => {
                // SAFETY: it is on the list, so nobody uses it.
                self.free[place] = unsafe { piece.as_ref() }.next;
                piece.cast()
            }
            None => self.cut(place * UNIT),
        }
    }

    /// Takes back what `take` gave for that size.
    ///
    /// # Safety
    ///
    /// It has to be that, and nobody may use it again.
    #[inline(always)]
    pub unsafe fn give(&mut self, piece: NonNull<u8>, size: usize) {
        if !is_small(size) {
            // SAFETY: up to the caller.
            unsafe { alloc::dealloc(piece.as_ptr(), layout(size)) };
            return;
        }
        let first = &mut self.free[size.div_ceil(UNIT)];
        let piece = piece.cast::<Free>().as_ptr();
        // SAFETY: up to the caller, and every piece is large and even enough for this.
        unsafe { piece.write(Free { next: *first }) };
        *first = piece;
    }

    #[cold]
    #[inline(never)]
    fn cut(&mut self, size: usize) -> NonNull<u8> {
        if self.left < size {
            // The little that is left of the last one is not worth looking for.
            let block = ask(BLOCK);
            self.blocks.push(block);
            (self.rest, self.left) = (block.as_ptr(), BLOCK);
        }
        let piece = self.rest;
        // SAFETY: that much is left.
        self.rest = unsafe { piece.add(size) };
        self.left -= size;
        NonNull::new(piece).expect("it is inside a block")
    }
}

#[cold]
fn ask(size: usize) -> NonNull<u8> {
    let layout = layout(size.max(UNIT));
    // SAFETY: it is not empty.
    let made = unsafe { alloc::alloc(layout) };
    NonNull::new(made).unwrap_or_else(|| alloc::handle_alloc_error(layout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_do_not_overlap_and_are_used_again() {
        let mut pool = Pool::default();
        let mut pieces = Vec::new();
        for round in 0..3_u8 {
            for size in (8..700).step_by(9) {
                for _ in 0..20 {
                    let piece = pool.take(size);
                    // SAFETY: it is that long.
                    unsafe { piece.write_bytes(size as u8 ^ round, size) };
                    pieces.push((piece, size, size as u8 ^ round));
                }
            }
            let mut place = 0;
            pieces.retain(|&(piece, size, mark)| {
                // SAFETY: it was written just now or in a round before.
                let bytes = unsafe { std::slice::from_raw_parts(piece.as_ptr(), size) };
                assert!(bytes.iter().all(|byte| *byte == mark));
                place += 1;
                if place % 3 == 0 {
                    // SAFETY: it goes off the list.
                    unsafe { pool.give(piece, size) };
                }
                place % 3 != 0
            });
        }
        for (piece, size, _) in pieces {
            // SAFETY: these are the rest.
            unsafe { pool.give(piece, size) };
        }
    }
}
