//! `base64`: bytes as text that goes through anything, and back.

use super::Args;
use crate::fault::Kind;
use crate::machine::Machine;
use crate::ops::fault;
use crate::value::{Arity, Outcome};

pub(super) const METHODS: super::Functions = &[
    ("decode", "base64.decode()", Arity(1, 1), decode),
    ("encode", "base64.encode()", Arity(1, 1), |machine, args| {
        let text = written(&machine.content(args, 0)?, b"+/", true);
        machine.text(text)
    }),
    ("encodeForURL", "base64.encodeForURL()", Arity(1, 1), |machine, args| {
        let text = written(&machine.content(args, 0)?, b"-_", false);
        machine.text(text)
    }),
];

/// Bytes as most programs write them.
#[cfg(feature = "http")]
pub(crate) fn usual(bytes: &[u8]) -> String {
    written(bytes, b"+/", true)
}

/// Three bytes are four letters. `last` has the two that differ between the ways to write it.
fn written(bytes: &[u8], last: &[u8; 2], is_filled: bool) -> String {
    let letter = |number: u32| match (number & 63) as u8 {
        number @ 0..=25 => b'A' + number,
        number @ 26..=51 => b'a' + number - 26,
        number @ 52..=61 => b'0' + number - 52,
        number => last[usize::from(number - 62)],
    };
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let byte = |index| u32::from(part.get(index).copied().unwrap_or(0));
        let all = byte(0) << 16 | byte(1) << 8 | byte(2);
        for index in 0..4 {
            if index <= part.len() {
                out.push(letter(all >> (18 - 6 * index)).into());
            } else if is_filled {
                out.push('=');
            }
        }
    }
    out
}

/// `base64.decode(text)`: the bytes, whichever way they were written.
fn decode(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let letters = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(letters.len() / 4 * 3 + 3);
    let (mut all, mut bits) = (0_u32, 0);
    for (place, letter) in letters.chars().enumerate() {
        let number = match letter {
            'A'..='Z' => letter as u32 - 'A' as u32,
            'a'..='z' => letter as u32 - 'a' as u32 + 26,
            '0'..='9' => letter as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            // Letters are often broken into lines.
            '\n' | '\r' => continue,
            _ => {
                let letter = letter.escape_debug();
                let message = format!(
                    "`base64.decode()` can't read `{letter}` at {place}, which is no base64"
                );
                return Err(fault(Kind::Value, message));
            }
        };
        all = all << 6 | number;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((all >> bits) as u8);
        }
    }
    if bits == 6 {
        return Err(fault(Kind::Value, "`base64.decode()` can't read this: its end is missing"));
    }
    Ok(machine.heap.bytes(out))
}
