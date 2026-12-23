//! The methods of a number.

use super::Listed;
use crate::fault::Kind;
use crate::ops::{self, fault};
use crate::value::{Arity, Outcome, Value};
use std::cmp::Ordering;

const NONE: Arity = Arity(0, 0);

pub(super) const METHODS: Listed<Value> = &[
    ("abs", "number.abs()", NONE, |_, number, args| ops::absolute(number, args.name)),
    ("ceil", "number.ceil()", NONE, |_, number, _| Ok(ops::to_whole(number, f64::ceil))),
    ("clamp", "number.clamp()", Arity(2, 2), |machine, number, args| {
        ops::clamp(number, machine.number(args, 0)?, machine.number(args, 1)?, args.name)
    }),
    ("floor", "number.floor()", NONE, |_, number, _| Ok(ops::to_whole(number, f64::floor))),
    ("isEven", "number.isEven()", NONE, |_, number, _| {
        Ok(Value::Bool(is_even(number) == Some(true)))
    }),
    ("isFinite", "number.isFinite()", NONE, |_, number, _| Ok(Value::Bool(is_finite(number)))),
    ("isInfinite", "number.isInfinite()", NONE, |_, number, _| {
        Ok(Value::Bool(is_infinite(number)))
    }),
    ("isInteger", "number.isInteger()", NONE, |_, number, _| Ok(Value::Bool(is_whole(number)))),
    ("isNaN", "number.isNaN()", NONE, |_, number, _| Ok(Value::Bool(is_nan(number)))),
    ("isNegative", "number.isNegative()", NONE, |_, number, _| {
        Ok(Value::Bool(against_nought(number) == Some(Ordering::Less)))
    }),
    ("isOdd", "number.isOdd()", NONE, |_, number, _| {
        Ok(Value::Bool(is_even(number) == Some(false)))
    }),
    ("isPositive", "number.isPositive()", NONE, |_, number, _| {
        Ok(Value::Bool(against_nought(number) == Some(Ordering::Greater)))
    }),
    ("isZero", "number.isZero()", NONE, |_, number, _| {
        Ok(Value::Bool(against_nought(number) == Some(Ordering::Equal)))
    }),
    ("pow", "number.pow()", Arity(1, 1), |machine, number, args| {
        Ok(ops::power(number, machine.number(args, 0)?))
    }),
    ("round", "number.round()", Arity(0, 1), |machine, number, args| {
        let places = if args.count == 1 { machine.integer(args, 0)? } else { 0 };
        ops::round(number, places, args.name)
    }),
];

/// Whether a number is even, if it has no fraction.
pub(super) fn is_even(number: Value) -> Option<bool> {
    match number {
        Value::Integer(number) => Some(number & 1 == 0),
        Value::Decimal(number) if number.is_finite() && number.trunc() == number => {
            Some(number % 2.0 == 0.0)
        }
        _ => None,
    }
}

pub(super) fn is_whole(number: Value) -> bool {
    is_even(number).is_some()
}

pub(super) fn is_finite(number: Value) -> bool {
    !matches!(number, Value::Decimal(number) if !number.is_finite())
}

pub(super) fn is_infinite(number: Value) -> bool {
    matches!(number, Value::Decimal(number) if number.is_infinite())
}

pub(super) fn is_nan(number: Value) -> bool {
    matches!(number, Value::Decimal(number) if number.is_nan())
}

/// On which side of nought a number is, unless it is not a number.
pub(super) fn against_nought(number: Value) -> Option<Ordering> {
    match number {
        Value::Integer(number) => Some(number.cmp(&0)),
        Value::Decimal(number) => number.partial_cmp(&0.0),
        _ => None,
    }
}

/// A number as text, by the rules for writing one in a program, but with a sign
/// and spaces allowed around it.
pub(super) fn parse(text: &str) -> Outcome {
    let trimmed = text.trim();
    if let Ok(whole) = trimmed.parse::<i64>() {
        return Ok(Value::Integer(whole));
    }
    // Rust also reads names, such as `inf`.
    let is_plain = trimmed.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c));
    match trimmed.parse::<f64>() {
        Ok(number) if is_plain && number.is_finite() => Ok(Value::Decimal(number)),
        _ => {
            let message = format!("`string.toNumber()` cannot read `{text}` as a number");
            let help =
                "a number is digits, optionally with a sign, a decimal point, or an exponent";
            let mut fault = fault(Kind::Value, message);
            *fault = fault.with_help(help);
            Err(fault)
        }
    }
}
