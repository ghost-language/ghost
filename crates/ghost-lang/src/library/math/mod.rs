//! `ghost:math`.
//!
//! What works on one number is written for one number here, and works on lists
//! of them, element by element, because every such function goes through
//! [`each`]. What reads whole lists is in the files beside this one.

mod arrays;
mod product;
mod special;
mod statistics;
mod whole;

pub(super) use arrays::rows_given;

use super::number::{against_nought, is_even, is_finite, is_infinite, is_nan, is_whole};
use super::{Args, Functions, Properties, too_long};
use crate::broadcast::{MAX_RANK, broadcast};
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::matrix::{self, Form, Numbers, Real, with_numbers};
use crate::ops::{self, MAX_ITEMS, decimal, fault};
use crate::tree::BinaryOp;
use crate::value::{Arity, Outcome, Value};
use std::f64::consts;
use std::ops::Range;

const ONE: Arity = Arity(1, 1);
const TWO: Arity = Arity(2, 2);
const THREE: Arity = Arity(3, 3);

pub(super) const ALL: [Functions; 4] =
    [METHODS, statistics::METHODS, whole::METHODS, arrays::METHODS];

/// A method made of a function from decimals to a decimal.
macro_rules! decimals {
    ($name:literal, $x:ident => $answer:expr) => {
        ($name, concat!("math.", $name, "()"), ONE, |machine, args| {
            each(machine, args, |[$x]| {
                let $x = decimal($x);
                Ok(Value::Decimal($answer))
            })
        })
    };
    ($name:literal, $x:ident, $y:ident => $answer:expr) => {
        ($name, concat!("math.", $name, "()"), TWO, |machine, args| {
            each(machine, args, |[$x, $y]| {
                let ($x, $y) = (decimal($x), decimal($y));
                Ok(Value::Decimal($answer))
            })
        })
    };
    ($name:literal, $x:ident, $y:ident, $z:ident => $answer:expr) => {
        ($name, concat!("math.", $name, "()"), THREE, |machine, args| {
            each(machine, args, |[$x, $y, $z]| {
                let ($x, $y, $z) = (decimal($x), decimal($y), decimal($z));
                Ok(Value::Decimal($answer))
            })
        })
    };
}

/// A method that says whether something is true of a number.
macro_rules! test {
    ($name:literal, $x:ident => $answer:expr) => {
        ($name, concat!("math.", $name, "()"), ONE, |machine, args| {
            each(machine, args, |[$x]| Ok(Value::Bool($answer)))
        })
    };
}

