//! Text that has styles in it, in lines and columns.
//!
//! A block of text is an ordinary string with escape sequences where its style changes.
//! Whatever puts blocks together reads them into [`Line`]s, where each character knows its
//! style and how wide it is, and writes them again. So blocks fit into each other in any
//! order, and no style leaks out of the block it belongs to.

use crate::color::{Palette, Style};
use crate::render::columns;

/// A character, or a mark that goes on the one before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub character: char,
    /// How many columns it takes up.
    pub width: u8,
    pub style: Style,
}

pub(crate) type Line = Vec<Glyph>;

/// Where something goes that has more room than it needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    /// At the left or the top.
    Start,
    Center,
    /// At the right or the bottom.
    End,
}

impl Side {
    /// How much of the room is before it.
    pub fn before(self, room: usize) -> usize {
        match self {
            Side::Start => 0,
            Side::Center => room / 2,
            Side::End => room,
        }
    }
}

const TAB: usize = 4;

/// What joins two pictures into one, as in a family.
const JOINER: char = '\u{200d}';
/// What makes a picture of a character that can be a letter.
const PICTURE: char = '\u{fe0f}';

/// Reads a text with escape sequences. Those that are not about style are left out, as
/// are other characters that would make a terminal do something.
pub(crate) fn read(text: &str) -> Vec<Line> {
    let mut lines = vec![Line::new()];
    let mut style = Style::default();
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        let line = lines.last_mut().expect("there is always one");
        match character {
            '\x1b' => rest = escape(rest, &mut style),
            '\n' => lines.push(Line::new()),
            '\t' => {
                let stop = TAB - width(line) % TAB;
                line.extend(blank(stop, style));
            }
            _ if character.is_control() => {}
            _ => add(line, character, style),
        }
    }
    lines
}

/// Reads one escape sequence and answers what is after it.
fn escape<'a>(rest: &'a str, style: &mut Style) -> &'a str {
    let Some(inside) = rest.strip_prefix('[') else {
        // A title or a link goes on until it is ended. Anything else is one character.
        if let Some(inside) = rest.strip_prefix(']') {
            let end = inside.find(['\x07', '\x1b']).unwrap_or(inside.len());
            let rest = &inside[end..];
            return rest.strip_prefix('\x07').or(rest.strip_prefix("\x1b\\")).unwrap_or(rest);
        }
        let mut rest = rest.chars();
        rest.next();
        return rest.as_str();
    };
    let Some(end) = inside.find(|c: char| ('@'..='~').contains(&c)) else {
        return "";
    };
    if inside[end..].starts_with('m') {
        style.read(&inside[..end]);
    }
    &inside[end + 1..]
}

fn add(line: &mut Line, character: char, style: Style) {
    let mut width = columns(character) as u8;
    if let Some(last) = line.last_mut() {
        if last.character == JOINER {
            width = 0;
        }
        if character == PICTURE && last.width == 1 {
            last.width = 2;
        }
    }
    line.push(Glyph { character, width, style });
}

/// A plain text as a line. It has no escape sequences in it.
pub(crate) fn plain(text: &str, style: Style) -> Line {
    let mut line = Line::new();
    text.chars().for_each(|character| add(&mut line, character, style));
    line
}

/// Room without anything in it.
pub(crate) fn blank(count: usize, style: Style) -> impl Iterator<Item = Glyph> {
    std::iter::repeat_n(Glyph { character: ' ', width: 1, style }, count)
}

pub(crate) fn width(line: &[Glyph]) -> usize {
    line.iter().map(|glyph| usize::from(glyph.width)).sum()
}

/// How wide the widest line is.
pub(crate) fn widest(lines: &[Line]) -> usize {
    lines.iter().map(|line| width(line)).max().unwrap_or(0)
}

