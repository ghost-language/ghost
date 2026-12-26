//! A part of the terminal that changes while a program runs.
//!
//! What is shown is compared with what was, and only lines that differ are written. All of
//! it goes out at once, so nobody sees a picture that is half done.

use crate::color::{Color, Palette};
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

/// Tells whether the window of the terminal has the keyboard.
const FOCUS_ON: &str = "\x1b[?1004h";
const FOCUS_OFF: &str = "\x1b[?1004l";
/// Tells keys apart that are the same otherwise, and when they are let go.
const KEYS_ON: &str = "\x1b[>7u";
const KEYS_OFF: &str = "\x1b[<u";

/// How much of the terminal a program takes, and what it does with the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Manner {
    /// All of it, and not only some lines below what is there.
    pub is_full: bool,
    pub has_mouse: bool,
    /// Whether it wants to know when keys are let go.
    pub has_releases: bool,
    /// What the window is called.
    pub title: Option<String>,
    /// The colours of the terminal itself: of its letters, and behind them.
    pub colors: [Option<Color>; 2],
    /// How far something has got, which some terminals show at the window: a state that has a
    /// number, and how much of a hundred.
    pub progress: Option<(u8, u8)>,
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
    /// Where the cursor is shown, if it is, and which.
    cursor: Option<(usize, usize, u8)>,
}

impl Screen {
    /// Takes over the terminal. What has to be written for it is put in `out`.
    pub fn new(manner: Manner, palette: Palette, out: &mut String) -> Screen {
        let (size, lines) = ((0, 0), Vec::new());
        let screen = Screen { manner, palette, size, lines, row: 0, cursor: None };
        screen.enter(out);
        screen
    }

    fn enter(&self, out: &mut String) {
        if self.manner.is_full {
            out.push_str(OTHER_SCREEN);
        }
        if !self.manner.is_passive {
            out.push_str(HIDE_CURSOR);
            out.push_str(PASTE_ON);
            out.push_str(FOCUS_ON);
        }
        self.tell(&Manner::default(), out);
    }

    /// Writes what is different from another manner, but for how much of the terminal it takes.
    fn tell(&self, before: &Manner, out: &mut String) {
        let now = &self.manner;
        if now.has_mouse != before.has_mouse {
            out.push_str(if now.has_mouse { MOUSE_ON } else { MOUSE_OFF });
        }
        if now.has_releases != before.has_releases {
            out.push_str(if now.has_releases { KEYS_ON } else { KEYS_OFF });
        }
        if now.title != before.title {
            // The terminal remembers the one it had.
            if before.title.is_none() {
                out.push_str("\x1b[22;2t");
            }
            match &now.title {
                Some(title) => {
                    let title: String = title.chars().filter(|c| !c.is_control()).collect();
                    let _ = write!(out, "\x1b]2;{title}\x07");
                }
                None => out.push_str("\x1b[23;2t"),
            }
        }
        for (index, (now, before)) in now.colors.iter().zip(before.colors).enumerate() {
            if *now != before {
                let _ = match now {
                    Some(color) => {
                        let (red, green, blue) = color.parts();
                        write!(out, "\x1b]{};#{red:02x}{green:02x}{blue:02x}\x07", 10 + index)
                    }
                    None => write!(out, "\x1b]{}\x07", 110 + index),
                };
            }
        }
        if now.progress != before.progress {
            let (state, share) = now.progress.unwrap_or((0, 0));
            let _ = write!(out, "\x1b]9;4;{state};{share}\x07");
        }
    }

    /// Goes on in another manner. All of it is shown anew if it moves to another screen.
    pub fn change(&mut self, manner: Manner, out: &mut String) {
        let before = std::mem::replace(&mut self.manner, manner);
        if before.is_full != self.manner.is_full {
            if self.manner.is_full {
                // What it had shown does not stay behind.
                self.go_to(0, out);
                out.push_str("\x1b[J");
                out.push_str(OTHER_SCREEN);
            } else {
                out.push_str(OWN_SCREEN);
            }
            self.forget(out);
        }
        self.tell(&before, out);
    }

    pub fn manner(&self) -> &Manner {
        &self.manner
    }

    /// Whatever was shown is not there any more.
    fn forget(&mut self, out: &mut String) {
        if self.cursor.is_some() {
            out.push_str(HIDE_CURSOR);
        }
        (self.size, self.row, self.cursor) = ((0, 0), 0, None);
        self.lines.clear();
    }

