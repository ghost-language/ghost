//! The product of two matrices, which is most of what a neural network does.
//!
//! What each number of the answer is made of is added up in the order of the rows of the right
//! side, however it is worked out, so a program gets the same numbers on every computer. That is
//! why nothing here multiplies and adds in one step: it rounds once instead of twice, and not
//! every processor can.

/// How many rows of the left side are worked on at once.
const ROWS: usize = 4;

/// Below this many rows on the left, putting the right side in order takes longer than it saves.
const FEW: usize = 4;

/// Multiplies a matrix of `height` rows with one that is `width` wide. The left one is as wide as
/// the right one is high.
pub(super) fn product(a: &[f64], b: &[f64], height: usize, width: usize) -> Vec<f64> {
    let mut answer = vec![0.0; height * width];
    if answer.is_empty() || b.is_empty() {
        return answer;
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: this processor has what it is compiled for.
        #[allow(unsafe_code)]
        unsafe {
            with_avx2(a, b, width, &mut answer);
        }
        return answer;
    }
    fill::<{ if cfg!(target_arch = "aarch64") { 8 } else { 4 } }>(a, b, width, &mut answer);
    answer
}

/// The same with registers of four numbers, where every x86 has those of two.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn with_avx2(a: &[f64], b: &[f64], width: usize, answer: &mut [f64]) {
    fill::<8>(a, b, width, answer);
}

/// `WIDE` is how many columns are worked on at once.
#[inline(always)]
fn fill<const WIDE: usize>(a: &[f64], b: &[f64], width: usize, answer: &mut [f64]) {
    let depth = b.len() / width;
    if answer.len() / width < FEW {
        for (row, into) in a.chunks_exact(depth).zip(answer.chunks_exact_mut(width)) {
            add_rows(row, b, width, into);
        }
        return;
    }
    // A strip of the right side, a few columns wide, with its rows one after another.
    let mut strip = vec![[0.0; WIDE]; depth];
    for left in (0..width).step_by(WIDE) {
        let count = WIDE.min(width - left);
        for (into, row) in strip.iter_mut().zip(b.chunks_exact(width)) {
            into[..count].copy_from_slice(&row[left..left + count]);
        }
        let bands = a.chunks(depth * ROWS).zip(answer.chunks_mut(width * ROWS));
        for (band, into) in bands {
            if band.len() == depth * ROWS {
                put(&sums::<ROWS, WIDE>(band, &strip), into, width, left, count);
                continue;
            }
            let rows = band.chunks_exact(depth).zip(into.chunks_exact_mut(width));
            for (row, into) in rows {
                put(&sums::<1, WIDE>(row, &strip), into, width, left, count);
            }
        }
    }
}

/// A few rows times a strip. The sums stay in registers until they are done, which the compiler
/// only sees when the loops count.
#[inline(always)]
#[allow(clippy::needless_range_loop)]
fn sums<const HIGH: usize, const WIDE: usize>(
    band: &[f64],
    strip: &[[f64; WIDE]],
) -> [[f64; WIDE]; HIGH] {
    let depth = strip.len();
    let rows: [&[f64]; HIGH] = std::array::from_fn(|row| &band[row * depth..][..depth]);
    let mut sums = [[0.0; WIDE]; HIGH];
    for (index, from) in strip.iter().enumerate() {
        for row in 0..HIGH {
            let scale = rows[row][index];
            for column in 0..WIDE {
                sums[row][column] += scale * from[column];
            }
        }
    }
    sums
}

#[inline(always)]
fn put<const WIDE: usize>(
    sums: &[[f64; WIDE]],
    into: &mut [f64],
    width: usize,
    left: usize,
    count: usize,
) {
    for (sums, into) in sums.iter().zip(into.chunks_exact_mut(width)) {
        into[left..left + count].copy_from_slice(&sums[..count]);
    }
}

/// Adds the rows of the right side to a row of the answer, each times its number of the left side.
#[inline(always)]
fn add_rows(row: &[f64], b: &[f64], width: usize, into: &mut [f64]) {
    let (scales, other_scales) = row.as_chunks::<4>();
    let mut from = b.chunks_exact(width * 4);
    for (scales, from) in scales.iter().zip(&mut from) {
        let (first, from) = from.split_at(width);
        let (second, from) = from.split_at(width);
        let (third, fourth) = from.split_at(width);
        let rows = first.iter().zip(second).zip(third).zip(fourth);
        for (into, (((first, second), third), fourth)) in into.iter_mut().zip(rows) {
            *into = *into
                + scales[0] * first
                + scales[1] * second
                + scales[2] * third
                + scales[3] * fourth;
        }
    }
    for (scale, from) in other_scales.iter().zip(from.remainder().chunks_exact(width)) {
        for (into, from) in into.iter_mut().zip(from) {
            *into += scale * from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fill, product};

    /// As it is written in a book.
    fn plain(a: &[f64], b: &[f64], height: usize, width: usize) -> Vec<f64> {
        let depth = b.len() / width;
        let at = |row: usize, column: usize| {
            (0..depth)
                .fold(0.0, |sum, index| sum + a[row * depth + index] * b[index * width + column])
        };
        (0..height).flat_map(|row| (0..width).map(move |column| at(row, column))).collect()
    }

    fn numbers(count: usize, mut seed: u64) -> Vec<f64> {
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (seed >> 11) as f64 / (1_u64 << 50) as f64 - 4.0
        };
        (0..count).map(|_| next()).collect()
    }

    #[test]
    fn every_size_gives_the_same_bits_as_the_plain_way() {
        let bits = |numbers: &[f64]| numbers.iter().map(|it| it.to_bits()).collect::<Vec<_>>();
        for height in [1, 2, 3, 4, 5, 8, 11] {
            for depth in [1, 2, 3, 4, 7, 16] {
                for width in [1, 2, 3, 4, 5, 8, 9, 17] {
                    let mut a = numbers(height * depth, 7);
                    let b = numbers(depth * width, 11);
                    // Nothing is left out because it is multiplied by nought.
                    a[0] = 0.0;
                    let expected = bits(&plain(&a, &b, height, width));
                    let size = format!("{height}x{depth} by {depth}x{width}");
                    assert_eq!(bits(&product(&a, &b, height, width)), expected, "{size}");
                    let mut answer = vec![0.0; height * width];
                    fill::<4>(&a, &b, width, &mut answer);
                    assert_eq!(bits(&answer), expected, "{size}, four wide");
                }
            }
        }
    }

    #[test]
    fn what_is_no_number_is_not_lost() {
        let (a, b) = ([0.0; 5], [f64::INFINITY]);
        assert!(product(&a, &b, 5, 1).iter().all(|number| number.is_nan()));
    }
}
