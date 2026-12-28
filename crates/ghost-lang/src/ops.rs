//! What the operators mean, in one place for the machine, the compiler's
//! constant folding and the library.
//!
//! Whole numbers are exact: a result too large to hold is a fault, never a
//! wrong answer.
#![deny(clippy::arithmetic_side_effects)]

use crate::fault::{Fault, Kind, Part};
use crate::tree::BinaryOp;
use crate::value::{Gc, Key, List, Map, Outcome, Value, whole};
use std::cmp::Ordering;
use std::rc::Rc;

/// The longest list one operation will make, a gigabyte's worth. Past this a
/// program is mistaken, and failing here is kinder than running out of memory.
pub(crate) const MAX_ITEMS: usize = 1 << 26;

/// The longest string one operation will make, in bytes.
pub(crate) const MAX_TEXT: usize = 1 << 30;

impl BinaryOp {
    /// How it is written.
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::Range => "..",
            BinaryOp::RangeBelow => "..<",
            BinaryOp::Is => "is",
        }
    }
}

#[cold]
pub(crate) fn fault(kind: Kind, message: impl Into<String>) -> Box<Fault> {
    Box::new(Fault::new(kind, message))
}

#[cold]
pub(crate) fn too_large(operator: &str) -> Box<Fault> {
    let message = format!("the result of `{operator}` is outside the range of whole numbers");
    let help = format!(
        "the largest whole number is {}; a decimal, such as `1.0`, goes further but is not exact",
        i64::MAX
    );
    Box::new(Fault::new(Kind::Value, message).with_help(help))
}

/// The two operands as decimals, if both are numbers.
#[inline(always)]
fn decimals(left: Value, right: Value) -> Option<(f64, f64)> {
    #[inline(always)]
    fn one(value: Value) -> Option<f64> {
        match value {
            Value::Integer(value) => Some(value as f64),
            Value::Decimal(value) => Some(value),
            _ => None,
        }
    }
    Some((one(left)?, one(right)?))
}

/// A number of either kind as a decimal.
#[inline(always)]
pub(crate) fn decimal(value: Value) -> f64 {
    match value {
        Value::Integer(value) => value as f64,
        Value::Decimal(value) => value,
        _ => f64::NAN,
    }
}

/// Arithmetic on two numbers, or `None` if they are not both numbers.
///
/// Always inlined, as whoever knows the operator beforehand then has code for that one only.
#[inline(always)]
pub(crate) fn arithmetic(operator: BinaryOp, left: Value, right: Value) -> Option<Outcome> {
    let (a, b) = decimals(left, right)?;
    if b == 0.0 {
        let problem = match operator {
            BinaryOp::Divide => Some("can't divide by zero"),
            BinaryOp::Remainder => Some("can't take the remainder of a division by zero"),
            _ => None,
        };
        if let Some(problem) = problem {
            return Some(Err(fault(Kind::Value, problem)));
        }
    }
    if let (Value::Integer(a), Value::Integer(b)) = (left, right) {
        let exact = match operator {
            BinaryOp::Add => a.checked_add(b),
            BinaryOp::Subtract => a.checked_sub(b),
            BinaryOp::Multiply => a.checked_mul(b),
            // The one case with no answer in range is the smallest number and -1,
            // whose remainder is still nought.
            BinaryOp::Remainder => Some(a.checked_rem(b).unwrap_or(0)),
            BinaryOp::Divide => return Some(Ok(Value::Decimal(a as f64 / b as f64))),
            _ => return None,
        };
        return Some(exact.map(Value::Integer).ok_or_else(|| too_large(operator.symbol())));
    }
    Some(Ok(Value::Decimal(match operator {
        BinaryOp::Add => a + b,
        BinaryOp::Subtract => a - b,
        BinaryOp::Multiply => a * b,
        BinaryOp::Divide => a / b,
        BinaryOp::Remainder => a % b,
        _ => return None,
    })))
}

/// `value++` or `value--`.
pub(crate) fn step(value: Value, increase: bool) -> Outcome {
    let symbol = if increase { "++" } else { "--" };
    let change = if increase { 1 } else { -1 };
    match value {
        Value::Integer(value) => {
            value.checked_add(change).map(Value::Integer).ok_or_else(|| too_large(symbol))
        }
        Value::Decimal(value) => Ok(Value::Decimal(value + change as f64)),
        _ => Err(refused(value, format!("can't use `{symbol}` on {}", value.described()))),
    }
}

