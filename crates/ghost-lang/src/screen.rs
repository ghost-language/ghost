//! A part of the terminal that changes while a program runs.
//!
//! What is shown is compared with what was, and only lines that differ are written. All of
//! it goes out at once, so nobody sees a picture that is half done.

use crate::color::Palette;
use crate::styled::{self, Line};
use std::fmt::Write;

/// Asks a terminal to show nothing until it has everything, and then to go on.
const HOLD: &str = "\x1b[?2026h";
const SHOW: &str = "\x1b[?2026l";

const HIDE_CURSOR: &str = "\x1b[?25l";
const SHOW_CURSOR: &str = "\x1b[?25h";
/// A second screen, which leaves the first one as it was.
const OTHER_SCREEN: &str = "\x1b[?1049h\x1b[H\x1b[2J";
const OWN_SCREEN: &str = "\x1b[?1049l";
const PASTE_ON: &str = "\x1b[?2004h";
const PASTE_OFF: &str = "\x1b[?2004l";
/// Buttons, moves and the wheel, told in a way that has no limits.
const MOUSE_ON: &str = "\x1b[?1003h\x1b[?1006h";
const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1003l";

/// How much of the terminal a program takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Manner {
    /// All of it, and not only some lines below what is there.
    pub is_full: bool,
    pub has_mouse: bool,
    /// It only shows something, so the terminal has to be right if it ends at any time.
    pub is_passive: bool,
}

/// What is shown now.
pub(crate) struct Screen {
    manner: Manner,
    palette: Palette,
    size: (usize, usize),
    lines: Vec<Line>,
    /// Which line the cursor is in.
    row: usize,
}

impl Screen {
    /// Takes over the terminal. What has to be written for it is put in `out`.
    pub fn new(manner: Manner, palette: Palette, out: &mut String) -> Screen {
        if manner.is_full {
            out.push_str(OTHER_SCREEN);
        }
        if !manner.is_passive {
            out.push_str(HIDE_CURSOR);
            out.push_str(PASTE_ON);
        }
        if manner.has_mouse {
            out.push_str(MOUSE_ON);
        }
        Screen { manner, palette, size: (0, 0), lines: Vec::new(), row: 0 }
    }

    /// Shows other lines. What there is no room for is left out.
    pub fn show(&mut self, mut lines: Vec<Line>, size: (usize, usize), out: &mut String) {
        let (width, height) = size;
        lines.truncate(height.max(1));
        for line in &mut lines {
            styled::truncate(line, width);
            styled::trim_end(line);
        }
        let is_new = self.size != size;
        if !is_new && lines == self.lines {
            return;
        }
        out.push_str(HOLD);
        if is_new {
            self.clear(width, out);
            self.size = size;
        }
        for (row, line) in lines.iter().enumerate() {
            if self.lines.get(row) == Some(line) {
                continue;
            }
            self.go_to(row, out);
            out.push_str(&styled::write(std::slice::from_ref(line), self.palette));
            // A full line leaves the cursor on its last letter, which this would take away.
            if styled::width(line) < width {
                out.push_str("\x1b[K");
            }
        }
        if lines.len() < self.lines.len() {
            self.go_to(lines.len(), out);
            out.push_str("\x1b[J");
            self.go_to(lines.len().saturating_sub(1), out);
        }
        self.lines = lines;
        out.push_str(SHOW);
    }

    /// Takes everything away, because the terminal has another size than it had.
    fn clear(&mut self, width: usize, out: &mut String) {
        if self.manner.is_full {
            out.push_str("\x1b[H\x1b[2J");
        } else {
            // A terminal that gets narrower breaks the lines that no longer fit.
            let above = self.lines.iter().take(self.row);
            let rows = above.map(|line| styled::width(line).div_ceil(width.max(1)).max(1)).sum();
            up(rows, out);
            out.push_str("\r\x1b[J");
        }
        self.lines.clear();
        self.row = 0;
    }

    /// Goes to the beginning of a line, which may be the first below all there are.
    fn go_to(&mut self, row: usize, out: &mut String) {
        up(self.row.saturating_sub(row), out);
        // This makes room at the end of the terminal, which going down does not.
        (self.row..row).for_each(|_| out.push('\n'));
        out.push('\r');
        self.row = row;
    }

    /// Puts something above, which stays there. Only some lines of a terminal have an above.
    pub fn print(&mut self, text: &str, out: &mut String) {
        if self.manner.is_full {
            return;
        }
        let (lines, size) = (std::mem::take(&mut self.lines), self.size);
        out.push_str(HOLD);
        self.go_to(0, out);
        out.push_str("\x1b[J");
        for line in text.lines() {
            let _ = write!(out, "{line}\r\n");
        }
        self.show(lines, size, out);
        out.push_str(SHOW);
    }

    /// Gives the terminal back. The last lines stay where they are, unless they were on a
    /// screen of their own or are not wanted.
    pub fn leave(mut self, stays: bool, out: &mut String) {
        if self.manner.has_mouse {
            out.push_str(MOUSE_OFF);
        }
        if !self.manner.is_passive {
            out.push_str(PASTE_OFF);
        }
        if self.manner.is_full {
            out.push_str(OWN_SCREEN);
        } else if stays && !self.lines.is_empty() {
            let last = self.lines.len() - 1;
            self.go_to(last, out);
            out.push_str("\r\n");
        } else {
            self.go_to(0, out);
            out.push_str("\x1b[J");
        }
        if !self.manner.is_passive {
            out.push_str(SHOW_CURSOR);
        }
    }
}

