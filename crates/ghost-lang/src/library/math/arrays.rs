//! Lists of numbers as vectors, and lists of those as matrices.

use super::product::{Wide, product};
use super::{ONE, TWO, form_of, in_a_row, numbers, too_deep};
use crate::broadcast::MAX_RANK;
use crate::fault::Kind;
use crate::library::{Args, Functions, too_long};
use crate::machine::Machine;
use crate::matrix::{Form, Lent, Numbers, Real};
use crate::ops::{MAX_ITEMS, decimal, fault};
use crate::value::{Arity, Gc, List, Outcome, Value};

pub(super) const METHODS: Functions = &[
    // Making them
    ("arange", "math.arange()", Arity(1, 3), arange),
    ("linspace", "math.linspace()", Arity(3, 3), linspace),
    ("zeros", "math.zeros()", Arity(1, 2), |machine, args| {
        filled(machine, args, args.count, Value::Integer(0))
    }),
    ("ones", "math.ones()", Arity(1, 2), |machine, args| {
        filled(machine, args, args.count, Value::Integer(1))
    }),
    ("full", "math.full()", Arity(2, 3), |machine, args| {
        let last = args.count - 1;
        let fill = machine.number(args, last)?;
        filled(machine, args, last, fill)
    }),
    ("identity", "math.identity()", ONE, |machine, args| {
        let size = size(args, "a size", machine.integer(args, 0)?)?;
        check_size(size, size)?;
        let row = |row| (0..size).map(move |column| Value::Integer(i64::from(row == column)));
        Ok(rows(machine, size, |index| row(index).collect()))
    }),
    // Rearranging them
    ("reshape", "math.reshape()", Arity(2, 3), reshape),
    ("flatten", "math.flatten()", Arity(1, u8::MAX), |machine, args| {
        let numbers = numbers(machine, args, 0..args.count)?;
        in_a_row(machine, args, numbers)
    }),
    ("shape", "math.shape()", ONE, |machine, args| {
        if let Value::Matrix(matrix) = machine.argument(args, 0) {
            let lengths = [matrix.rows, matrix.columns];
            return Ok(machine.heap.list(lengths.map(|it| Value::Integer(it as i64)).to_vec()));
        }
        let list = machine.list(args, 0)?;
        let lengths = shape(args, list, 0, &mut 0)?;
        let lengths = lengths.into_iter().map(|length| Value::Integer(length as i64));
        Ok(machine.heap.list(lengths.collect()))
    }),
    ("transpose", "math.transpose()", ONE, |machine, args| {
        if let Value::Matrix(matrix) = machine.argument(args, 0) {
            let (rows, columns) = (matrix.rows, matrix.columns);
            let turned = match &*matrix.read() {
                Numbers::Single(numbers) => Numbers::Single(turned(numbers, rows, columns)),
                Numbers::Double(numbers) => Numbers::Double(turned(numbers, rows, columns)),
            };
            return Ok(machine.heap.matrix(columns, rows, turned));
        }
        let Given { width, items, is_vector, .. } = matrix(machine, args, 0, |number| number)?;
        if is_vector {
            return Ok(machine.heap.list(items));
        }
        Ok(rows(machine, width, |column| {
            items.iter().skip(column).step_by(width).copied().collect()
        }))
    }),
    // Vectors
    ("dot", "math.dot()", TWO, multiply),
    ("matmul", "math.matmul()", TWO, multiply),
    ("cross", "math.cross()", TWO, |machine, args| {
        let (a, b) = (vector(machine, args, 0)?, vector(machine, args, 1)?);
        match (&a[..], &b[..]) {
            (&[a, b], &[c, d]) => Ok(Value::Decimal(a * d - b * c)),
            (&[a, b, c], &[d, e, f]) => {
                let cross = [b * f - c * e, c * d - a * f, a * e - b * d];
                in_a_row(machine, args, cross.map(Value::Decimal).to_vec())
            }
            _ => {
                let expected =
                    "expects two vectors of the same length, either both of 2 or both of 3";
                Err(fault(Kind::Value, format!("`{}` {expected}", args.name)))
            }
        }
    }),
    ("outer", "math.outer()", TWO, |machine, args| {
        let (a, b) = (vector(machine, args, 0)?, vector(machine, args, 1)?);
        check_size(a.len(), b.len())?;
        if let Some(form) = form_of(machine, args)? {
            let products = a.iter().flat_map(|a| b.iter().map(move |b| a * b)).collect();
            return Ok(machine.heap.matrix(a.len(), b.len(), Numbers::of(form, products)));
        }
        Ok(rows(machine, a.len(), |row| b.iter().map(|b| Value::Decimal(a[row] * b)).collect()))
    }),
    ("norm", "math.norm()", Arity(1, 2), |machine, args| {
        let values = decimals(&numbers(machine, args, 0..1)?);
        let order = if args.count == 2 { decimal(machine.number(args, 1)?) } else { 2.0 };
        if order <= 0.0 {
            let message = format!("`{}` expects an order greater than zero", args.name);
            return Err(fault(Kind::Value, message));
        }
        Ok(Value::Decimal(if order == 2.0 {
            length(&values)
        } else if order == f64::INFINITY {
            values
                .iter()
                .fold(0.0, |most, value| if value.abs() > most { value.abs() } else { most })
        } else {
            values.iter().fold(0.0, |sum, value| sum + value.abs().powf(order)).powf(1.0 / order)
        }))
    }),
    ("normalize", "math.normalize()", ONE, |machine, args| {
        let mut values = vector(machine, args, 0)?;
        let length = length(&values);
        if length == 0.0 {
            let message = format!("`{}` can't normalize a vector of length zero", args.name);
            return Err(fault(Kind::Value, message));
        }
        values.iter_mut().for_each(|value| *value /= length);
        if let Value::Matrix(own) = machine.argument(args, 0) {
            let values = Numbers::of(own.form(), values);
            return Ok(machine.heap.matrix(own.rows, own.columns, values));
        }
        Ok(list(machine, &values))
    }),
    ("distance", "math.distance()", Arity(2, u8::MAX), |machine, args| {
        let values = decimals(&numbers(machine, args, 0..args.count)?);
        let count = values.len();
        if count < 2 || !count.is_multiple_of(2) {
            let expected = "expects two points of the same number of coordinates";
            let message = format!("`{}` {expected}, got {count} coordinates", args.name);
            return Err(fault(Kind::Value, message));
        }
        let (from, to) = values.split_at(count / 2);
        let apart: Vec<f64> = from.iter().zip(to).map(|(from, to)| to - from).collect();
        Ok(Value::Decimal(length(&apart)))
    }),
    ("angle", "math.angle()", Arity(2, u8::MAX), |machine, args| {
        let values = decimals(&numbers(machine, args, 0..args.count)?);
        let [x, y, to_x, to_y] = values[..] else {
            let expected = "expects two points of two coordinates";
            let count = values.len();
            let message = format!("`{}` {expected}, got {count} coordinates", args.name);
            return Err(fault(Kind::Value, message));
        };
        Ok(Value::Decimal((to_y - y).atan2(to_x - x)))
    }),
    // Matrices
    ("trace", "math.trace()", ONE, |machine, args| {
        let Given { width, items, .. } = square(machine, args)?;
        let diagonal = items.into_iter().step_by(width + 1);
        Ok(Value::Decimal(diagonal.fold(0.0, |sum, value| sum + value)))
    }),
    ("determinant", "math.determinant()", ONE, |machine, args| {
        let Given { width, items, .. } = square(machine, args)?;
        Ok(Value::Decimal(eliminate(items, width, &mut [], 0).unwrap_or(0.0)))
    }),
    ("inverse", "math.inverse()", ONE, |machine, args| {
        let Given { width, items, .. } = square(machine, args)?;
        let mut answer = vec![0.0; items.len()];
        answer.iter_mut().step_by(width + 1).for_each(|value| *value = 1.0);
        if eliminate(items, width, &mut answer, width).is_none() {
            let message = format!("`{}` can't invert a singular matrix", args.name);
            return Err(fault(Kind::Value, message));
        }
        let form = form_of(machine, args)?;
        Ok(table(machine, form, answer, width, width))
    }),
    ("solve", "math.solve()", TWO, |machine, args| {
        let Given { width: size, items, .. } = square(machine, args)?;
        let right = matrix(machine, args, 1, decimal)?.standing();
        if right.height != size {
            let expected = format!("expects the right-hand side to have {size} rows");
            let message = format!("`{}` {expected}, got {}", args.name, right.height);
            return Err(fault(Kind::Value, message));
        }
        let mut answer = right.items;
        if eliminate(items, size, &mut answer, right.width).is_none() {
            let message = format!("`{}` can't solve a singular system", args.name);
            return Err(fault(Kind::Value, message));
        }
        let form = form_of(machine, args)?;
        if right.is_vector && form.is_none() {
            return Ok(list(machine, &answer));
        }
        Ok(table(machine, form, answer, size, right.width))
    }),
];

