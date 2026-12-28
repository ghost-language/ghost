//! `Bytes` and its methods.

use super::arguments::Args;
use super::{Functions, Listed, range};
use crate::bytes::MAX_BYTES;
use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::ops::{MAX_ITEMS, fault};
use crate::suggest::nearest;
use crate::value::{Arity, Bytes, Gc, Outcome, Value, whole};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

pub(super) const MAKE: Functions = &[("Bytes", "new Bytes()", Arity(0, 1), |machine, args| {
    let bytes = match machine.argument(args, 0) {
        Value::Null if args.count == 0 => Vec::new(),
        Value::List(list) => from_list(&list.snapshot())?,
        Value::Bytes(bytes) => bytes.read().clone(),
        Value::Integer(_) | Value::Decimal(_) => {
            let count = machine.integer(args, 0)?;
            let Ok(count) = usize::try_from(count) else {
                let message = format!("`new Bytes()` can't make {count} bytes");
                return Err(fault(Kind::Value, message));
            };
            check_length(count)?;
            vec![0; count]
        }
        other @ Value::String(_) => {
            let fault = args.refuse(0, "a number or a list", other);
            return Err(Box::new(fault.with_help("`text.toBytes()` answers the bytes of a text")));
        }
        other => return Err(args.refuse(0, "a number or a list", other)),
    };
    Ok(machine.heap.bytes(bytes))
})];

pub(super) const METHODS: Listed<Gc<Bytes>> = &[
    ("append", "bytes.append()", ONE, |machine, bytes, args| {
        let more = given(machine, args)?;
        put(machine, bytes, bytes.len(), &more)?;
        Ok(Value::Bytes(bytes))
    }),
    ("concat", "bytes.concat()", ONE, |machine, bytes, args| {
        let mut joined = bytes.read().clone();
        joined.extend_from_slice(&given(machine, args)?);
        check_length(joined.len())?;
        Ok(machine.heap.bytes(joined))
    }),
    ("contains", "bytes.contains()", ONE, |machine, bytes, args| {
        Ok(Value::Bool(place_of(machine, bytes, args)?.is_some()))
    }),
    ("indexOf", "bytes.indexOf()", ONE, |machine, bytes, args| {
        let place = place_of(machine, bytes, args)?;
        Ok(Value::Integer(place.map_or(-1, |place| place as i64)))
    }),
    ("isEmpty", "bytes.isEmpty()", NONE, |_, bytes, _| Ok(Value::Bool(bytes.len() == 0))),
    ("length", "bytes.length()", NONE, |_, bytes, _| Ok(Value::Integer(bytes.len() as i64))),
    ("push", "bytes.push()", ONE, |machine, bytes, args| {
        let byte = byte(machine.argument(args, 0))
            .map_err(|fault| Box::new(fault.about(Part::Argument(0), machine.argument(args, 0))))?;
        put(machine, bytes, bytes.len(), &[byte])?;
        Ok(Value::Integer(bytes.len() as i64))
    }),
    ("read", "bytes.read()", Arity(2, 2), |machine, bytes, args| {
        let (at, form) = (machine.integer(args, 0)?, form(machine, args, 1)?);
        let place = usize::try_from(at).ok().and_then(|at| Some(at..at.checked_add(form.size)?));
        let all = bytes.read();
        let Some(part) = place.and_then(|place| all.get(place)) else {
            let (name, size, length) = (form.said(), form.size, all.len());
            let plural = if size == 1 { "" } else { "s" };
            let message = format!(
                "`bytes.read()` can't read {name} at {at}: it takes {size} byte{plural}, and \
                 there are {length}"
            );
            return Err(fault(Kind::Index, message));
        };
        Ok(form.read(part))
    }),
    ("slice", "bytes.slice()", Arity(1, 2), |machine, bytes, args| {
        let from = machine.integer(args, 0)?;
        let to = if args.count == 2 { machine.integer(args, 1)? } else { bytes.len() as i64 };
        let (from, to) = range(args, from, to, bytes.len(), "bytes")?;
        let part = bytes.read()[from..to].to_vec();
        Ok(machine.heap.bytes(part))
    }),
    ("toList", "bytes.toList()", NONE, |machine, bytes, _| {
        if bytes.len() > MAX_ITEMS {
            return Err(super::too_long());
        }
        let items = bytes.read().iter().map(|byte| Value::Integer((*byte).into())).collect();
        Ok(machine.heap.list(items))
    }),
    ("toMatrix", "bytes.toMatrix()", Arity(2, 3), super::matrix::from_bytes),
    ("toText", "bytes.toText()", NONE, |machine, bytes, _| {
        let text = str::from_utf8(&bytes.read()).map(String::from).map_err(|why| {
            let at = why.valid_up_to();
            let message = format!("these bytes are not text from byte {at} on");
            fault(Kind::Value, message)
        })?;
        Ok(machine.heap.string(text))
    }),
    ("write", "bytes.write()", Arity(3, 3), |machine, bytes, args| {
        let (at, form) = (machine.integer(args, 0)?, form(machine, args, 1)?);
        let number = machine.number(args, 2)?;
        let Ok(at) = usize::try_from(at) else {
            let message = format!("`bytes.write()` can't write at {at}, which is before the start");
            return Err(fault(Kind::Index, message));
        };
        let (made, size) = form.write(number).ok_or_else(|| {
            let (name, got) = (form.said(), display::text(number));
            let message = format!("`bytes.write()` can't put {got} in {name}");
            let fault = Fault::new(Kind::Value, message).with_help(form.range());
            Box::new(fault.about(Part::Argument(2), number))
        })?;
        put(machine, bytes, at, &made[..size])?;
        Ok(Value::Bytes(bytes))
    }),
];