const METHODS: Functions = &[
    // Signs and rounding
    ("abs", "math.abs()", ONE, |machine, args| {
        each(machine, args, |[x]| ops::absolute(x, args.name))
    }),
    ("sign", "math.sign()", ONE, |machine, args| each(machine, args, |[x]| Ok(sign(x)))),
    ("floor", "math.floor()", ONE, |machine, args| {
        each(machine, args, |[x]| Ok(ops::to_whole(x, f64::floor)))
    }),
    ("ceil", "math.ceil()", ONE, |machine, args| {
        each(machine, args, |[x]| Ok(ops::to_whole(x, f64::ceil)))
    }),
    ("truncate", "math.truncate()", ONE, |machine, args| {
        each(machine, args, |[x]| Ok(ops::to_whole(x, f64::trunc)))
    }),
    ("round", "math.round()", Arity(1, 2), |machine, args| {
        let places = if args.count == 2 { machine.integer(args, 1)? } else { 0 };
        let number = machine.argument(args, 0);
        over(machine, args, [number], |[x]| ops::round(x, places, args.name))
    }),
    // Powers, roots and logarithms
    decimals!("sqrt", x => x.sqrt()),
    decimals!("cbrt", x => x.cbrt()),
    ("square", "math.square()", ONE, |machine, args| {
        each(machine, args, |[x]| exact(BinaryOp::Multiply, x, x, args))
    }),
    ("reciprocal", "math.reciprocal()", ONE, |machine, args| {
        each(machine, args, |[x]| divide(BinaryOp::Divide, Value::Integer(1), x, args))
    }),
    decimals!("exp", x => x.exp()),
    decimals!("exp2", x => x.exp2()),
    decimals!("expm1", x => x.exp_m1()),
    decimals!("log2", x => x.log2()),
    decimals!("log10", x => x.log10()),
    decimals!("log1p", x => x.ln_1p()),
    ("log", "math.log()", Arity(1, 2), |machine, args| {
        let number = machine.argument(args, 0);
        if args.count == 1 {
            return over(machine, args, [number], |[x]| Ok(Value::Decimal(decimal(x).ln())));
        }
        let base = decimal(machine.number(args, 1)?).ln();
        over(machine, args, [number], |[x]| Ok(Value::Decimal(decimal(x).ln() / base)))
    }),
    ("pow", "math.pow()", TWO, |machine, args| each(machine, args, |[x, y]| Ok(ops::power(x, y)))),
    decimals!("hypot", x, y => x.hypot(y)),
    // Trigonometry, in radians
    decimals!("sin", x => x.sin()),
    decimals!("cos", x => x.cos()),
    decimals!("tan", x => x.tan()),
    decimals!("asin", x => x.asin()),
    decimals!("acos", x => x.acos()),
    decimals!("atan", x => x.atan()),
    decimals!("atan2", y, x => y.atan2(x)),
    decimals!("sinh", x => x.sinh()),
    decimals!("cosh", x => x.cosh()),
    decimals!("tanh", x => x.tanh()),
    decimals!("asinh", x => x.asinh()),
    decimals!("acosh", x => x.acosh()),
    decimals!("atanh", x => x.atanh()),
    decimals!("degrees", x => x * 180.0 / consts::PI),
    decimals!("radians", x => x * consts::PI / 180.0),
    // For statistics
    decimals!("gamma", x => special::gamma(x)),
    decimals!("logGamma", x => special::log_gamma(x)),
    decimals!("erf", x => special::erf(x)),
    decimals!("erfc", x => special::erfc(x)),
    // Arithmetic
    ("add", "math.add()", TWO, |machine, args| {
        each(machine, args, |[x, y]| exact(BinaryOp::Add, x, y, args))
    }),
    ("subtract", "math.subtract()", TWO, |machine, args| {
        each(machine, args, |[x, y]| exact(BinaryOp::Subtract, x, y, args))
    }),
    ("multiply", "math.multiply()", TWO, |machine, args| {
        each(machine, args, |[x, y]| exact(BinaryOp::Multiply, x, y, args))
    }),
    ("divide", "math.divide()", TWO, |machine, args| {
        each(machine, args, |[x, y]| divide(BinaryOp::Divide, x, y, args))
    }),
    ("mod", "math.mod()", TWO, |machine, args| {
        each(machine, args, |[x, y]| divide(BinaryOp::Remainder, x, y, args))
    }),
    decimals!("remainder", x, y => special::remainder(x, y)),
    decimals!("copySign", x, y => x.copysign(y)),
    ("maximum", "math.maximum()", TWO, |machine, args| {
        each(machine, args, |[x, y]| Ok(if goes_past(BinaryOp::Greater, y, x) { y } else { x }))
    }),
    ("minimum", "math.minimum()", TWO, |machine, args| {
        each(machine, args, |[x, y]| Ok(if goes_past(BinaryOp::Less, y, x) { y } else { x }))
    }),
    // What is true of a number
    test!("isNaN", x => is_nan(x)),
    test!("isFinite", x => is_finite(x)),
    test!("isInfinite", x => is_infinite(x)),
    test!("isInteger", x => is_whole(x)),
    test!("isEven", x => is_even(x) == Some(true)),
    test!("isOdd", x => is_even(x) == Some(false)),
    test!("isNegative", x => against_nought(x).is_some_and(|order| order.is_lt())),
    test!("isPositive", x => against_nought(x).is_some_and(|order| order.is_gt())),
    test!("isZero", x => against_nought(x).is_some_and(|order| order.is_eq())),
    ("isClose", "math.isClose()", Arity(2, 3), |machine, args| {
        // Enough to take up the rounding of a few operations.
        let mut leeway = Value::Decimal(1e-9);
        if args.count == 3 {
            leeway = machine.number(args, 2)?;
        }
        let numbers = [machine.argument(args, 0), machine.argument(args, 1), leeway];
        over(machine, args, numbers, |numbers| {
            let [x, y, leeway] = numbers.map(decimal);
            let apart = (x - y).abs();
            let size = x.abs().max(y.abs());
            Ok(Value::Bool(x == y || apart <= leeway || apart <= leeway * size))
        })
    }),
    // Between two bounds
    ("clamp", "math.clamp()", THREE, |machine, args| {
        each(machine, args, |[x, low, high]| ops::clamp(x, low, high, args.name))
    }),
    decimals!("lerp", from, to, amount => from + (to - from) * amount),
    decimals!("smoothstep", low, high, x => {
        if low == high {
            if x < low { 0.0 } else { 1.0 }
        } else {
            eased(((x - low) / (high - low)).clamp(0.0, 1.0))
        }
    }),
    // Randomness
    ("noise", "math.noise()", Arity(1, 2), |machine, args| {
        let x = decimal(machine.number(args, 0)?);
        let y = if args.count == 2 { decimal(machine.number(args, 1)?) } else { 0.0 };
        Ok(Value::Decimal(noise(x, y)))
    }),
];

