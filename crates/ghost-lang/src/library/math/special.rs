//! The functions that Rust's standard library does not have.
//!
//! The methods and their numbers are the usual ones: `erf`, `erfc` and
//! `log_gamma` follow FreeBSD's `msun`, and `gamma` the Cephes library.
//!
//! > Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//! > Developed at SunPro, a Sun Microsystems, Inc. business.
//! > Permission to use, copy, modify, and distribute this software is freely
//! > granted, provided that this notice is preserved.
//!
//! > Cephes Math Library Release 2.8: June, 2000
//! > Copyright 1984, 1987, 1989, 1992, 2000 by Stephen L. Moshier

use std::f64::consts::PI;

/// `c[0] + c[1] x + c[2] x² + …`
fn series<const N: usize>(x: f64, factors: &[f64; N]) -> f64 {
    factors.iter().rev().fold(0.0, |sum, factor| sum * x + factor)
}

/// What is left after taking away the nearest whole number of `y`s, the even one
/// if two are as near.
pub(super) fn remainder(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() || x.is_infinite() || y == 0.0 {
        return f64::NAN;
    }
    if y.is_infinite() {
        return x;
    }
    let y = y.abs();
    // Below twice `y`, unless that is too large to write.
    let mut left = if y <= f64::MAX / 2.0 { x.abs() % (y + y) } else { x.abs() };
    // Halving a very small `y` would lose its last digit.
    let is_tiny = y < 2.0 * f64::MIN_POSITIVE;
    let past_half = |left: f64, or_at: bool| {
        let (left, half) = if is_tiny { (left + left, y) } else { (left, 0.5 * y) };
        left > half || or_at && left == half
    };
    if past_half(left, false) {
        left -= y;
        if past_half(left, true) {
            left -= y;
        }
    }
    if x.is_sign_negative() { -left } else { left }
}

/// Where `erf` and `erfc` are worked out from their value at one.
const AT_ONE: f64 = 0.8450629115104675;

/// `erf` up to 0.84375, as one polynomial over another in the square of the argument.
const NEAR_NOUGHT: [f64; 5] = [
    0.12837916709551256,
    -0.3250421072470015,
    -0.02848174957559851,
    -0.005770270296489442,
    -2.3763016656650163e-05,
];

const NEAR_NOUGHT_BELOW: [f64; 6] = [
    1.0,
    0.39791722395915535,
    0.0650222499887673,
    0.005081306281875766,
    0.00013249473800432164,
    -3.960228278775368e-06,
];

/// `erf` from there to 1.25.
const NEAR_ONE: [f64; 7] = [
    -0.0023621185607526594,
    0.41485611868374833,
    -0.3722078760357013,
    0.31834661990116175,
    -0.11089469428239668,
    0.035478304325618236,
    -0.002166375594868791,
];

const NEAR_ONE_BELOW: [f64; 7] = [
    1.0,
    0.10642088040084423,
    0.540397917702171,
    0.07182865441419627,
    0.12617121980876164,
    0.01363708391202905,
    0.011984499846799107,
];

/// `erfc` from there to 1/0.35.
const MIDDLE: [f64; 8] = [
    -0.009864944034847148,
    -0.6938585727071818,
    -10.558626225323291,
    -62.375332450326006,
    -162.39666946257347,
    -184.60509290671104,
    -81.2874355063066,
    -9.814329344169145,
];

const MIDDLE_BELOW: [f64; 9] = [
    1.0,
    19.651271667439257,
    137.65775414351904,
    434.56587747522923,
    645.3872717332679,
    429.00814002756783,
    108.63500554177944,
    6.570249770319282,
    -0.0604244152148581,
];

/// `erfc` from there to 28.
const FAR: [f64; 7] = [
    -0.0098649429247001,
    -0.799283237680523,
    -17.757954917754752,
    -160.63638485582192,
    -637.5664433683896,
    -1025.0951316110772,
    -483.5191916086514,
];

