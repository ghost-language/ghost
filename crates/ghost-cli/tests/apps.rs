//! Apps and questions on a terminal of their own, with somebody who presses keys.

#![cfg(unix)]
// Only the system can make a terminal.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

unsafe extern "C" {
    fn posix_openpt(flags: c_int) -> c_int;
    fn grantpt(terminal: c_int) -> c_int;
    fn unlockpt(terminal: c_int) -> c_int;
    fn ptsname(terminal: c_int) -> *mut c_char;
}

const READ_AND_WRITE: c_int = 2;

/// Both ends of a new terminal: the one of whoever sits there, and that of the program.
fn terminal() -> (File, File) {
    // SAFETY: each call gets what the one before has made, and the name is copied before
    // anything else can ask for one, because `Session::new` holds `NAMES`.
    unsafe {
        let ours = posix_openpt(READ_AND_WRITE);
        assert!(ours >= 0, "the system has no terminal to give");
        assert_eq!((grantpt(ours), unlockpt(ours)), (0, 0));
        let name = CStr::from_ptr(ptsname(ours)).to_str().unwrap().to_owned();
        (File::from_raw_fd(ours), OpenOptions::new().read(true).write(true).open(name).unwrap())
    }
}

static NAMES: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Session {
    keys: File,
    program: Child,
    written: Receiver<Vec<u8>>,
    seen: String,
    file: Option<PathBuf>,
}

impl Session {
    fn new(name: &str, program: &str) -> Session {
        let file = std::env::temp_dir().join(format!("ghost-{}-{name}.gs", std::process::id()));
        std::fs::write(&file, program).unwrap();
        let mut session = Session::open(&file);
        session.file = Some(file);
        session
    }