/// `-value`.
pub(crate) fn negate(value: Value) -> Outcome {
    match value {
        Value::Integer(value) => {
            value.checked_neg().map(Value::Integer).ok_or_else(|| too_large("-"))
        }
        Value::Decimal(value) => Ok(Value::Decimal(-value)),
        _ => Err(refused(value, format!("can't negate {}", value.described()))),
    }
}

/// A number without its sign. `name` is what messages call this.
pub(crate) fn absolute(value: Value, name: &str) -> Outcome {
    match value {
        Value::Integer(value) => {
            value.checked_abs().map(Value::Integer).ok_or_else(|| too_large(name))
        }
        Value::Decimal(value) => Ok(Value::Decimal(value.abs())),
        _ => Ok(value),
    }
}

/// Rounds a decimal in the way it is given. One that is too large to hold as a
/// whole number, or is not a number, stays a decimal.
pub(crate) fn to_whole(value: Value, round: fn(f64) -> f64) -> Value {
    let Value::Decimal(number) = value else { return value };
    let number = round(number);
    whole(number).map_or(Value::Decimal(number), Value::Integer)
}

/// Rounds to a number of decimal places, or to a whole number for none. Fewer
/// than none is to tens, hundreds, and so on.
pub(crate) fn round(value: Value, places: i64, name: &str) -> Outcome {
    let number = match value {
        Value::Decimal(number) => number,
        Value::Integer(number) if places < 0 => {
            return match round_down_to(number, places.unsigned_abs()) {
                Some(rounded) => Ok(Value::Integer(rounded)),
                None => Err(too_large(name)),
            };
        }
        _ => return Ok(value),
    };
    if places == 0 {
        return Ok(to_whole(value, f64::round));
    }
    let shift = 10_f64.powi(places.clamp(-400, 400) as i32);
    let shifted = number * shift;
    Ok(Value::Decimal(if shift == 0.0 {
        0.0
    } else if shifted.is_finite() && shift.is_finite() {
        shifted.round() / shift
    } else {
        // It has no digits that far down.
        number
    }))
}

/// Rounds a whole number to so many noughts at the end.
fn round_down_to(number: i64, noughts: u64) -> Option<i64> {
    let Some(shift) = u32::try_from(noughts).ok().and_then(|noughts| 10_i128.checked_pow(noughts))
    else {
        return Some(0);
    };
    let number = i128::from(number);
    let past = number.checked_rem(shift)?;
    let up = if past.unsigned_abs().checked_mul(2)? >= shift.unsigned_abs() {
        shift.checked_mul(number.signum())?
    } else {
        0
    };
    number.checked_sub(past)?.checked_add(up)?.try_into().ok()
}

/// One number to the power of another. Whole numbers stay whole while the answer
/// fits, and become a decimal when it does not.
pub(crate) fn power(base: Value, exponent: Value) -> Value {
    if let (Value::Integer(base), Value::Integer(exponent @ 0..)) = (base, exponent)
        // Far enough up, only -1, 0 and 1 have an answer that fits, and all that
        // matters is whether the exponent is odd.
        && let exponent = u32::try_from(exponent).unwrap_or(64 | (exponent & 1) as u32)
        && let Some(answer) = base.checked_pow(exponent)
    {
        return Value::Integer(answer);
    }
    match decimals(base, exponent) {
        Some((base, exponent)) => Value::Decimal(base.powf(exponent)),
        None => Value::Null,
    }
}

/// The nearest number to a value that is between two others.
pub(crate) fn clamp(value: Value, low: Value, high: Value, name: &str) -> Outcome {
    let is_less =
        |a, b| -> Outcome<bool> { Ok(order(BinaryOp::Less, a, b)?.is_some_and(Ordering::is_lt)) };
    if is_less(high, low)? {
        let message =
            format!("`{name}` expects the lower bound to be no greater than the upper bound");
        return Err(fault(Kind::Value, message));
    }
    Ok(if is_less(value, low)? {
        low
    } else if is_less(high, value)? {
        high
    } else {
        value
    })
}