macro_rules! constants {
    ($($name:literal => $value:expr,)*) => { &[$(($name, |_| Ok($value)),)*] };
}

pub(super) const CONSTANTS: Properties = constants! {
    "pi" => Value::Decimal(consts::PI),
    "tau" => Value::Decimal(consts::TAU),
    "e" => Value::Decimal(consts::E),
    "phi" => Value::Decimal(consts::GOLDEN_RATIO),
    "sqrt2" => Value::Decimal(consts::SQRT_2),
    "sqrtPi" => Value::Decimal(1.772_453_850_905_516),
    "ln2" => Value::Decimal(consts::LN_2),
    "ln10" => Value::Decimal(consts::LN_10),
    "log2e" => Value::Decimal(consts::LOG2_E),
    "log10e" => Value::Decimal(consts::LOG10_E),
    "epsilon" => Value::Decimal(f64::EPSILON),
    "smallestNumber" => Value::Decimal(5e-324),
    "largestNumber" => Value::Decimal(f64::MAX),
    "infinity" => Value::Decimal(f64::INFINITY),
    "nan" => Value::Decimal(f64::NAN),
    "largestInteger" => Value::Integer(i64::MAX),
    "smallestInteger" => Value::Integer(i64::MIN),
};

/// Whether the module has a function of this name.
pub(crate) fn has(name: &str) -> bool {
    ALL.iter().copied().flatten().any(|function| function.0 == name)
}

/// Applies an operation on numbers to the arguments, which can be lists.
#[inline(always)]
fn each<const N: usize>(
    machine: &mut Machine,
    args: Args,
    operation: impl FnMut([Value; N]) -> Outcome,
) -> Outcome {
    let values = std::array::from_fn(|index| machine.argument(args, index));
    over(machine, args, values, operation)
}

/// The same, where the values are not the arguments just as they are.
#[inline(always)]
fn over<const N: usize>(
    machine: &mut Machine,
    args: Args,
    values: [Value; N],
    mut operation: impl FnMut([Value; N]) -> Outcome,
) -> Outcome {
    if values.iter().all(|value| matches!(value, Value::Integer(_) | Value::Decimal(_))) {
        return operation(values);
    }
    let complaint = format_args!("`{}`", args.name);
    if values.iter().any(|value| matches!(value, Value::Matrix(_))) {
        return matrix::each(&mut machine.heap, values, complaint, &mut operation);
    }
    broadcast(&mut machine.heap, values, complaint, &mut operation)
}

/// Arithmetic that can only go wrong by being too large.
#[inline(always)]
fn exact(operator: BinaryOp, left: Value, right: Value, args: Args) -> Outcome {
    let answer = ops::arithmetic(operator, left, right).unwrap_or(Ok(Value::Null));
    answer.map_err(|_| ops::too_large(args.name))
}