const FAR_BELOW: [f64; 8] = [
    1.0,
    30.33806074348246,
    325.7925129965739,
    1536.729586084437,
    3199.8582195085955,
    2553.0504064331644,
    474.52854120695537,
    -22.44095244658582,
];

/// The error function.
pub(super) fn erf(x: f64) -> f64 {
    let size = x.abs();
    let answer = if x.is_nan() {
        return x;
    } else if size < 0.84375 {
        size + size * near_nought(size)
    } else if size < 1.25 {
        AT_ONE + near_one(size)
    } else if size < 6.0 {
        1.0 - tail(size)
    } else {
        1.0
    };
    answer.copysign(x)
}

/// One less the error function, exact even where that is close to nought.
pub(super) fn erfc(x: f64) -> f64 {
    let size = x.abs();
    if x.is_nan() {
        x
    } else if x < 0.25 && size < 0.84375 {
        1.0 - (x + x * near_nought(size))
    } else if size < 0.84375 {
        0.5 - (x * near_nought(size) + (x - 0.5))
    } else if size < 1.25 {
        if x < 0.0 { 1.0 + AT_ONE + near_one(size) } else { 1.0 - AT_ONE - near_one(size) }
    } else {
        let tail = if size < 28.0 { tail(size) } else { 0.0 };
        if x < 0.0 { 2.0 - tail } else { tail }
    }
}

fn near_nought(size: f64) -> f64 {
    let square = size * size;
    series(square, &NEAR_NOUGHT) / series(square, &NEAR_NOUGHT_BELOW)
}

fn near_one(size: f64) -> f64 {
    let past = size - 1.0;
    series(past, &NEAR_ONE) / series(past, &NEAR_ONE_BELOW)
}

/// `erfc` from 1.25 up.
fn tail(size: f64) -> f64 {
    let s = 1.0 / (size * size);
    let rest = if size < 1.0 / 0.35 {
        series(s, &MIDDLE) / series(s, &MIDDLE_BELOW)
    } else {
        series(s, &FAR) / series(s, &FAR_BELOW)
    };
    // The first half of the digits, whose square is exact.
    let front = f64::from_bits(size.to_bits() & 0xFFFF_FFFF_0000_0000);
    (-front * front - 0.5625).exp() * ((front - size) * (front + size) + rest).exp() / size
}

/// `log_gamma` counted down from two.
const BELOW_TWO_EVEN: [f64; 6] = [
    0.07721566490153287,
    0.06735230105312927,
    0.007385550860814029,
    0.0011927076318336207,
    0.00022086279071390839,
    2.5214456545125733e-05,
];

const BELOW_TWO_ODD: [f64; 6] = [
    0.3224670334241136,
    0.020580808432516733,
    0.0028905138367341563,
    0.0005100697921535113,
    0.00010801156724758394,
    4.4864094961891516e-05,
];

/// Around the lowest point it has, near 1.46.
const AT_LOWEST_0: [f64; 5] = [
    0.48383612272381005,
    -0.032788541075985965,
    0.006100538702462913,
    -0.0014034646998923284,
    0.00031563207090362595,
];

const AT_LOWEST_1: [f64; 5] = [
    -0.1475877229945939,
    0.01797067508118204,
    -0.0036845201678113826,
    0.000881081882437654,
    -0.00031275416837512086,
];

const AT_LOWEST_2: [f64; 5] = [
    0.06462494023913339,
    -0.010314224129834144,
    0.0022596478090061247,
    -0.0005385953053567405,
    0.0003355291926355191,
];

/// Counted up from one.
const ABOVE_ONE: [f64; 6] = [
    -0.07721566490153287,
    0.6328270640250934,
    1.4549225013723477,
    0.9777175279633727,
    0.22896372806469245,
    0.013381091853678766,
];

const ABOVE_ONE_BELOW: [f64; 6] = [
    1.0,
    2.4559779371304113,
    2.128489763798934,
    0.7692851504566728,
    0.10422264559336913,
    0.003217092422824239,
];