/// Writes lines as one text.
pub(crate) fn write(lines: &[Line], palette: Palette) -> String {
    let mut out = String::with_capacity(lines.iter().map(Vec::len).sum::<usize>() + lines.len());
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let mut style = Style::default();
        for glyph in line {
            style.change(glyph.style, &mut out, palette);
            style = glyph.style;
            out.push(glyph.character);
        }
        // Each line stands by itself, so that it can be put beside others.
        style.change(Style::default(), &mut out, palette);
    }
    out
}

/// Puts a style under whatever lines have already.
pub(crate) fn paint(lines: &mut [Line], style: Style) {
    for glyph in lines.iter_mut().flatten() {
        glyph.style = glyph.style.over(style);
    }
}

/// Some text again and again, as wide as it is told.
pub(crate) fn repeat(text: &[Glyph], to: usize, style: Style) -> Line {
    let mut line = Line::new();
    let mut room = to;
    if width(text) > 0 {
        for glyph in text.iter().cycle() {
            let wide = usize::from(glyph.width);
            if wide > room {
                break;
            }
            room -= wide;
            line.push(Glyph { style: glyph.style.over(style), ..*glyph });
        }
    }
    line.extend(blank(room, style));
    line
}

/// Puts a text in front of a line, from some column on.
pub(crate) fn cover(line: &mut Line, column: usize, text: Line) {
    let none = Style::default();
    let end = column + width(&text);
    let (mut before, mut after) = (Line::new(), Line::new());
    let mut at = 0;
    for glyph in line.drain(..) {
        let next = at + usize::from(glyph.width);
        if next <= column {
            before.push(glyph);
        } else if at >= end && !(after.is_empty() && glyph.width == 0) {
            if after.is_empty() {
                // Half of a wide letter can't be shown.
                after.extend(blank(at - end, none));
            }
            after.push(glyph);
        }
        at = next;
    }
    pad(&mut before, column, Side::Start, none);
    before.extend(text);
    before.append(&mut after);
    *line = before;
}

/// Fills a line up to a width.
pub(crate) fn pad(line: &mut Line, to: usize, side: Side, style: Style) {
    let room = to.saturating_sub(width(line));
    let before = side.before(room);
    if before > 0 {
        line.splice(0..0, blank(before, style));
    }
    line.extend(blank(room - before, style));
}

/// Takes away room at the end of a line that nobody can see.
pub(crate) fn trim_end(line: &mut Line) {
    let blank = Glyph { character: ' ', width: 1, style: Style::default() };
    let end = line.iter().rposition(|glyph| *glyph != blank).map_or(0, |last| last + 1);
    line.truncate(end);
}

/// Breaks a line into some that are no wider than a width, between words if it can.
pub(crate) fn wrap(line: &[Glyph], to: usize) -> Vec<Line> {
    let to = to.max(1);
    let mut lines = Vec::new();
    let mut rest = line;
    loop {
        // How much fits, and the last place in it where a new line may begin.
        let (mut end, mut taken, mut place) = (0, 0, None);
        while let Some(glyph) = rest.get(end) {
            // Text in wide letters has no spaces, and may break anywhere.
            let is_wide = glyph.width == 2;
            if end > 0 && is_wide && rest[end - 1].character != JOINER {
                place = Some((end, end));
            }
            taken += usize::from(glyph.width);
            if taken > to && (end > 0 || glyph.character == ' ') {
                break;
            }
            if glyph.character == ' ' && rest[..end].iter().any(|glyph| glyph.character != ' ') {
                let mut start = end;
                while start > 0 && rest[start - 1].character == ' ' {
                    start -= 1;
                }
                place = Some((start, end + 1));
            }
            end += 1;
        }
        if end == rest.len() {
            lines.push(rest.to_vec());
            return lines;
        }
        let (mut stop, mut next) = match place {
            // The line is full just where a word ends.
            _ if rest[end].character == ' ' => (end, end),
            Some(place) => place,
            None => (end, end),
        };
        while rest.get(next).is_some_and(|glyph| glyph.character == ' ') {
            next += 1;
        }
        while stop > 0 && rest[stop - 1].character == ' ' {
            stop -= 1;
        }
        lines.push(rest[..stop].to_vec());
        rest = &rest[next..];
        if rest.is_empty() {
            return lines;
        }
    }
}