    /// Runs a program that is there already.
    fn open(file: &Path) -> Session {
        let (ours, theirs) = {
            let _names = NAMES.lock();
            terminal()
        };
        let end = || theirs.try_clone().unwrap();
        let program = Command::new(env!("CARGO_BIN_EXE_ghost"))
            .arg(file)
            .current_dir(file.parent().unwrap())
            .env_clear()
            .env("TERM", "xterm-256color")
            .stdin(end())
            .stdout(end())
            .stderr(end())
            .spawn()
            .unwrap();
        let (out, written) = channel();
        let mut screen = ours.try_clone().unwrap();
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            // Once the program has gone, some systems say so with an error.
            while let Ok(count @ 1..) = screen.read(&mut bytes) {
                if out.send(bytes[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Session { keys: ours, program, written, seen: String::new(), file: None }
    }

    /// Waits until the program has written something, and forgets all that came before it.
    fn sees(&mut self, text: &str) -> String {
        loop {
            if let Some(at) = self.seen.find(text) {
                let rest = self.seen.split_off(at + text.len());
                return std::mem::replace(&mut self.seen, rest);
            }
            match self.written.recv_timeout(Duration::from_secs(20)) {
                Ok(bytes) => self.seen.push_str(&String::from_utf8_lossy(&bytes)),
                Err(_) => panic!("never saw {text:?}, but {:?}", self.seen),
            }
        }
    }

    fn press(&mut self, keys: &str) {
        self.keys.write_all(keys.as_bytes()).unwrap();
    }

    /// Waits for the end, and answers the status.
    fn ends(&mut self) -> Option<i32> {
        self.program.wait().unwrap().code()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
        if let Some(file) = &self.file {
            let _ = std::fs::remove_file(file);
        }
    }
}

const COUNTER: &str = r#"
import { App, run } from "ghost:terminal";
class Counter extends App {
    count = 0;
    key(key) {
        switch (key) {
            case "up" { this.count += 1; console.log("printed", this.count); }
            case "x" { this.nothing(); }
            default { this.quit(this.count); }
        }
    }
    view() { return `count ${this.count}`; }
}
console.log("answer", await run(new Counter()));
"#;

const SHOW_CURSOR: &str = "\x1b[?25h";
const HIDE_CURSOR: &str = "\x1b[?25l";

#[test]
fn an_app_is_drawn_and_hears_keys() {
    let mut session = Session::new("counter", COUNTER);
    session.sees(HIDE_CURSOR);
    session.sees("count 0");
    session.press("\x1b[A");
    session.sees("printed 1");
    session.sees("count 1");
    session.press("q");
    session.sees(SHOW_CURSOR);
    session.sees("answer 1");
    assert_eq!(session.ends(), Some(0));
}

#[test]
fn a_failure_gives_the_terminal_back_first() {
    let mut session = Session::new("failing", COUNTER);
    session.sees("count 0");
    session.press("x");
    let before = session.sees(SHOW_CURSOR);
    assert!(!before.contains("nothing"), "{before:?}");
    session.sees("nothing");
    assert_eq!(session.ends(), Some(1));
}

#[test]
fn ctrl_c_ends_the_program() {
    let mut session = Session::new("ended", COUNTER);
    session.sees("count 0");
    session.press("\x03");
    let rest = session.sees(SHOW_CURSOR);
    assert!(!rest.contains("answer"), "{rest:?}");
    assert_eq!(session.ends(), Some(130));
}

#[test]
fn questions_get_what_was_typed_ahead() {
    let mut session = Session::new(
        "questions",
        r#"
import { ask, choose, confirm } from "ghost:terminal";
const name = await ask("Who?");
const many = await choose("Which?", ["a", "b", "c"], { many: true });
console.log("got", name, many, await confirm("Sure?"));
"#,
    );
    session.sees("Who?");
    session.press("Bo\r \x1b[B \rn");
    session.sees("got Bo [\"a\", \"b\"] false");
    assert_eq!(session.ends(), Some(0));
}

#[test]
fn a_loop_shows_how_far_it_has_got() {
    let mut session = Session::new(
        "progress",
        r#"
import { progress } from "ghost:terminal";
let sum = 0;
for (let number in progress([1, 2], "Adding")) { sum += number; console.log("at", number); }
console.log("sum", sum);
"#,
    );
    let shown = session.sees("sum 3");
    let places = ["Adding", "0%", "at 1", "at 2", "100%"].map(|text| shown.find(text));
    assert!(places.is_sorted() && places[0].is_some(), "{places:?} in {shown:?}");
    // Nothing is left to be put right if the program is ended in between.
    assert!(!shown.contains(HIDE_CURSOR));
    assert_eq!(session.ends(), Some(0));
}

/// What moves is drawn again, though nothing else happens in the program.
#[test]
fn an_app_moves_by_itself() {
    let program = r#"
import { App, Motion, run, Spinner } from "ghost:terminal";
class Moving extends App {
    spinner = new Spinner({ frames: ["one", "two", "three"], time: 30 });
    motion = new Motion(0, { time: 100, ease: "spring" });
    start() { this.motion.to(7); }
    key(key) { this.quit(); }
    view() { return `${this.spinner.view()} ${if (this.motion.isMoving) { "goes"; } else { this.motion.value; }}`; }
}
await run(new Moving());
"#;
    let mut session = Session::new("moving", program);
    for text in ["one", "goes", "two", "three", "one", "7"] {
        session.sees(text);
    }
    session.press("q");
    session.sees(SHOW_CURSOR);
    assert_eq!(session.ends(), Some(0));
}

/// The programs of `examples/terminal/NAME`.
fn examples(name: &str) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/terminal").join(name);
    let files = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path());
    let mut files: Vec<_> = files.filter(|file| file.extension() == Some("gs".as_ref())).collect();
    files.sort();
    files
}

#[test]
fn examples_that_draw_do() {
    for file in examples("drawing") {
        let ran = Command::new(env!("CARGO_BIN_EXE_ghost")).arg(&file).output().unwrap();
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success() && !ran.stdout.is_empty(), "{}: {said}", file.display());
    }
}

