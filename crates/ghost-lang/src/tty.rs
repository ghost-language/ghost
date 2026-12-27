//! The terminal as a source of keys: every byte as it comes, and nothing shown by itself.
#![allow(unsafe_code)]

use std::time::Duration;

pub(crate) use system::{Raw, Reader, ask_to_end, not_interrupted, suspend};

/// What came of waiting for the keyboard.
pub(crate) enum Typed {
    Bytes(Vec<u8>),
    /// Nothing did in that time.
    Nothing,
    /// There is nobody at the other end any more.
    Over,
}

fn milliseconds(time: Duration) -> u32 {
    // Not for ever, which is what the largest number means on Windows.
    time.as_millis().min(60_000) as u32
}

#[cfg(unix)]
mod system {
    use super::{Duration, Typed, milliseconds};
    use std::ffi::{c_char, c_int, c_short, c_void};

    /// How the terminal is set. Every system lays this out in its own way, and only its own
    /// functions look inside, so all that matters here is that it is big enough. The
    /// largest there is has 72 bytes.
    #[derive(Clone, Copy)]
    #[repr(C, align(16))]
    struct Settings([u8; 256]);

    #[repr(C)]
    struct Poll {
        file: c_int,
        wanted: c_short,
        found: c_short,
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    type Count = std::ffi::c_ulong;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    type Count = std::ffi::c_uint;

    unsafe extern "C" {
        // These are in the C library, which every Rust program on Unix has.
        fn tcgetattr(file: c_int, settings: *mut Settings) -> c_int;
        fn tcsetattr(file: c_int, when: c_int, settings: *const Settings) -> c_int;
        fn cfmakeraw(settings: *mut Settings);
        fn poll(files: *mut Poll, count: Count, milliseconds: c_int) -> c_int;
        fn read(file: c_int, into: *mut c_void, size: usize) -> isize;
        fn ttyname_r(file: c_int, into: *mut c_char, size: usize) -> c_int;
        fn kill(process: c_int, signal: c_int) -> c_int;
        fn signal(number: c_int, handler: usize) -> usize;
    }

    /// Where keys come from: the input, or the terminal that the output goes to if something
    /// else is sent to the input.
    fn input() -> c_int {
        use std::io::IsTerminal;
        use std::os::fd::IntoRawFd;
        static INPUT: std::sync::OnceLock<c_int> = std::sync::OnceLock::new();
        *INPUT.get_or_init(|| {
            if std::io::stdin().is_terminal() {
                return 0;
            }
            let mut name = [0; 256];
            // SAFETY: there is room for as many bytes as this says.
            if unsafe { ttyname_r(1, name.as_mut_ptr(), name.len()) } != 0 {
                return 0;
            }
            let end = name.iter().position(|byte| *byte == 0).unwrap_or(0);
            let bytes: Vec<u8> = name[..end].iter().map(|byte| *byte as u8).collect();
            let path = String::from_utf8_lossy(&bytes).into_owned();
            std::fs::File::open(path).map_or(0, IntoRawFd::into_raw_fd)
        })
    }

    /// Once what was written has been shown.
    const TCSADRAIN: c_int = 1;
    const POLLIN: c_short = 1;

    /// While there is one, the terminal hands over each key and shows nothing by itself.
    pub struct Raw(Settings);

    impl Raw {
        /// Answers `None` if the input is not a terminal that can do this.
        pub fn new() -> Option<Raw> {
            let mut before = Settings([0; 256]);
            // SAFETY: there is room for the settings of any system.
            if unsafe { tcgetattr(input(), &raw mut before) } != 0 {
                return None;
            }
            let mut raw = before;
            // SAFETY: as above, and they have just been filled in.
            let changed = unsafe {
                cfmakeraw(&raw mut raw);
                tcsetattr(input(), TCSADRAIN, &raw const raw)
            };
            (changed == 0).then_some(Raw(before))
        }
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            // SAFETY: these came from `tcgetattr`.
            unsafe { tcsetattr(input(), TCSADRAIN, &raw const self.0) };
        }
    }

