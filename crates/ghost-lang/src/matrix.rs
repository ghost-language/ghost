//! What a `Matrix` is: rows and columns of decimals, side by side in memory.
//!
//! A list has sixteen bytes for each number, of which half say what it is, and a list for each
//! row. Here all are of one form, and the arithmetic goes over them without asking. Its rules
//! are those of `broadcast.rs`, for two dimensions.

use crate::broadcast::{self, describe_size};
use crate::fault::{Fault, Kind, Part};
use crate::heap::{Gc, Heap, Marker, Trace};
use crate::ops::{self, MAX_ITEMS};
use crate::tree::BinaryOp;
use crate::value::{Outcome, Value};
use std::cell::{Ref, RefCell, RefMut};
use std::fmt;
use std::ops::{Add, Deref, Div, Mul, Rem, Sub};

/// How much memory a number has, by the names that `Bytes` has for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Single,
    Double,
}

impl Form {
    pub const ALL: [Form; 2] = [Form::Single, Form::Double];

    pub fn name(self) -> &'static str {
        match self {
            Form::Single => "float32",
            Form::Double => "float64",
        }
    }

    /// How many bytes one takes.
    pub fn size(self) -> usize {
        match self {
            Form::Single => 4,
            Form::Double => 8,
        }
    }
}

/// The numbers, row by row.
#[derive(Clone)]
pub(crate) enum Numbers {
    Single(Vec<f32>),
    Double(Vec<f64>),
}

/// What a number can be here.
pub(crate) trait Real:
    Copy
    + Default
    + PartialEq
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Rem<Output = Self>
{
    fn of(number: f64) -> Self;
    fn double(self) -> f64;
    fn wrap(numbers: Vec<Self>) -> Numbers;
    fn part(numbers: &Numbers) -> Option<&[Self]>;
}

macro_rules! real {
    ($real:ty, $form:ident) => {
        impl Real for $real {
            #[inline(always)]
            fn of(number: f64) -> $real {
                number as $real
            }

            #[inline(always)]
            fn double(self) -> f64 {
                self.into()
            }

            fn wrap(numbers: Vec<$real>) -> Numbers {
                Numbers::$form(numbers)
            }

            fn part(numbers: &Numbers) -> Option<&[$real]> {
                if let Numbers::$form(numbers) = numbers { Some(numbers) } else { None }
            }
        }
    };
}

real!(f32, Single);
real!(f64, Double);

/// Does the same with the numbers of either form.
macro_rules! with_numbers {
    ($numbers:expr, $name:ident => $answer:expr) => {
        match $numbers {
            $crate::matrix::Numbers::Single($name) => $answer,
            $crate::matrix::Numbers::Double($name) => $answer,
        }
    };
}
pub(crate) use with_numbers;

impl Numbers {
    /// Some decimals in a form.
    pub fn of(form: Form, numbers: Vec<f64>) -> Numbers {
        match form {
            Form::Single => Numbers::Single(numbers.into_iter().map(|it| it as f32).collect()),
            Form::Double => Numbers::Double(numbers),
        }
    }

    pub fn zeros(form: Form, count: usize) -> Numbers {
        match form {
            Form::Single => Numbers::Single(vec![0.0; count]),
            Form::Double => Numbers::Double(vec![0.0; count]),
        }
    }

    pub fn len(&self) -> usize {
        with_numbers!(self, numbers => numbers.len())
    }

    pub fn form(&self) -> Form {
        match self {
            Numbers::Single(_) => Form::Single,
            Numbers::Double(_) => Form::Double,
        }
    }

    #[inline(always)]
    pub fn get(&self, index: usize) -> f64 {
        with_numbers!(self, numbers => numbers[index].double())
    }

    pub fn doubles(&self) -> Vec<f64> {
        with_numbers!(self, numbers => numbers.iter().map(|it| it.double()).collect())
    }
}

pub(crate) struct Matrix {
    pub rows: usize,
    pub columns: usize,
    /// As many as rows times columns, always.
    numbers: RefCell<Numbers>,
}

