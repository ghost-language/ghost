//! The methods of a number.

use super::Listed;
use crate::fault::Kind;
use crate::ops::{self, fault};
use crate::tree::BinaryOp;
use crate::value::{Arity, Outcome, Value};

const NONE: Arity = Arity(0, 0);

pub(super) const METHODS: Listed<Value> = &[
    ("abs", "number.abs()", NONE, |_, number, args| ops::absolute(number, args.name)),
    ("ceil", "number.ceil()", NONE, |_, number, _| Ok(ops::to_whole(number, f64::ceil))),
    ("clamp", "number.clamp()", Arity(2, 2), |machine, number, args| {
        ops::clamp(number, machine.number(args, 0)?, machine.number(args, 1)?, args.name)
    }),
    ("floor", "number.floor()", NONE, |_, number, _| Ok(ops::to_whole(number, f64::floor))),
    ("isEven", "number.isEven()", NONE, |_, number, _| Ok(Value::Bool(parity(number) == Some(0)))),
    ("isFinite", "number.isFinite()", NONE, |_, number, _| {
        Ok(Value::Bool(!matches!(number, Value::Decimal(number) if !number.is_finite())))
    }),
    ("isInfinite", "number.isInfinite()", NONE, |_, number, _| {
        Ok(Value::Bool(matches!(number, Value::Decimal(number) if number.is_infinite())))
    }),
    ("isInteger", "number.isInteger()", NONE, |_, number, _| {
        Ok(Value::Bool(parity(number).is_some()))
    }),
    ("isNaN", "number.isNaN()", NONE, |_, number, _| {
        Ok(Value::Bool(matches!(number, Value::Decimal(number) if number.is_nan())))
    }),
    ("isNegative", "number.isNegative()", NONE, |_, number, _| {
        against_nought(BinaryOp::Less, number)
    }),
    ("isOdd", "number.isOdd()", NONE, |_, number, _| Ok(Value::Bool(parity(number) == Some(1)))),
    ("isPositive", "number.isPositive()", NONE, |_, number, _| {
        against_nought(BinaryOp::Greater, number)
    }),
    ("isZero", "number.isZero()", NONE, |_, number, _| {
        Ok(Value::Bool(ops::same(number, Value::Integer(0))))
    }),
    ("pow", "number.pow()", Arity(1, 1), |machine, number, args| {
        Ok(ops::power(number, machine.number(args, 0)?))
    }),
    ("round", "number.round()", Arity(0, 1), |machine, number, args| {
        let places = if args.count == 1 { machine.integer(args, 0)? } else { 0 };
        Ok(ops::round(number, places))
    }),
];

/// What is left after dividing by two, for a number with no fraction.
fn parity(number: Value) -> Option<u8> {
    match number {
        Value::Integer(number) => Some((number & 1) as u8),
        Value::Decimal(number) if number.is_finite() && number.trunc() == number => {
            Some(u8::from(number % 2.0 != 0.0))
        }
        _ => None,
    }
}

fn against_nought(operator: BinaryOp, number: Value) -> Outcome {
    let order = ops::order(operator, number, Value::Integer(0))?;
    Ok(Value::Bool(order.is_some_and(|order| match operator {
        BinaryOp::Less => order.is_lt(),
        _ => order.is_gt(),
    })))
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
