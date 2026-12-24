//! Reading a line that can be edited while it is typed.
//!
//! The keys are those most shells have. Up and down go through earlier lines
//! that begin with what has been typed, and Ctrl-R searches them. Pasted text is
//! taken as one piece, however many lines it has.

use crate::history::History;
use crate::terminal::Raw;
use ghost_lang::color;
use std::io::{self, BufRead, IsTerminal, Write};

/// What stands before every line but the first of a piece of text.
const MORE: &str = ".. ";

/// The width of a terminal that does not say.
const WIDTH: usize = 80;

/// What a terminal is asked to put around pasted text, and asked to stop.
const PASTE_ON: &str = "\x1b[?2004h";
const PASTE_OFF: &str = "\x1b[?2004l";

/// Asks for a line. `None` means that there are no more.
pub fn read(prompt: &str, history: &History) -> io::Result<Option<String>> {
    let (mut keys, mut out) = (io::stdin().lock(), io::stdout());
    // Without a terminal on both sides there is nobody to edit anything.
    let can_edit = keys.is_terminal()
        && out.is_terminal()
        && std::env::var_os("TERM").is_none_or(|term| term != "dumb");
    if let Some(_raw) = can_edit.then(Raw::new).flatten() {
        write!(out, "{PASTE_ON}")?;
        let line = edit(prompt, history, &mut keys, &mut out, || {
            color::width(&io::stdout()).unwrap_or(WIDTH)
        });
        write!(out, "{PASTE_OFF}\r\n")?;
        out.flush()?;
        return line;
    }
    write!(out, "{prompt}")?;
    out.flush()?;
    let mut line = Vec::new();
    if keys.read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    let line = String::from_utf8_lossy(&line);
    Ok(Some(line.trim_end_matches(['\n', '\r']).to_owned()))
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    Text(String),
    Enter,
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    Up,
    Down,
    Backspace,
    Delete,
    DeleteWord,
    DeleteToStart,
    DeleteToEnd,
    Clear,
    Search,
    /// Ctrl-C.
    Cancel,
    /// Ctrl-D, which deletes unless there is nothing typed.
    Close,
    Unknown,
}

fn edit(
    prompt: &str,
    history: &History,
    keys: &mut impl BufRead,
    out: &mut impl Write,
    width: impl Fn() -> usize,
) -> io::Result<Option<String>> {
    let mut line = Line::default();
    let mut screen = Screen::default();
    // The earlier line that is shown, and what was typed before.
    let mut earlier: Option<(usize, String)> = None;
    loop {
        screen.show(out, prompt, &line, width())?;
        let mut key = read_key(keys)?;
        if key == Key::Search {
            let found = search(history, &mut line, keys, out, &mut screen, &width)?;
            earlier = None;
            screen.show(out, prompt, &line, width())?;
            key = found;
        }
        match key {
            Key::Enter => break,
            Key::Cancel => return Ok(None),
            Key::Close if line.text.is_empty() => return Ok(None),
            Key::Up | Key::Down => {
                let (place, typed) =
                    earlier.take().unwrap_or_else(|| (history.len(), line.text.clone()));
                let found = match key {
                    Key::Up => history.before(place, |entry| entry.starts_with(&typed)),
                    _ => history.after(place, |entry| entry.starts_with(&typed)),
                };
                match found {
                    Some(found) => {
                        line = Line::new(history.get(found));
                        earlier = Some((found, typed));
                    }
                    // There is nothing before the first, and after the last
                    // comes what was typed.
                    None if key == Key::Down => line = Line::new(&typed),
                    None => earlier = Some((place, typed)),
                }
            }
            Key::Clear => {
                write!(out, "\x1b[H\x1b[2J")?;
                screen = Screen::default();
            }
            key => {
                let before = line.text.len();
                line.press(key);
                if line.text.len() != before {
                    earlier = None;
                }
            }
        }
    }
    line.cursor = line.text.len();
    screen.show(out, prompt, &line, width())?;
    Ok(Some(line.text))
}

/// Finds an earlier line by any part of it. The key that ended the search is
/// answered, for the caller to act on.
fn search(
    history: &History,
    line: &mut Line,
    keys: &mut impl BufRead,
    out: &mut impl Write,
    screen: &mut Screen,
    width: &impl Fn() -> usize,
) -> io::Result<Key> {
    let typed = line.clone();
    let mut wanted = String::new();
    let mut place = history.len();
    loop {
        screen.show(out, &format!("search `{wanted}`: "), line, width())?;
        let from = match read_key(keys)? {
            Key::Search => place,
            Key::Text(text) => {
                wanted.push_str(&text);
                // The line that is shown may still do.
                place + 1
            }
            Key::Backspace => {
                wanted.pop();
                history.len()
            }
            Key::Cancel => {
                *line = typed;
                return Ok(Key::Unknown);
            }
            key => return Ok(key),
        };
        if let Some(found) = history.before(from, |entry| entry.contains(&wanted)) {
            place = found;
            *line = Line::new(history.get(found));
        }
    }
}