/// Writes over what is there, or makes room for it.
fn put(machine: &mut Machine, bytes: Gc<Bytes>, at: usize, more: &[u8]) -> Outcome<()> {
    check_length(at.saturating_add(more.len()))?;
    bytes.write(&mut machine.heap, at, more);
    Ok(())
}

/// A number that one byte can be.
pub(crate) fn byte(value: Value) -> Outcome<u8> {
    let number = match value {
        Value::Integer(number) => Some(number),
        Value::Decimal(number) => whole(number),
        other => {
            let message = format!("a byte has to be a number, got {}", other.described());
            return Err(fault(Kind::Type, message));
        }
    };
    number.and_then(|number| u8::try_from(number).ok()).ok_or_else(|| {
        let got = display::text(value);
        fault(Kind::Value, format!("a byte has to be a whole number from 0 to 255, got {got}"))
    })
}

fn from_list(items: &[Value]) -> Outcome<Vec<u8>> {
    items.iter().map(|item| byte(*item)).collect()
}

/// An argument that is bytes, in one way or another.
fn given(machine: &Machine, args: Args) -> Outcome<Vec<u8>> {
    Ok(match machine.argument(args, 0) {
        Value::Bytes(bytes) => bytes.read().clone(),
        Value::List(list) => from_list(&list.snapshot())?,
        Value::String(text) => text.as_bytes().to_vec(),
        other => return Err(args.refuse(0, "bytes, a list or a string", other)),
    })
}

/// Where a byte or a few of them are.
fn place_of(machine: &Machine, bytes: Gc<Bytes>, args: Args) -> Outcome<Option<usize>> {
    let all = bytes.read();
    if let value @ (Value::Integer(_) | Value::Decimal(_)) = machine.argument(args, 0) {
        let wanted = byte(value)?;
        return Ok(all.iter().position(|byte| *byte == wanted));
    }
    let wanted = given(machine, args)?;
    if wanted.is_empty() {
        return Ok(Some(0));
    }
    // From one place that has the first of them to the next.
    let mut from = 0;
    while let Some(next) = all[from..].iter().position(|byte| *byte == wanted[0]) {
        from += next;
        if all[from..].starts_with(&wanted) {
            return Ok(Some(from));
        }
        from += 1;
    }
    Ok(None)
}

fn check_length(length: usize) -> Outcome<()> {
    if length <= MAX_BYTES { Ok(()) } else { Err(too_long()) }
}

#[cold]
pub(crate) fn too_long() -> Box<Fault> {
    fault(Kind::Value, format!("there can't be more than {MAX_BYTES} bytes in one"))
}

