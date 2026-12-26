//! What a terminal sends when somebody uses the keyboard or the mouse.
//!
//! A key is a name, such as `a`, `up` or `ctrl+c`, which is all that a program sees of it.

/// Something that somebody did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Input {
    /// A key. One that writes something is called what it writes.
    Key(String),
    /// A key that is no longer held down. Only some terminals tell this.
    Released(String),
    /// Whether the window has the keyboard now.
    Focus(bool),
    /// Whether what is behind the letters is dark, which a terminal says if it is asked.
    Dark(bool),
    /// Text that was put in all at once.
    Paste(String),
    Mouse(Mouse),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mouse {
    /// `press`, `release`, `move`, `drag` or `scroll`.
    pub action: &'static str,
    /// `left`, `middle` or `right`, or which way the wheel was turned.
    pub button: Option<&'static str>,
    /// Counted from zero.
    pub column: usize,
    pub row: usize,
}

const PASTE: &[u8] = b"\x1b[200~";
const PASTED: &[u8] = b"\x1b[201~";

/// The keys that write nothing.
pub(crate) const NAMES: [&str; 27] = [
    "enter",
    "tab",
    "backspace",
    "escape",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageUp",
    "pageDown",
    "insert",
    "delete",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "shift+tab",
];

/// Whether a terminal could send a key of a name.
pub(crate) fn is_key(full: &str) -> bool {
    let mut name = full;
    for other in ["ctrl+", "alt+", "shift+"] {
        // A plus is a key itself.
        name = name.strip_prefix(other).filter(|rest| !rest.is_empty()).unwrap_or(name);
    }
    let mut characters = name.chars();
    let is_one = characters
        .next()
        .is_some_and(|character| characters.next().is_none() && !character.is_control());
    is_one || NAMES.contains(&name) || name == "space" && full != name
}

/// No sequence that means something is longer.
const LONGEST: usize = 64;

/// Makes sense of bytes as they come in, however they are cut into pieces.
#[derive(Default)]
pub(crate) struct Keyboard {
    /// What may be the beginning of something longer.
    waiting: Vec<u8>,
}

/// What was found at the beginning of some bytes.
enum Found {
    /// So many bytes are something, or nothing that is known.
    Input(usize, Option<Input>),
    /// More has to come before anybody can tell.
    Part,
}

impl Keyboard {
    /// Takes in some bytes, and answers what they come to.
    pub fn take(&mut self, bytes: &[u8]) -> Vec<Input> {
        self.waiting.extend_from_slice(bytes);
        self.look(false)
    }

    /// Whether something has begun, and may be all there is. An escape is a key as well as
    /// the beginning of most others.
    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty() && !self.waiting.starts_with(PASTE)
    }

    /// Says that nothing more has come for a while.
    pub fn settle(&mut self) -> Vec<Input> {
        self.look(true)
    }

    fn look(&mut self, is_all: bool) -> Vec<Input> {
        let mut found = Vec::new();
        let mut start = 0;
        while start < self.waiting.len() {
            let rest = &self.waiting[start..];
            match read(rest) {
                Found::Input(length, input) => {
                    start += length;
                    found.extend(input);
                }
                Found::Part if !is_all || rest.starts_with(PASTE) => break,
                // It was no beginning after all.
                Found::Part => {
                    start += 1;
                    if rest[0] == 0x1b {
                        found.push(Input::Key("escape".into()));
                    }
                }
            }
        }
        self.waiting.drain(..start);
        found
    }
}

fn key(length: usize, name: impl Into<String>) -> Found {
    Found::Input(length, Some(Input::Key(name.into())))
}

fn read(bytes: &[u8]) -> Found {
    match bytes[0] {
        0x1b => escape(bytes),
        b'\r' | b'\n' => key(1, "enter"),
        b'\t' => key(1, "tab"),
        0x08 | 0x7f => key(1, "backspace"),
        0 => key(1, "ctrl+space"),
        control @ 1..=26 => key(1, format!("ctrl+{}", char::from(control + b'a' - 1))),
        0x1c..=0x1f => Found::Input(1, None),
        _ => character(bytes),
    }
}

fn character(bytes: &[u8]) -> Found {
    // How many bytes a character has is in how many ones it begins with.
    let length = match bytes[0].leading_ones() {
        0 => 1,
        count @ 2..=4 => count as usize,
        _ => return Found::Input(1, None),
    };
    let Some(bytes) = bytes.get(..length) else { return Found::Part };
    match std::str::from_utf8(bytes) {
        Ok(text) if text.contains(char::is_control) => Found::Input(length, None),
        Ok(text) => key(length, text),
        Err(_) => Found::Input(1, None),
    }
}

