//! `Matrix`, a class of `ghost:math`, and its methods. What `ghost:math` does with one is in
//! `math/`, as it is for lists.

use super::arguments::Args;
use super::math::rows_given;
use super::{Functions, Listed, range};
use crate::bytes::MAX_BYTES;
use crate::display;
use crate::fault::{Fault, Kind, Part};
use crate::machine::Machine;
use crate::matrix::{Form, Matrix, Numbers, Real, check_size, with_numbers};
use crate::ops::{decimal, fault};
use crate::suggest::nearest;
use crate::value::{Arity, Bytes, Gc, Outcome, Value};

const NONE: Arity = Arity(0, 0);
const ONE: Arity = Arity(1, 1);

/// What can be read without a call.
pub(crate) const PROPERTIES: [&str; 3] = ["rows", "columns", "form"];

pub(crate) fn property(machine: &mut Machine, matrix: Gc<Matrix>, name: &str) -> Option<Value> {
    Some(match name {
        "rows" => Value::Integer(matrix.rows as i64),
        "columns" => Value::Integer(matrix.columns as i64),
        "form" => machine.heap.string(matrix.form().name()),
        _ => return None,
    })
}

pub(super) const MAKE: Functions =
    &[("Matrix", "new Matrix()", Arity(1, 3), |machine, args| match machine.argument(args, 0) {
        Value::Integer(_) | Value::Decimal(_) => {
            if args.count == 1 {
                let message = "`new Matrix()` expects how many columns there are too";
                let help = "`new Matrix(2, 3)` has two rows and three columns, all zero";
                return Err(Box::new(Fault::new(Kind::Argument, message).with_help(help)));
            }
            let (rows, columns) = size(machine, args, 0)?;
            let form = if args.count == 3 { form(machine, args, 2)? } else { Form::Double };
            Ok(machine.heap.matrix(rows, columns, Numbers::zeros(form, rows * columns)))
        }
        Value::Matrix(matrix) => {
            check_two(args)?;
            let own = matrix.form();
            let form = if args.count == 2 { form(machine, args, 1)? } else { own };
            let numbers = matrix.read();
            let numbers =
                if form == own { numbers.clone() } else { Numbers::of(form, numbers.doubles()) };
            Ok(machine.heap.matrix(matrix.rows, matrix.columns, numbers))
        }
        Value::List(_) => {
            check_two(args)?;
            let form = if args.count == 2 { form(machine, args, 1)? } else { Form::Double };
            let (rows, columns, numbers) = rows_given(machine, args, 0)?;
            check_size(rows, columns)?;
            Ok(machine.heap.matrix(rows, columns, Numbers::of(form, numbers)))
        }
        other => Err(args.refuse(0, "a list, a matrix or how many rows there are", other)),
    })];

/// Only a size has three arguments.
fn check_two(args: Args) -> Outcome<()> {
    if args.count <= 2 {
        return Ok(());
    }
    let message = "`new Matrix()` takes what is in it and a form, or rows, columns and a form";
    Err(fault(Kind::Argument, message))
}

