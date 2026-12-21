//! MDCT scan for AAC / Vorbis style codecs: 2048-point windows, hop 1024, all 1024 offsets.
use std::f64::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use super::fastmath::sum_log2;
use super::score::BANDS;

/// Window length and hop.
pub const WIN: usize = 2048;
pub const HOP: usize = WIN / 2;
/// Bins scored: 70..780 of 1024, split into `BANDS` equal bands.
const BIN0: usize = 70;
const BIN1: usize = 780;
/// Frames averaged per offset.
pub const MAX_FRAMES: usize = 24;

/// Window shapes scanned for each position, in result order.
pub const WINDOWS: usize = 3;

pub fn sine(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (PI / n as f64 * (i as f64 + 0.5)).sin() as f32)
        .collect()
}

pub fn vorbis(n: usize) -> Vec<f32> {
    sine(n)
        .iter()
        .map(|&s| (PI / 2.0 * f64::from(s) * f64::from(s)).sin() as f32)
        .collect()
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..60 {
        term *= q / (f64::from(k) * f64::from(k));
        sum += term;
    }
    sum
}

/// Kaiser-Bessel-derived window of length `n` (alpha 4 is the AAC choice).
pub fn kbd(n: usize, alpha: f64) -> Vec<f32> {
    let m = n / 2 + 1;
    let beta = PI * alpha;
    let kaiser: Vec<f64> = (0..m)
        .map(|i| {
            let r = 2.0 * i as f64 / (m as f64 - 1.0) - 1.0;
            bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt())
        })
        .collect();
    let total: f64 = kaiser.iter().sum();
    let mut acc = 0.0;
    let half: Vec<f32> = kaiser[..m - 1]
        .iter()
        .map(|k| {
            acc += k;
            (acc / total).sqrt() as f32
        })
        .collect();
    half.iter().chain(half.iter().rev()).copied().collect()
}

/// Orthonormal MDCT of `n2` inputs to `n2 / 2` coefficients through an `n2 / 4`-point complex FFT.
pub struct Mdct {
    n2: usize,
    fft: Arc<dyn Fft<f32>>,
    pre: Vec<Complex<f32>>,
    post: Vec<Complex<f32>>,
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    u: Vec<f32>,
    out: Vec<f32>,
}

impl Mdct {
    pub fn new(n2: usize) -> Self {
        let m = n2 / 2;
        let h = m / 2;
        let fft = FftPlanner::<f32>::new().plan_fft_forward(h);
        let tw = |a: f64| Complex::new(a.cos() as f32, -a.sin() as f32);
        let pre = (0..h)
            .map(|n| tw(PI * (4.0 * n as f64 + 1.0) / (4.0 * m as f64)))
            .collect();
        let post = (0..h).map(|n| tw(PI * n as f64 / m as f64)).collect();
        let scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        Self {
            n2,
            fft,
            pre,
            post,
            buf: vec![Complex::new(0.0, 0.0); h],
            scratch,
            u: vec![0.0; m],
            out: vec![0.0; m],
        }
    }

    /// Transform one frame `x[..n2]` with window `w`. The result lives until the next call.
    pub fn transform(&mut self, x: &[f32], w: &[f32]) -> &[f32] {
        let m = self.n2 / 2;
        let h = m / 2;
        let (x, w) = (&x[..self.n2], &w[..self.n2]);
        // Fold (a, b, c, d) into (-c_r - d, a - b_r), windowed.
        for n in 0..h {
            let (i, j) = (3 * h - 1 - n, 3 * h + n);
            self.u[n] = -w[i] * x[i] - w[j] * x[j];
            let (i, j) = (n, m - 1 - n);
            self.u[h + n] = w[i] * x[i] - w[j] * x[j];
        }
        for n in 0..h {
            let v = Complex::new(self.u[2 * n], self.u[m - 1 - 2 * n]);
            self.buf[n] = v * self.pre[n];
        }
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);
        let scale = (2.0 / m as f32).sqrt();
        for k in 0..h {
            let y = self.buf[k] * self.post[k];
            self.out[2 * k] = y.re * scale;
            self.out[m - 1 - 2 * k] = -y.im * scale;
        }
        &self.out
    }
}

/// Scans all offsets for the three window shapes.
pub struct MdctScan {
    mdct: Mdct,
    windows: [Vec<f32>; WINDOWS],
    frames: usize,
}

impl MdctScan {
    pub fn new(frames: usize) -> Self {
        Self {
            mdct: Mdct::new(WIN),
            windows: [kbd(WIN, 4.0), sine(WIN), vorbis(WIN)],
            frames,
        }
    }

