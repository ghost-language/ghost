//! The product of two matrices, which is most of what a neural network does.
//!
//! What each number of the answer is made of is added up in the order of the rows of the right
//! side, however it is worked out, so a program gets the same numbers on every computer. That is
//! why nothing here multiplies and adds in one step: it rounds once instead of twice, and not
//! every processor can.

//!
//! The inner loop says itself which registers it uses. Left to the compiler, the same lines were
//! nearly three times slower in one build than in another.

use crate::matrix::Real;

/// How many rows of the left side are worked on at once, and how many registers of columns.
const ROWS: usize = 4;
const ACROSS: usize = 2;

/// The most numbers that so many registers hold.
const MOST: usize = 16;

/// Below this many rows on the left, putting the right side in order takes longer than it saves.
const FEW: usize = 4;

/// Multiplies a matrix of `height` rows with one that is `width` wide. The left one is as wide as
/// the right one is high.
pub(super) fn product<T: Wide>(a: &[T], b: &[T], height: usize, width: usize) -> Vec<T> {
    let mut answer = vec![T::default(); height * width];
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
    fill::<T::Usual>(a, b, width, &mut answer);
    answer
}

/// The same with registers of 32 bytes, where every x86 has those of 16.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn with_avx2<T: Wide>(a: &[T], b: &[T], width: usize, answer: &mut [T]) {
    fill::<T::Avx2>(a, b, width, answer);
}

/// A number that there are registers for.
pub(super) trait Wide: Real {
    /// Those that every processor of this sort has.
    type Usual: Register<Number = Self>;
    #[cfg(target_arch = "x86_64")]
    type Avx2: Register<Number = Self>;
}

/// Some numbers that a processor works on at once.
///
/// All of it may only be called where the processor has these registers, and `load` and `store`
/// need as many numbers there as one holds.
#[allow(unsafe_code)]
pub(super) trait Register: Copy {
    type Number: Real;
    const COUNT: usize;
    unsafe fn all(number: Self::Number) -> Self;
    unsafe fn load(from: *const Self::Number) -> Self;
    unsafe fn store(self, to: *mut Self::Number);
    unsafe fn plus(self, other: Self) -> Self;
    unsafe fn times(self, other: Self) -> Self;
}

