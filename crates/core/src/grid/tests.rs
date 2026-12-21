//! End-to-end tests on synthetic audio.
use std::f32::consts::PI;

use realfft::RealFftPlanner;

use super::mdct::{HOP, Mdct, WIN, kbd};
use crate::analyze::analyze;
use crate::model::{AudioInfo, Depth, Family, Report, Segment, Verdict};

const SR: u32 = 44_100;

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

fn lowpassed(n: usize, a: f32, rng: &mut Rng) -> Vec<f32> {
    let mut y = 0.0;
    let v: Vec<f32> = (0..n)
        .map(|_| {
            y = y * a + rng.next() * (1.0 - a);
            y
        })
        .collect();
    let rms = (v.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt();
    v.iter().map(|x| x / rms).collect()
}

/// Music-like noise: three filtered noises, RMS about 4000 LSB, in LSB units.
pub(super) fn music(n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Rng(seed);
    let parts = [(0.99, 1.0), (0.8, 0.6), (0.3, 0.35)].map(|(a, w)| (lowpassed(n, a, &mut rng), w));
    (0..n)
        .map(|i| parts.iter().map(|(p, w)| p[i] * w).sum::<f32>() * 3000.0)
        .collect()
}

fn info(rate: u32, bits: u32, frames: usize) -> AudioInfo {
    AudioInfo {
        codec: "FLAC".into(),
        lossless: true,
        sample_rate: rate,
        channels: 1,
        bits: Some(bits),
        frames: Some(frames as u64),
    }
}

pub(super) fn run(x: &[f32], start: u64, rate: u32, bits: u32) -> Report {
    let seg = Segment {
        start,
        channels: vec![x.iter().map(|v| v / 32768.0).collect()],
    };
    analyze(&info(rate, bits, x.len()), &[seg], Depth::Quick)
}

pub(super) fn round16(x: &[f32]) -> Vec<f32> {
    x.iter()
        .map(|v| v.round().clamp(-32768.0, 32767.0))
        .collect()
}

/// Encode like a transform codec: KBD MDCT frames from sample `off`, dead-zone quantiser, decode.
/// Returns the decoded samples from the first fully overlapped one.
fn fake_codec(x: &[f32], off: usize, step: f32) -> Vec<f32> {
    let w = kbd(WIN, 4.0);
    let mut mdct = Mdct::new(WIN);
    let m = HOP;
    let cos: Vec<f32> = (0..WIN * m)
        .map(|i| {
            let (n, k) = (i / m, i % m);
            (PI as f64 / m as f64 * (n as f64 + 0.5 + m as f64 / 2.0) * (k as f64 + 0.5)).cos()
                as f32
        })
        .collect();
    let scale = (2.0 / m as f32).sqrt();
    let mut y = vec![0.0f32; x.len()];
    let mut s = off;
    while s + WIN <= x.len() {
        let q: Vec<f32> = mdct
            .transform(&x[s..s + WIN], &w)
            .iter()
            .map(|c| c.signum() * (c.abs() / step + 0.35).floor() * step)
            .collect();
        for n in 0..WIN {
            let row = &cos[n * m..(n + 1) * m];
            let v: f32 = row.iter().zip(&q).map(|(a, b)| a * b).sum();
            y[s + n] += v * scale * w[n];
        }
        s += HOP;
    }
    y
}

#[test]
fn fake_codec_is_found_at_its_offset() {
    let off = 300;
    let src = music(3 * SR as usize, 42);
    let coded = round16(&fake_codec(&src, off, 2500.0));
    // First fully overlapped sample is off + HOP; segment start shifts the absolute offset.
    let lo = off + HOP;
    let extra = 777u64;
    let r = run(&coded[lo..coded.len() - HOP], lo as u64 + extra, SR, 16);
    let g = r.grid.expect("grid ran");
    assert_eq!(g.family, Family::Aac);
    assert!(g.score >= 6.5, "score {}", g.score);
    assert_eq!(g.offset as u64, (off as u64 + extra) % HOP as u64);
    assert_eq!(r.verdict, Verdict::Fake);
    assert!(g.curve.iter().all(|v| v.is_finite()));
}

#[test]
fn unquantised_music_scores_low() {
    let src = round16(&music(3 * SR as usize, 43));
    let r = run(&src, 0, SR, 16);
    let g = r.grid.expect("grid ran");
    assert!(g.score < 5.0, "score {}", g.score);
    assert_ne!(r.verdict, Verdict::Fake);
}

/// Zero everything above `hz` through one long FFT.
fn brick_wall(x: &[f32], rate: u32, hz: f32) -> Vec<f32> {
    let n = x.len();
    let mut p = RealFftPlanner::<f32>::new();
    let (fwd, inv) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mut buf = x.to_vec();
    let mut spec = fwd.make_output_vec();
    fwd.process(&mut buf, &mut spec).expect("fft");
    let first = (hz / rate as f32 * n as f32).ceil() as usize;
    for c in spec.iter_mut().skip(first) {
        *c = Default::default();
    }
    spec[0].im = 0.0;
    if n.is_multiple_of(2) {
        let last = spec.len() - 1;
        spec[last].im = 0.0;
    }
    inv.process(&mut spec, &mut buf).expect("ifft");
    buf.iter().map(|v| v / n as f32).collect()
}

/// White-ish noise, so the shelf stands well above the floor.
fn bright(n: usize, seed: u32) -> Vec<f32> {
    let mut rng = Rng(seed);
    (0..n).map(|_| rng.next() * 6000.0).collect()
}

#[test]
fn steep_lowpass_gives_a_cutoff_and_suspect() {
    let x = brick_wall(&bright(3 * SR as usize, 5), SR, 16_000.0);
    let r = run(&x, 0, SR, 16);
    let c = r.cutoff.expect("cutoff");
    assert!((c.hz - 16_000.0).abs() < 200.0, "cutoff {}", c.hz);
    assert_eq!(r.verdict, Verdict::Suspect);
}

#[test]
fn upsampled_hi_res_is_flagged() {
    let rate = 96_000;
    let x = brick_wall(&bright(3 * rate as usize, 6), rate, 22_050.0);
    let r = run(&x, 0, rate, 24);
    assert_eq!(r.upsampled_from, Some(44_100), "cutoff {:?}", r.cutoff);
    assert_eq!(r.verdict, Verdict::Upscaled);
    assert!(r.grid.is_none(), "grid must not run above 48 kHz");
}

#[test]
fn padded_24_bit_is_flagged() {
    let x = round16(&music(3 * SR as usize, 7));
    let r = run(&x, 0, SR, 24);
    assert_eq!(r.real_bits, Some(16));
    assert_eq!(r.verdict, Verdict::Upscaled);
}

#[test]
fn silence_is_unknown() {
    let r = run(&vec![0.0; 3 * SR as usize], 0, SR, 16);
    assert_eq!(r.verdict, Verdict::Unknown);
    assert!(r.spectrum.iter().all(|v| v.is_finite()));
}

#[test]
fn tiny_and_odd_inputs_do_not_panic() {
    for n in [0usize, 1, 5, 100, 5000, 40_000, 52_900] {
        let x = music(n, 9);
        for depth in [Depth::Quick, Depth::Deep] {
            let seg = Segment {
                start: 3,
                channels: vec![x.clone(), x.clone()],
            };
            let r = analyze(&info(SR, 16, n), &[seg], depth);
            assert!(r.spectrum.iter().all(|v| v.is_finite()));
            if let Some(g) = r.grid {
                assert!(g.score.is_finite());
            }
        }
    }
    let none = Segment {
        start: 0,
        channels: vec![],
    };
    let r = analyze(&info(SR, 16, 0), &[none], Depth::Quick);
    assert_eq!(r.verdict, Verdict::Unknown);
    let r = analyze(&info(SR, 16, 0), &[], Depth::Deep);
    assert_eq!(r.verdict, Verdict::Unknown);
}