impl Matrix {
    pub fn new(rows: usize, columns: usize, numbers: Numbers) -> Matrix {
        assert_eq!(rows * columns, numbers.len(), "a matrix is full");
        Matrix { rows, columns, numbers: RefCell::new(numbers) }
    }

    /// All of them. Nothing may change them until it is done with.
    pub fn read(&self) -> Ref<'_, Numbers> {
        self.numbers.borrow()
    }

    /// The same, to change them. There are as many afterwards.
    pub fn change(&self) -> RefMut<'_, Numbers> {
        self.numbers.borrow_mut()
    }

    pub fn form(&self) -> Form {
        self.read().form()
    }

    /// Its numbers, if they are of this kind.
    pub fn part<T: Real>(&self) -> Option<Ref<'_, [T]>> {
        Ref::filter_map(self.read(), T::part).ok()
    }

    /// How large it is, as people write it: `64×256`.
    pub fn size(&self) -> String {
        describe_size(self.rows, self.columns)
    }
}

impl Trace for Matrix {
    const IS_LEAF: bool = true;

    fn extra(&self) -> usize {
        let numbers = self.read();
        numbers.len() * numbers.form().size()
    }

    fn trace(&self, _: usize, _: &mut Marker) -> Option<usize> {
        None
    }
}

impl PartialEq for Matrix {
    /// The numbers count, and not what they are kept in.
    fn eq(&self, other: &Matrix) -> bool {
        (self.rows, self.columns) == (other.rows, other.columns)
            && match (&*self.read(), &*other.read()) {
                (Numbers::Single(a), Numbers::Single(b)) => a == b,
                (Numbers::Double(a), Numbers::Double(b)) => a == b,
                (Numbers::Single(a), Numbers::Double(b))
                | (Numbers::Double(b), Numbers::Single(a)) => {
                    a.iter().zip(b).all(|(a, b)| f64::from(*a) == *b)
                }
            }
    }
}

impl Heap {
    pub fn matrix(&mut self, rows: usize, columns: usize, numbers: Numbers) -> Value {
        Value::Matrix(self.add(Matrix::new(rows, columns, numbers)))
    }
}

/// Whether there can be a matrix of this size.
pub(crate) fn check_size(rows: usize, columns: usize) -> Outcome<()> {
    match rows.checked_mul(columns) {
        Some(total) if total <= MAX_ITEMS && rows.max(columns) <= MAX_ITEMS => Ok(()),
        _ => {
            let message = format!("a matrix can't have more than {MAX_ITEMS} numbers");
            Err(ops::fault(Kind::Value, message))
        }
    }
}

/// The form that some values have together, if one of them is a matrix. Two forms are none, as
/// one of them would have to change without a word. What begins the report is `complaint`.
pub(crate) fn form_of(
    values: impl IntoIterator<Item = Value>,
    complaint: fmt::Arguments<'_>,
) -> Outcome<Option<Form>> {
    let mut found = None;
    for value in values {
        let Value::Matrix(matrix) = value else { continue };
        let form = matrix.form();
        if *found.get_or_insert(form) != form {
            let message = format!("{complaint} one matrix is of float32 and another of float64");
            let help = "`new Matrix(matrix, \"float32\")` answers one in the other form";
            return Err(Box::new(Fault::new(Kind::Type, message).with_help(help)));
        }
    }
    Ok(found)
}

/// Numbers that are a matrix's own, or were put together for this.
pub(crate) enum Lent<'a, T> {
    Matrix(Ref<'a, [T]>),
    Made(Vec<T>),
}

impl<T> Deref for Lent<'_, T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        match self {
            Lent::Matrix(numbers) => numbers,
            Lent::Made(numbers) => numbers,
        }
    }
}

/// A value that takes part in arithmetic, with its size. One row or column stands for all.
struct Side<'a, T> {
    rows: usize,
    columns: usize,
    numbers: Lent<'a, T>,
}