fn divide(operator: BinaryOp, left: Value, right: Value, args: Args) -> Outcome {
    let answer = ops::arithmetic(operator, left, right).unwrap_or(Ok(Value::Null));
    answer.map_err(|_| fault(Kind::Value, format!("`{}` can't divide by zero", args.name)))
}

fn sign(x: Value) -> Value {
    against_nought(x).map_or(x, |order| Value::Integer(order as i64))
}

/// Whether a number is further that way than the best so far. One that is not a
/// number is past everything, so that it is not lost.
fn goes_past(way: BinaryOp, number: Value, best: Value) -> bool {
    if is_nan(number) || is_nan(best) {
        return !is_nan(best);
    }
    let order = ops::order(way, number, best).ok().flatten();
    order.is_some_and(|order| if way == BinaryOp::Greater { order.is_gt() } else { order.is_lt() })
}

/// Reads arguments as one run of numbers, however deep in lists they are.
fn numbers(machine: &Machine, args: Args, which: Range<usize>) -> Outcome<Vec<Value>> {
    let mut found = Vec::new();
    for index in which {
        let given = machine.argument(args, index);
        gather(args, given, 0, &mut found)
            .map_err(|fault| Box::new(fault.about(Part::Argument(index), given)))?;
    }
    Ok(found)
}

fn gather(args: Args, value: Value, depth: usize, found: &mut Vec<Value>) -> Outcome<()> {
    match value {
        Value::Integer(_) | Value::Decimal(_) if found.len() < MAX_ITEMS => found.push(value),
        Value::Integer(_) | Value::Decimal(_) => return Err(too_long()),
        Value::Matrix(matrix) if found.len() + matrix.read().len() <= MAX_ITEMS => {
            with_numbers!(&*matrix.read(), numbers => {
                found.extend(numbers.iter().map(|number| Value::Decimal(number.double())));
            });
        }
        Value::Matrix(_) => return Err(too_long()),
        Value::List(_) if depth == MAX_RANK => return Err(too_deep(args)),
        Value::List(list) => {
            for index in 0..list.len() {
                gather(args, list.get(index).unwrap_or(Value::Null), depth + 1, found)?;
            }
        }
        _ => {
            let got = value.described();
            let message = format!("`{}` expects numbers or lists of numbers, got {got}", args.name);
            return Err(fault(Kind::Argument, message));
        }
    }
    Ok(())
}

/// The form that the answer has, if one of the arguments is a matrix.
fn form_of(machine: &Machine, args: Args) -> Outcome<Option<Form>> {
    let values = (0..args.count).map(|index| machine.argument(args, index));
    matrix::form_of(values, format_args!("`{}` can't do this:", args.name))
}

/// Numbers in a row: a list, or a matrix with one row if one was given.
fn in_a_row(machine: &mut Machine, args: Args, numbers: Vec<Value>) -> Outcome {
    let Some(form) = form_of(machine, args)? else { return Ok(machine.heap.list(numbers)) };
    let numbers: Vec<f64> = numbers.into_iter().map(decimal).collect();
    Ok(machine.heap.matrix(1, numbers.len(), Numbers::of(form, numbers)))
}

/// Also what a list that contains itself comes to.
#[cold]
fn too_deep(args: Args) -> Box<Fault> {
    let message = format!("`{}` can't read lists nested more than {MAX_RANK} deep", args.name);
    fault(Kind::Value, message)
}

/// Interpolation that starts and ends slowly, for something from nought to one.
fn eased(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

/// Numbers from nought to one that belong to points on a plane and change
/// smoothly between them. The same point always has the same one.
fn noise(x: f64, y: f64) -> f64 {
    fn corner(x: i64, y: i64) -> f64 {
        let mixed = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        let mixed = (mixed ^ (mixed >> 33)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        ((mixed ^ (mixed >> 33)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (eased(x - left), eased(y - top));
    let (left, top) = (left as i64, top as i64);
    let (right, bottom) = (left.wrapping_add(1), top.wrapping_add(1));
    let row = |y| {
        let start = corner(left, y);
        start + (corner(right, y) - start) * across
    };
    let above = row(top);
    above + (row(bottom) - above) * down
}