/// How a number is written in bytes.
#[derive(Clone, Copy)]
struct Form {
    name: &'static str,
    size: usize,
    sort: Sort,
    /// Whether the largest part comes first, as it does on networks. Most files and every usual
    /// processor have it the other way round.
    is_big: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Signed,
    Unsigned,
    Float,
}

const FORMS: [Form; 16] = {
    use Sort::{Float, Signed, Unsigned};
    const fn form(name: &'static str, size: usize, sort: Sort, is_big: bool) -> Form {
        Form { name, size, sort, is_big }
    }
    [
        form("int8", 1, Signed, false),
        form("uint8", 1, Unsigned, false),
        form("int16", 2, Signed, false),
        form("uint16", 2, Unsigned, false),
        form("int32", 4, Signed, false),
        form("uint32", 4, Unsigned, false),
        form("int64", 8, Signed, false),
        form("float32", 4, Float, false),
        form("float64", 8, Float, false),
        form("int16be", 2, Signed, true),
        form("uint16be", 2, Unsigned, true),
        form("int32be", 4, Signed, true),
        form("uint32be", 4, Unsigned, true),
        form("int64be", 8, Signed, true),
        form("float32be", 4, Float, true),
        form("float64be", 8, Float, true),
    ]
};

fn form(machine: &Machine, args: Args, index: usize) -> Outcome<Form> {
    let text = machine.string(args, index)?;
    if let Some(form) = FORMS.iter().find(|form| *form.name == **text) {
        return Ok(*form);
    }
    let message = format!("`{}` does not know the form `{}`", args.name, &**text);
    let fault = Fault::new(Kind::Argument, message);
    let names = FORMS.iter().map(|form| form.name);
    let fault = match nearest(&text, names) {
        Some(meant) => fault.meaning(&format!("\"{meant}\"")),
        None => fault.with_help(
            "there are `int8`, `int16`, `int32`, `int64`, the same with a `u` in front up to 32, \
             `float32` and `float64`; `be` at the end puts the largest byte first",
        ),
    };
    Err(Box::new(fault.about(Part::Argument(index), Value::String(text))))
}

impl Form {
    fn said(self) -> String {
        format!("{} {}", if self.name.starts_with('i') { "an" } else { "a" }, self.name)
    }

    fn read(self, part: &[u8]) -> Value {
        let mut bits = 0_u64;
        for (place, byte) in part.iter().enumerate() {
            let place = if self.is_big { self.size - 1 - place } else { place };
            bits |= u64::from(*byte) << (place * 8);
        }
        let unused = 64 - self.size * 8;
        match self.sort {
            Sort::Unsigned => Value::Integer(bits as i64),
            // Brings the sign along.
            Sort::Signed => Value::Integer((bits << unused) as i64 >> unused),
            Sort::Float if self.size == 4 => Value::Decimal(f32::from_bits(bits as u32).into()),
            Sort::Float => Value::Decimal(f64::from_bits(bits)),
        }
    }

    /// The bytes of a number and how many of them count, or `None` if it does not fit.
    fn write(self, number: Value) -> Option<([u8; 8], usize)> {
        let bits = match (self.sort, number) {
            (Sort::Float, _) => {
                let number = match number {
                    Value::Decimal(number) => number,
                    Value::Integer(number) => number as f64,
                    _ => return None,
                };
                if self.size == 4 { u64::from((number as f32).to_bits()) } else { number.to_bits() }
            }
            _ => {
                let number = match number {
                    Value::Integer(number) => number,
                    Value::Decimal(number) => whole(number)?,
                    _ => return None,
                };
                let (low, high) = self.ends();
                (low..=high).contains(&number).then_some(number as u64)?
            }
        };
        let mut made = bits.to_le_bytes();
        if self.is_big {
            made[..self.size].reverse();
        }
        Some((made, self.size))
    }

    /// The least and the most that a whole number can be.
    fn ends(self) -> (i64, i64) {
        let bits = self.size * 8;
        match self.sort {
            Sort::Unsigned => (0, (1 << bits) - 1),
            _ => (i64::MIN >> (64 - bits), i64::MAX >> (64 - bits)),
        }
    }

    fn range(self) -> String {
        let (low, high) = self.ends();
        format!("it takes whole numbers from {low} to {high}")
    }
}
