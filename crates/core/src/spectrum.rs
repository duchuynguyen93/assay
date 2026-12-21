//! Average spectrum (Welch) and the steep lowpass shelf in it.
use std::f32::consts::PI;

use realfft::RealFftPlanner;

use crate::model::{Cutoff, Segment};

const FFT: usize = 8192;
/// Smallest level drop that counts as a shelf, dB.
pub const MIN_DROP_DB: f32 = 14.0;
/// Everything above the edge must stay this far below the level under it, dB.
const ABOVE_MARGIN_DB: f32 = 10.0;
/// Shelves are looked for above this frequency.
const MIN_EDGE_HZ: f32 = 10_000.0;
/// Bands each side of the edge, Hz away from it: (near, far).
const NEAR_HZ: f32 = 150.0;
const FAR_HZ: f32 = 900.0;
const GUARD_HZ: f32 = 300.0;
/// Converter filters end here for rates up to 48 kHz, as a fraction of the sample rate.
const NORMAL_FILTER_FRAC: f32 = 0.47;
/// Floor of the power estimate, about -150 dBFS.
const FLOOR: f64 = 1e-15;

/// Mean power of all channels over all segments, in dBFS (full-scale sine = 0).
/// `FFT / 2 + 1` bins, bin 0 = 0 Hz, last = Nyquist. Empty when no segment holds a frame.
pub fn welch(segments: &[Segment]) -> Vec<f32> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
    let win: Vec<f32> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT as f32).cos())
        .collect();
    let gain = f64::from(win.iter().sum::<f32>() / 2.0).powi(2);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut power = vec![0.0f64; FFT / 2 + 1];
    let mut count = 0usize;
    for seg in segments {
        for ch in &seg.channels {
            let mut s = 0;
            while s + FFT <= ch.len() {
                for ((b, &x), &w) in buf.iter_mut().zip(&ch[s..s + FFT]).zip(&win) {
                    *b = x * w;
                }
                if fft
                    .process_with_scratch(&mut buf, &mut spec, &mut scratch)
                    .is_ok()
                {
                    for (p, c) in power.iter_mut().zip(&spec) {
                        *p += f64::from(c.norm_sqr());
                    }
                    count += 1;
                }
                s += FFT / 2;
            }
        }
    }
    if count == 0 {
        return Vec::new();
    }
    power
        .iter()
        .map(|&p| (10.0 * (p / count as f64 / gain).max(FLOOR).log10()) as f32)
        .collect()
}

/// Strongest steep lowpass shelf above 10 kHz, if it is sharp enough to be a codec's.
pub fn find_cutoff(db: &[f32], sample_rate: u32) -> Option<Cutoff> {
    let nyq = sample_rate as f32 / 2.0;
    if db.len() < 16 || nyq <= 0.0 {
        return None;
    }
    let bin_hz = nyq / (db.len() - 1) as f32;
    let hz = |h: f32| (h / bin_hz).round() as usize;
    let (near, far, guard) = (hz(NEAR_HZ).max(1), hz(FAR_HZ).max(2), hz(GUARD_HZ).max(1));
    let max_edge = if sample_rate <= 48_000 {
        NORMAL_FILTER_FRAC * sample_rate as f32
    } else {
        nyq
    };
    // Prefix sums for band means, suffix maxima for "everything above".
    let mut pre = vec![0.0f64; db.len() + 1];
    for (i, &v) in db.iter().enumerate() {
        pre[i + 1] = pre[i] + f64::from(v);
    }
    let mean = |a: usize, b: usize| ((pre[b] - pre[a]) / (b - a) as f64) as f32;
    let mut top = vec![f32::MIN; db.len() + 1];
    for i in (0..db.len()).rev() {
        top[i] = top[i + 1].max(db[i]);
    }
    let mut best: Option<(usize, f32, f32, f32)> = None;
    for f in hz(MIN_EDGE_HZ).max(far)..db.len().saturating_sub(far) {
        if f as f32 * bin_hz > max_edge {
            break;
        }
        let below = mean(f - far, f - near);
        let above = mean(f + near, f + far);
        let drop = below - above;
        if drop < MIN_DROP_DB || best.is_some_and(|b| drop <= b.1) {
            continue;
        }
        if top[(f + guard).min(db.len())] > below - ABOVE_MARGIN_DB {
            continue;
        }
        best = Some((f, drop, below, above));
    }
    let (f, drop, below, above) = best?;
    // Edge = first bin around `f` that falls under the halfway level.
    let mid = (below + above) / 2.0;
    let edge = (f - far / 2..=f + far / 2)
        .find(|&i| db[i] <= mid)
        .unwrap_or(f);
    Some(Cutoff {
        hz: edge as f32 * bin_hz,
        drop_db: drop,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_scale_sine_is_zero_db() {
        let sr = 44_100.0f32;
        // Bin-centred tone: 1000 bins * sr / FFT.
        let f = 1000.0 * sr / FFT as f32;
        let x: Vec<f32> = (0..FFT * 3)
            .map(|i| (2.0 * PI * f * i as f32 / sr).sin())
            .collect();
        let db = welch(&[Segment {
            start: 0,
            channels: vec![x],
        }]);
        assert_eq!(db.len(), FFT / 2 + 1);
        assert!(db[1000].abs() < 0.2, "{}", db[1000]);
    }

    #[test]
    fn synthetic_shelf_is_found() {
        let sr = 44_100u32;
        let bins = FFT / 2 + 1;
        let bin_hz = sr as f32 / 2.0 / (bins - 1) as f32;
        let db: Vec<f32> = (0..bins)
            .map(|i| {
                if i as f32 * bin_hz < 16_000.0 {
                    -50.0
                } else {
                    -110.0
                }
            })
            .collect();
        let c = find_cutoff(&db, sr).expect("shelf");
        assert!((c.hz - 16_000.0).abs() < 200.0, "{}", c.hz);
        let flat = vec![-60.0f32; bins];
        assert!(find_cutoff(&flat, sr).is_none());
        assert!(find_cutoff(&[], sr).is_none());
    }

    #[test]
    fn normal_converter_edge_is_ignored() {
        let sr = 44_100u32;
        let bins = FFT / 2 + 1;
        let bin_hz = sr as f32 / 2.0 / (bins - 1) as f32;
        let db: Vec<f32> = (0..bins)
            .map(|i| {
                if i as f32 * bin_hz < 21_500.0 {
                    -50.0
                } else {
                    -110.0
                }
            })
            .collect();
        assert!(find_cutoff(&db, sr).is_none());
    }
}