    /// Frames averaged for a signal of `len` samples.
    fn frames_for(&self, len: usize) -> Option<usize> {
        if len < WIN + HOP {
            return None;
        }
        Some(self.frames.min((len - WIN - HOP) / HOP).max(1))
    }

    /// Mean `log2(|c| + 0.5)` per band at offset `o`, window shape `wi`, `nf` frames.
    fn offset_stats(&mut self, x: &[f32], wi: usize, o: usize, nf: usize, out: &mut [f32]) {
        let width = (BIN1 - BIN0) / BANDS;
        let w = &self.windows[wi];
        let mut acc = [0.0f32; BANDS];
        for j in 0..nf {
            let s = o + j * HOP;
            let c = self.mdct.transform(&x[s..s + WIN], w);
            for (b, a) in acc.iter_mut().enumerate() {
                let lo = BIN0 + b * width;
                *a += sum_log2(&c[lo..lo + width], 1.0);
            }
        }
        let norm = 1.0 / (nf * width) as f32;
        for (o, a) in out.iter_mut().zip(&acc) {
            *o = a * norm;
        }
    }

    /// For each window shape in `wins`: `stats[o * BANDS + b]`, mean `log2(|c| + 0.5)` of band `b`
    /// at offset `o`. `None` when `x` is too short for a single frame.
    pub fn scan(&mut self, x: &[f32], wins: &[usize]) -> Option<Vec<Vec<f32>>> {
        let nf = self.frames_for(x.len())?;
        let mut out: Vec<Vec<f32>> = wins.iter().map(|_| vec![0.0; HOP * BANDS]).collect();
        for o in 0..HOP {
            for (res, &wi) in out.iter_mut().zip(wins) {
                self.offset_stats(x, wi, o, nf, &mut res[o * BANDS..(o + 1) * BANDS]);
            }
        }
        Some(out)
    }

    /// Band stats of one window shape at the given offsets only: `stats[i * BANDS + b]`.
    pub fn stats_at(&mut self, x: &[f32], wi: usize, offsets: &[usize]) -> Option<Vec<f32>> {
        let nf = self.frames_for(x.len())?;
        let mut out = vec![0.0; offsets.len() * BANDS];
        for (i, &o) in offsets.iter().enumerate() {
            self.offset_stats(x, wi, o % HOP, nf, &mut out[i * BANDS..(i + 1) * BANDS]);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 8) as f32 / 8_388_608.0 - 1.0
            })
            .collect()
    }

    fn direct(x: &[f32], w: &[f32]) -> Vec<f64> {
        let n2 = x.len();
        let m = n2 / 2;
        (0..m)
            .map(|k| {
                let s: f64 = (0..n2)
                    .map(|n| {
                        let ph =
                            PI / m as f64 * (n as f64 + 0.5 + m as f64 / 2.0) * (k as f64 + 0.5);
                        f64::from(x[n]) * f64::from(w[n]) * ph.cos()
                    })
                    .sum();
                s * (2.0 / m as f64).sqrt()
            })
            .collect()
    }

    #[test]
    fn fast_equals_direct() {
        for n2 in [64usize, 256, 2048] {
            let x = noise(n2, 3);
            let w = sine(n2);
            let mut m = Mdct::new(n2);
            let fast = m.transform(&x, &w).to_vec();
            let want = direct(&x, &w);
            for (a, b) in fast.iter().zip(&want) {
                assert!((f64::from(*a) - b).abs() < 1e-3, "{n2}: {a} vs {b}");
            }
        }
    }

    #[test]
    fn windows_are_power_complementary() {
        for w in [kbd(WIN, 4.0), sine(WIN), vorbis(WIN)] {
            for i in 0..HOP {
                let s = w[i] * w[i] + w[i + HOP] * w[i + HOP];
                assert!((s - 1.0).abs() < 1e-4, "{i}: {s}");
            }
        }
    }

    #[test]
    fn scan_is_finite_and_short_input_is_none() {
        let mut sc = MdctScan::new(2);
        assert!(sc.scan(&noise(1000, 1), &[0]).is_none());
        let r = sc.scan(&noise(6000, 2), &[0, 1, 2]).expect("long enough");
        assert!(r.iter().all(|s| s.iter().all(|v| v.is_finite())));
        let a = sc
            .stats_at(&noise(6000, 2), 1, &[5, 1030])
            .expect("long enough");
        assert_eq!(a.len(), 2 * BANDS);
        assert_eq!(a[..BANDS], r[1][5 * BANDS..6 * BANDS]);
    }
}