/// How two numbers, two strings or two dates compare. `Ok(None)` is a comparison with
/// `NaN`, which is false whichever way it is asked.
pub(crate) fn order(operator: BinaryOp, left: Value, right: Value) -> Outcome<Option<Ordering>> {
    match (left, right) {
        (Value::Integer(a), Value::Integer(b)) => Ok(Some(a.cmp(&b))),
        (Value::String(a), Value::String(b)) => Ok(Some((**a).cmp(&**b))),
        (Value::Date(a), Value::Date(b)) => Ok(Some((*a).cmp(&*b))),
        _ => match decimals(left, right) {
            Some((a, b)) => Ok(a.partial_cmp(&b)),
            None => Err(unsuited(operator, left, right)),
        },
    }
}

/// `left == right`, for either of the operators that ask it. Values of two types cannot be compared, except that
/// anything can be compared with null.
///
/// Not a part of what asks for it, which orders values as well and has to stay quick at that.
#[inline(never)]
pub(crate) fn equal(operator: BinaryOp, left: Value, right: Value) -> Outcome<bool> {
    if matches!(left, Value::Null) || matches!(right, Value::Null) {
        return Ok(matches!((left, right), (Value::Null, Value::Null)));
    }
    if left.type_name() != right.type_name() {
        return Err(unsuited(operator, left, right));
    }
    Ok(same(left, right))
}

/// Whether two values are equal, for any two values: by content for lists, maps,
/// sets, bytes, strings, dates and durations, by identity for the rest.
pub(crate) fn same(left: Value, right: Value) -> bool {
    match (left, right) {
        (Value::List(_), Value::List(_)) | (Value::Map(_), Value::Map(_)) => {
            same_contents(left, right)
        }
        _ => same_alone(left, right).unwrap_or(false),
    }
}

/// Compares two values that hold no others, or answers `None` for two
/// collections of one kind.
fn same_alone(left: Value, right: Value) -> Option<bool> {
    Some(match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Integer(a), Value::Integer(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b || **a == **b,
        // Reading a method twice from one instance makes two functions that are
        // the same in every way.
        (Value::Function(a), Value::Function(b)) => {
            a == b
                || !matches!(a.receiver, Value::Null)
                    && same_alone(a.receiver, b.receiver) == Some(true)
                    && a.home == b.home
                    && Rc::ptr_eq(&a.chunk, &b.chunk)
        }
        (Value::Native(a), Value::Native(b)) => a == b,
        (Value::Module(a), Value::Module(b)) => a == b,
        (Value::Class(a), Value::Class(b)) => a == b,
        (Value::Trait(a), Value::Trait(b)) => a == b,
        (Value::Maker(a), Value::Maker(b)) => a == b,
        (Value::Object(a), Value::Object(b)) => a.is(&b),
        (Value::Instance(a), Value::Instance(b)) => a == b,
        (Value::Date(a), Value::Date(b)) => *a == *b,
        (Value::Duration(a), Value::Duration(b)) => *a == *b,
        (Value::Set(a), Value::Set(b)) => {
            let is_in = |item| Key::new(item).is_some_and(|item| b.find(item).is_some());
            a == b || a.len() == b.len() && a.keys().into_iter().all(is_in)
        }
        (Value::Bytes(a), Value::Bytes(b)) => a == b || *a == *b,
        (Value::Matrix(a), Value::Matrix(b)) => a == b || *a == *b,
        (Value::Pattern(a), Value::Pattern(b)) => a.text == b.text,
        (Value::Html(a), Value::Html(b)) => **a == **b,
        (Value::List(_), Value::List(_)) | (Value::Map(_), Value::Map(_)) => return None,
        _ => decimals(left, right).is_some_and(|(a, b)| a == b),
    })
}