macro_rules! register {
    ($register:ty, $number:ty, $count:literal, $all:ident, $load:ident, $store:ident, $add:ident,
     $multiply:ident) => {
        #[allow(unsafe_code)]
        // SAFETY, of each: up to the caller.
        impl Register for $register {
            type Number = $number;
            const COUNT: usize = $count;

            #[inline(always)]
            unsafe fn all(number: $number) -> Self {
                unsafe { arch::$all(number) }
            }

            #[inline(always)]
            unsafe fn load(from: *const $number) -> Self {
                unsafe { arch::$load(from) }
            }

            #[inline(always)]
            unsafe fn store(self, to: *mut $number) {
                unsafe { arch::$store(to, self) }
            }

            #[inline(always)]
            unsafe fn plus(self, other: Self) -> Self {
                unsafe { arch::$add(self, other) }
            }

            #[inline(always)]
            unsafe fn times(self, other: Self) -> Self {
                unsafe { arch::$multiply(self, other) }
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
mod registers {
    use super::{Register, Wide};
    use std::arch::x86_64 as arch;

    register!(
        arch::__m128,
        f32,
        4,
        _mm_set1_ps,
        _mm_loadu_ps,
        _mm_storeu_ps,
        _mm_add_ps,
        _mm_mul_ps
    );
    register!(
        arch::__m128d,
        f64,
        2,
        _mm_set1_pd,
        _mm_loadu_pd,
        _mm_storeu_pd,
        _mm_add_pd,
        _mm_mul_pd
    );
    register!(
        arch::__m256,
        f32,
        8,
        _mm256_set1_ps,
        _mm256_loadu_ps,
        _mm256_storeu_ps,
        _mm256_add_ps,
        _mm256_mul_ps
    );
    register!(
        arch::__m256d,
        f64,
        4,
        _mm256_set1_pd,
        _mm256_loadu_pd,
        _mm256_storeu_pd,
        _mm256_add_pd,
        _mm256_mul_pd
    );

    impl Wide for f32 {
        type Usual = arch::__m128;
        type Avx2 = arch::__m256;
    }

    impl Wide for f64 {
        type Usual = arch::__m128d;
        type Avx2 = arch::__m256d;
    }
}

#[cfg(target_arch = "aarch64")]
mod registers {
    use super::{Register, Wide};
    use std::arch::aarch64 as arch;

    register!(arch::float32x4_t, f32, 4, vdupq_n_f32, vld1q_f32, vst1q_f32, vaddq_f32, vmulq_f32);
    register!(arch::float64x2_t, f64, 2, vdupq_n_f64, vld1q_f64, vst1q_f64, vaddq_f64, vmulq_f64);

    impl Wide for f32 {
        type Usual = arch::float32x4_t;
    }

    impl Wide for f64 {
        type Usual = arch::float64x2_t;
    }
}

/// Where nothing is known of the processor, a few numbers stand for a register.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
impl Wide for f32 {
    type Usual = [f32; 4];
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
impl Wide for f64 {
    type Usual = [f64; 2];
}

#[cfg(any(test, not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
#[allow(unsafe_code)]
impl<T: Real, const N: usize> Register for [T; N] {
    type Number = T;
    const COUNT: usize = N;

    #[inline(always)]
    unsafe fn all(number: T) -> Self {
        [number; N]
    }

    #[inline(always)]
    unsafe fn load(from: *const T) -> Self {
        // SAFETY: there are as many, says the caller.
        unsafe { from.cast::<[T; N]>().read() }
    }

    #[inline(always)]
    unsafe fn store(self, to: *mut T) {
        // SAFETY: there is room for as many, says the caller.
        unsafe { to.cast::<[T; N]>().write(self) }
    }

    #[inline(always)]
    unsafe fn plus(self, other: Self) -> Self {
        std::array::from_fn(|index| self[index] + other[index])
    }

    #[inline(always)]
    unsafe fn times(self, other: Self) -> Self {
        std::array::from_fn(|index| self[index] * other[index])
    }
}

/// Only called where the processor has these registers.
#[inline(always)]
fn fill<R: Register>(a: &[R::Number], b: &[R::Number], width: usize, answer: &mut [R::Number]) {
    let depth = b.len() / width;
    if answer.len() / width < FEW {
        for (row, into) in a.chunks_exact(depth).zip(answer.chunks_exact_mut(width)) {
            add_rows(row, b, width, into);
        }
        return;
    }
    let wide = R::COUNT * ACROSS;
    // A strip of the right side, a few columns wide, with its rows one after another.
    let mut strip = vec![R::Number::default(); depth * wide];
    for left in (0..width).step_by(wide) {
        let count = wide.min(width - left);
        for (into, row) in strip.chunks_exact_mut(wide).zip(b.chunks_exact(width)) {
            into[..count].copy_from_slice(&row[left..left + count]);
        }
        let bands = a.chunks(depth * ROWS).zip(answer.chunks_mut(width * ROWS));
        for (band, into) in bands {
            if band.len() == depth * ROWS {
                sums::<R, ROWS>(band, &strip, depth, into, width, left, count);
                continue;
            }
            let rows = band.chunks_exact(depth).zip(into.chunks_exact_mut(width));
            for (row, into) in rows {
                sums::<R, 1>(row, &strip, depth, into, width, left, count);
            }
        }
    }
}

/// A few rows times a strip, put into the answer from the column `left` on. The sums stay in
/// registers until they are done.
#[inline(always)]
fn sums<R: Register, const HIGH: usize>(
    band: &[R::Number],
    strip: &[R::Number],
    depth: usize,
    into: &mut [R::Number],
    width: usize,
    left: usize,
    count: usize,
) {
    let wide = R::COUNT * ACROSS;
    assert!(band.len() == HIGH * depth && strip.len() == depth * wide && wide <= MOST);
    let mut made = [[R::Number::default(); MOST]; HIGH];
    // SAFETY: whoever calls `fill` knows the processor, and no place is past the lengths above.
    #[allow(unsafe_code)]
    unsafe {
        let mut sums = [[R::all(R::Number::default()); ACROSS]; HIGH];
        for index in 0..depth {
            let from = strip.as_ptr().add(index * wide);
            let from = [R::load(from), R::load(from.add(R::COUNT))];
            for (row, sums) in sums.iter_mut().enumerate() {
                let scale = R::all(*band.get_unchecked(row * depth + index));
                sums[0] = sums[0].plus(scale.times(from[0]));
                sums[1] = sums[1].plus(scale.times(from[1]));
            }
        }
        for (made, sums) in made.iter_mut().zip(sums) {
            sums[0].store(made.as_mut_ptr());
            sums[1].store(made.as_mut_ptr().add(R::COUNT));
        }
    }
    for (made, into) in made.iter().zip(into.chunks_exact_mut(width)) {
        into[left..left + count].copy_from_slice(&made[..count]);
    }
}

/// Adds the rows of the right side to a row of the answer, each times its number of the left side.
#[inline(always)]
fn add_rows<T: Real>(row: &[T], b: &[T], width: usize, into: &mut [T]) {
    let (scales, other_scales) = row.as_chunks::<4>();
    let mut from = b.chunks_exact(width * 4);
    for (scales, from) in scales.iter().zip(&mut from) {
        let (first, from) = from.split_at(width);
        let (second, from) = from.split_at(width);
        let (third, fourth) = from.split_at(width);
        let rows = first.iter().zip(second).zip(third).zip(fourth);
        for (into, (((first, second), third), fourth)) in into.iter_mut().zip(rows) {
            *into = *into
                + scales[0] * *first
                + scales[1] * *second
                + scales[2] * *third
                + scales[3] * *fourth;
        }
    }
    for (scale, from) in other_scales.iter().zip(from.remainder().chunks_exact(width)) {
        for (into, from) in into.iter_mut().zip(from) {
            *into = *into + *scale * *from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Register, Wide, fill, product};

    /// As it is written in a book.
    fn plain<T: Wide>(a: &[T], b: &[T], height: usize, width: usize) -> Vec<T> {
        let depth = b.len() / width;
        let at = |row: usize, column: usize| {
            (0..depth).fold(T::default(), |sum, index| {
                sum + a[row * depth + index] * b[index * width + column]
            })
        };
        (0..height).flat_map(|row| (0..width).map(move |column| at(row, column))).collect()
    }

    fn numbers<T: Wide>(count: usize, mut seed: u64) -> Vec<T> {
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (seed >> 11) as f64 / (1_u64 << 50) as f64 - 4.0
        };
        (0..count).map(|_| T::of(next())).collect()
    }

    /// Each number as it lies in memory. A float32 as a float64 is one of its own.
    fn bits<T: Wide>(numbers: &[T]) -> Vec<u64> {
        numbers.iter().map(|it| it.double().to_bits()).collect()
    }

    fn compare<T: Wide, Plain: Register<Number = T>>() {
        for height in [1, 2, 3, 4, 5, 8, 11] {
            for depth in [1, 2, 3, 4, 7, 16] {
                for width in [1, 2, 3, 4, 5, 8, 9, 17, 33] {
                    let mut a = numbers::<T>(height * depth, 7);
                    let b = numbers::<T>(depth * width, 11);
                    // Nothing is left out because it is multiplied by nought.
                    a[0] = T::default();
                    let expected = bits(&plain(&a, &b, height, width));
                    let size = format!("{height}x{depth} by {depth}x{width}");
                    assert_eq!(bits(&product(&a, &b, height, width)), expected, "{size}");
                    let mut answer = vec![T::default(); height * width];
                    fill::<T::Usual>(&a, &b, width, &mut answer);
                    assert_eq!(bits(&answer), expected, "{size}, with the usual registers");
                    let mut answer = vec![T::default(); height * width];
                    fill::<Plain>(&a, &b, width, &mut answer);
                    assert_eq!(bits(&answer), expected, "{size}, without registers");
                }
            }
        }
    }

    #[test]
    fn every_size_gives_the_same_bits_as_the_plain_way() {
        compare::<f64, [f64; 2]>();
        compare::<f32, [f32; 4]>();
    }

    #[test]
    fn what_is_no_number_is_not_lost() {
        let (a, b) = ([0.0; 5], [f64::INFINITY]);
        assert!(product(&a, &b, 5, 1).iter().all(|number| number.is_nan()));
    }
}