fn escape(bytes: &[u8]) -> Found {
    match bytes.get(1) {
        None => Found::Part,
        Some(b'[') => sequence(bytes),
        Some(b']') if bytes.get(2).is_none_or(u8::is_ascii_digit) => answer(bytes),
        Some(b'O') => match bytes.get(2) {
            None => Found::Part,
            Some(kind) => Found::Input(3, named(*kind, &[]).map(|name| Input::Key(name.into()))),
        },
        Some(0x1b) => key(1, "escape"),
        // Alt puts an escape before what the key sends without it.
        Some(_) => match read(&bytes[1..]) {
            Found::Input(length, Some(Input::Key(name))) => key(length + 1, with_alt(&name)),
            Found::Input(length, _) => Found::Input(length + 1, None),
            Found::Part => Found::Part,
        },
    }
}

/// What a terminal answers when it was asked for something, and nobody waits for that any more.
fn answer(bytes: &[u8]) -> Found {
    let end = bytes.iter().skip(2).position(|byte| matches!(byte, 0x07 | 0x1b));
    match end {
        Some(end) => {
            let input = background(&bytes[2..end + 2]).map(Input::Dark);
            match (bytes[end + 2], bytes.get(end + 3)) {
                (0x1b, None) => Found::Part,
                (0x1b, Some(b'\\')) => Found::Input(end + 4, input),
                (0x1b, Some(_)) => Found::Input(end + 2, input),
                _ => Found::Input(end + 3, input),
            }
        }
        None if bytes.len() < LONGEST => Found::Part,
        None => key(2, "alt+]"),
    }
}

/// Reads `11;rgb:1e1e/1e1e/2e2e`: whether that colour is dark.
fn background(text: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(text).ok()?;
    let mut parts = text.strip_prefix("11;rgb:")?.split('/').map(|part| {
        let most = 16_u32.checked_pow(u32::try_from(part.len()).ok()?)?.checked_sub(1)?;
        Some(f64::from(u32::from_str_radix(part, 16).ok()?) / f64::from(most.max(1)))
    });
    let mut next = || parts.next().flatten();
    let (red, green, blue) = (next()?, next()?, next()?);
    Some(red * 0.3 + green * 0.59 + blue * 0.11 < 0.5)
}

fn with_alt(name: &str) -> String {
    match name.strip_prefix("ctrl+") {
        Some(name) => format!("ctrl+alt+{name}"),
        None => with_others(name, 3),
    }
}

/// Reads what begins with an escape and a bracket: numbers, and then what kind it is.
fn sequence(bytes: &[u8]) -> Found {
    if bytes.starts_with(PASTE) {
        let text = &bytes[PASTE.len()..];
        let Some(end) = text.windows(PASTED.len()).position(|part| part == PASTED) else {
            return Found::Part;
        };
        let pasted =
            String::from_utf8_lossy(&text[..end]).replace("\r\n", "\n").replace('\r', "\n");
        return Found::Input(PASTE.len() + end + PASTED.len(), Some(Input::Paste(pasted)));
    }
    let inside = &bytes[2..];
    let Some(end) = inside.iter().position(|byte| (0x40..=0x7e).contains(byte)) else {
        let is_text = inside.iter().all(|byte| (0x20..0x40).contains(byte));
        return if is_text && bytes.len() < LONGEST { Found::Part } else { key(1, "escape") };
    };
    let length = end + 3;
    if !inside[..end].iter().all(|byte| (0x20..0x40).contains(byte)) {
        return key(1, "escape");
    }
    if let Some(mouse) = inside.strip_prefix(b"<") {
        return Found::Input(length, mouse_at(&mouse[..end]).map(Input::Mouse));
    }
    if let (0, focus @ (b'I' | b'O')) = (end, inside[end]) {
        return Found::Input(length, Some(Input::Focus(focus == b'I')));
    }
    // A number can have others after it: what the key is with shift, and what was done to it.
    let part = |index: usize, inner: usize| {
        let part = inside[..end].split(|byte| *byte == b';').nth(index)?;
        let number = part.split(|byte| *byte == b':').nth(inner)?;
        std::str::from_utf8(number).ok()?.parse::<u32>().ok()
    };
    let is_released = part(1, 1) == Some(3);
    let others = part(1, 0).unwrap_or(1).max(1);
    let numbers: Vec<u32> = numbers(&inside[..end]);
    if inside[end] == b'u' && (others - 1) & !0b1100_0000 == 1 {
        // With shift alone it is what it writes.
        let own = part(0, 0).and_then(char::from_u32);
        let own = own.map(|own| own.to_uppercase().next().unwrap_or(own) as u32);
        let shifted = part(0, 1).or(own.filter(|own| Some(*own) != part(0, 0)));
        if let Some(name) = shifted.and_then(from_code) {
            let input = if is_released { Input::Released(name) } else { Input::Key(name) };
            return Found::Input(length, Some(input));
        }
    }
    let name = match inside[end] {
        // What some terminals send for a character that is pressed with others.
        b'u' => numbers.first().and_then(|number| from_code(*number)),
        kind => named(kind, &numbers).map(String::from),
    };
    let name = name.map(|name| with_others(&name, others));
    Found::Input(length, name.map(if is_released { Input::Released } else { Input::Key }))
}

