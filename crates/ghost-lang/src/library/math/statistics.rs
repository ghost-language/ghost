//! What makes one answer of many numbers. They can be given one by one, in a
//! list, or in lists of lists.

use super::{TWO, exact, goes_past, in_a_row, is_nan, numbers};
use crate::display;
use crate::fault::{Fault, Kind};
use crate::library::list::sort_numbers;
use crate::library::{Args, Functions};
use crate::machine::Machine;
use crate::map::Entries;
use crate::ops::{decimal, fault};
use crate::tree::BinaryOp;
use crate::value::{Arity, Key, Outcome, Value};
use std::cmp::Ordering;

const SOME: Arity = Arity(1, u8::MAX);

pub(super) const METHODS: Functions = &[
    ("sum", "math.sum()", SOME, |machine, args| {
        total(&given(machine, args)?, BinaryOp::Add, args, |_| ())
    }),
    ("product", "math.product()", SOME, |machine, args| {
        total(&given(machine, args)?, BinaryOp::Multiply, args, |_| ())
    }),
    ("cumulativeSum", "math.cumulativeSum()", SOME, |machine, args| {
        let mut running = Vec::new();
        total(&given(machine, args)?, BinaryOp::Add, args, |sum| running.push(sum))?;
        in_a_row(machine, args, running)
    }),
    ("cumulativeProduct", "math.cumulativeProduct()", SOME, |machine, args| {
        let mut running = Vec::new();
        total(&given(machine, args)?, BinaryOp::Multiply, args, |product| running.push(product))?;
        in_a_row(machine, args, running)
    }),
    ("mean", "math.mean()", SOME, |machine, args| Ok(Value::Decimal(mean(&given(machine, args)?)))),
    ("median", "math.median()", SOME, |machine, args| {
        Ok(Value::Decimal(quantile(&given(machine, args)?, 0.5)))
    }),
    ("mode", "math.mode()", SOME, |machine, args| Ok(mode(&given(machine, args)?))),
    ("variance", "math.variance()", SOME, |machine, args| {
        Ok(Value::Decimal(variance(&given(machine, args)?, 0)))
    }),
    ("sampleVariance", "math.sampleVariance()", SOME, |machine, args| {
        Ok(Value::Decimal(variance(&at_least_two(machine, args)?, 1)))
    }),
    ("standardDeviation", "math.standardDeviation()", SOME, |machine, args| {
        Ok(Value::Decimal(variance(&given(machine, args)?, 0).sqrt()))
    }),
    ("sampleStandardDeviation", "math.sampleStandardDeviation()", SOME, |machine, args| {
        Ok(Value::Decimal(variance(&at_least_two(machine, args)?, 1).sqrt()))
    }),
    ("min", "math.min()", SOME, |machine, args| {
        Ok(furthest(BinaryOp::Less, &given(machine, args)?).1)
    }),
    ("max", "math.max()", SOME, |machine, args| {
        Ok(furthest(BinaryOp::Greater, &given(machine, args)?).1)
    }),
    ("argmin", "math.argmin()", SOME, |machine, args| {
        Ok(Value::Integer(furthest(BinaryOp::Less, &given(machine, args)?).0 as i64))
    }),
    ("argmax", "math.argmax()", SOME, |machine, args| {
        Ok(Value::Integer(furthest(BinaryOp::Greater, &given(machine, args)?).0 as i64))
    }),
    ("percentile", "math.percentile()", TWO, |machine, args| position(machine, args, 100.0)),
    ("quantile", "math.quantile()", TWO, |machine, args| position(machine, args, 1.0)),
    ("sort", "math.sort()", Arity(1, 2), |machine, args| {
        let given = numbers(machine, args, 0..1)?;
        let is_descending = args.count == 2 && machine.boolean(args, 1)?;
        in_a_row(machine, args, sort_numbers(given, is_descending))
    }),
    ("unique", "math.unique()", SOME, |machine, args| {
        let mut given = numbers(machine, args, 0..args.count)?;
        let (mut seen, mut has_nan) = (Entries::default(), false);
        given.retain(|&number| match Key::new(number) {
            Some(key) => {
                let is_new = seen.get(key).is_none();
                seen.set(key, Value::Null);
                is_new
            }
            None => !std::mem::replace(&mut has_nan, true),
        });
        in_a_row(machine, args, given)
    }),
];