/// Counts from one number to another. Whole numbers give whole numbers.
fn arange(machine: &mut Machine, args: Args) -> Outcome {
    let mut bounds = [Value::Integer(0), Value::Integer(0), Value::Integer(1)];
    if args.count == 1 {
        bounds[1] = machine.number(args, 0)?;
    } else {
        for (index, bound) in bounds.iter_mut().enumerate().take(args.count) {
            *bound = machine.number(args, index)?;
        }
    }
    if decimal(bounds[2]) == 0.0 {
        return Err(fault(Kind::Value, format!("`{}` expects a step other than zero", args.name)));
    }
    if let [Value::Integer(start), Value::Integer(stop), Value::Integer(step)] = bounds {
        let [start, stop, step] = [start, stop, step].map(i128::from);
        // Rounded up, whichever way it counts.
        let count = (stop - start + step - step.signum()) / step;
        let count = usize::try_from(count).unwrap_or(0);
        check_size(count, 1)?;
        let numbers = (0..count as i128).map(|index| Value::Integer((start + index * step) as i64));
        return Ok(machine.heap.list(numbers.collect()));
    }
    let [start, stop, step] = bounds.map(decimal);
    let count = ((stop - start) / step).ceil() as usize;
    check_size(count, 1)?;
    let numbers = (0..count).map(|index| Value::Decimal(start + index as f64 * step));
    Ok(machine.heap.list(numbers.collect()))
}