/// From two to eight.
const FROM_TWO: [f64; 7] = [
    -0.07721566490153287,
    0.21498241596060885,
    0.325778796408931,
    0.14635047265246445,
    0.02664227030336386,
    0.0018402845140733772,
    3.194753265841009e-05,
];

const FROM_TWO_BELOW: [f64; 7] = [
    1.0,
    1.3920053346762105,
    0.7219355475671381,
    0.17193386563280308,
    0.01864591917156529,
    0.0007779424963818936,
    7.326684307446256e-06,
];

/// From eight, on what Stirling's formula leaves over.
const LARGE: [f64; 7] = [
    0.4189385332046727,
    0.08333333333333297,
    -0.0027777777772877554,
    0.0007936505586430196,
    -0.00059518755745034,
    0.0008363399189962821,
    -0.0016309293409657527,
];

/// The logarithm of `gamma` without its sign, for where `gamma` is too large.
pub(super) fn log_gamma(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return x;
    }
    if x > 0.0 {
        return log_gamma_above_nought(x);
    }
    let size = -x;
    // Smaller than this, all that counts is how close to nought it is.
    if size < 1.0 / (1_u128 << 70) as f64 {
        return if size == 0.0 { f64::INFINITY } else { -size.ln() };
    }
    let sine = sine_of_turns(size);
    if sine == 0.0 {
        return f64::INFINITY;
    }
    (PI / (sine * size).abs()).ln() - log_gamma_above_nought(size)
}

fn log_gamma_above_nought(x: f64) -> f64 {
    /// Where it is lowest, how low that is, and what that leaves out.
    const LOWEST: f64 = 1.461_632_144_968_362_2;
    const LOW: f64 = -0.121_486_290_535_849_61;
    const LOW_REST: f64 = -3.638_676_997_039_505e-18;

    if x == 1.0 || x == 2.0 {
        return 0.0;
    }
    if x < 1.0 / (1_u128 << 70) as f64 {
        return -x.ln();
    }
    if x < 2.0 {
        // One step up from the bottom is easier to work out.
        let (start, x) = if x <= 0.9 { (-x.ln(), x) } else { (0.0, x - 1.0) };
        let lowest = LOWEST - 1.0;
        return start
            + if x >= lowest + 0.27 {
                let y = 1.0 - x;
                let square = y * y;
                let sum =
                    y * series(square, &BELOW_TWO_EVEN) + square * series(square, &BELOW_TWO_ODD);
                sum - 0.5 * y
            } else if x >= lowest - 0.27 {
                let y = x - lowest;
                let square = y * y;
                let cube = square * y;
                let rest = series(cube, &AT_LOWEST_1) + y * series(cube, &AT_LOWEST_2);
                LOW + (square * series(cube, &AT_LOWEST_0) - (LOW_REST - cube * rest))
            } else {
                -0.5 * x + x * series(x, &ABOVE_ONE) / series(x, &ABOVE_ONE_BELOW)
            };
    }
    if x < 8.0 {
        let whole = x.floor();
        let y = x - whole;
        let steps =
            (2..whole as i32).rev().fold(1.0, |product, step| product * (y + f64::from(step)));
        let start = 0.5 * y + y * series(y, &FROM_TWO) / series(y, &FROM_TWO_BELOW);
        return start + steps.ln();
    }
    if x < (1_u64 << 58) as f64 {
        let z = 1.0 / x;
        let [first, rest @ ..] = &LARGE;
        return (x - 0.5) * (x.ln() - 1.0) + (first + z * series(z * z, rest));
    }
    x * (x.ln() - 1.0)
}

/// The sine of `x` half turns, for an `x` above nought.
fn sine_of_turns(x: f64) -> f64 {
    let x = x % 2.0;
    match (x * 4.0) as u8 {
        0 => (PI * x).sin(),
        1 | 2 => (PI * (0.5 - x)).cos(),
        3 | 4 => (PI * (1.0 - x)).sin(),
        5 | 6 => -(PI * (x - 1.5)).cos(),
        _ => (PI * (x - 2.0)).sin(),
    }
}