/// Every line of a text, broken where it is too wide.
pub(crate) fn wrap_all(lines: Vec<Line>, to: usize) -> Vec<Line> {
    if widest(&lines) <= to {
        return lines;
    }
    lines.iter().flat_map(|line| wrap(line, to)).collect()
}

/// Cuts a line that is too wide, and says so with `…`.
pub(crate) fn truncate(line: &mut Line, to: usize) {
    if width(line) <= to {
        return;
    }
    let mut taken = 0;
    let end = line.iter().position(|glyph| {
        taken += usize::from(glyph.width);
        taken + 1 > to
    });
    let end = end.unwrap_or(line.len());
    let style = line.get(end).map_or(Style::default(), |glyph| glyph.style);
    line.truncate(end);
    // What joins two characters is of no use with only one.
    while line.last().is_some_and(|glyph| glyph.character == JOINER) {
        line.pop();
    }
    if to > 0 {
        line.push(Glyph { character: '…', width: 1, style });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, to: usize) -> Vec<String> {
        let lines = wrap_all(read(text), to);
        assert!(widest(&lines) <= to.max(2), "{text:?} in {to}");
        lines.iter().map(|line| line.iter().map(|glyph| glyph.character).collect()).collect()
    }

    #[test]
    fn lines_break_between_words() {
        assert_eq!(wrapped("the quick brown fox", 9), ["the quick", "brown fox"]);
        assert_eq!(wrapped("the quick   brown fox", 10), ["the quick", "brown fox"]);
        assert_eq!(wrapped("extraordinary", 5), ["extra", "ordin", "ary"]);
        assert_eq!(wrapped("an extraordinary", 5), ["an", "extra", "ordin", "ary"]);
        assert_eq!(wrapped("  in here is more", 9), ["  in here", "is more"]);
        assert_eq!(wrapped("a\n\nb c", 1), ["a", "", "b", "c"]);
        assert_eq!(wrapped("東京の天気は", 5), ["東京", "の天", "気は"]);
        assert_eq!(wrapped("東", 1), ["東"]);
        assert_eq!(wrapped("a    ", 2), ["a"]);
    }

    #[test]
    fn a_picture_may_be_many_characters() {
        for (text, expected) in
            [("👨‍👩‍👧", 2), ("❤️", 2), ("❤", 1), ("e\u{301}", 1), ("🇳🇱", 2), ("a\tb", 5)]
        {
            assert_eq!(widest(&read(text)), expected, "{text}");
        }
    }

    #[test]
    fn only_styles_are_read_from_escapes() {
        let text = "a\x1b[2J\x1b]8;;http://x\x1b\\b\x1b]0;title\x07\x1b[1mc\x1b(\r\x07d\x1b[";
        let lines = read(text);
        assert_eq!(write(&lines, Palette::Basic), "ab\x1b[1mcd\x1b[0m");
        assert_eq!(
            write(&read("\x1b[31ma\nb"), Palette::Basic),
            "\x1b[31ma\x1b[0m\n\x1b[31mb\x1b[0m"
        );
    }

    #[test]
    fn a_long_line_is_cut() {
        let cut = |text: &str, to| {
            let mut lines = read(text);
            truncate(&mut lines[0], to);
            assert!(widest(&lines) <= to);
            write(&lines, Palette::Basic)
        };
        assert_eq!(cut("hello", 5), "hello");
        assert_eq!(cut("hello", 4), "hel…");
        assert_eq!(cut("東京都", 4), "東…");
        assert_eq!(cut("hello", 0), "");
        assert_eq!(cut("\x1b[1mhello\x1b[0m", 3), "\x1b[1mhe…\x1b[0m");
    }
}