/// Waits for a key. The end of the input counts as Ctrl-D.
fn read_key(keys: &mut impl BufRead) -> io::Result<Key> {
    let Some(first) = byte(keys)? else { return Ok(Key::Cancel) };
    Ok(match first {
        b'\r' | b'\n' => Key::Enter,
        0x01 => Key::Home,
        0x02 => Key::Left,
        0x03 => Key::Cancel,
        0x04 => Key::Close,
        0x05 => Key::End,
        0x06 => Key::Right,
        0x08 | 0x7f => Key::Backspace,
        b'\t' => Key::Text("\t".into()),
        0x0b => Key::DeleteToEnd,
        0x0c => Key::Clear,
        0x0e => Key::Down,
        0x10 => Key::Up,
        0x12 => Key::Search,
        0x15 => Key::DeleteToStart,
        0x17 => Key::DeleteWord,
        0x1b => escape(keys)?,
        ..0x20 => Key::Unknown,
        _ => {
            // How many bytes a character has is in how many ones it begins with.
            let mut character = vec![first];
            for _ in 1..first.leading_ones().min(4) {
                character.extend(byte(keys)?);
            }
            Key::Text(String::from_utf8_lossy(&character).into_owned())
        }
    })
}

fn byte(keys: &mut impl BufRead) -> io::Result<Option<u8>> {
    let mut byte = [0];
    match keys.read_exact(&mut byte) {
        Ok(()) => Ok(Some(byte[0])),
        Err(why) if why.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(why) => Err(why),
    }
}

/// Reads the rest of a key that a terminal sends as several characters.
fn escape(keys: &mut impl BufRead) -> io::Result<Key> {
    match byte(keys)? {
        Some(b'b') => return Ok(Key::WordLeft),
        Some(b'f') => return Ok(Key::WordRight),
        Some(0x7f | 0x08) => return Ok(Key::DeleteWord),
        Some(b'[' | b'O') => {}
        _ => return Ok(Key::Unknown),
    }
    // Numbers and what separates them, and then what kind of key it is.
    let mut numbers = String::new();
    let kind = loop {
        match byte(keys)? {
            Some(byte @ (b'0'..=b'9' | b';')) => numbers.push(byte.into()),
            Some(kind) => break kind,
            None => return Ok(Key::Unknown),
        }
    };
    // The second number says which other keys were down. Alt or Ctrl with an
    // arrow goes by words.
    let by_word = matches!(numbers.split_once(';'), Some((_, "3" | "5" | "7")));
    Ok(match (kind, numbers.as_str()) {
        (b'A', _) => Key::Up,
        (b'B', _) => Key::Down,
        (b'C', _) if by_word => Key::WordRight,
        (b'D', _) if by_word => Key::WordLeft,
        (b'C', _) => Key::Right,
        (b'D', _) => Key::Left,
        (b'H', _) | (b'~', "1" | "7") => Key::Home,
        (b'F', _) | (b'~', "4" | "8") => Key::End,
        (b'~', "3") => Key::Delete,
        (b'~', "200") => pasted(keys)?,
        _ => Key::Unknown,
    })
}

/// Reads pasted text up to where the terminal says it ends.
fn pasted(keys: &mut impl BufRead) -> io::Result<Key> {
    const END: &[u8] = b"\x1b[201~";
    let mut text = Vec::new();
    while !text.ends_with(END) {
        match byte(keys)? {
            Some(byte) => text.push(byte),
            None => return Ok(Key::Unknown),
        }
    }
    text.truncate(text.len() - END.len());
    let text = String::from_utf8_lossy(&text).replace("\r\n", "\n").replace('\r', "\n");
    let shown = |character: &char| !character.is_control() || matches!(character, '\n' | '\t');
    Ok(Key::Text(text.trim_end_matches('\n').chars().filter(shown).collect()))
}

/// The text being edited.
#[derive(Clone, Debug, Default)]
struct Line {
    text: String,
    /// Where in it the cursor is, in bytes.
    cursor: usize,
}

impl Line {
    fn new(text: &str) -> Line {
        Line { text: text.into(), cursor: text.len() }
    }

    /// Does what a key does to the text.
    fn press(&mut self, key: Key) {
        let cursor = self.cursor;
        match key {
            Key::Text(text) => {
                self.text.insert_str(cursor, &text);
                self.cursor += text.len();
            }
            Key::Left => self.cursor = self.left(),
            Key::Right => self.cursor = self.right(),
            Key::WordLeft => self.cursor = self.word_left(),
            Key::WordRight => self.cursor = self.word_right(),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Backspace => self.delete(self.left(), cursor),
            Key::Delete | Key::Close => self.delete(cursor, self.right()),
            Key::DeleteWord => self.delete(self.word_left(), cursor),
            Key::DeleteToStart => self.delete(0, cursor),
            Key::DeleteToEnd => self.delete(cursor, self.text.len()),
            _ => {}
        }
    }

