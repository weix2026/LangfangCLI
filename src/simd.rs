// Copyright 2026 weix2026.
// Licensed under the Apache License, Version 2.0.

//! Small hot-path SIMD helpers.
//!
//! Scope conflict checks compare many short relative paths. The operation is
//! a byte-prefix comparison, so SSE2 can compare 16 bytes at a time before
//! the component-boundary check. The scalar fallback keeps the binary
//! portable on non-x86 targets.

#[inline]
pub fn common_prefix_len(left: &[u8], right: &[u8]) -> usize {
    #[cfg(target_arch = "x86_64")]
    {
        return unsafe { common_prefix_len_sse2(left, right) };
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        scalar_common_prefix_len(left, right)
    }
}

#[inline]
fn scalar_common_prefix_len(left: &[u8], right: &[u8]) -> usize {
    let limit = left.len().min(right.len());
    let mut i = 0;
    while i < limit && left[i] == right[i] {
        i += 1;
    }
    i
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn common_prefix_len_sse2(left: &[u8], right: &[u8]) -> usize {
    use std::arch::x86_64::*;

    let limit = left.len().min(right.len());
    let mut offset = 0;
    while offset + 16 <= limit {
        let (a, b) = unsafe {
            (
                _mm_loadu_si128(left.as_ptr().add(offset) as *const __m128i),
                _mm_loadu_si128(right.as_ptr().add(offset) as *const __m128i),
            )
        };
        let equal = _mm_cmpeq_epi8(a, b);
        let mask = _mm_movemask_epi8(equal) as u32;
        if mask != u32::MAX {
            return offset + mask.trailing_ones() as usize;
        }
        offset += 16;
    }
    offset + scalar_common_prefix_len(&left[offset..limit], &right[offset..limit])
}

#[cfg(test)]
mod tests {
    use super::common_prefix_len;

    #[test]
    fn matches_scalar_semantics() {
        for (a, b, expected) in [
            (b"src/a".as_slice(), b"src/a/x".as_slice(), 5),
            (b"src/a".as_slice(), b"src/ab".as_slice(), 5),
            (b"".as_slice(), b"src".as_slice(), 0),
            (
                b"abcdefghijklmnoX".as_slice(),
                b"abcdefghijklmnoY".as_slice(),
                15,
            ),
        ] {
            assert_eq!(common_prefix_len(a, b), expected);
        }
    }
}