impl<T: Real> Side<'_, T> {
    /// A row, which has one number if that is for all columns.
    #[inline(always)]
    fn row(&self, row: usize) -> &[T] {
        let row = if self.rows == 1 { 0 } else { row };
        &self.numbers[row * self.columns..][..self.columns]
    }
}

/// Makes the operands ready, and answers how large the result is.
fn sides<'a, T: Real, const N: usize>(
    operands: &'a [Value; N],
    complaint: fmt::Arguments<'_>,
) -> Outcome<([Side<'a, T>; N], usize, usize)> {
    let mismatch = |reason: String| Fault::new(Kind::Value, format!("{complaint} {reason}"));
    let mut sides = Vec::with_capacity(N);
    let (mut rows, mut columns) = (1, 1);
    for (index, operand) in operands.iter().enumerate() {
        let side = match operand {
            Value::Matrix(matrix) => Side {
                rows: matrix.rows,
                columns: matrix.columns,
                numbers: Lent::Matrix(matrix.part().expect("all are of one form")),
            },
            _ => {
                let (rows, columns, numbers) = broadcast::table(*operand, |number| T::of(number))
                    .map_err(|reason| {
                    Box::new(mismatch(reason).about(Part::Argument(index), *operand))
                })?;
                Side { rows, columns, numbers: Lent::Made(numbers) }
            }
        };
        let combine = |a: usize, b: usize| match (a, b) {
            _ if a == b => Some(a),
            (1, other) | (other, 1) => Some(other),
            _ => None,
        };
        let combined = combine(rows, side.rows).zip(combine(columns, side.columns));
        (rows, columns) = combined.ok_or_else(|| {
            let (left, right) =
                (describe_size(rows, columns), describe_size(side.rows, side.columns));
            let fault = mismatch(format!("shapes {left} and {right} can't be combined"));
            let parts = operands.iter().enumerate();
            Box::new(parts.fold(fault, |fault, (index, operand)| {
                fault.about(Part::Argument(index), *operand)
            }))
        })?;
        sides.push(side);
    }
    check_size(rows, columns)?;
    let sides = sides.try_into().unwrap_or_else(|_| unreachable!("there is one for each"));
    Ok((sides, rows, columns))
}

/// An operator on two values, one of which is a matrix and the other that, a list or a number.
pub(crate) fn operate(heap: &mut Heap, operator: BinaryOp, left: Value, right: Value) -> Outcome {
    let operands = [left, right];
    let complaint = format_args!("can't use `{}` on these values:", operator.symbol());
    let form = form_of(operands, complaint)?.expect("one is a matrix");
    let (rows, columns, numbers) = match form {
        Form::Single => combined::<f32>(operator, &operands, complaint)?,
        Form::Double => combined::<f64>(operator, &operands, complaint)?,
    };
    Ok(heap.matrix(rows, columns, numbers))
}

fn combined<T: Real>(
    operator: BinaryOp,
    operands: &[Value; 2],
    complaint: fmt::Arguments<'_>,
) -> Outcome<(usize, usize, Numbers)> {
    let (sides, rows, columns) = sides::<T, 2>(operands, complaint)?;
    if matches!(operator, BinaryOp::Divide | BinaryOp::Remainder)
        && rows * columns > 0
        && sides[1].numbers.contains(&T::default())
    {
        // As it is for two numbers.
        let [one, nought] = [1.0, 0.0].map(Value::Decimal);
        if let Some(Err(fault)) = ops::arithmetic(operator, one, nought) {
            return Err(fault);
        }
    }
    // Each is a loop of its own.
    let numbers = match operator {
        BinaryOp::Add => pairs(&sides, rows, columns, |a, b| a + b),
        BinaryOp::Subtract => pairs(&sides, rows, columns, |a, b| a - b),
        BinaryOp::Multiply => pairs(&sides, rows, columns, |a, b| a * b),
        BinaryOp::Divide => pairs(&sides, rows, columns, |a, b| a / b),
        BinaryOp::Remainder => pairs(&sides, rows, columns, |a, b| a % b),
        _ => return Err(ops::unsuited(operator, operands[0], operands[1])),
    };
    Ok((rows, columns, T::wrap(numbers)))
}

#[inline(always)]
fn pairs<T: Real>(
    [left, right]: &[Side<'_, T>; 2],
    rows: usize,
    columns: usize,
    operation: impl Fn(T, T) -> T,
) -> Vec<T> {
    let mut answer = Vec::with_capacity(rows * columns);
    if (left.rows, left.columns) == (right.rows, right.columns) {
        let both = left.numbers.iter().zip(right.numbers.iter());
        answer.extend(both.map(|(a, b)| operation(*a, *b)));
        return answer;
    }
    for row in 0..rows {
        let (left, right) = (left.row(row), right.row(row));
        match (left, right) {
            _ if left.len() == right.len() => {
                answer.extend(left.iter().zip(right).map(|(a, b)| operation(*a, *b)));
            }
            (&[one], _) => answer.extend(right.iter().map(|b| operation(one, *b))),
            (_, &[one]) => answer.extend(left.iter().map(|a| operation(*a, one))),
            _ => unreachable!("they were compared before"),
        }
    }
    answer
}

/// How many numbers at once are made decimals and back.
const PART: usize = 128;

/// Applies an operation to operands of which one is a matrix, number by number. An answer that
/// is a boolean becomes 1 or 0.
pub(crate) fn each<const N: usize>(
    heap: &mut Heap,
    operands: [Value; N],
    complaint: fmt::Arguments<'_>,
    operation: &mut impl FnMut([Value; N]) -> Outcome,
) -> Outcome {
    let form = form_of(operands, complaint)?.expect("one is a matrix");
    let operation = &mut |parts: &[[f64; PART]; N], into: &mut [f64]| {
        for (index, into) in into.iter_mut().enumerate() {
            let numbers = std::array::from_fn(|operand| Value::Decimal(parts[operand][index]));
            *into = match operation(numbers)? {
                Value::Bool(is_so) => f64::from(is_so),
                number => ops::decimal(number),
            };
        }
        Ok(())
    };
    let (rows, columns, numbers) = match form {
        Form::Single => in_parts::<f32, N>(&operands, complaint, operation)?,
        Form::Double => in_parts::<f64, N>(&operands, complaint, operation)?,
    };
    Ok(heap.matrix(rows, columns, numbers))
}

/// What is done with a few numbers of each operand, and where the answers go.
type Operation<'a, const N: usize> = dyn FnMut(&[[f64; PART]; N], &mut [f64]) -> Outcome<()> + 'a;

/// Calls the operation with a few numbers of a row at a time, and where to put the answers. This
/// way it is compiled once, and not for each form.
fn in_parts<T: Real, const N: usize>(
    operands: &[Value; N],
    complaint: fmt::Arguments<'_>,
    operation: &mut Operation<N>,
) -> Outcome<(usize, usize, Numbers)> {
    let (sides, rows, columns) = sides::<T, N>(operands, complaint)?;
    let mut answer = Vec::with_capacity(rows * columns);
    let (mut parts, mut made) = ([[0.0; PART]; N], [0.0; PART]);
    for row in 0..rows {
        for start in (0..columns).step_by(PART) {
            let count = PART.min(columns - start);
            for (side, part) in sides.iter().zip(&mut parts) {
                match side.row(row) {
                    &[one] => part[..count].fill(one.double()),
                    row => {
                        for (into, from) in part.iter_mut().zip(&row[start..start + count]) {
                            *into = from.double();
                        }
                    }
                }
            }
            operation(&parts, &mut made[..count])?;
            answer.extend(made[..count].iter().map(|number| T::of(*number)));
        }
    }
    Ok((rows, columns, T::wrap(answer)))
}

impl Gc<Matrix> {
    /// A number of it, or `None` outside.
    pub fn number(self, row: usize, column: usize) -> Option<f64> {
        let is_inside = row < self.rows && column < self.columns;
        is_inside.then(|| self.read().get(row * self.columns + column))
    }
}