/// Compares collections to any depth, without recursion. A pair met before is
/// not compared again, which is what lets one that contains itself finish.
fn same_contents(left: Value, right: Value) -> bool {
    enum Pair {
        Lists(Gc<List>, Gc<List>),
        Maps(Gc<Map>, Gc<Map>),
    }
    let mut waiting = Vec::new();
    let mut met = std::collections::HashSet::new();
    let mut compare = |left: Value, right: Value, waiting: &mut Vec<Pair>| match (left, right) {
        (Value::List(a), Value::List(b)) => {
            if a != b && met.insert((a.address(), b.address())) {
                if a.len() != b.len() {
                    return false;
                }
                waiting.push(Pair::Lists(a, b));
            }
            true
        }
        (Value::Map(a), Value::Map(b)) => {
            if a != b && met.insert((a.address(), b.address())) {
                if a.len() != b.len() {
                    return false;
                }
                waiting.push(Pair::Maps(a, b));
            }
            true
        }
        _ => same_alone(left, right).unwrap_or(false),
    };
    if !compare(left, right, &mut waiting) {
        return false;
    }
    while let Some(pair) = waiting.pop() {
        let equal = match pair {
            Pair::Lists(a, b) => (0..a.len()).all(|index| match (a.get(index), b.get(index)) {
                (Some(a), Some(b)) => compare(a, b, &mut waiting),
                _ => false,
            }),
            Pair::Maps(a, b) => {
                let mut place = 0;
                std::iter::from_fn(|| a.next(&mut place)).all(|(key, value)| {
                    match Key::new(key).and_then(|key| b.get(key)) {
                        Some(other) => compare(value, other, &mut waiting),
                        None => false,
                    }
                })
            }
        };
        if !equal {
            return false;
        }
    }
    true
}

/// The first number of `left..<right` and how many there are.
pub(crate) fn range_below(left: Value, right: Value) -> Outcome<(i64, i64)> {
    let (first, count) = range(left, right)?;
    Ok((first, count.saturating_sub(1).max(0)))
}

/// The first number of `left..right` and how many there are.
pub(crate) fn range(left: Value, right: Value) -> Outcome<(i64, i64)> {
    if decimals(left, right).is_none() {
        return Err(unsuited(BinaryOp::Range, left, right));
    }
    let bound = |value: Value| match value {
        Value::Integer(value) => Ok(value),
        Value::Decimal(value) if whole(value).is_some() => Ok(value as i64),
        _ => Err(fault(Kind::Value, "both ends of a range have to be whole numbers")),
    };
    let (first, last) = (bound(left)?, bound(right)?);
    if first > last {
        return Ok((first, 0));
    }
    Ok((first, last.saturating_sub(first).saturating_add(1)))
}

/// The one operand of an operator that has no meaning for it.
#[cold]
fn refused(value: Value, message: String) -> Box<Fault> {
    Box::new(Fault::new(Kind::Type, message).about(Part::Operand, value))
}

/// An operator that has no meaning for its operands.
#[cold]
pub(crate) fn unsuited(operator: BinaryOp, left: Value, right: Value) -> Box<Fault> {
    Box::new(
        unsuited_items(operator, left, right).about(Part::Left, left).about(Part::Right, right),
    )
}

