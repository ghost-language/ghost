//! What stands in for machine code where there can be none.

use super::{Heated, Machine};
use crate::bytecode::Op;
use crate::heap::Marker;
use crate::value::{Outcome, Value};

/// What a chunk has of its own.
#[derive(Default)]
pub(crate) struct Own;

impl Own {
    #[inline(always)]
    pub fn is_warm(&self) -> bool {
        false
    }

    pub fn trace(&self, _: &mut Marker) {}

    pub fn forget(&self) {}
}

/// What the machine has.
#[derive(Default)]
pub(super) struct Engine {
    pub returned: bool,
}

impl Engine {
    pub fn stack_moved(&mut self, _: &mut [Value]) {}

    pub fn begins_at(&mut self, _: usize) {}

    pub fn lends(&mut self) {}

    #[inline(always)]
    pub fn is_watching(&self) -> bool {
        false
    }
}

impl Machine {
    #[inline(always)]
    pub(super) fn heated(&mut self, _: bool, _: bool) -> Heated {
        Heated::GoOn
    }

    pub(super) fn watch(&mut self, _: *const Op) -> bool {
        true
    }

    #[inline(always)]
    pub(super) fn run_new(&mut self, floor: usize) -> Outcome {
        self.run(floor)
    }
}