pub(super) const METHODS: Listed<Gc<Matrix>> = &[
    ("addToRows", "matrix.addToRows()", Arity(2, 2), |machine, matrix, args| {
        let rows = rows_named(machine, matrix, args)?;
        let more = other(machine, matrix, args, 1)?;
        if (more.rows, more.columns) != (rows.len(), matrix.columns) {
            let wanted = crate::broadcast::describe_size(rows.len(), matrix.columns);
            let message = format!("`{}` expects {wanted} to add, got {}", args.name, more.size());
            let fault = Fault::new(Kind::Value, message);
            return Err(Box::new(fault.about(Part::Argument(1), machine.argument(args, 1))));
        }
        // A copy, as it may be this one.
        let more = more.read().clone();
        match (&mut *matrix.change(), &more) {
            (Numbers::Single(into), Numbers::Single(more)) => {
                add_to_rows(into, &rows, more, matrix.columns);
            }
            (Numbers::Double(into), Numbers::Double(more)) => {
                add_to_rows(into, &rows, more, matrix.columns);
            }
            _ => unreachable!("they are of one form"),
        }
        Ok(Value::Matrix(matrix))
    }),
    ("concatColumns", "matrix.concatColumns()", ONE, |machine, matrix, args| {
        let more = other(machine, matrix, args, 0)?;
        if more.rows != matrix.rows {
            let (own, got) = (matrix.rows, more.rows);
            let message = format!("`{}` expects as many rows, {own}, got {got}", args.name);
            let fault = Fault::new(Kind::Value, message);
            return Err(Box::new(fault.about(Part::Argument(0), machine.argument(args, 0))));
        }
        let columns = matrix.columns + more.columns;
        check_size(matrix.rows, columns)?;
        let joined = match (&*matrix.read(), &*more.read()) {
            (Numbers::Single(a), Numbers::Single(b)) => beside(a, b, &matrix, &more),
            (Numbers::Double(a), Numbers::Double(b)) => beside(a, b, &matrix, &more),
            _ => unreachable!("they are of one form"),
        };
        Ok(machine.heap.matrix(matrix.rows, columns, joined))
    }),
    ("maxRows", "matrix.maxRows()", NONE, |machine, matrix, args| {
        if matrix.columns == 0 {
            let message = format!("`{}` expects at least one column", args.name);
            return Err(fault(Kind::Value, message));
        }
        // What is not a number is past everything, as it is for `math.max()`.
        let past = |best: f64, number: f64| {
            if number > best || number.is_nan() && !best.is_nan() { number } else { best }
        };
        Ok(for_rows(machine, matrix, |numbers| numbers.reduce(past).expect("there is a column")))
    }),
    ("pickRows", "matrix.pickRows()", ONE, |machine, matrix, args| {
        let rows = rows_named(machine, matrix, args)?;
        let columns = matrix.columns;
        check_size(rows.len(), columns)?;
        let picked = with_numbers!(&*matrix.read(), numbers => {
            let mut picked = Vec::with_capacity(rows.len() * columns);
            for row in &rows {
                picked.extend_from_slice(&numbers[row * columns..][..columns]);
            }
            Real::wrap(picked)
        });
        Ok(machine.heap.matrix(rows.len(), columns, picked))
    }),
    ("read", "matrix.read()", Arity(2, 2), |machine, matrix, args| {
        let [row, column] = [machine.integer(args, 0)?, machine.integer(args, 1)?];
        let place = usize::try_from(row).ok().zip(usize::try_from(column).ok());
        let found = place.and_then(|(row, column)| matrix.number(row, column));
        Ok(found.map_or(Value::Null, Value::Decimal))
    }),
    ("sliceColumns", "matrix.sliceColumns()", Arity(1, 2), |machine, matrix, args| {
        let from = machine.integer(args, 0)?;
        let to = if args.count == 2 { machine.integer(args, 1)? } else { matrix.columns as i64 };
        let (from, to) = range(args, from, to, matrix.columns, "a row")?;
        let part = with_numbers!(&*matrix.read(), numbers => {
            let mut part = Vec::with_capacity(matrix.rows * (to - from));
            for row in 0..matrix.rows {
                part.extend_from_slice(&numbers[row * matrix.columns..][from..to]);
            }
            Real::wrap(part)
        });
        Ok(machine.heap.matrix(matrix.rows, to - from, part))
    }),
    ("sumColumns", "matrix.sumColumns()", NONE, |machine, matrix, _| {
        let mut sums = vec![0.0; matrix.columns];
        with_numbers!(&*matrix.read(), numbers => {
            for row in numbers.chunks_exact(matrix.columns.max(1)) {
                for (sum, number) in sums.iter_mut().zip(row) {
                    *sum += number.double();
                }
            }
        });
        let sums = Numbers::of(matrix.form(), sums);
        Ok(machine.heap.matrix(1, matrix.columns, sums))
    }),
    ("sumRows", "matrix.sumRows()", NONE, |machine, matrix, _| {
        Ok(for_rows(machine, matrix, |numbers| numbers.fold(0.0, |sum, number| sum + number)))
    }),
    ("toBytes", "matrix.toBytes()", NONE, |machine, matrix, _| {
        let numbers = matrix.read();
        if numbers.len().saturating_mul(numbers.form().size()) > MAX_BYTES {
            return Err(super::bytes::too_long());
        }
        let bytes = with_numbers!(&*numbers, numbers => {
            numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
        });
        Ok(machine.heap.bytes(bytes))
    }),
    ("toList", "matrix.toList()", NONE, |machine, matrix, _| {
        let numbers = matrix.read();
        let row = |row: usize| {
            let places = row * matrix.columns..(row + 1) * matrix.columns;
            places.map(|place| Value::Decimal(numbers.get(place))).collect()
        };
        let rows = (0..matrix.rows).map(|index| machine.heap.list(row(index))).collect();
        Ok(machine.heap.list(rows))
    }),
    ("write", "matrix.write()", Arity(3, 3), |machine, matrix, args| {
        let [row, column] = [machine.integer(args, 0)?, machine.integer(args, 1)?];
        let number = decimal(machine.number(args, 2)?);
        let place = usize::try_from(row).ok().zip(usize::try_from(column).ok());
        let place = place.filter(|(row, column)| *row < matrix.rows && *column < matrix.columns);
        let Some((row, column)) = place else {
            let message = format!(
                "`{}` can't write at row {row}, column {column}: the matrix is {}",
                args.name,
                matrix.size()
            );
            let help = "rows and columns are counted from 0, and a matrix doesn't grow";
            return Err(Box::new(Fault::new(Kind::Index, message).with_help(help)));
        };
        let place = row * matrix.columns + column;
        with_numbers!(&mut *matrix.change(), numbers => numbers[place] = Real::of(number));
        Ok(Value::Matrix(matrix))
    }),
];