fn numbers(text: &[u8]) -> Vec<u32> {
    let numbers = text.split(|byte| *byte == b';');
    let number = |digits: &[u8]| {
        std::str::from_utf8(digits.split(|byte| *byte == b':').next()?).ok()?.parse().ok()
    };
    numbers.map(|digits| number(digits).unwrap_or(1)).collect()
}

/// Says which other keys were down, which a terminal tells as a sum.
fn with_others(name: &str, others: u32) -> String {
    let others = others.saturating_sub(1);
    let mut all = String::new();
    for (bit, other) in [(4, "ctrl+"), (2, "alt+"), (1, "shift+")] {
        if others & bit != 0 && !name.starts_with(other) {
            all.push_str(other);
        }
    }
    // With others it writes nothing.
    let name = if name == " " && !all.is_empty() { "space" } else { name };
    all + name
}

fn from_code(code: u32) -> Option<String> {
    let character = char::from_u32(code)?;
    match read(character.encode_utf8(&mut [0; 4]).as_bytes()) {
        Found::Input(_, Some(Input::Key(name))) => Some(name),
        // An escape by itself.
        Found::Part => Some("escape".into()),
        _ => None,
    }
}

fn named(kind: u8, numbers: &[u32]) -> Option<&'static str> {
    Some(match kind {
        b'A' => "up",
        b'B' => "down",
        b'C' => "right",
        b'D' => "left",
        b'H' => "home",
        b'F' => "end",
        b'M' => "enter",
        b'P' => "f1",
        b'Q' => "f2",
        b'R' => "f3",
        b'S' => "f4",
        b'Z' => "shift+tab",
        b'~' => match numbers.first()? {
            1 | 7 => "home",
            2 => "insert",
            3 => "delete",
            4 | 8 => "end",
            5 => "pageUp",
            6 => "pageDown",
            11 => "f1",
            12 => "f2",
            13 => "f3",
            14 => "f4",
            15 => "f5",
            17 => "f6",
            18 => "f7",
            19 => "f8",
            20 => "f9",
            21 => "f10",
            23 => "f11",
            24 => "f12",
            _ => return None,
        },
        _ => return None,
    })
}

/// Reads what the mouse did: a sum that says what, the column and the row, and `M`, or `m`
/// when a button is let go.
fn mouse_at(text: &[u8]) -> Option<Mouse> {
    let (kind, numbers) = text.split_last()?;
    let [what, column, row] = numbers_of_mouse(numbers)?;
    let button = match what & 0b11 {
        0 => Some("left"),
        1 => Some("middle"),
        2 => Some("right"),
        _ => None,
    };
    let (action, button) = match what & 0b110_0000 {
        0b100_0000 => ("scroll", Some(["up", "down", "left", "right"][(what & 0b11) as usize])),
        0b010_0000 if button.is_some() => ("drag", button),
        0b010_0000 => ("move", None),
        0 if *kind == b'm' => ("release", button),
        0 => ("press", button),
        _ => return None,
    };
    let place = |number: u32| number.saturating_sub(1) as usize;
    Some(Mouse { action, button, column: place(column), row: place(row) })
}