/// `gamma` from two to three.
const GAMMA: [f64; 7] = [
    1.0,
    0.4942148268014971,
    0.20744822764843598,
    0.04763678004571372,
    0.010421379756176158,
    0.0011913514700658638,
    0.00016011952247675185,
];

const GAMMA_BELOW: [f64; 8] = [
    1.0,
    0.0714304917030273,
    -0.23459179571824335,
    0.035823639860549865,
    0.011813978522206043,
    -0.004456419138517973,
    0.0005396055804933034,
    -2.3158187332412014e-05,
];

/// What Stirling's formula is out by.
const STIRLING: [f64; 6] = [
    1.0,
    0.08333333333334822,
    0.0034722222160545866,
    -0.0026813261780578124,
    -0.00022954996161337813,
    0.0007873113957930937,
];

/// The product of the whole numbers below `x`, and what is between those.
pub(super) fn gamma(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY || x < 0.0 && x.fract() == 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::INFINITY.copysign(x);
    }
    if x > 33.0 {
        let (one, other) = stirling(x);
        return one * other;
    }
    if x < -33.0 {
        return mirrored(-x);
    }

    // Step to where the polynomials are good, from two to three.
    let (mut x, mut product) = (x, 1.0);
    while x >= 3.0 {
        x -= 1.0;
        product *= x;
    }
    while x < 2.0 {
        if x.abs() < 1e-9 {
            const EULER: f64 = 0.577_215_664_901_532_9;
            return product / ((1.0 + EULER * x) * x);
        }
        product /= x;
        x += 1.0;
    }
    if x == 2.0 {
        return product;
    }
    product * series(x - 2.0, &GAMMA) / series(x - 2.0, &GAMMA_BELOW)
}

/// `gamma` far below nought, from what it is as far above.
fn mirrored(size: f64) -> f64 {
    let whole = size.floor();
    let sign = if whole % 2.0 == 0.0 { -1.0 } else { 1.0 };
    let past = size - whole;
    let nearest = if past > 0.5 { size - (whole + 1.0) } else { past };
    let sine = (size * (PI * nearest).sin()).abs();
    if sine == 0.0 {
        return f64::INFINITY * sign;
    }
    let (one, other) = stirling(size);
    let product = sine * one * other;
    sign * if product.is_infinite() { PI / sine / one / other } else { PI / product }
}

