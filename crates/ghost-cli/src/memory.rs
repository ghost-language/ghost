//! What the program for any Linux has instead of parts of musl, which are small rather than fast:
//! how memory is handed out, and how it is copied. Only programs built against musl have this.
//!
//! On x86-64, musl copies with an instruction that takes a while to begin, and a program that works
//! with text copies a few bytes at a time. With both, such programs take about as long as with glibc.
#![allow(unsafe_code)]

#[cfg(all(target_env = "musl", target_pointer_width = "64"))]
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(all(target_env = "musl", target_arch = "x86_64"))]
mod replaced {
    /// # Safety
    /// As in C.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, count: usize) -> *mut u8 {
        // SAFETY: what the caller promises.
        unsafe { super::copy(to, from, count) };
        to
    }

    /// # Safety
    /// As in C.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, count: usize) -> *mut u8 {
        // SAFETY: what the caller promises.
        unsafe { super::copy(to, from, count) };
        to
    }
}

/// Copies `count` bytes. The two places may overlap.
///
/// Up to 32 bytes are read whole before any are written: the first and the last few, which
/// share some in the middle. Of more, the last 16 are read first and written last.
///
/// # Safety
/// All of `from` can be read, and all of `to` written.
#[cfg(all(any(target_env = "musl", test), target_arch = "x86_64"))]
#[inline(always)]
unsafe fn copy(to: *mut u8, from: *const u8, count: usize) {
    use std::arch::asm;

    /// Longer ones are quicker with the instruction that takes a while to begin.
    const LONG: usize = 2048;

    /// The first and the last bytes, as many of each as `$kind` has.
    macro_rules! ends {
        ($kind:ty) => {{
            let last = count - size_of::<$kind>();
            let (a, b) = (
                from.cast::<$kind>().read_unaligned(),
                from.add(last).cast::<$kind>().read_unaligned(),
            );
            to.cast::<$kind>().write_unaligned(a);
            to.add(last).cast::<$kind>().write_unaligned(b);
        }};
    }

    type Wide = std::arch::x86_64::__m128i;
    const WIDE: usize = size_of::<Wide>();

    // SAFETY: every place is within `count` bytes of where the two begin.
    unsafe {
        match count {
            0 => {}
            1 => *to = *from,
            2..=3 => ends!(u16),
            4..=7 => ends!(u32),
            8..=15 => ends!(u64),
            16..=32 => ends!(Wide),
            // Forwards is right unless `to` begins inside of `from`.
            _ if (to as usize).wrapping_sub(from as usize) >= count => {
                if count >= LONG {
                    asm!("rep movsb", inout("rcx") count => _, inout("rdi") to => _, inout("rsi") from => _,
                        options(nostack, preserves_flags));
                    return;
                }
                let last = from.add(count - WIDE).cast::<Wide>().read_unaligned();
                let mut at = 0;
                while at < count - WIDE {
                    to.add(at)
                        .cast::<Wide>()
                        .write_unaligned(from.add(at).cast::<Wide>().read_unaligned());
                    at += WIDE;
                    // Without this the compiler may see that the loop is a copy, and call `memcpy`.
                    asm!("", options(nostack, preserves_flags));
                }
                to.add(count - WIDE).cast::<Wide>().write_unaligned(last);
            }
            _ => {
                let first = from.cast::<Wide>().read_unaligned();
                let mut at = count;
                while at > WIDE {
                    at -= WIDE;
                    to.add(at)
                        .cast::<Wide>()
                        .write_unaligned(from.add(at).cast::<Wide>().read_unaligned());
                    asm!("", options(nostack, preserves_flags));
                }
                to.cast::<Wide>().write_unaligned(first);
            }
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    #[test]
    fn a_copy_is_as_the_original_however_the_two_lie() {
        let original: Vec<u8> = (0..6000u32).map(|at| (at * 31 % 251) as u8).collect();
        for count in (0..=300).chain([511, 512, 1023, 2047, 2048, 2049, 2500]) {
            for apart in [0, 1, 2, 7, 8, 15, 16, 17, 31, 32, 33, 64, 200, 2047, 2048, 2600] {
                for (from, to) in [(100, 100 + apart), (100 + apart, 100)] {
                    let mut ours = original.clone();
                    let mut right = original.clone();
                    right.copy_within(from..from + count, to);
                    let start = ours.as_mut_ptr();
                    // SAFETY: both places end before 6000.
                    unsafe { super::copy(start.add(to), start.add(from), count) };
                    assert!(ours == right, "{count} bytes from {from} to {to}");
                }
            }
        }
    }
}