/// So many numbers from one to another, both included, all as far apart.
fn linspace(machine: &mut Machine, args: Args) -> Outcome {
    let start = decimal(machine.number(args, 0)?);
    let stop = decimal(machine.number(args, 1)?);
    let count = size(args, "a count", machine.integer(args, 2)?)?;
    check_size(count, 1)?;
    let step = (stop - start) / count.saturating_sub(1) as f64;
    let mut numbers: Vec<f64> = (0..count).map(|index| start + index as f64 * step).collect();
    match &mut numbers[..] {
        [] => {}
        // The step is not a number for one.
        [only] => *only = start,
        [.., last] => *last = stop,
    }
    Ok(list(machine, &numbers))
}

/// A list of the same number, or rows of it. The first `dimensions` arguments say
/// how many.
fn filled(machine: &mut Machine, args: Args, dimensions: usize, fill: Value) -> Outcome {
    let first = size(args, "sizes", machine.integer(args, 0)?)?;
    if dimensions == 1 {
        check_size(first, 1)?;
        return Ok(machine.heap.list(vec![fill; first]));
    }
    let width = size(args, "sizes", machine.integer(args, 1)?)?;
    check_size(first, width)?;
    Ok(rows(machine, first, |_| vec![fill; width]))
}

fn size(args: Args, what: &str, size: i64) -> Outcome<usize> {
    usize::try_from(size).map_err(|_| {
        let message = format!("`{}` expects {what} of zero or greater, got {size}", args.name);
        fault(Kind::Value, message)
    })
}

fn check_size(height: usize, width: usize) -> Outcome<()> {
    // Rows without anything in them are still lists.
    match height.checked_mul(width.max(1)) {
        Some(total) if total <= MAX_ITEMS => Ok(()),
        _ => Err(too_long()),
    }
}

