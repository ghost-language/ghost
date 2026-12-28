//! Arithmetic on whole lists.
//!
//! The rules are numpy's. Shapes are lined up from the right, and an axis of
//! length one, or one that is not there, repeats:
//!
//! ```text
//! [1, 2, 3] + 10                  the number goes with every element
//! [1, 2, 3] + [10, 20, 30]        the elements are paired off
//! [[1, 2], [3, 4]] + [10, 20]     the row goes with every row
//! ```
//!
//! `a + b` and `math.add(a, b)` both come here, so that they cannot disagree.

use crate::fault::{Fault, Kind, Part};
use crate::library::too_long;
use crate::ops::{self, MAX_ITEMS};
use crate::tree::BinaryOp;
use crate::value::{Gc, Heap, List, Outcome, Value};
use std::fmt::{self, Write};

/// How deeply lists can be nested and still be combined. Also what stops a list
/// that contains itself.
pub(crate) const MAX_RANK: usize = 32;

/// The length of a list at each level. A number has no levels.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    rank: usize,
    axes: [usize; MAX_RANK],
}

impl Shape {
    const NUMBER: Shape = Shape { rank: 0, axes: [1; MAX_RANK] };

    fn axes(&self) -> &[usize] {
        &self.axes[..self.rank]
    }

    /// The length of an axis counted from the right, or one where there is none.
    fn axis(&self, axis: usize) -> usize {
        if axis < self.rank { self.axes[self.rank - 1 - axis] } else { 1 }
    }
}

/// An operator on two values of which one at least is a list.
pub(crate) fn operate(heap: &mut Heap, operator: BinaryOp, left: Value, right: Value) -> Outcome {
    let complaint = format_args!("can't use `{}` on these values:", operator.symbol());
    // Each is a loop of its own, which doesn't ask for every number what to do with it.
    macro_rules! with {
        ($operator:expr) => {
            broadcast(heap, [left, right], complaint, &mut |[a, b]| {
                ops::arithmetic($operator, a, b)
                    .unwrap_or_else(|| Err(Box::new(ops::unsuited_items($operator, a, b))))
            })
        };
    }
    match operator {
        BinaryOp::Add => with!(BinaryOp::Add),
        BinaryOp::Subtract => with!(BinaryOp::Subtract),
        BinaryOp::Multiply => with!(BinaryOp::Multiply),
        BinaryOp::Divide => with!(BinaryOp::Divide),
        BinaryOp::Remainder => with!(BinaryOp::Remainder),
        _ => with!(operator),
    }
}

/// Applies an operation to its operands element by element. It is given one
/// number from each.
///
/// What begins a report about operands that do not go together is `complaint`.
pub(crate) fn broadcast<const N: usize>(
    heap: &mut Heap,
    operands: [Value; N],
    complaint: fmt::Arguments<'_>,
    operation: &mut impl FnMut([Value; N]) -> Outcome,
) -> Outcome {
    if let Some(items) = flat(operands, operation) {
        return Ok(heap.list(items));
    }
    let mismatch = |reason: String| Fault::new(Kind::Value, format!("{complaint} {reason}"));
    let mut shapes = [Shape::NUMBER; N];
    let mut result = Shape::NUMBER;
    for (index, (operand, shape)) in operands.iter().zip(&mut shapes).enumerate() {
        *shape = shape_of(*operand)
            .map_err(|reason| Box::new(mismatch(reason).about(Part::Argument(index), *operand)))?;
        result = combine(&result, shape).ok_or_else(|| {
            let (left, right) = (describe(&result), describe(shape));
            let fault = mismatch(format!("shapes {left} and {right} can't be combined"));
            let parts = operands.iter().enumerate();
            Box::new(parts.fold(fault, |fault, (index, operand)| {
                fault.about(Part::Argument(index), *operand)
            }))
        })?;
    }
    if is_too_large(&result) {
        return Err(too_long());
    }
    walk(heap, operands, &shapes, result.axes(), operation)
}

/// The answer for numbers and plain lists of them that are of one length, which is what nearly
/// all are. Whatever else there is, a failure too, is left to the rest, which has the reports.
#[inline(always)]
fn flat<const N: usize>(
    operands: [Value; N],
    operation: &mut impl FnMut([Value; N]) -> Outcome,
) -> Option<Vec<Value>> {
    let mut length = None;
    for operand in operands {
        match operand {
            Value::List(list) if *length.get_or_insert(list.len()) == list.len() => {}
            Value::Integer(_) | Value::Decimal(_) => {}
            _ => return None,
        }
    }
    let length = length.filter(|length| *length <= MAX_ITEMS)?;
    let mut items = Vec::with_capacity(length);
    for index in 0..length {
        let mut parts = operands;
        for part in &mut parts {
            if let Value::List(list) = *part {
                *part = list.get(index)?;
                if !matches!(part, Value::Integer(_) | Value::Decimal(_)) {
                    return None;
                }
            }
        }
        items.push(operation(parts).ok()?);
    }
    Some(items)
}

