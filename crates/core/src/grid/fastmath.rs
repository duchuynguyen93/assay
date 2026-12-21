//! Fast `log2` for the scan hot loops.

/// `log2(x)` for positive normal `x`: exponent bits plus a 4th-degree polynomial on the mantissa.
/// Max error about 2e-4 (test checks < 0.01).
#[inline(always)]
pub fn log2(x: f32) -> f32 {
    let b = x.to_bits();
    let e = ((b >> 23) as i32 - 127) as f32;
    let m = f32::from_bits((b & 0x007f_ffff) | 0x3f80_0000);
    let p = -2.496_773_8
        + (4.028_370_3 + (-2.081_060_2 + (0.628_812_8 - 0.079_150_37 * m) * m) * m) * m;
    p + e
}

/// Sum of `log2(|c| * scale + 0.5)`.
#[inline]
pub fn sum_log2(c: &[f32], scale: f32) -> f32 {
    let mut acc = [0.0f32; 8];
    let (chunks, rest) = c.as_chunks::<8>();
    for ch in chunks {
        for (a, &v) in acc.iter_mut().zip(ch) {
            *a += log2(v.abs() * scale + 0.5);
        }
    }
    let tail: f32 = rest.iter().map(|&v| log2(v.abs() * scale + 0.5)).sum();
    acc.iter().sum::<f32>() + tail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log2_error_is_small() {
        let mut worst = 0.0f32;
        let mut x = 0.5f32;
        while x < 70000.0 {
            worst = worst.max((log2(x) - x.log2()).abs());
            x *= 1.0007;
        }
        assert!(worst < 0.01, "worst error {worst}");
    }

    #[test]
    fn sum_matches_scalar() {
        let v: Vec<f32> = (0..37).map(|i| i as f32 * 0.7 - 5.0).collect();
        let want: f32 = v.iter().map(|&c| (c.abs() * 0.5 + 0.5).log2()).sum();
        assert!((sum_log2(&v, 0.5) - want).abs() < 0.05);
    }
}