/// Lays numbers out in rows. One of the sizes can be left to work out, by giving
/// it as -1.
fn reshape(machine: &mut Machine, args: Args) -> Outcome {
    let numbers = numbers(machine, args, 0..1)?;
    let total = numbers.len();
    let wrong = |what: String| fault(Kind::Value, format!("`{}` {what}", args.name));
    let mut sizes = [Some(1), Some(1)];
    for (index, wanted) in sizes.iter_mut().enumerate().take(args.count - 1) {
        *wanted = match machine.integer(args, index + 1)? {
            -1 => None,
            size => Some(usize::try_from(size).map_err(|_| {
                let expected = "expects sizes of zero or greater, or -1 to infer";
                wrong(format!("{expected}, got {size}"))
            })?),
        };
    }
    let infer = |known: usize| match total.checked_rem(known) {
        Some(0) => Ok(total / known),
        _ => Err(wrong(format!("can't infer a dimension for {total} values"))),
    };
    let (height, width) = match sizes {
        [Some(height), Some(width)] => (height, width),
        [Some(height), None] => (height, infer(height)?),
        [None, Some(width)] => (infer(width)?, width),
        [None, None] => return Err(wrong("can infer only one dimension".into())),
    };
    if height.checked_mul(width) != Some(total) {
        return Err(wrong(format!("can't fit {total} values into the requested shape")));
    }
    if args.count == 2 {
        return in_a_row(machine, args, numbers);
    }
    check_size(height, width)?;
    if let Value::Matrix(own) = machine.argument(args, 0) {
        return Ok(machine.heap.matrix(height, width, own.read().clone()));
    }
    Ok(rows(machine, height, |row| numbers[row * width..][..width].to_vec()))
}

/// The length of a list at each level, down to where its elements differ.
fn shape(args: Args, list: Gc<List>, depth: usize, met: &mut usize) -> Outcome<Vec<usize>> {
    if depth == MAX_RANK {
        return Err(too_deep(args));
    }
    *met += list.len();
    if *met > MAX_ITEMS {
        return Err(too_long());
    }
    let mut inner: Option<Vec<usize>> = None;
    let mut is_even = true;
    for index in 0..list.len() {
        let lengths = match list.get(index) {
            Some(Value::List(list)) => shape(args, list, depth + 1, met)?,
            _ => Vec::new(),
        };
        match &inner {
            None => inner = Some(lengths),
            Some(first) => is_even = is_even && *first == lengths,
        }
    }
    let mut lengths = vec![list.len()];
    if is_even {
        lengths.extend(inner.into_iter().flatten());
    }
    Ok(lengths)
}

/// The numbers of a matrix, row by row.
struct Given<T> {
    height: usize,
    width: usize,
    items: Vec<T>,
    /// It was given as a plain list of numbers, which reads as one row.
    is_vector: bool,
}

impl<T> Given<T> {
    /// A plain list of numbers as a column rather than a row.
    fn standing(self) -> Given<T> {
        if self.is_vector { Given { height: self.width, width: 1, ..self } } else { self }
    }
}

/// Reads a matrix, whose numbers are kept as `of` makes them.
fn matrix<T>(
    machine: &Machine,
    args: Args,
    index: usize,
    of: impl Fn(Value) -> T,
) -> Outcome<Given<T>> {
    if let Value::Matrix(given) = machine.argument(args, index) {
        let items = given.read().doubles().into_iter().map(|it| of(Value::Decimal(it))).collect();
        let (height, width) = (given.rows, given.columns);
        return Ok(Given { height, width, items, is_vector: false });
    }
    let list = machine.list(args, index)?;
    let height = list.len();
    let (name, number) = (args.name, index + 1);
    let wrong = |what: String| fault(Kind::Argument, format!("`{name}` expects {what}"));
    let Some(first) = list.get(0) else {
        return Err(wrong(format!("argument {number} to be a non-empty list")));
    };
    let mut items = Vec::new();
    if let Value::Integer(_) | Value::Decimal(_) = first {
        read_row(args, index, list, &mut items, &of)?;
        return Ok(Given { height: 1, width: height, items, is_vector: true });
    }
    let mut width = None;
    for position in 0..height {
        let row = match list.get(position).unwrap_or(Value::Null) {
            Value::List(row) => row,
            other => {
                let wanted = format!("argument {number} to be a list of numbers or a list of rows");
                let got = other.described();
                return Err(wrong(format!("{wanted}, got {got} at index {position}")));
            }
        };
        read_row(args, index, row, &mut items, &of)?;
        let width = *width.get_or_insert(row.len());
        if width != row.len() {
            let wanted = format!("every row of argument {number} to be the same length");
            return Err(wrong(format!("{wanted}, got {width} and {}", row.len())));
        }
    }
    Ok(Given { height, width: width.unwrap_or(0), items, is_vector: false })
}