/// Goes through one level of the result, given what is left of each operand.
fn walk<const N: usize>(
    heap: &mut Heap,
    operands: [Value; N],
    shapes: &[Shape; N],
    axes: &[usize],
    operation: &mut impl FnMut([Value; N]) -> Outcome,
) -> Outcome {
    let Some((&length, inner)) = axes.split_first() else { return operation(operands) };
    if inner.is_empty()
        && let Some(items) = flat(operands, operation)
    {
        return Ok(heap.list(items));
    }
    let mut items = Vec::with_capacity(length);
    for index in 0..length {
        let mut parts = operands;
        for (part, shape) in parts.iter_mut().zip(shapes) {
            // One without this level goes with every element as it is.
            if shape.rank >= axes.len()
                && let Value::List(list) = *part
            {
                let repeats = shape.axis(inner.len()) == 1;
                *part = list.get(if repeats { 0 } else { index }).unwrap_or(Value::Null);
            }
        }
        items.push(walk(heap, parts, shapes, inner, operation)?);
    }
    Ok(heap.list(items))
}

/// A number, or a list of numbers or of rows of them, as rows and columns that lie one after
/// another.
pub(crate) fn table<T>(
    value: Value,
    of: impl Fn(f64) -> T,
) -> Result<(usize, usize, Vec<T>), String> {
    let shape = shape_of(value)?;
    let (rows, columns) = match *shape.axes() {
        [] => return Ok((1, 1, vec![of(ops::decimal(value))])),
        [columns] => (1, columns),
        [rows, columns] => (rows, columns),
        _ => return Err(format!("a matrix has two dimensions, and {} has more", describe(&shape))),
    };
    let mut numbers = Vec::with_capacity(rows * columns);
    let Value::List(list) = value else { unreachable!("it has a shape") };
    for item in items(list) {
        match item {
            Value::List(row) => numbers.extend(items(row).map(|item| of(ops::decimal(item)))),
            number => numbers.push(of(ops::decimal(number))),
        }
    }
    Ok((rows, columns, numbers))
}

fn combine(left: &Shape, right: &Shape) -> Option<Shape> {
    let rank = left.rank.max(right.rank);
    let mut combined = Shape { rank, ..Shape::NUMBER };
    for axis in 0..rank {
        combined.axes[rank - 1 - axis] = match (left.axis(axis), right.axis(axis)) {
            (a, b) if a == b => a,
            (1, other) | (other, 1) => other,
            _ => return None,
        };
    }
    Some(combined)
}

fn is_too_large(shape: &Shape) -> bool {
    let total = shape.axes().iter().try_fold(1_usize, |total, axis| total.checked_mul(*axis));
    total.is_none_or(|total| total > MAX_ITEMS)
}

/// Measures a value, or says why it has no shape.
fn shape_of(value: Value) -> Result<Shape, String> {
    // The first element of each level says what the rest should be.
    let mut shape = Shape::NUMBER;
    let mut first = Some(value);
    while let Some(value) = first {
        let Value::List(list) = value else { break };
        if shape.rank == MAX_RANK {
            return Err(too_deep());
        }
        shape.axes[shape.rank] = list.len();
        shape.rank += 1;
        first = list.get(0);
    }
    if is_too_large(&shape) {
        return Err(format!("they have more than {MAX_ITEMS} numbers"));
    }
    if fits(value, shape.axes()) { Ok(shape) } else { measure(value, 0) }
}

fn fits(value: Value, axes: &[usize]) -> bool {
    match (value, axes.split_first()) {
        (Value::List(list), Some((&length, []))) => {
            let is_number = |item| matches!(item, Value::Integer(_) | Value::Decimal(_));
            list.len() == length && items(list).all(is_number)
        }
        (Value::Integer(_) | Value::Decimal(_), None) => true,
        (Value::List(list), Some((&length, inner))) => {
            list.len() == length && items(list).all(|item| fits(item, inner))
        }
        _ => false,
    }
}

fn items(list: Gc<List>) -> impl Iterator<Item = Value> {
    (0..list.len()).filter_map(move |index| list.get(index))
}

/// Measures a value piece by piece, which finds the first reason it has no
/// shape. Slow, so only used when it is known that there is one.
fn measure(value: Value, depth: usize) -> Result<Shape, String> {
    let list = match value {
        Value::Integer(_) | Value::Decimal(_) => return Ok(Shape::NUMBER),
        Value::List(list) if depth < MAX_RANK => list,
        Value::List(_) => return Err(too_deep()),
        _ => {
            let got = value.described();
            return Err(format!("expected a number or a list of numbers, found {got}"));
        }
    };
    let mut inner = None;
    for item in items(list) {
        let shape = measure(item, depth + 1)?;
        if *inner.get_or_insert(shape) != shape {
            return Err("lists have to be rectangular to combine elementwise".into());
        }
    }
    let inner = inner.unwrap_or(Shape::NUMBER);
    let mut shape = Shape { rank: inner.rank + 1, ..Shape::NUMBER };
    shape.axes[0] = list.len();
    shape.axes[1..shape.rank].copy_from_slice(inner.axes());
    Ok(shape)
}

fn too_deep() -> String {
    format!("lists nested more than {MAX_RANK} deep can't be combined")
}

fn describe(shape: &Shape) -> String {
    let mut text = String::new();
    for (index, axis) in shape.axes().iter().enumerate() {
        let cross = if index > 0 { "×" } else { "" };
        write!(text, "{cross}{axis}").expect("writing to a string does not fail");
    }
    if text.is_empty() { "a number".into() } else { text }
}

/// The size of a matrix, as the shapes of lists are written.
pub(crate) fn describe_size(rows: usize, columns: usize) -> String {
    format!("{rows}×{columns}")
}