/// Each begins, draws itself and ends when it is told to.
#[test]
fn examples_that_are_apps_run() {
    for files in examples("apps").chunks(8) {
        let begun = files.iter().map(|file| (file, Session::open(file)));
        for (file, mut session) in begun.collect::<Vec<_>>() {
            if file.ends_with("pipe.gs") {
                session.press("hello\n");
            }
            session.sees(HIDE_CURSOR);
            session.sees("\x1b[?2026l");
            // Some are over by themselves by now, and macOS takes no keys for a terminal that
            // nobody has any more. How they ended is looked at either way.
            let _ = session.keys.write_all(b"\x03");
            let status = session.ends();
            while let Ok(bytes) = session.written.recv_timeout(Duration::from_millis(500)) {
                session.seen.push_str(&String::from_utf8_lossy(&bytes));
            }
            let is_right = matches!(status, Some(0 | 130));
            assert!(is_right, "{}: {status:?} {}", file.display(), session.seen);
        }
    }
}

const LOOK: &str = r#"
import { App, run } from "ghost:terminal";
import "ghost:terminal";
class Look extends App {
    said = [];
    key(key) {
        switch (key) {
            case "t" { this.window({ title: "Second", progress: 0.25, color: null }); }
            case "f" { this.window({ fullScreen: true }); }
            case "q" { this.quit(); }
            default { this.said.push(key); }
        }
    }
    release(key) { this.said.push(`-${key}`); }
    focused(isFocused) { this.said.push(if (isFocused) { "in"; } else { "out"; }); }
    view() { return `${terminal.isDark} ${this.said.join(" ")}.`; }
}
await run(new Look(), { title: "First", background: 17, color: 9, releases: true });
"#;

/// What an app does to the terminal itself is undone at its end.
#[test]
fn an_app_changes_the_terminal_for_a_while() {
    let mut session = Session::new("look", LOOK);
    let begun = session.sees("true .");
    for text in ["\x1b]2;First", "\x1b]11;#00005f", "\x1b]10;", "\x1b[>7u"] {
        assert!(begun.contains(text), "{text:?} is not in {begun:?}");
    }
    session.press("\x1b[97;1:1u\x1b[97;1:3u\x1b[O\x1b[I");
    session.sees("a -a out in.");
    // The terminal says late that it is light.
    session.press("\x1b]11;rgb:ffff/ffff/ffff\x07");
    session.sees("false a -a out in.");
    session.press("t");
    let changed = session.sees("\x1b]9;4;1;25");
    assert!(changed.contains("\x1b]2;Second") && changed.contains("\x1b]110"), "{changed:?}");
    session.press("f");
    session.sees("\x1b[?1049h");
    session.press("q");
    let end = session.sees(SHOW_CURSOR);
    assert_eq!(session.ends(), Some(0));
    for text in ["\x1b[?1049l", "\x1b]111", "\x1b]9;4;0", "\x1b[<u"] {
        assert!(end.contains(text), "{text:?} is not in {end:?}");
    }
}

const LENDS: &str = r#"
import { run as start } from "ghost:process";
import { App, run } from "ghost:terminal";
class Lends extends App {
    said = "nothing";
    async key(key) {
        if (key == "q") { this.quit(this.said); return; }
        if (key != "e") { this.said = key; return; }
        const other = await start("sh", ["-c", "echo name?; read name; echo is $name; exit 4"], { terminal: true });
        this.said = `code ${other.code}`;
    }
    view() { return `said ${this.said}.`; }
}
console.log(await run(new Lends()), "at last");
"#;

/// Another program can have the terminal of an app, which goes on where it was.
#[test]
fn an_app_lends_its_terminal() {
    let mut session = Session::new("lends", LENDS);
    session.sees("said nothing.");
    session.press("e");
    let before = session.sees("name?");
    assert!(before.contains(SHOW_CURSOR), "{before:?}");
    session.press("Ada\n");
    session.sees("is Ada");
    session.sees("said ");
    session.sees("code 4.");
    session.press("w");
    session.sees("w.");
    session.press("q");
    session.sees("w at last");
    assert_eq!(session.ends(), Some(0));
}