fn read_row<T>(
    args: Args,
    index: usize,
    row: Gc<List>,
    items: &mut Vec<T>,
    of: impl Fn(Value) -> T,
) -> Outcome<()> {
    if items.len() + row.len() > MAX_ITEMS {
        return Err(too_long());
    }
    items.reserve(row.len());
    for position in 0..row.len() {
        match row.get(position).unwrap_or(Value::Null) {
            number @ (Value::Integer(_) | Value::Decimal(_)) => items.push(of(number)),
            other => {
                let wanted = format!("argument {} to be a list of numbers", index + 1);
                let got = other.described();
                let message =
                    format!("`{}` expects {wanted}, got {got} at index {position}", args.name);
                return Err(fault(Kind::Argument, message));
            }
        }
    }
    Ok(())
}

/// The first argument, which has to have as many rows as columns.
fn square(machine: &Machine, args: Args) -> Outcome<Given<f64>> {
    let matrix = matrix(machine, args, 0, decimal)?;
    if matrix.is_vector || matrix.height != matrix.width {
        return Err(fault(Kind::Argument, format!("`{}` expects a square matrix", args.name)));
    }
    Ok(matrix)
}

fn vector(machine: &Machine, args: Args, index: usize) -> Outcome<Vec<f64>> {
    if let Value::Matrix(given) = machine.argument(args, index) {
        if given.rows != 1 && given.columns != 1 {
            let wanted = format!("argument {} to have one row or one column", index + 1);
            let message = format!("`{}` expects {wanted}, got {}", args.name, given.size());
            return Err(fault(Kind::Argument, message));
        }
        return Ok(given.read().doubles());
    }
    let mut items = Vec::new();
    read_row(args, index, machine.list(args, index)?, &mut items, decimal)?;
    Ok(items)
}

fn decimals(values: &[Value]) -> Vec<f64> {
    values.iter().map(|value| decimal(*value)).collect()
}

fn list(machine: &mut Machine, values: &[f64]) -> Value {
    machine.heap.list(values.iter().map(|value| Value::Decimal(*value)).collect())
}

fn rows(machine: &mut Machine, height: usize, row: impl Fn(usize) -> Vec<Value>) -> Value {
    let rows = (0..height).map(|index| machine.heap.list(row(index))).collect();
    machine.heap.list(rows)
}

fn matrix_list(machine: &mut Machine, values: &[f64], height: usize, width: usize) -> Value {
    // Rows may be empty, and there are as many of them all the same.
    let rows = (0..height).map(|row| list(machine, &values[row * width..][..width])).collect();
    machine.heap.list(rows)
}

/// Rows of numbers, as a matrix if there is a form for it.
fn table(
    machine: &mut Machine,
    form: Option<Form>,
    values: Vec<f64>,
    height: usize,
    width: usize,
) -> Value {
    match form {
        Some(form) => machine.heap.matrix(height, width, Numbers::of(form, values)),
        None => matrix_list(machine, &values, height, width),
    }
}

/// Rows as columns.
fn turned<T: Real>(numbers: &[T], rows: usize, columns: usize) -> Vec<T> {
    let mut turned = Vec::with_capacity(numbers.len());
    for column in 0..columns {
        turned.extend((0..rows).map(|row| numbers[row * columns + column]));
    }
    turned
}

/// What a list holds, as rows, columns and all of its numbers, for `new Matrix()`.
pub(in crate::library) fn rows_given(
    machine: &Machine,
    args: Args,
    index: usize,
) -> Outcome<(usize, usize, Vec<f64>)> {
    let given = matrix(machine, args, index, decimal)?;
    Ok((given.height, given.width, given.items))
}