/// The same for values inside of the operands.
#[cold]
pub(crate) fn unsuited_items(operator: BinaryOp, left: Value, right: Value) -> Fault {
    use BinaryOp::{Add, Divide, Multiply, Range, RangeBelow, Remainder, Subtract};
    let kind = left.type_name();
    let alike = kind == right.type_name() && kind != "null";
    let (a, b) = if alike {
        (format!("one {kind}"), "another".to_string())
    } else {
        (left.described(), right.described())
    };
    let both = if alike {
        match kind {
            "matrix" => "two matrices".into(),
            _ => format!("two {kind}{}", if kind.ends_with('s') { "es" } else { "s" }),
        }
    } else {
        format!("{a} and {b}")
    };
    let mut fault = Fault::new(
        Kind::Type,
        match operator {
            Add => format!("can't add {both}"),
            Subtract if alike => format!("can't subtract {a} from {b}"),
            Subtract => format!("can't subtract {b} from {a}"),
            Multiply => format!("can't multiply {a} by {b}"),
            Divide => format!("can't divide {a} by {b}"),
            Remainder => format!("can't take the remainder of {both}"),
            Range | RangeBelow => format!("can't make a range from {a} to {b}"),
            _ if alike => format!("can't compare {both} with `{}`", operator.symbol()),
            _ => format!("can't compare {a} with {b}"),
        },
    );
    if let (Value::List(_), Value::List(_)) = (left, right) {
        let covers = "list arithmetic covers `+`, `-`, `*`, `/`, and `%`";
        fault = fault.with_help(format!("{covers}; to join two lists use `concat`"));
    }
    if let (Value::Date(_), Value::Date(_)) = (left, right) {
        let covers = "date arithmetic goes through the date module";
        fault = fault.with_help(format!("{covers} - addDays, differenceInDays, and the rest"));
    }
    fault
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use crate::value::Heap;

    fn integers(operator: BinaryOp, left: i64, right: i64) -> Option<i64> {
        match arithmetic(operator, Value::Integer(left), Value::Integer(right)) {
            Some(Ok(Value::Integer(value))) => Some(value),
            _ => None,
        }
    }

    #[test]
    fn whole_numbers_are_exact_or_refused() {
        assert_eq!(integers(BinaryOp::Add, i64::MAX - 1, 1), Some(i64::MAX));
        assert_eq!(integers(BinaryOp::Add, i64::MAX, 1), None);
        assert_eq!(integers(BinaryOp::Subtract, i64::MIN, 1), None);
        assert_eq!(integers(BinaryOp::Multiply, i64::MIN, -1), None);
        assert_eq!(integers(BinaryOp::Remainder, i64::MIN, -1), Some(0));
        assert_eq!(integers(BinaryOp::Remainder, -7, 3), Some(-1));
        assert!(negate(Value::Integer(i64::MIN)).is_err());
        assert!(step(Value::Integer(i64::MAX), true).is_err());
        assert!(step(Value::Integer(i64::MIN), false).is_err());
    }

    #[test]
    fn powers_are_exact_while_they_fit() {
        let power = |base, exponent| power(Value::Integer(base), Value::Integer(exponent));
        assert!(matches!(power(2, 62), Value::Integer(4_611_686_018_427_387_904)));
        assert!(matches!(power(-2, 63), Value::Integer(i64::MIN)));
        assert!(matches!(power(2, 63), Value::Decimal(9_223_372_036_854_775_808.0)));
        assert!(matches!(power(2, 129), Value::Decimal(big) if big > 1e38));
        assert!(matches!(power(-1, i64::MAX), Value::Integer(-1)));
        assert!(matches!(power(-1, i64::MAX - 1), Value::Integer(1)));
        assert!(matches!(power(0, 1000), Value::Integer(0)));
        assert!(matches!(power(2, -1), Value::Decimal(0.5)));
    }

    #[test]
    fn rounding_leaves_what_it_cannot_round() {
        let round = |number, places| match round(Value::Decimal(number), places, "").unwrap() {
            Value::Integer(number) => number as f64,
            Value::Decimal(number) => number,
            _ => unreachable!(),
        };
        assert_eq!(round(2.5, 0), 3.0);
        assert_eq!(round(-2.5, 0), -3.0);
        assert_eq!(round(2.34567, 2), 2.35);
        assert_eq!(round(1234.5, -2), 1200.0);
        assert_eq!(round(1e300, 20), 1e300);
        assert_eq!(round(1.5, i64::MAX), 1.5);
        assert_eq!(round(1.5, i64::MIN), 0.0);

        assert_eq!(round_down_to(1250, 2), Some(1300));
        assert_eq!(round_down_to(-1250, 2), Some(-1300));
        assert_eq!(round_down_to(1249, 2), Some(1200));
        assert_eq!(round_down_to(i64::MAX, 1), None);
        assert_eq!(round_down_to(i64::MAX, 38), Some(0));
        assert_eq!(round_down_to(i64::MIN, u64::MAX), Some(0));
    }

    #[test]
    fn a_range_knows_its_length() {
        let range = |a, b| range(Value::Integer(a), Value::Integer(b)).unwrap();
        assert_eq!(range(1, 3), (1, 3));
        assert_eq!(range(3, 3), (3, 1));
        assert_eq!(range(3, 1), (3, 0));
        assert_eq!(range(i64::MIN, i64::MAX), (i64::MIN, i64::MAX));
    }

    #[test]
    fn deep_and_circular_lists_compare_without_recursion() {
        let mut heap = Heap::default();
        let nest = |heap: &mut Heap| {
            // Deep enough to overflow a stack, except under Miri, which is slow.
            let depth = if cfg!(miri) { 100 } else { 100_000 };
            (0..depth).fold(Value::Integer(1), |inner, _| heap.list(vec![inner]))
        };
        let (a, b) = (nest(&mut heap), nest(&mut heap));
        assert!(same(a, b));

        let (c, d) = (heap.list(vec![Value::Null]), heap.list(vec![Value::Null]));
        let (Value::List(first), Value::List(second)) = (c, d) else { unreachable!() };
        first.set(&mut heap, 0, c);
        second.set(&mut heap, 0, d);
        assert!(same(c, d));
        second.push(Value::Null);
        assert!(!same(c, d));
    }
}
