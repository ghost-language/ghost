//! What is only defined for whole numbers.

use super::{ONE, TWO, numbers, special};
use crate::display;
use crate::fault::Kind;
use crate::library::{Args, Functions};
use crate::machine::Machine;
use crate::ops::{self, fault};
use crate::value::{Arity, Outcome, Value};

pub(super) const METHODS: Functions = &[
    ("gcd", "math.gcd()", Arity(1, u8::MAX), |machine, args| {
        let divisor = whole_numbers(machine, args)?.into_iter().fold(0, common_divisor);
        signed(divisor).ok_or_else(|| ops::too_large(args.name))
    }),
    ("lcm", "math.lcm()", Arity(1, u8::MAX), |machine, args| {
        let mut numbers = whole_numbers(machine, args)?;
        if numbers.contains(&0) {
            return Ok(Value::Integer(0));
        }
        let first = numbers.pop().unwrap_or(1);
        let multiple = numbers.into_iter().try_fold(first, |multiple, number| {
            (multiple / common_divisor(multiple, number)).checked_mul(number)
        });
        multiple.and_then(signed).ok_or_else(|| {
            let name = args.name;
            let message = format!("`{name}` overflowed; the result is too large to represent");
            fault(Kind::Value, message)
        })
    }),
    ("factorial", "math.factorial()", ONE, factorial),
    ("isPrime", "math.isPrime()", ONE, |machine, args| {
        let number = match machine.number(args, 0)? {
            Value::Integer(number) => number,
            // One too large to hold as a whole number is even.
            Value::Decimal(number) => crate::value::whole(number).unwrap_or(0),
            _ => 0,
        };
        Ok(Value::Bool(u64::try_from(number).is_ok_and(is_prime)))
    }),
    ("combinations", "math.combinations()", TWO, |machine, args| {
        let (total, chosen) = choice(machine, args)?;
        let chosen = chosen.min(total - chosen);
        // Each product is of so many numbers in a row that the division is exact.
        let exact = (0..chosen).try_fold(1_i64, |ways, step| {
            let product = i128::from(ways) * i128::from(total - step);
            i64::try_from(product / i128::from(step + 1)).ok()
        });
        Ok(exact
            .map(Value::Integer)
            .unwrap_or_else(|| product(chosen, |step| (total - step) as f64 / (step + 1) as f64)))
    }),
    ("permutations", "math.permutations()", TWO, |machine, args| {
        let (total, chosen) = choice(machine, args)?;
        let exact = (0..chosen).try_fold(1_i64, |ways, step| ways.checked_mul(total - step));
        Ok(exact
            .map(Value::Integer)
            .unwrap_or_else(|| product(chosen, |step| (total - step) as f64)))
    }),
];

/// A product as a decimal, for one that is too large to be exact.
fn product(count: i64, factor: impl Fn(i64) -> f64) -> Value {
    let mut product = 1.0;
    for step in 0..count {
        product *= factor(step);
        // The factors are never below one, so it stays there.
        if product == f64::INFINITY {
            break;
        }
    }
    Value::Decimal(product.round())
}

/// The numbers given, without their signs.
fn whole_numbers(machine: &Machine, args: Args) -> Outcome<Vec<u64>> {
    let given = numbers(machine, args, 0..args.count)?;
    if given.is_empty() {
        return Err(super::statistics::nothing(args));
    }
    let read = |value| match value {
        Value::Integer(number) => Some(number.unsigned_abs()),
        Value::Decimal(number) => crate::value::whole(number).map(i64::unsigned_abs),
        _ => None,
    };
    let refuse = |value| {
        let message =
            format!("`{}` expects whole numbers, got {}", args.name, display::text(value));
        fault(Kind::Argument, message)
    };
    given.into_iter().map(|value| read(value).ok_or_else(|| refuse(value))).collect()
}

fn signed(number: u64) -> Option<Value> {
    i64::try_from(number).ok().map(Value::Integer)
}

fn common_divisor(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn factorial(machine: &mut Machine, args: Args) -> Outcome {
    let number = machine.integer(args, 0)?;
    if number < 0 {
        let expected = "expects a value of zero or greater";
        let message = format!("`{}` {expected}, got {number}", args.name);
        return Err(fault(Kind::Value, message));
    }
    let exact = (2..=number).try_fold(1_i64, |product, step| product.checked_mul(step));
    Ok(exact.map_or_else(|| Value::Decimal(special::gamma(number as f64 + 1.0)), Value::Integer))
}

/// How many there are to choose from, and how many are chosen.
fn choice(machine: &Machine, args: Args) -> Outcome<(i64, i64)> {
    let (total, chosen) = (machine.integer(args, 0)?, machine.integer(args, 1)?);
    let name = args.name;
    if total < 0 || chosen < 0 {
        return Err(fault(Kind::Value, format!("`{name}` expects values of zero or greater")));
    }
    if chosen > total {
        let message = format!("`{name}` cannot choose {chosen} from {total}");
        return Err(fault(Kind::Value, message));
    }
    Ok((total, chosen))
}

/// The Miller–Rabin test. With these bases it is right for every number that
/// fits.
fn is_prime(number: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if number < 2 {
        return false;
    }
    if let Some(base) = BASES.iter().find(|&&base| number.is_multiple_of(base)) {
        return number == *base;
    }
    let multiply = |a: u64, b: u64| (u128::from(a) * u128::from(b) % u128::from(number)) as u64;
    let halvings = (number - 1).trailing_zeros();
    BASES.iter().all(|&base| {
        let (mut power, mut square, mut exponent) = (1, base, (number - 1) >> halvings);
        while exponent > 0 {
            if exponent & 1 == 1 {
                power = multiply(power, square);
            }
            square = multiply(square, square);
            exponent >>= 1;
        }
        if power == 1 {
            return true;
        }
        for _ in 1..halvings {
            if power == number - 1 {
                return true;
            }
            power = multiply(power, power);
        }
        power == number - 1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primes_are_found() {
        let slow = |number: u64| number > 1 && (2..number).all(|n| !number.is_multiple_of(n));
        for number in 0..500 {
            assert_eq!(is_prime(number), slow(number), "{number}");
        }
        for prime in [9_223_372_036_854_775_783, 2_305_843_009_213_693_951, 1_000_000_007] {
            assert!(is_prime(prime), "{prime}");
        }
        // These pass the test for several of the bases.
        for product in [3_215_031_751, 3_825_123_056_546_413_051, 561, 9_223_372_036_854_775_807] {
            assert!(!is_prime(product), "{product}");
        }
    }
}