/// `bytes.toMatrix()`
pub(super) fn from_bytes(machine: &mut Machine, bytes: Gc<Bytes>, args: Args) -> Outcome {
    let (rows, columns) = size(machine, args, 0)?;
    let form = if args.count == 3 { form(machine, args, 2)? } else { Form::Double };
    let (wanted, got) = (rows * columns * form.size(), bytes.len());
    if wanted != got {
        let size = crate::broadcast::describe_size(rows, columns);
        let message = format!(
            "`{}` expects {wanted} bytes for {size} numbers of {}, got {got}",
            args.name,
            form.name()
        );
        return Err(fault(Kind::Value, message));
    }
    let bytes = bytes.read();
    let numbers = match form {
        Form::Single => {
            Numbers::Single(bytes.as_chunks().0.iter().map(|it| f32::from_le_bytes(*it)).collect())
        }
        Form::Double => {
            Numbers::Double(bytes.as_chunks().0.iter().map(|it| f64::from_le_bytes(*it)).collect())
        }
    };
    drop(bytes);
    Ok(machine.heap.matrix(rows, columns, numbers))
}

/// Two arguments that say how many rows and columns there are.
fn size(machine: &Machine, args: Args, first: usize) -> Outcome<(usize, usize)> {
    let count = |index: usize, what: &str| {
        let count = machine.integer(args, index)?;
        usize::try_from(count).map_err(|_| {
            let message = format!("`{}` can't make {count} {what}", args.name);
            let fault = Fault::new(Kind::Value, message);
            Box::new(fault.about(Part::Argument(index), machine.argument(args, index)))
        })
    };
    let (rows, columns) = (count(first, "rows")?, count(first + 1, "columns")?);
    check_size(rows, columns)?;
    Ok((rows, columns))
}

