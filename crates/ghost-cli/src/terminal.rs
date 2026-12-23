//! What the line editor needs of the terminal: every key as it is pressed, and
//! how wide a line can be.
//!
//! The console of Windows edits lines and remembers them by itself, so there is
//! nothing for the editor to do there.
#![allow(unsafe_code)]

pub use system::{Raw, width};

/// A stream of the process.
#[derive(Clone, Copy)]
pub enum Stream {
    Output,
    Errors,
}

/// The width of what does not say.
const WIDTH: usize = 80;

#[cfg(unix)]
mod system {
    use super::{Stream, WIDTH};
    use std::ffi::{c_int, c_ulong};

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
        fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
    }

    const INPUT: c_int = 0;
    /// Once what was written has been shown.
    const TCSADRAIN: c_int = 1;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const TIOCGWINSZ: c_ulong = 0x5413;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const TIOCGWINSZ: c_ulong = 0x4008_7468;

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

    /// How many characters fit beside each other.
    pub fn width(stream: Stream) -> usize {
        let file = match stream {
            Stream::Output => 1,
            Stream::Errors => 2,
        };
        // Rows and columns, and the same in pixels.
        let mut size = [0_u16; 4];
        // SAFETY: this request writes four numbers of this size.
        let answered = unsafe { ioctl(file, TIOCGWINSZ, size.as_mut_ptr()) } == 0;
        if answered && size[1] > 0 { size[1].into() } else { WIDTH }
    }
}

#[cfg(windows)]
mod system {
    use super::{Stream, WIDTH};
    use std::io;
    use std::os::windows::io::{AsRawHandle, RawHandle};

    /// What the console says of itself: pairs of columns and rows, the colours,
    /// and the edges of the window.
    #[derive(Default)]
    #[repr(C)]
    struct Console {
        size: [i16; 2],
        cursor: [i16; 2],
        colours: u16,
        /// Left, top, right and bottom.
        window: [i16; 4],
        largest: [i16; 2],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleScreenBufferInfo(console: RawHandle, info: *mut Console) -> i32;
    }

    pub struct Raw;

    impl Raw {
        pub fn new() -> Option<Raw> {
            None
        }
    }

    /// How many characters fit beside each other.
    pub fn width(stream: Stream) -> usize {
        let handle = match stream {
            Stream::Output => io::stdout().as_raw_handle(),
            Stream::Errors => io::stderr().as_raw_handle(),
        };
        let mut console = Console::default();
        // SAFETY: the handle belongs to the process, and there is room for what
        // this writes. It fails on what is not a console.
        let answered = unsafe { GetConsoleScreenBufferInfo(handle, &raw mut console) } != 0;
        let [left, _, right, _] = console.window;
        match usize::try_from(i32::from(right) - i32::from(left) + 1) {
            Ok(width) if answered && width > 1 => width,
            _ => WIDTH,
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    use super::{Stream, WIDTH};

    pub struct Raw;

    impl Raw {
        pub fn new() -> Option<Raw> {
            None
        }
    }

    pub fn width(_: Stream) -> usize {
        WIDTH
    }
}