fn length(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |sum, value| sum + value * value).sqrt()
}

/// `math.dot()` and `math.matmul()`. A plain list on the left is a row, and one
/// on the right a column.
fn multiply(machine: &mut Machine, args: Args) -> Outcome {
    match form_of(machine, args)? {
        Some(Form::Single) => multiply_as::<f32>(machine, args),
        Some(Form::Double) => multiply_as::<f64>(machine, args),
        None => {
            let left = matrix(machine, args, 0, decimal)?;
            let right = matrix(machine, args, 1, decimal)?.standing();
            check_product(args, left.width, right.height)?;
            check_size(left.height, right.width)?;
            let product = product(&left.items, &right.items, left.height, right.width);
            Ok(match (left.is_vector, right.is_vector) {
                (true, true) => Value::Decimal(product[0]),
                (false, false) => matrix_list(machine, &product, left.height, right.width),
                _ => list(machine, &product),
            })
        }
    }
}

/// The same where one is a matrix, and the answer too.
fn multiply_as<T: Wide>(machine: &mut Machine, args: Args) -> Outcome {
    let values = [0, 1].map(|index| machine.argument(args, index));
    let side = |index: usize| -> Outcome<(usize, usize, Lent<'_, T>)> {
        if let Value::Matrix(given) = &values[index] {
            let numbers = Lent::Matrix(given.part::<T>().expect("they are of one form"));
            return Ok((given.rows, given.columns, numbers));
        }
        let given = matrix(machine, args, index, |number| T::of(decimal(number)))?;
        let given = if index == 1 { given.standing() } else { given };
        Ok((given.height, given.width, Lent::Made(given.items)))
    };
    let ((height, across, left), (down, width, right)) = (side(0)?, side(1)?);
    check_product(args, across, down)?;
    crate::matrix::check_size(height, width)?;
    let answer = T::wrap(product(&left, &right, height, width));
    Ok(machine.heap.matrix(height, width, answer))
}

fn check_product(args: Args, width: usize, height: usize) -> Outcome<()> {
    if width == height {
        return Ok(());
    }
    let expected = "expects the width of the first operand to match the height of the second";
    let message = format!("`{}` {expected}, got {width} and {height}", args.name);
    Err(fault(Kind::Value, message))
}

/// Turns a square matrix into the identity, doing the same to the rows of
/// `right`, which are `width` long. Answers with the determinant of the matrix,
/// or nothing if it has no inverse.
fn eliminate(mut left: Vec<f64>, size: usize, right: &mut [f64], width: usize) -> Option<f64> {
    /// A row to change, and another to read.
    fn two(values: &mut [f64], width: usize, row: usize, other: usize) -> (&mut [f64], &[f64]) {
        let (before, after) = values.split_at_mut(row.max(other) * width);
        let low = row.min(other) * width;
        let (low, high) = (&mut before[low..low + width], &mut after[..width]);
        if row < other { (low, high) } else { (high, low) }
    }

    let mut determinant = 1.0;
    for column in 0..size {
        let at = |row: usize| left[row * size + column];
        let mut pivot = column;
        for row in column + 1..size {
            if at(row).abs() > at(pivot).abs() {
                pivot = row;
            }
        }
        let scale = at(pivot);
        if scale == 0.0 {
            return None;
        }
        if pivot != column {
            for (values, width) in [(&mut left[..], size), (&mut right[..], width)] {
                for index in 0..width {
                    values.swap(pivot * width + index, column * width + index);
                }
            }
            determinant = -determinant;
        }
        determinant *= scale;
        left[column * size..][..size].iter_mut().for_each(|value| *value /= scale);
        right[column * width..][..width].iter_mut().for_each(|value| *value /= scale);
        for row in (0..size).filter(|row| *row != column) {
            let factor = left[row * size + column];
            if factor == 0.0 {
                continue;
            }
            for (values, width) in [(&mut left[..], size), (&mut right[..], width)] {
                let (row, from) = two(values, width, row, column);
                for (value, from) in row.iter_mut().zip(from) {
                    *value -= factor * from;
                }
            }
        }
    }
    Some(determinant)
}