/// Two numbers whose product is `gamma(x)`. That may be too large where they are
/// not.
fn stirling(x: f64) -> (f64, f64) {
    const ROOT_OF_TAU: f64 = 2.506_628_274_631_000_7;
    if x > 200.0 {
        return (f64::INFINITY, 1.0);
    }
    let rest = ROOT_OF_TAU * series(1.0 / x, &STIRLING);
    // Past this, the power by itself is too large.
    if x > 143.016_08 {
        let half = x.powf(0.5 * x - 0.25);
        return (half, rest * (half / x.exp()));
    }
    (x.powf(x - 0.5) / x.exp(), rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, function: fn(f64) -> f64, known: &[(f64, f64)]) {
        for &(x, want) in known {
            let got = function(x);
            let near = got == want || ((got - want) / want).abs() < 1e-14;
            assert!(near || got.is_nan() && want.is_nan(), "{name}({x}) is {want}, not {got}");
        }
    }

    // The numbers to compare with come from Python, whose own are another
    // implementation.

    #[test]
    fn gamma_is_right() {
        check(
            "gamma",
            gamma,
            &[
                (1e-10, 9999999999.422785),
                (0.1, 9.513507698668732),
                (0.5, 1.7724538509055159),
                (1.0, 1.0),
                (2.0, 1.0),
                (2.5, 1.3293403881791372),
                (3.0, 2.0),
                (5.0, 24.0),
                (10.25, 639232.5987795768),
                (33.0, 2.631308369336936e+35),
                (34.5, 5.044620868349454e+37),
                (100.0, 9.332621544394415e+155),
                (150.5, 4.661072627097377e+261),
                (171.5, 9.483367566824801e+307),
                (-0.5, -3.544907701811032),
                (-1.5, 2.3632718012073544),
                (-10.25, -6.780818043294673e-07),
                (-40.5, -6.0316608221785065e-49),
                (-150.25, -2.219713930949431e-263),
            ],
        );
        assert!(gamma(-2.0).is_nan());
        assert_eq!(gamma(0.0), f64::INFINITY);
        assert_eq!(gamma(-0.0), f64::NEG_INFINITY);
        assert_eq!(gamma(172.0), f64::INFINITY);
    }

    #[test]
    fn log_gamma_is_right() {
        check(
            "log_gamma",
            log_gamma,
            &[
                (1e-300, 690.7755278982137),
                (1e-05, 11.512919692895824),
                (0.2, 1.5240638224307843),
                (0.5, 0.5723649429247004),
                (0.8, 0.15205967839983708),
                (0.95, 0.030968795237972913),
                (1.1, -0.049872441259839764),
                (1.4, -0.11961291417237085),
                (1.7, -0.0958076974070654),
                (1.9, -0.0389842759230834),
                (2.5, 0.2846828704729196),
                (3.5, 1.2009736023470738),
                (7.9, 8.324265868008808),
                (8.0, 8.525161361065415),
                (100.5, 361.4355404677776),
                (10000000000.0, 220258509288.81058),
                (1e+20, 4.5051701859880917e+21),
                (1e+300, 6.897755278982137e+302),
                (-0.5, 1.265512123484645),
                (-3.3, -0.824355805017426),
                (-100.7, -365.6122557618053),
            ],
        );
        assert_eq!(log_gamma(-3.0), f64::INFINITY);
        assert_eq!(log_gamma(0.0), f64::INFINITY);
    }

    #[test]
    fn the_error_function_is_right() {
        let xs = &[
            (1e-310, 1.1283791670955e-310),
            (1e-20, 1.1283791670955125e-20),
            (1e-05, 1.1283791670579e-05),
            (0.3, 0.3286267594591274),
            (0.8, 0.7421009647076605),
            (0.9, 0.7969082124228322),
            (1.2, 0.9103139782296353),
            (1.3, 0.9340079449406524),
            (2.5, 0.999593047982555),
            (3.0, 0.9999779095030014),
            (5.0, 0.9999999999984626),
            (7.0, 1.0),
        ];
        check("erf", erf, xs);
        check("erf", |x| -erf(-x), xs);
        check(
            "erfc",
            erfc,
            &[
                (1e-20, 1.0),
                (0.1, 0.8875370839817152),
                (0.3, 0.6713732405408726),
                (0.8, 0.2578990352923395),
                (0.9, 0.20309178757716786),
                (1.2, 0.08968602177036465),
                (1.3, 0.06599205505934755),
                (2.5, 0.0004069520174449589),
                (3.0, 2.2090496998585438e-05),
                (5.0, 1.5374597944280351e-12),
                (10.0, 2.088487583762545e-45),
                (26.0, 5.663192408856143e-296),
                (30.0, 0.0),
                (-0.1, 1.1124629160182848),
                (-0.3, 1.3286267594591274),
                (-1.0, 1.842700792949715),
                (-2.0, 1.9953222650189528),
                (-4.0, 1.999999984582742),
                (-7.0, 2.0),
            ],
        );
    }

    #[test]
    fn the_nearest_multiple_is_taken_away() {
        for (x, y, want) in [
            (5.0, 3.0, -1.0),
            (-5.0, 3.0, 1.0),
            (3.0, 2.0, -1.0),
            (5.0, 2.0, 1.0),
            (1e300, 7.0, 1.0),
            (5e-324, 1e-323, 5e-324),
            (1.0, f64::INFINITY, 1.0),
            (f64::MAX, 1.7e308, 9.769313486231577e+306),
        ] {
            assert_eq!(remainder(x, y), want, "{x} and {y}");
        }
        assert!(remainder(1.0, 0.0).is_nan());
    }
}