fn form(machine: &Machine, args: Args, index: usize) -> Outcome<Form> {
    let text = machine.string(args, index)?;
    if let Some(form) = Form::ALL.into_iter().find(|form| *form.name() == **text) {
        return Ok(form);
    }
    let message = format!("`{}` does not know the form `{}`", args.name, &**text);
    let fault = Fault::new(Kind::Argument, message);
    let fault = match nearest(&text, Form::ALL.map(Form::name)) {
        Some(meant) => fault.meaning(&format!("\"{meant}\"")),
        None => fault.with_help("a matrix is of `float32` or `float64`"),
    };
    Err(Box::new(fault.about(Part::Argument(index), Value::String(text))))
}

/// Another matrix, which has to be of the same form, or a list as one.
fn other(machine: &mut Machine, own: Gc<Matrix>, args: Args, index: usize) -> Outcome<Gc<Matrix>> {
    let value = machine.argument(args, index);
    let made = match value {
        Value::Matrix(other) => {
            let values = [Value::Matrix(own), value];
            crate::matrix::form_of(values, format_args!("`{}` can't do this:", args.name))?;
            return Ok(other);
        }
        Value::List(_) => {
            let (rows, columns, numbers) = rows_given(machine, args, index)?;
            check_size(rows, columns)?;
            machine.heap.matrix(rows, columns, Numbers::of(own.form(), numbers))
        }
        _ => return Err(args.refuse(index, "a matrix or a list", value)),
    };
    let Value::Matrix(made) = made else { unreachable!("it was just made") };
    Ok(made)
}

/// The first argument as rows that there are.
fn rows_named(machine: &Machine, matrix: Gc<Matrix>, args: Args) -> Outcome<Vec<usize>> {
    let list = machine.list(args, 0)?;
    let mut rows = Vec::with_capacity(list.len());
    for index in 0..list.len() {
        let item = list.get(index).unwrap_or(Value::Null);
        let row = match item {
            Value::Integer(row) => row,
            Value::Decimal(number) if crate::value::whole(number).is_some() => number as i64,
            other => {
                let got = match other {
                    Value::Decimal(_) => display::text(other),
                    _ => other.described(),
                };
                let message = format!(
                    "`{}` expects a list of whole numbers, got {got} at index {index}",
                    args.name
                );
                return Err(fault(Kind::Argument, message));
            }
        };
        let place = usize::try_from(row).ok().filter(|row| *row < matrix.rows);
        rows.push(place.ok_or_else(|| {
            let message =
                format!("`{}` has no row {row}: the matrix is {}", args.name, matrix.size());
            Box::new(Fault::new(Kind::Index, message).with_help("rows are counted from 0"))
        })?);
    }
    Ok(rows)
}

fn add_to_rows<T: Real>(into: &mut [T], rows: &[usize], more: &[T], columns: usize) {
    for (index, row) in rows.iter().enumerate() {
        let from = &more[index * columns..][..columns];
        for (into, from) in into[row * columns..][..columns].iter_mut().zip(from) {
            *into = *into + *from;
        }
    }
}

/// The rows of two, one beside the other.
fn beside<T: Real>(a: &[T], b: &[T], left: &Matrix, right: &Matrix) -> Numbers {
    let mut joined = Vec::with_capacity(a.len() + b.len());
    for row in 0..left.rows {
        joined.extend_from_slice(&a[row * left.columns..][..left.columns]);
        joined.extend_from_slice(&b[row * right.columns..][..right.columns]);
    }
    T::wrap(joined)
}

/// One number for each row, in a matrix with one column.
fn for_rows(
    machine: &mut Machine,
    matrix: Gc<Matrix>,
    of: impl Fn(&mut dyn Iterator<Item = f64>) -> f64,
) -> Value {
    let numbers = matrix.read();
    let answers = with_numbers!(&*numbers, numbers => {
        let row = |row: usize| &numbers[row * matrix.columns..][..matrix.columns];
        (0..matrix.rows).map(|index| of(&mut row(index).iter().map(|it| it.double()))).collect()
    });
    let answers = Numbers::of(numbers.form(), answers);
    drop(numbers);
    machine.heap.matrix(matrix.rows, 1, answers)
}