    fn delete(&mut self, from: usize, to: usize) {
        self.text.drain(from..to);
        self.cursor = from;
    }

    /// One character back, with whatever is drawn on top of it.
    fn left(&self) -> usize {
        let mut before = self.text[..self.cursor].char_indices().rev();
        before.find(|(_, character)| width_of(*character) > 0).map_or(0, |found| found.0)
    }

    fn right(&self) -> usize {
        let mut after = self.text[self.cursor..].char_indices().skip(1);
        let next = after.find(|(_, character)| width_of(*character) > 0);
        next.map_or(self.text.len(), |found| self.cursor + found.0)
    }

    fn word_left(&self) -> usize {
        let before = self.text[..self.cursor].trim_end_matches(|c: char| !c.is_alphanumeric());
        before.trim_end_matches(char::is_alphanumeric).len()
    }

    fn word_right(&self) -> usize {
        let after = self.text[self.cursor..].trim_start_matches(|c: char| !c.is_alphanumeric());
        self.text.len() - after.trim_start_matches(char::is_alphanumeric).len()
    }
}

/// How many columns a character takes. A line break has one to be moved over.
fn width_of(character: char) -> usize {
    match u32::from(character) {
        0x09 => 4,
        // What is drawn on top of the character before.
        0x0300..=0x036f
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x200b..=0x200f
        | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f
        | 0xe0100..=0xe01ef => 0,
        // Chinese, Japanese and Korean, and pictures.
        0x1100..=0x115f
        | 0x2e80..=0x303e
        | 0x3041..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

/// What the editor has drawn.
#[derive(Default)]
struct Screen {
    /// How many rows the cursor is below the first.
    row: usize,
}

impl Screen {
    /// Draws the line in place of what was there.
    fn show(
        &mut self,
        out: &mut impl Write,
        prompt: &str,
        line: &Line,
        width: usize,
    ) -> io::Result<()> {
        let (text, end, cursor) = lay_out(prompt, line, width);
        if self.row > 0 {
            write!(out, "\x1b[{}A", self.row)?;
        }
        write!(out, "\r\x1b[J{text}")?;
        if end.0 > cursor.0 {
            write!(out, "\x1b[{}A", end.0 - cursor.0)?;
        }
        write!(out, "\r")?;
        if cursor.1 > 0 {
            write!(out, "\x1b[{}C", cursor.1)?;
        }
        self.row = cursor.0;
        out.flush()
    }
}

/// Breaks the line into rows, so that it is known where everything is. Answers
/// what to write and, as rows and columns, where it ends and where the cursor is.
fn lay_out(prompt: &str, line: &Line, width: usize) -> (String, (usize, usize), (usize, usize)) {
    let mut text = String::new();
    let (mut row, mut column) = (0, 0);
    let mut cursor = None;
    let characters = prompt.chars().map(|character| (None, character));
    let typed = line.text.char_indices().map(|(place, character)| (Some(place), character));
    for (place, character) in characters.chain(typed) {
        let wide = if character == '\n' { 0 } else { width_of(character) };
        if column + wide > width && column > 0 {
            text.push_str("\r\n");
            (row, column) = (row + 1, 0);
        }
        if place == Some(line.cursor) {
            cursor = Some((row, column));
        }
        match character {
            '\n' => {
                text.push_str("\r\n");
                text.push_str(MORE);
                (row, column) = (row + 1, MORE.len());
            }
            '\t' => text.push_str("    "),
            _ => text.push(character),
        }
        column += wide;
    }
    if column >= width {
        // Terminals differ in where the cursor is after a row that is full.
        text.push_str("\r\n");
        (row, column) = (row + 1, 0);
    }
    let cursor = cursor.map_or((row, column), |(row, column)| (row, column.min(width - 1)));
    (text, (row, column), cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types something, answering the line and what is on a screen of 20 columns.
    fn type_in(history: &[&str], keys: &str) -> (Option<String>, Vec<String>) {
        let mut out = Vec::new();
        let history = History::of(history);
        let line = edit(">> ", &history, &mut keys.as_bytes(), &mut out, || 20).unwrap();
        (line, draw(&String::from_utf8(out).unwrap()))
    }

    /// Does what a terminal would.
    fn draw(output: &str) -> Vec<String> {
        let mut rows: Vec<Vec<char>> = vec![Vec::new()];
        let (mut row, mut column) = (0, 0);
        let mut rest = output.chars();
        while let Some(character) = rest.next() {
            match character {
                '\r' => column = 0,
                '\n' => {
                    row += 1;
                    if row == rows.len() {
                        rows.push(Vec::new());
                    }
                }
                '\x1b' => {
                    assert_eq!(rest.next(), Some('['));
                    let mut number = String::new();
                    let kind = loop {
                        let next = rest.next().unwrap();
                        if !next.is_ascii_digit() {
                            break next;
                        }
                        number.push(next);
                    };
                    let number = number.parse().unwrap_or(1);
                    match kind {
                        'A' => row -= number,
                        'C' => column += number,
                        'J' => {
                            rows.truncate(row + 1);
                            rows[row].truncate(column);
                        }
                        'H' => (row, column) = (0, 0),
                        _ => panic!("`{kind}` is not known"),
                    }
                }
                _ => {
                    assert!(column < 20, "a row is too long");
                    let shown = &mut rows[row];
                    if shown.len() <= column {
                        shown.resize(column + 1, ' ');
                    }
                    shown[column] = character;
                    column += 1;
                }
            }
        }
        rows.into_iter().map(|row| row.into_iter().collect()).collect()
    }

    fn typed(keys: &str) -> String {
        type_in(&[], keys).0.expect("a line")
    }

    #[test]
    fn keys_change_the_line() {
        for (keys, want) in [
            ("abc\r", "abc"),
            ("ac\x1b[Db\r", "abc"),
            ("bc\x01a\x05d\r", "abcd"),
            ("bc\x1b[Ha\x1bOFd\r", "abcd"),
            ("abcd\x7f\x7f\r", "ab"),
            ("abc\x1b[D\x1b[D\x1b[3~\r", "ac"),
            ("abc\x02\x02\x04\r", "ac"),
            ("one two.three\x17\r", "one two."),
            ("one two three\x1b[1;5D\x1bb!\r", "one !two three"),
            ("one two\x01\x1bf,\r", "one, two"),
            ("one two\x02\x02\x02\x0b\r", "one "),
            ("one two\x02\x02\x02\x15\r", "two"),
            ("ab\x1b[Z\x1b[24~\x1bxc\r", "abc"),
            ("a\x7f\x7f\x1b[D\x1b[Cb\r", "b"),
            ("ño 日本\x1b[D\x7f\r", "ño 本"),
            // The accent goes with its letter.
            ("ae\u{301}\x7fb\r", "ab"),
            ("\x1b[200~if (x) {\r\n\ty\r}\n\x1b[201~\r", "if (x) {\n\ty\n}"),
        ] {
            assert_eq!(typed(keys), want, "{keys:?}");
        }
    }

    #[test]
    fn a_line_can_be_given_up() {
        assert_eq!(type_in(&[], "abc\x03").0, None);
        assert_eq!(type_in(&[], "\x04").0, None);
        assert_eq!(type_in(&[], "a\x7f\x04").0, None);
        assert_eq!(type_in(&[], "abc").0, None);
    }

    #[test]
    fn earlier_lines_come_back() {
        let earlier = ["x = 1", "print(x)", "x = 2", "y = 3"];
        for (keys, want) in [
            ("\x1b[A\r", "y = 3"),
            ("\x1b[A\x1b[A\x1b[A\x1b[A\x1b[A\x1b[A\r", "x = 1"),
            ("\x1b[A\x1b[A\x1b[B\r", "y = 3"),
            ("new\x1b[A\x1b[B\r", "new"),
            ("x\x1b[A\x1b[A\r", "x = 1"),
            ("x\x1b[A\x1b[A\x1b[B\x1b[B\r", "x"),
            ("\x1b[A0\r", "y = 30"),
            ("\x12x\r", "x = 2"),
            ("\x12x\x12\r", "print(x)"),
            ("\x12x =\x12\r", "x = 1"),
            ("\x12prn\x7fi\x05!\r", "print(x)!"),
            ("abc\x12y\x03\r", "abc"),
        ] {
            assert_eq!(type_in(&earlier, keys).0.as_deref(), Some(want), "{keys:?}");
        }
    }

    #[test]
    fn long_lines_are_broken_into_rows() {
        let (line, rows) = type_in(&[], "0123456789abcdefgh\x01\x1b[C-\x05!\r");
        assert_eq!(line.unwrap(), "0-123456789abcdefgh!");
        assert_eq!(rows, [">> 0-123456789abcdef", "gh!"]);
        // A row that is exactly full, and going back over it.
        let (_, rows) = type_in(&[], "0123456789abcdefg\x7f\x7f!\r");
        assert_eq!(rows, [">> 0123456789abcde!"]);
        let (_, rows) = type_in(&[], "\x1b[200~if (x) {\n\ty\n}\x1b[201~\x1b[A\x7f)\r");
        assert_eq!(rows, [">> if (x) {", "..     y", ".. )"]);
    }
}
