//! Ctrl-C while a program serves requests: the first one asks the server to
//! finish, and another ends the process as it always would.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the next Ctrl-C is for the server.
static LISTENING: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether Ctrl-C was pressed since the server started. From the first time this
/// is asked, that no longer ends the process at once.
pub fn is_asked() -> bool {
    if ASKED.swap(false, Ordering::Relaxed) {
        return true;
    }
    if !LISTENING.swap(true, Ordering::Relaxed) {
        system::listen();
    }
    false
}

#[cfg(unix)]
mod system {
    use super::{ASKED, LISTENING, Ordering};
    use std::ffi::c_int;

    const SIGINT: c_int = 2;
    /// The handler that ends the process.
    const DEFAULT: usize = 0;

    unsafe extern "C" {
        /// The one of the C library, which every Rust program on Unix has.
        fn signal(number: c_int, handler: usize) -> usize;
    }

    pub fn listen() {
        let handler: extern "C" fn(c_int) = asked;
        // SAFETY: the handler only does what is allowed in one, which is to use
        // atomic variables and to call `signal`.
        unsafe { signal(SIGINT, handler as usize) };
    }

    extern "C" fn asked(_: c_int) {
        ASKED.store(true, Ordering::Relaxed);
        LISTENING.store(false, Ordering::Relaxed);
        // SAFETY: it may be called from a handler.
        unsafe { signal(SIGINT, DEFAULT) };
    }
}

#[cfg(windows)]
mod system {
    use super::{ASKED, LISTENING, Ordering};

    /// The event of Ctrl-C itself, and not of a window that is closed.
    const CTRL_C: u32 = 0;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    pub fn listen() {
        // SAFETY: the handler runs on a thread of its own and only uses atomic
        // variables. Adding it again changes nothing, as it asks who listens.
        unsafe { SetConsoleCtrlHandler(Some(asked), 1) };
    }

    /// Answers whether the event has been dealt with.
    unsafe extern "system" fn asked(event: u32) -> i32 {
        let is_ours = event == CTRL_C && LISTENING.swap(false, Ordering::Relaxed);
        if is_ours {
            ASKED.store(true, Ordering::Relaxed);
        }
        is_ours.into()
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    pub fn listen() {}
}
