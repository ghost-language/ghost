//! `ghost:random` and its generator.

use super::{Args, Functions, Properties};
use crate::fault::Kind;
use crate::machine::Machine;
use crate::ops::{decimal, fault};
use crate::value::{Arity, Outcome, Value};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

pub(super) const METHODS: Functions = &[
    ("random", "random.random()", Arity(0, 2), random),
    ("integer", "random.integer()", Arity(2, 2), |machine, args| {
        let (low, high) = (machine.integer(args, 0)?, machine.integer(args, 1)?);
        if low > high {
            let expected = "expects the upper bound to be at least the lower bound";
            return Err(fault(Kind::Value, format!("`{}` {expected}", args.name)));
        }
        Ok(Value::Integer(machine.random.whole(low, high)))
    }),
    ("seed", "random.seed()", Arity(0, 1), |machine, args| {
        let seed = if args.count == 1 { machine.integer(args, 0)? } else { any_seed() };
        machine.random = Random::new(seed);
        Ok(Value::Null)
    }),
];

pub(super) const PROPERTIES: Properties =
    &[("currentSeed", |machine| Ok(Value::Integer(machine.random.seed)))];

/// Numbers that look random and follow from a seed.
///
/// A seed gives the same numbers in every version from 1.0 on, which games rely
/// on to make a world again. So nothing here may change: not the generator,
/// which is xoshiro256++ started by SplitMix64, and not how its numbers are
/// brought into a range.
pub(crate) struct Random {
    seed: i64,
    state: [u64; 4],
}

impl Default for Random {
    fn default() -> Self {
        Random::new(any_seed())
    }
}

/// A seed that is another one every time.
fn any_seed() -> i64 {
    // Rust starts its hash maps from random numbers of the system.
    (RandomState::new().hash_one(0) >> 1) as i64
}

impl Random {
    pub fn new(seed: i64) -> Random {
        let mut next = seed as u64;
        let state = std::array::from_fn(|_| {
            next = next.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mixed = (next ^ (next >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            mixed ^ (mixed >> 31)
        });
        Random { seed, state }
    }

    fn next(&mut self) -> u64 {
        let [a, b, c, d] = &mut self.state;
        let next = a.wrapping_add(*d).rotate_left(23).wrapping_add(*a);
        let shifted = *b << 17;
        *c ^= *a;
        *d ^= *b;
        *b ^= *c;
        *a ^= *d;
        *c ^= shifted;
        *d = d.rotate_left(45);
        next
    }

    /// A decimal from nought up to, but not including, one.
    fn fraction(&mut self) -> f64 {
        // As many bits as a decimal holds.
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// A whole number from `low` to `high`, both included. Each is as likely as
    /// any other.
    pub fn whole(&mut self, low: i64, high: i64) -> i64 {
        let Some(count) = (high.wrapping_sub(low) as u64).checked_add(1) else {
            return self.next() as i64;
        };
        // The upper half of the product is in the range. Leaving out the first
        // few of the lower halves gives every number the same share.
        let unfair = count.wrapping_neg() % count;
        loop {
            let product = u128::from(self.next()) * u128::from(count);
            if product as u64 >= unfair {
                return low.wrapping_add((product >> 64) as i64);
            }
        }
    }
}

/// A decimal from the first bound up to the second, or from nought to the only
/// one, or from nought to one.
fn random(machine: &mut Machine, args: Args) -> Outcome {
    let bound = |index| machine.number(args, index).map(decimal);
    let (low, high) = match args.count {
        0 => (0.0, 1.0),
        1 => (0.0, bound(0)?),
        _ => (bound(0)?, bound(1)?),
    };
    let number = low + machine.random.fraction() * (high - low);
    // Rounding can bring it up to the bound.
    let number = match high.partial_cmp(&low) {
        Some(std::cmp::Ordering::Greater) if number >= high => high.next_down(),
        Some(std::cmp::Ordering::Less) if number <= high => high.next_up(),
        _ => number,
    };
    Ok(Value::Decimal(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_is_the_one_it_says() {
        // From the test vectors of its authors' own code.
        let mut random = Random { seed: 0, state: [1, 2, 3, 4] };
        let numbers: [u64; 6] = std::array::from_fn(|_| random.next());
        let want = [
            41_943_041,
            58_720_359,
            3_588_806_011_781_223,
            3_591_011_842_654_386,
            9_228_616_714_210_784_205,
            9_973_669_472_204_895_162,
        ];
        assert_eq!(numbers, want);
        let started = Random::new(1_477_776_061_723_855_037).state;
        let want = [
            1_985_237_415_132_408_290,
            2_979_275_885_539_914_483,
            13_511_426_838_097_143_398,
            8_488_337_342_461_049_707,
        ];
        assert_eq!(started, want);
    }

    #[test]
    fn whole_numbers_cover_their_range() {
        let mut random = Random::new(7);
        let mut seen = [0; 6];
        for _ in 0..600 {
            seen[(random.whole(-2, 3) + 2) as usize] += 1;
        }
        assert!(seen.iter().all(|&count| count > 50), "{seen:?}");
        assert_eq!(random.whole(i64::MAX, i64::MAX), i64::MAX);
        let halves = [0; 64].map(|_| random.whole(i64::MIN, i64::MAX) < 0);
        assert!(halves.contains(&true) && halves.contains(&false));
    }
}
