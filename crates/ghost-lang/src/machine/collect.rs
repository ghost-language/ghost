//! When memory is reclaimed, and what the machine itself still uses.

use super::Machine;
use crate::value::Value;
use std::time::{Duration, Instant};

impl Machine {
    /// Sees to whatever the machine was signalled for, and answers whether the
    /// program has to stop. Everything the program uses has to be in registers.
    #[cold]
    #[inline(never)]
    pub(super) fn attend(&mut self) -> bool {
        if self.is_stopped() {
            return true;
        }
        let work = self.heap.due();
        self.collect(work);
        false
    }

    /// Does some of the work of collecting, beginning a round if there is none.
    fn collect(&mut self, work: usize) {
        if self.heap.is_resting() {
            self.begin();
        }
        self.heap.work(work);
    }

    pub fn collect_for(&mut self, time: Duration) -> bool {
        /// Takes a few hundredths of a millisecond.
        const WORK: usize = 64 << 10;
        let start = Instant::now();
        if self.heap.is_resting() {
            if !self.heap.is_worth_it() {
                return true;
            }
            self.begin();
        }
        // Always some, so that a host with hardly any time gets there as well.
        loop {
            self.heap.work(WORK);
            if self.heap.is_resting() {
                return true;
            }
            if start.elapsed() >= time {
                return false;
            }
        }
    }

    /// Begins a round by marking all that the machine holds.
    fn begin(&mut self) {
        let lost = self.heap.lost.clone();
        let marker = self.heap.begin();
        marker.mark_all(&lost);
        let in_use = match self.frames.last() {
            Some(frame) => frame.base + frame.function.chunk.registers,
            None => 0,
        };
        let (used, unused) = self.stack.split_at_mut(in_use);
        marker.values(used);
        // These are left from calls that have ended. A later call could take them
        // for its own, and by then what they point at may be gone.
        unused.fill(Value::Unset);
        marker.mark_all(self.frames.iter().map(|frame| &frame.function));
        marker.values(&self.held);
        marker.mark_all([&self.error, &self.promise, &self.generator].into_iter().flatten());
        self.waits.trace(marker);
        self.terminal.trace(marker);
        self.timing.trace(marker);
        marker.mark_all(&self.thrown);
        self.files.trace(marker);
        self.host.trace(marker);
        marker.mark_all(self.session.iter());
        self.renewal.iter().for_each(|renewal| renewal.trace(marker));
        #[cfg(feature = "http")]
        self.serving.trace(marker);
        marker.mark_all(&self.programs.parts);
    }
}
