//! The calls in progress.
//!
//! This is one of the few modules allowed `unsafe`. There is room for as many calls as there
//! can ever be, so that a frame stays where it is and machine code can begin and end a call by
//! writing to it. What makes it sound: `start` is one allocation with places for [`MOST`]
//! frames, `end` is one of them or just past the last, and all before `end` are written.
#![allow(unsafe_code)]

use super::MAX_CALLS;
use crate::bytecode::Op;
use crate::value::{Function, Gc};
use std::alloc::{self, Layout};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

/// A call in progress.
#[repr(C)]
pub(super) struct Frame {
    pub function: Gc<Function>,
    /// The instruction to carry on with.
    pub pc: *const Op,
    /// Where its registers begin.
    pub base: usize,
}

/// What was set aside in a call can go on inside of others, so there can be more calls than
/// one of them may have begun.
const MOST: usize = 2 * MAX_CALLS + 16;

/// A stack of frames that never moves.
#[repr(C)]
pub(super) struct Frames {
    /// Just past the last.
    end: NonNull<Frame>,
    start: NonNull<Frame>,
}

impl Default for Frames {
    fn default() -> Frames {
        // SAFETY: it is not empty.
        let made = unsafe { alloc::alloc(Self::LAYOUT) }.cast::<Frame>();
        let Some(start) = NonNull::new(made) else { alloc::handle_alloc_error(Self::LAYOUT) };
        Frames { end: start, start }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        // SAFETY: this is how `default` got it, and frames need no dropping.
        unsafe { alloc::dealloc(self.start.as_ptr().cast(), Self::LAYOUT) };
    }
}

impl Deref for Frames {
    type Target = [Frame];

    #[inline(always)]
    fn deref(&self) -> &[Frame] {
        // SAFETY: see the top of this file.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.len()) }
    }
}

impl DerefMut for Frames {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [Frame] {
        // SAFETY: as above.
        unsafe { std::slice::from_raw_parts_mut(self.start.as_ptr(), self.len()) }
    }
}

impl Frames {
    const LAYOUT: Layout = match Layout::array::<Frame>(MOST) {
        Ok(layout) => layout,
        Err(_) => unreachable!(),
    };

    #[inline(always)]
    pub fn len(&self) -> usize {
        // SAFETY: both are places in the same allocation, and `end` is no earlier.
        unsafe { self.end.offset_from_unsigned(self.start) }
    }

    /// The last one, which there has to be.
    ///
    /// # Safety
    ///
    /// Something has to be running.
    // Only machine code asks for it, and not everywhere is there some.
    #[allow(dead_code)]
    #[inline(always)]
    pub unsafe fn top(&mut self) -> &mut Frame {
        // SAFETY: up to the caller.
        unsafe { self.end.sub(1).as_mut() }
    }

    #[inline(always)]
    pub fn push(&mut self, frame: Frame) {
        assert!(self.len() < MOST, "too many calls are waiting for each other");
        // SAFETY: there is a place for it.
        unsafe {
            self.end.write(frame);
            self.end = self.end.add(1);
        }
    }

    #[inline(always)]
    pub fn pop(&mut self) -> Option<Frame> {
        if self.end == self.start {
            return None;
        }
        // SAFETY: there is one before the end, which nothing uses after this.
        unsafe {
            self.end = self.end.sub(1);
            Some(self.end.read())
        }
    }

    pub fn truncate(&mut self, len: usize) {
        if len < self.len() {
            // SAFETY: it is before the end.
            self.end = unsafe { self.start.add(len) };
        }
    }

    pub fn clear(&mut self) {
        self.end = self.start;
    }

    /// Where the place for the last call that a program may begin is.
    #[allow(dead_code)]
    pub fn limit(&self) -> *const Frame {
        // SAFETY: there is room for more.
        unsafe { self.start.add(MAX_CALLS).as_ptr() }
    }
}