    /// Reads what has been typed, waiting for it up to some time.
    pub struct Reader;

    impl Reader {
        pub fn new() -> Reader {
            Reader
        }

        pub fn read(&mut self, time: Duration) -> Typed {
            let mut file = Poll { file: input(), wanted: POLLIN, found: 0 };
            // SAFETY: this is one file, and it is there for the whole call.
            let count = unsafe { poll(&raw mut file, 1, milliseconds(time) as c_int) };
            if count <= 0 {
                // Something else may have interrupted it, which is nothing as well.
                return Typed::Nothing;
            }
            let mut bytes = vec![0; 4096];
            // SAFETY: there is room for as many bytes as this says.
            let count = unsafe { read(input(), bytes.as_mut_ptr().cast(), bytes.len()) };
            match usize::try_from(count) {
                Ok(0) => Typed::Over,
                Ok(count) => {
                    bytes.truncate(count);
                    Typed::Bytes(bytes)
                }
                Err(_) if is_interrupted() => Typed::Nothing,
                Err(_) => Typed::Over,
            }
        }
    }

    /// Lets the shell go on, until somebody asks for this program again.
    pub fn suspend() {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        const SIGTSTP: c_int = 20;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        const SIGTSTP: c_int = 18;
        // SAFETY: this only sends a signal, to all that the shell has started with this program.
        unsafe { kill(0, SIGTSTP) };
        // Another thread may be the one that hears it, which takes a moment.
        std::thread::sleep(Duration::from_millis(20));
    }

    /// Asks another program to end. It answers false if that can't be done.
    pub fn ask_to_end(process: u32) -> bool {
        const SIGTERM: c_int = 15;
        // SAFETY: this only sends a signal, and never to a group, whose numbers are not positive.
        c_int::try_from(process).is_ok_and(|id| id > 0 && unsafe { kill(id, SIGTERM) } == 0)
    }

    /// Does something during which Ctrl-C is meant for somebody else.
    pub fn not_interrupted<T>(work: impl FnOnce() -> T) -> T {
        const SIGINT: c_int = 2;
        extern "C" fn nothing(_: c_int) {}
        // SAFETY: the function does nothing at all. A program that is started has the usual one
        // again, which it would not if the signal were ignored.
        let before = unsafe { signal(SIGINT, nothing as extern "C" fn(c_int) as usize) };
        let answer = work();
        // SAFETY: this is what was there, or -1, which is refused.
        unsafe { signal(SIGINT, before) };
        answer
    }

    fn is_interrupted() -> bool {
        std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
    }
}

#[cfg(windows)]
mod system {
    use super::{Duration, Typed, milliseconds};
    use std::os::windows::io::{AsRawHandle, RawHandle};

    /// An event of the console. Only those of keys are looked into.
    #[derive(Clone, Copy, Default)]
    #[repr(C)]
    struct Event {
        kind: u16,
        _room: u16,
        is_down: i32,
        repeats: u16,
        key: u16,
        scan: u16,
        letter: u16,
        others: u32,
    }

    const KEY: u16 = 1;
    /// What a letter arrives with that was put together with Alt and numbers.
    const ALT: u16 = 0x12;

    unsafe extern "system" {
        fn GetConsoleMode(console: RawHandle, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: RawHandle, mode: u32) -> i32;
        fn SetConsoleCtrlHandler(
            handler: unsafe extern "system" fn(u32) -> i32,
            is_added: i32,
        ) -> i32;
        fn WaitForSingleObject(object: RawHandle, milliseconds: u32) -> u32;
        fn ReadConsoleInputW(
            console: RawHandle,
            into: *mut Event,
            size: u32,
            count: *mut u32,
        ) -> i32;
    }

    /// Ctrl-C, whole lines, showing what is typed, and marking text with the mouse.
    const OFF: u32 = 0x1 | 0x2 | 0x4 | 0x40;
    /// Keys as other systems send them, and what lets the mouse be told about.
    const ON: u32 = 0x200 | 0x80;

