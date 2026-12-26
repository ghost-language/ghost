//! `hex`: bytes as two digits each, and back.

use super::Args;
use crate::fault::Kind;
use crate::machine::Machine;
use crate::ops::{MAX_TEXT, fault};
use crate::value::{Arity, Outcome};

pub(super) const METHODS: super::Functions = &[
    ("decode", "hex.decode()", Arity(1, 1), decode),
    ("encode", "hex.encode()", Arity(1, 1), |machine, args| {
        let bytes = machine.content(args, 0)?;
        if bytes.len() > MAX_TEXT / 2 {
            return Err(super::string::too_long());
        }
        let digit = |number: u8| char::from(b"0123456789abcdef"[usize::from(number)]);
        machine.text(bytes.iter().flat_map(|byte| [digit(byte >> 4), digit(byte & 15)]).collect())
    }),
];

/// `hex.decode(text)`, whose letters may be large or small.
fn decode(machine: &mut Machine, args: Args) -> Outcome {
    let text = machine.string(args, 0)?;
    let mut digits = Vec::with_capacity(text.len());
    for (place, digit) in text.chars().enumerate() {
        let Some(number) = digit.to_digit(16) else {
            let digit = digit.escape_debug();
            let message =
                format!("`hex.decode()` can't read `{digit}` at {place}, which is no digit");
            return Err(fault(Kind::Value, message));
        };
        digits.push(number as u8);
    }
    if digits.len() % 2 == 1 {
        let message = format!(
            "`hex.decode()` can't read {} digits: every byte takes two of them",
            digits.len()
        );
        return Err(fault(Kind::Value, message));
    }
    Ok(machine.heap.bytes(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()))
}