fn numbers_of_mouse(text: &[u8]) -> Option<[u32; 3]> {
    numbers(text).try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &str) -> String {
        let mut keyboard = Keyboard::default();
        let mut all = keyboard.take(bytes.as_bytes());
        all.extend(keyboard.settle());
        let names = all.into_iter().map(|input| match input {
            Input::Key(name) => name,
            other => format!("{other:?}"),
        });
        names.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn keys_have_names() {
        for (bytes, want) in [
            ("aB1é日👻", "a B 1 é 日 👻"),
            ("a b\r\n\t\x7f\x08", "a   b enter enter tab backspace backspace"),
            ("\x01\x03\x1a\0", "ctrl+a ctrl+c ctrl+z ctrl+space"),
            ("\x1b", "escape"),
            ("\x1b\x1b", "escape escape"),
            ("\x1b[A\x1b[B\x1b[C\x1b[D\x1bOA\x1b[H\x1bOF", "up down right left up home end"),
            (
                "\x1b[1~\x1b[2~\x1b[3~\x1b[4~\x1b[5~\x1b[6~",
                "home insert delete end pageUp pageDown",
            ),
            ("\x1bOP\x1b[15~\x1b[24~", "f1 f5 f12"),
            (
                "\x1b[1;5D\x1b[1;2C\x1b[1;3A\x1b[1;6H\x1b[3;5~",
                "ctrl+left shift+right alt+up ctrl+shift+home ctrl+delete",
            ),
            (
                "\x1b \x1b[Z\x1bf\x1b\x7f\x1b\r\x1b\x01",
                "alt+space shift+tab alt+f alt+backspace alt+enter ctrl+alt+a",
            ),
            // Some terminals tell more about keys if they are asked to.
            ("\x1b[97;5u\x1b[13;2u\x1b[27u\x1b[32;5u", "ctrl+a shift+enter escape ctrl+space"),
            // What nobody knows is nothing.
            ("a\x1b[99~\x1b[?1;2cb\x1c", "a b"),
            ("\u{80}", ""),
        ] {
            assert_eq!(keys(bytes), want, "{bytes:?}");
        }
    }

    #[test]
    fn it_does_not_matter_how_the_bytes_are_cut() {
        let bytes = "a\x1b[A é\x1b[200~x\r\ny\x1b[201~\x1b[<0;3;4Mz日".as_bytes();
        let whole = Keyboard::default().take(bytes);
        assert_eq!(whole.len(), 8);
        for size in 1..bytes.len() {
            let mut keyboard = Keyboard::default();
            let cut: Vec<_> = bytes.chunks(size).flat_map(|part| keyboard.take(part)).collect();
            assert_eq!(cut, whole, "in pieces of {size}");
            assert!(!keyboard.is_waiting());
        }
    }

    #[test]
    fn pasted_text_is_one_thing() {
        let mut keyboard = Keyboard::default();
        assert_eq!(keyboard.take(b"\x1b[200~one\rtwo \x1b[A"), []);
        // However long the rest takes.
        assert!(!keyboard.is_waiting());
        assert_eq!(keyboard.settle(), []);
        let all = keyboard.take(b"\x1b[201~!");
        assert_eq!(all, [Input::Paste("one\ntwo \x1b[A".into()), Input::Key("!".into())]);
    }

    #[test]
    fn the_mouse_is_followed() {
        let at = |bytes: &str| match Keyboard::default().take(bytes.as_bytes()).pop() {
            Some(Input::Mouse(mouse)) => (mouse.action, mouse.button, mouse.column, mouse.row),
            other => panic!("{other:?}"),
        };
        assert_eq!(at("\x1b[<0;1;1M"), ("press", Some("left"), 0, 0));
        assert_eq!(at("\x1b[<2;10;5m"), ("release", Some("right"), 9, 4));
        assert_eq!(at("\x1b[<32;2;2M"), ("drag", Some("left"), 1, 1));
        assert_eq!(at("\x1b[<35;2;2M"), ("move", None, 1, 1));
        assert_eq!(at("\x1b[<64;2;2M"), ("scroll", Some("up"), 1, 1));
        assert_eq!(at("\x1b[<65;2;2M"), ("scroll", Some("down"), 1, 1));
        // With Ctrl held down.
        assert_eq!(at("\x1b[<16;2;2M"), ("press", Some("left"), 1, 1));
    }

    #[test]
    fn terminals_say_more_if_they_are_asked() {
        for (bytes, want) in [
            // Pressed, held, let go, and with a letter that shift makes of it.
            ("\x1b[97;1:1u\x1b[97;1:2u\x1b[97;1:3u", "a a Released(\"a\")"),
            ("\x1b[97:65;2u\x1b[1;1:3A", "A Released(\"up\")"),
            ("\x1b[I\x1b[O", "Focus(true) Focus(false)"),
            ("\x1b]11;rgb:1818/1818/1818\x07", "Dark(true)"),
            ("\x1b]11;rgb:ff/ff/ee\x1b\\", "Dark(false)"),
            // What nobody asked for is nothing.
            ("a\x1b]52;c;abc\x07b\x1b]11;what\x07c", "a b c"),
        ] {
            assert_eq!(keys(bytes), want, "{bytes:?}");
        }
    }

    #[test]
    fn nothing_that_comes_in_does_harm() {
        let mut state = 7_u64;
        let pieces = b"\x1b\x1b[[;;<~MmAuO0125\x7f\xc3\xa9\xf0\xff\x00 a\r";
        let mut keyboard = Keyboard::default();
        for _ in 0..50_000 {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let place = (state >> 40) as usize % pieces.len();
            keyboard.take(&pieces[place..=place]);
            if state >> 60 == 0 {
                keyboard.settle();
                assert!(!keyboard.is_waiting());
            }
            assert!(keyboard.waiting.len() <= LONGEST || keyboard.waiting.starts_with(PASTE));
        }
    }
}