    /// Takes the terminal again after `leave`.
    pub fn return_to(&mut self, out: &mut String) {
        self.forget(out);
        self.enter(out);
    }

    /// Shows other lines. What there is no room for is left out.
    pub fn show(&mut self, mut lines: Vec<Line>, size: (usize, usize), out: &mut String) {
        let (width, height) = size;
        lines.truncate(height.max(1));
        let mut cursor = None;
        for (row, line) in lines.iter_mut().enumerate() {
            styled::truncate(line, width);
            let mut column = 0;
            for glyph in line.iter_mut() {
                if glyph.style.cursor > 0 {
                    cursor = cursor.or(Some((row, column, glyph.style.cursor)));
                    glyph.style.cursor = 0;
                }
                column += usize::from(glyph.width);
            }
            styled::trim_end(line);
        }
        let is_new = self.size != size;
        if !is_new && lines == self.lines && cursor == self.cursor {
            return;
        }
        out.push_str(HOLD);
        if self.cursor.is_some() {
            out.push_str(HIDE_CURSOR);
        }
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
        if let Some((row, column, shape)) = cursor {
            self.go_to(row, out);
            if column > 0 {
                let _ = write!(out, "\x1b[{column}C");
            }
            if self.cursor.map_or(1, |(_, _, shape)| shape) != shape {
                let _ = write!(out, "\x1b[{} q", shape - 1);
            }
            out.push_str(SHOW_CURSOR);
        }
        // How it looks stays as it was told while it is hidden.
        let shape = self.cursor.map_or(1, |(_, _, shape)| shape);
        if cursor.is_none() && shape != 1 {
            out.push_str("\x1b[0 q");
        }
        self.cursor = cursor;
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
        let (mut lines, size) = (std::mem::take(&mut self.lines), self.size);
        if let Some((row, column, shape)) = self.cursor {
            // It goes where it was, which the lines have to say again.
            let missing = (column + 1).saturating_sub(styled::width(&lines[row]));
            lines[row].extend(styled::blank(missing, Default::default()));
            let mut at = 0;
            for glyph in &mut lines[row] {
                if at == column && glyph.width > 0 {
                    glyph.style.cursor = shape;
                }
                at += usize::from(glyph.width);
            }
        }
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
    pub fn leave(&mut self, stays: bool, out: &mut String) {
        let quiet = Manner { is_full: self.manner.is_full, ..Manner::default() };
        let is_passive = self.manner.is_passive;
        let manner = std::mem::replace(&mut self.manner, quiet);
        self.tell(&manner, out);
        self.manner = manner;
        if !is_passive {
            out.push_str(FOCUS_OFF);
            out.push_str(PASTE_OFF);
        }
        if self.cursor.is_some_and(|(_, _, shape)| shape != 1) {
            out.push_str("\x1b[0 q");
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

    /// All that `change` says is undone by `leave`, and nothing is said twice.
    #[test]
    fn what_a_terminal_was_told_is_taken_back() {
        let mut screen = Screen::new(Manner::default(), Palette::Full, &mut String::new());
        let manner = Manner {
            has_mouse: true,
            title: Some("A\x07\x1bB".into()),
            colors: [None, Some(Color::Mixed(1, 2, 3))],
            progress: Some((1, 50)),
            ..Manner::default()
        };
        let mut out = String::new();
        screen.change(manner.clone(), &mut out);
        assert!(out.contains("\x1b]2;AB\x07") && out.contains("\x1b]11;#010203\x07"), "{out:?}");
        let mut again = String::new();
        screen.change(manner, &mut again);
        assert_eq!(again, "");
        let mut out = String::new();
        screen.leave(true, &mut out);
        for end in [MOUSE_OFF, "\x1b[23;2t", "\x1b]111\x07", "\x1b]9;4;0;0\x07"] {
            assert!(out.contains(end), "{end:?} is not in {out:?}");
        }
    }

    #[test]
    fn the_cursor_is_where_a_letter_has_it() {
        let mut screen = Screen::new(Manner::default(), Palette::Full, &mut String::new());
        let mut lines = styled::read("ab\ncd");
        lines[0][1].style.cursor = 6;
        let mut out = String::new();
        screen.show(lines, (8, 5), &mut out);
        assert!(out.contains(SHOW_CURSOR) && out.contains("\x1b[5 q"), "{out:?}");
        let mut out = String::new();
        screen.show(styled::read("ab\ncd"), (8, 5), &mut out);
        assert!(out.contains(HIDE_CURSOR), "{out:?}");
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
