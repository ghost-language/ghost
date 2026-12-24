//! What the line editor needs of the terminal: every key as it is pressed.
//!
//! The console of Windows edits lines and remembers them by itself, so there is
//! nothing for the editor to do there.
#![allow(unsafe_code)]

pub use system::Raw;

#[cfg(unix)]
mod system {
    use std::ffi::c_int;

    /// How the terminal is set. Every system lays this out in its own way, and
    /// only its own functions look inside, so all that matters here is that it is
    /// big enough. The largest there is has 72 bytes.
    #[derive(Clone, Copy)]
    #[repr(C, align(16))]
    struct Settings([u8; 256]);

    unsafe extern "C" {
        // These are in the C library, which every Rust program on Unix has.
        fn tcgetattr(file: c_int, settings: *mut Settings) -> c_int;
        fn tcsetattr(file: c_int, when: c_int, settings: *const Settings) -> c_int;
        fn cfmakeraw(settings: *mut Settings);
    }

    const INPUT: c_int = 0;
    /// Once what was written has been shown.
    const TCSADRAIN: c_int = 1;
    /// While there is one, the terminal hands over each key and shows nothing by
    /// itself.
    pub struct Raw(Settings);

    impl Raw {
        /// Answers `None` if the input is not a terminal that can do this.
        pub fn new() -> Option<Raw> {
            let mut before = Settings([0; 256]);
            // SAFETY: there is room for the settings of any system.
            if unsafe { tcgetattr(INPUT, &raw mut before) } != 0 {
                return None;
            }
            let mut raw = before;
            // SAFETY: as above, and they have just been filled in.
            let changed = unsafe {
                cfmakeraw(&raw mut raw);
                tcsetattr(INPUT, TCSADRAIN, &raw const raw)
            };
            (changed == 0).then_some(Raw(before))
        }
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            // SAFETY: these came from `tcgetattr`.
            unsafe { tcsetattr(INPUT, TCSADRAIN, &raw const self.0) };
        }
    }
}

#[cfg(not(unix))]
mod system {
    pub struct Raw;

    impl Raw {
        pub fn new() -> Option<Raw> {
            None
        }
    }
}
