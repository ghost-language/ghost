//! Turns what [`make`](super::make) has planned into bytes, on a thread of its own.
//!
//! That is most of the work of making machine code, some milliseconds for a long function. A
//! game would stand still for them. So the program goes on in the interpreter and changes over
//! once the code is there.

use super::warm;
use cranelift_codegen::Context;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::isa::{OwnedTargetIsa, TargetIsa};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

/// Code that a unit is to have.
pub(super) struct Job {
    pub number: u32,
    pub context: Box<Context>,
}

/// What came of one.
pub(super) struct Done {
    pub number: u32,
    /// The bytes, and what the address of the first has to be a multiple of. Without them
    /// there can't be any code for it.
    pub code: Option<(Vec<u8>, u64)>,
    /// To be used again.
    pub context: Box<Context>,
}

/// The thread, which ends once this is gone.
pub(super) struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    /// Answers nothing if there can't be a thread, or if tests want everything in order.
    pub fn new(isa: OwnedTargetIsa) -> Option<Worker> {
        if warm() == 1 {
            return None;
        }
        let (jobs, wanted) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel();
        let work = move || {
            for job in wanted {
                if finished.send(compile(job, &*isa)).is_err() {
                    return;
                }
            }
        };
        thread::Builder::new().name("ghost machine code".into()).spawn(work).ok()?;
        Some(Worker { jobs, done })
    }

    /// Gives back what it can't take, because the thread has stopped.
    pub fn give(&self, job: Job) -> Result<(), Job> {
        self.jobs.send(job).map_err(|refused| refused.0)
    }

    /// Something that is finished, if anything is.
    pub fn take(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
}

pub(super) fn compile(mut job: Job, isa: &dyn TargetIsa) -> Done {
    let made = job.context.compile(isa, &mut ControlPlane::default());
    let code = match made {
        // It calls everything by its address, so there is nothing left to be filled in.
        Ok(made) if made.buffer.relocs().is_empty() => {
            let alignment = made.buffer.min_alignment.max(isa.function_alignment().minimum);
            Some((made.code_buffer().to_vec(), alignment.into()))
        }
        Ok(_) => {
            debug_assert!(false, "machine code has places to fill in");
            None
        }
        Err(problem) => {
            debug_assert!(false, "machine code could not be made: {problem:?}");
            None
        }
    };
    Done { number: job.number, code, context: job.context }
}