fn up(count: usize, out: &mut String) {
    if count > 0 {
        let _ = write!(out, "\x1b[{count}A");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal that does what it is told.
    struct Terminal {
        width: usize,
        height: usize,
        rows: Vec<Vec<char>>,
        row: usize,
        column: usize,
        above: Vec<String>,
    }

    impl Terminal {
        fn new(width: usize, height: usize) -> Terminal {
            let rows = vec![vec![' '; width]; height];
            Terminal { width, height, rows, row: 0, column: 0, above: Vec::new() }
        }

        fn write(&mut self, text: &str) {
            let mut rest = text.chars();
            while let Some(character) = rest.next() {
                match character {
                    '\r' => self.column = 0,
                    '\n' if self.row + 1 == self.height => {
                        let first = self.rows.remove(0);
                        self.above.push(first.iter().collect::<String>().trim_end().into());
                        self.rows.push(vec![' '; self.width]);
                    }
                    '\n' => self.row += 1,
                    '\x1b' => {
                        assert_eq!(rest.next(), Some('['));
                        let mut number = String::new();
                        let kind = loop {
                            let next = rest.next().unwrap();
                            if next.is_ascii_alphabetic() {
                                break next;
                            }
                            number.push(next);
                        };
                        match kind {
                            'A' => self.row -= number.parse::<usize>().unwrap(),
                            'K' => self.rows[self.row][self.column..].fill(' '),
                            'J' => {
                                self.rows[self.row][self.column..].fill(' ');
                                self.rows[self.row + 1..].iter_mut().for_each(|row| row.fill(' '));
                            }
                            'h' | 'l' | 'm' => {}
                            _ => panic!("`{kind}` is not known"),
                        }
                    }
                    _ => {
                        self.rows[self.row][self.column] = character;
                        self.column = (self.column + 1).min(self.width - 1);
                    }
                }
            }
        }

        fn seen(&self) -> String {
            let rows = self.rows.iter().map(|row| row.iter().collect::<String>());
            rows.map(|row| row.trim_end().to_owned()).collect::<Vec<_>>().join("/")
        }
    }

    fn show(screen: &mut Screen, terminal: &mut Terminal, text: &str) -> String {
        let mut out = String::new();
        let size = (terminal.width, terminal.height);
        screen.show(styled::read(text), size, &mut out);
        terminal.write(&out);
        out
    }

    #[test]
    fn only_what_changed_is_written() {
        let mut terminal = Terminal::new(8, 5);
        terminal.write("$ run\r\n");
        let mut out = String::new();
        let mut screen = Screen::new(Manner::default(), Palette::Full, &mut out);
        terminal.write(&out);
        show(&mut screen, &mut terminal, "one\ntwo\nthree");
        assert_eq!(terminal.seen(), "$ run/one/two/three/");
        let out = show(&mut screen, &mut terminal, "one\n2\nthree");
        assert_eq!(terminal.seen(), "$ run/one/2/three/");
        assert!(!out.contains("one") && !out.contains("three"), "{out:?}");
        assert_eq!(show(&mut screen, &mut terminal, "one\n2\nthree"), "");
        // Fewer lines, more than fit below, and one that is just as wide as there is room.
        show(&mut screen, &mut terminal, "one");
        assert_eq!(terminal.seen(), "$ run/one///");
        show(&mut screen, &mut terminal, "12345678\nb\nc\nd\ne\nf");
        assert_eq!(terminal.seen(), "12345678/b/c/d/e");
        assert_eq!(terminal.above, ["$ run"]);
        show(&mut screen, &mut terminal, "a line that is too long\nb");
        assert_eq!(terminal.seen(), "a line …/b///");

        let mut out = String::new();
        screen.print("said\nmore", &mut out);
        terminal.write(&out);
        assert_eq!(terminal.seen(), "said/more/a line …/b/");
        let mut out = String::new();
        screen.leave(true, &mut out);
        terminal.write(&out);
        terminal.write("$");
        assert_eq!(terminal.seen(), "said/more/a line …/b/$");
    }

    #[test]
    fn it_can_go_without_a_trace() {
        let mut terminal = Terminal::new(8, 4);
        terminal.write("$ run\r\n");
        let mut out = String::new();
        let mut screen = Screen::new(Manner::default(), Palette::Full, &mut out);
        show(&mut screen, &mut terminal, "one\ntwo");
        let mut out = String::new();
        screen.leave(false, &mut out);
        terminal.write(&out);
        terminal.write("$");
        assert_eq!(terminal.seen(), "$ run/$//");
    }

    #[test]
    fn a_terminal_that_gets_narrower_is_drawn_again() {
        let mut screen = Screen::new(Manner::default(), Palette::Full, &mut String::new());
        let mut out = String::new();
        screen.show(styled::read("12345678\nb\nc"), (8, 5), &mut out);
        let mut out = String::new();
        screen.show(styled::read("1234\nb"), (4, 5), &mut out);
        // The first line takes two rows by now.
        assert!(out.contains("\x1b[3A\r\x1b[J"), "{out:?}");
    }
}