    /// Where keys come from: the input, or the console if something else is sent to that.
    fn input() -> RawHandle {
        use std::io::IsTerminal;
        use std::os::windows::io::IntoRawHandle;
        static INPUT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *INPUT.get_or_init(|| {
            let own = std::io::stdin();
            if own.is_terminal() {
                return own.as_raw_handle() as usize;
            }
            let console = std::fs::File::options().read(true).write(true).open("CONIN$");
            console.map_or(own.as_raw_handle() as usize, |file| file.into_raw_handle() as usize)
        }) as RawHandle
    }

    /// There is no shell here that could go on.
    pub fn suspend() {}

    /// Windows has no way to ask.
    pub fn ask_to_end(_: u32) -> bool {
        false
    }

    /// Does something during which Ctrl-C is meant for somebody else.
    pub fn not_interrupted<T>(work: impl FnOnce() -> T) -> T {
        unsafe extern "system" fn nothing(_: u32) -> i32 {
            1
        }
        // SAFETY: the function says that it has seen to it, and does nothing.
        unsafe { SetConsoleCtrlHandler(nothing, 1) };
        let answer = work();
        // SAFETY: as above.
        unsafe { SetConsoleCtrlHandler(nothing, 0) };
        answer
    }

    /// While there is one, the terminal hands over each key and shows nothing by itself.
    pub struct Raw(u32);

    impl Raw {
        /// Answers `None` if the input is not a terminal that can do this.
        pub fn new() -> Option<Raw> {
            let mut mode = 0;
            // SAFETY: the handle is that of the input for as long as the program runs, and
            // both functions fail on one that is not a console.
            let changed = unsafe {
                GetConsoleMode(input(), &raw mut mode) != 0
                    && SetConsoleMode(input(), mode & !OFF | ON) != 0
            };
            changed.then_some(Raw(mode))
        }
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            // SAFETY: as above. What lets the mouse mark text again has to be said as well.
            unsafe { SetConsoleMode(input(), self.0 | 0x80) };
        }
    }

    /// Reads what has been typed, waiting for it up to some time.
    pub struct Reader {
        /// The first half of a character that has come without the other.
        half: Option<u16>,
    }

    impl Reader {
        pub fn new() -> Reader {
            Reader { half: None }
        }

        pub fn read(&mut self, time: Duration) -> Typed {
            // SAFETY: the handle is that of the input for as long as the program runs.
            match unsafe { WaitForSingleObject(input(), milliseconds(time)) } {
                0 => {}
                0x102 => return Typed::Nothing,
                _ => return Typed::Over,
            }
            let mut events = [Event::default(); 128];
            let mut count = 0;
            let size = events.len() as u32;
            // SAFETY: there is room for as many as this says, and there is one to read, so
            // it does not wait.
            let done =
                unsafe { ReadConsoleInputW(input(), events.as_mut_ptr(), size, &raw mut count) };
            if done == 0 {
                return Typed::Over;
            }
            let mut letters: Vec<u16> = self.half.take().into_iter().collect();
            for event in &events[..count as usize] {
                let is_typed = event.is_down != 0 || event.key == ALT;
                if event.kind == KEY && is_typed && event.letter != 0 {
                    let repeats = usize::from(event.repeats.max(1));
                    letters.extend(std::iter::repeat_n(event.letter, repeats));
                }
            }
            if letters.last().is_some_and(|last| (0xd800..0xdc00).contains(last)) {
                self.half = letters.pop();
            }
            if letters.is_empty() {
                return Typed::Nothing;
            }
            Typed::Bytes(String::from_utf16_lossy(&letters).into_bytes())
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    use super::{Duration, Typed};

    pub fn suspend() {}
    pub fn ask_to_end(_: u32) -> bool {
        false
    }
    pub fn not_interrupted<T>(work: impl FnOnce() -> T) -> T {
        work()
    }

    pub struct Raw;

    impl Raw {
        pub fn new() -> Option<Raw> {
            None
        }
    }

    pub struct Reader;

    impl Reader {
        pub fn new() -> Reader {
            Reader
        }

        pub fn read(&mut self, _: Duration) -> Typed {
            Typed::Over
        }
    }
}
