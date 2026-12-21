//! Exact checks: bits really used, and hi-res files that came from a lower rate.
use crate::model::{Cutoff, Segment};

/// Report real bits only when they fall short of the stated bits by this much.
const MIN_BIT_GAP: u32 = 4;
/// Edge match tolerance around an old Nyquist, Hz.
const EDGE_TOL_HZ: f32 = 900.0;
/// An edge below this in a hi-res file is a 44.1 kHz source with a low-pass.
const LOW_EDGE_HZ: f32 = 21_000.0;
/// The edge must sit below this fraction of the Nyquist of the file.
const MAX_EDGE_FRAC: f32 = 0.9;
/// (old Nyquist, old sample rate).
const OLD_NYQUIST: [(f32, u32); 4] = [
    (22_050.0, 44_100),
    (24_000.0, 48_000),
    (44_100.0, 88_200),
    (48_000.0, 96_000),
];

/// Bits really in use, when clearly fewer than `stated` (> 16): trailing zero bits of 24-bit
/// integers (every sample * 2^23 is exact for up to 24-bit input).
pub fn real_bits(segments: &[Segment], stated: Option<u32>) -> Option<u32> {
    let stated = stated.filter(|&b| b > 16)?;
    let mut or = 0u32;
    for v in segments.iter().flat_map(|s| s.channels.iter()).flatten() {
        if !v.is_finite() {
            continue;
        }
        or |= (v * 8_388_608.0).round().abs().min(16_777_215.0) as u32;
    }
    if or == 0 {
        return None;
    }
    let real = (24 - or.trailing_zeros()).max(1);
    (real + MIN_BIT_GAP <= stated).then_some(real)
}

/// Older sample rate a hi-res file fits in, judged from the spectral edge.
pub fn upsampled_from(cutoff: Option<&Cutoff>, sample_rate: u32) -> Option<u32> {
    if sample_rate <= 48_000 {
        return None;
    }
    let edge = cutoff?.hz;
    if edge >= MAX_EDGE_FRAC * sample_rate as f32 / 2.0 {
        return None;
    }
    if edge < LOW_EDGE_HZ {
        return Some(44_100);
    }
    OLD_NYQUIST
        .iter()
        .find(|(n, _)| (edge - n).abs() <= EDGE_TOL_HZ)
        .map(|&(_, r)| r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(f: impl Fn(usize) -> f32) -> Vec<Segment> {
        vec![Segment {
            start: 0,
            channels: vec![(0..5000).map(f).collect()],
        }]
    }

    #[test]
    fn padded_24_bit_reports_16() {
        let s = seg(|i| ((i as i32 * 37 % 60_000) - 30_000) as f32 / 32768.0);
        assert_eq!(real_bits(&s, Some(24)), Some(16));
        assert_eq!(real_bits(&s, Some(16)), None);
    }

    #[test]
    fn full_24_bit_is_not_reported() {
        let s = seg(|i| ((i as i32 * 7919 % 16_000_000) - 8_000_000 + 1) as f32 / 8_388_608.0);
        assert_eq!(real_bits(&s, Some(24)), None);
        assert_eq!(real_bits(&seg(|_| 0.0), Some(24)), None);
    }

    #[test]
    fn edges_map_to_old_rates() {
        let c = |hz| Some(Cutoff { hz, drop_db: 40.0 });
        assert_eq!(upsampled_from(c(22_000.0).as_ref(), 96_000), Some(44_100));
        assert_eq!(upsampled_from(c(24_100.0).as_ref(), 96_000), Some(48_000));
        assert_eq!(upsampled_from(c(44_000.0).as_ref(), 192_000), Some(88_200));
        assert_eq!(upsampled_from(c(18_000.0).as_ref(), 96_000), Some(44_100));
        assert_eq!(upsampled_from(c(30_000.0).as_ref(), 96_000), None);
        assert_eq!(upsampled_from(c(22_000.0).as_ref(), 44_100), None);
        assert_eq!(upsampled_from(None, 96_000), None);
    }
}