/// All the numbers in the arguments, of which there has to be one.
fn given(machine: &Machine, args: Args) -> Outcome<Vec<Value>> {
    let given = numbers(machine, args, 0..args.count)?;
    if given.is_empty() { Err(nothing(args)) } else { Ok(given) }
}

#[cold]
pub(super) fn nothing(args: Args) -> Box<Fault> {
    fault(Kind::Value, format!("`{}` expects at least one value", args.name))
}

fn at_least_two(machine: &Machine, args: Args) -> Outcome<Vec<Value>> {
    let given = given(machine, args)?;
    if given.len() < 2 {
        return Err(fault(Kind::Value, format!("`{}` expects at least two values", args.name)));
    }
    Ok(given)
}

/// A sum or a product, showing how it stands after each number.
fn total(
    given: &[Value],
    operator: BinaryOp,
    args: Args,
    mut after_each: impl FnMut(Value),
) -> Outcome {
    let nothing_yet = Value::Integer(if operator == BinaryOp::Add { 0 } else { 1 });
    given.iter().try_fold(nothing_yet, |total, number| {
        let total = exact(operator, total, *number, args)?;
        after_each(total);
        Ok(total)
    })
}

fn mean(given: &[Value]) -> f64 {
    given.iter().fold(0.0, |total, number| total + decimal(*number)) / given.len() as f64
}

/// How far numbers are from their mean, squared. `fewer` is one for a sample,
/// which says less about how far all of them are.
fn variance(given: &[Value], fewer: usize) -> f64 {
    let mean = mean(given);
    let total = given.iter().fold(0.0, |total, number| {
        let apart = decimal(*number) - mean;
        total + apart * apart
    });
    total / (given.len() - fewer) as f64
}

/// The first of those that go furthest one way, and where it is.
fn furthest(way: BinaryOp, given: &[Value]) -> (usize, Value) {
    let mut best = (0, given[0]);
    for (index, number) in given.iter().enumerate().skip(1) {
        if goes_past(way, *number, best.1) {
            best = (index, *number);
        }
    }
    best
}

/// The number that is there most often, and the smallest of those if there are
/// several.
fn mode(given: &[Value]) -> Value {
    if let Some(number) = given.iter().find(|number| is_nan(**number)) {
        return *number;
    }
    let mut counts = Entries::default();
    let mut best = (given[0], 0);
    for number in given {
        let Some(key) = Key::new(*number) else { continue };
        let count = match counts.get(key) {
            Some(Value::Integer(count)) => count + 1,
            _ => 1,
        };
        counts.set(key, Value::Integer(count));
        if count > best.1 || count == best.1 && goes_past(BinaryOp::Less, *number, best.0) {
            best = (*number, count);
        }
    }
    best.0
}

/// `math.percentile()` and `math.quantile()`, where the end is `scale`.
fn position(machine: &Machine, args: Args, scale: f64) -> Outcome {
    let given = numbers(machine, args, 0..1)?;
    if given.is_empty() {
        return Err(nothing(args));
    }
    let at = decimal(machine.number(args, 1)?);
    if !(0.0..=scale).contains(&at) {
        let [end, got] = [scale, at].map(|number| display::text(Value::Decimal(number)));
        let message = format!("`{}` expects a position between 0 and {end}, got {got}", args.name);
        return Err(fault(Kind::Value, message));
    }
    Ok(Value::Decimal(quantile(&given, at / scale)))
}

/// What is a part of the way through numbers once they are in order, between the
/// two nearest if need be.
fn quantile(given: &[Value], part: f64) -> f64 {
    let mut given: Vec<f64> = given.iter().map(|number| decimal(*number)).collect();
    if given.iter().any(|number| number.is_nan()) {
        return f64::NAN;
    }
    let at = part * (given.len() - 1) as f64;
    let (below, past) = (at.floor() as usize, at.fract());
    // Only what is on either side of the place has to be in order.
    let order = |a: &f64, b: &f64| a.partial_cmp(b).unwrap_or(Ordering::Equal);
    let (_, low, above) = given.select_nth_unstable_by(below, order);
    let low = *low;
    if past == 0.0 {
        return low;
    }
    low + (above.iter().copied().fold(f64::INFINITY, f64::min) - low) * past
}
