//! MP3 scan tests.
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

/// Direct analysis: slot `t`, subband `k`.
fn analysis(x: &[f32], h: &[f32], t: usize, k: usize) -> f64 {
    (0..512)
        .map(|n| {
            let c = ((2 * k + 1) as f64 * (n as f64 - 16.0) * PI / 64.0).cos();
            f64::from(h[n]) * c * f64::from(x[32 * t + 511 - n])
        })
        .sum()
}

#[test]
fn window_is_symmetric_and_signed() {
    let h = window();
    assert_eq!(h.len(), 512);
    assert!(h[1] < 0.0 && h[90] > 0.0 && h[150] < 0.0 && h[230] > 0.0);
    for n in 1..512 {
        assert_eq!(h[n], h[512 - n]);
    }
}

#[test]
fn folded_subbands_equal_direct() {
    let x = noise(2000, 5);
    let sc = Mp3Scan::new(1);
    let rev: Vec<f32> = x.iter().rev().copied().collect();
    let mut sub: [Vec<Lane>; 2] = [Vec::new(), Vec::new()];
    sc.subbands(&rev, 0, 20, &mut sub);
    let h = window();
    for t in [0usize, 7, 19] {
        for l in [0usize, 5, 23] {
            let want = analysis(&x, &h, t, SB0 + l);
            // class 0 flips odd t and odd subband.
            let sign = if t % 2 == 1 && (SB0 + l) % 2 == 1 {
                -1.0
            } else {
                1.0
            };
            let got = f64::from(sub[0][t][l]);
            assert!(
                (got - sign * want).abs() < 1e-3,
                "t{t} l{l}: {got} vs {}",
                sign * want
            );
        }
    }
}

/// Analysis with all 32 bands followed by the matching synthesis rebuilds the input.
#[test]
fn analysis_synthesis_reconstructs() {
    let x = noise(6000, 11);
    let h = window();
    let nt = (x.len() - 512) / 32 + 1;
    let mut out = vec![0.0f64; x.len() + 600];
    for t in 0..nt {
        for k in 0..32 {
            let y = analysis(&x, &h, t, k);
            for n in 0..512 {
                let c = ((2 * k + 1) as f64 * (n as f64 - 16.0) * PI / 64.0).cos();
                out[32 * t + 511 - n] += y * f64::from(h[n]) * c / 32.0;
            }
        }
    }
    let (mut e, mut p) = (0.0, 0.0);
    for i in 1200..4800 {
        let d = f64::from(x[i]) - out[i];
        e += d * d;
        p += f64::from(x[i]) * f64::from(x[i]);
    }
    let db = 10.0 * (e / p).log10();
    assert!(db < -80.0, "reconstruction error {db} dB");
}

/// Fold + DCT-IV equals the 36x18 matrix of the prototype, then the alias butterflies.
#[test]
fn granule_equals_direct_mdct() {
    let sc = Mp3Scan::new(1);
    let y: Vec<Lane> = (0..36)
        .map(|t| {
            noise(LANES, t as u32 + 1)
                .try_into()
                .unwrap_or([0.0; LANES])
        })
        .collect();
    let got = sc.granule(&y);
    let mut want = [[0.0f64; LANES]; 18];
    for (k, row) in want.iter_mut().enumerate() {
        for (l, v) in row.iter_mut().enumerate() {
            *v = (0..36)
                .map(|n| {
                    let w = (PI / 36.0 * (n as f64 + 0.5)).sin();
                    let c = (PI / 72.0 * (2.0 * n as f64 + 19.0) * (2.0 * k as f64 + 1.0)).cos();
                    w * c * f64::from(y[n][l])
                })
                .sum();
        }
    }
    for i in 0..8 {
        for l in 1..LANES {
            let (u, d) = (want[i][l], want[17 - i][l - 1]);
            want[i][l] = u * f64::from(CS[i]) + d * f64::from(CA[i]);
            want[17 - i][l - 1] = d * f64::from(CS[i]) - u * f64::from(CA[i]);
        }
    }
    for k in 0..18 {
        for l in 0..LANES {
            assert!(
                (f64::from(got[k][l]) - want[k][l]).abs() < 1e-3,
                "k{k} l{l}"
            );
        }
    }
}

#[test]
fn short_input_is_none_and_stats_finite() {
    let sc = Mp3Scan::new(3);
    assert!(sc.scan(&noise(500, 1)).is_none());
    let r = sc.scan(&noise(4000, 2)).expect("long enough");
    assert_eq!(r.len(), OFFSETS * BANDS);
    assert!(r.iter().all(|v| v.is_finite()));
}

/// A synthetic MP3 decoder: analysis bank, 36-point sine-window MDCT on a granule grid starting
/// at slot `s0` (with frequency inversion and alias butterflies), coarse dead-zone quantiser
/// (`step_mul` x the coefficient RMS, 0 = none), then the matching synthesis bank.
fn fake_mp3(x: &[f32], s0: usize, step_mul: f64) -> Vec<f32> {
    let h = window();
    let nt = (x.len() - 512) / 32 + 1;
    let y: Vec<[f64; 32]> = (0..nt)
        .map(|t| std::array::from_fn(|k| analysis(x, &h, t, k)))
        .collect();
    let sw: Vec<f64> = (0..36)
        .map(|n| (PI / 36.0 * (n as f64 + 0.5)).sin())
        .collect();
    let basis =
        |n: usize, i: usize| (PI / 72.0 * (2.0 * n as f64 + 19.0) * (2.0 * i as f64 + 1.0)).cos();
    let sign = |n: usize, sb: usize| if n % 2 == 1 && sb % 2 == 1 { -1.0 } else { 1.0 };
    let nf = (nt - s0 - 36) / 18 + 1;
    let mut a = vec![[[0.0f64; 18]; 32]; nf];
    for (f, fr) in a.iter_mut().enumerate() {
        let s = s0 + 18 * f;
        for sb in 0..32 {
            for (i, v) in fr[sb].iter_mut().enumerate() {
                *v = (0..36)
                    .map(|n| sw[n] * basis(n, i) * sign(n, sb) * y[s + n][sb])
                    .sum();
            }
        }
        for i in 0..8 {
            for sb in 1..32 {
                let (u, d) = (fr[sb][i], fr[sb - 1][17 - i]);
                fr[sb][i] = u * f64::from(CS[i]) + d * f64::from(CA[i]);
                fr[sb - 1][17 - i] = d * f64::from(CS[i]) - u * f64::from(CA[i]);
            }
        }
    }
    if step_mul > 0.0 {
        let n = (nf * 32 * 18) as f64;
        let rms = (a.iter().flatten().flatten().map(|v| v * v).sum::<f64>() / n).sqrt();
        let step = step_mul * rms;
        for v in a.iter_mut().flatten().flatten() {
            *v = v.signum() * (v.abs() / step + 0.35).floor() * step;
        }
    }
    let mut sub = y;
    for (f, fr) in a.iter_mut().enumerate() {
        let s = s0 + 18 * f;
        for i in (0..8).rev() {
            for sb in (1..32).rev() {
                let (u, d) = (fr[sb][i], fr[sb - 1][17 - i]);
                fr[sb][i] = u * f64::from(CS[i]) - d * f64::from(CA[i]);
                fr[sb - 1][17 - i] = d * f64::from(CS[i]) + u * f64::from(CA[i]);
            }
        }
        if f == 0 {
            for row in &mut sub[s..s + 36] {
                *row = [0.0; 32];
            }
        } else {
            for row in &mut sub[s + 18..s + 36] {
                *row = [0.0; 32];
            }
        }
        for sb in 0..32 {
            for n in 0..36 {
                let v: f64 = (0..18).map(|i| fr[sb][i] * basis(n, i)).sum();
                sub[s + n][sb] += sign(n, sb) * sw[n] * v / 9.0;
            }
        }
    }
    let mut out = vec![0.0f64; x.len() + 600];
    for (t, row) in sub.iter().enumerate() {
        for (k, &v) in row.iter().enumerate() {
            for n in 0..512 {
                let c = ((2 * k + 1) as f64 * (n as f64 - 16.0) * PI / 64.0).cos();
                out[32 * t + 511 - n] += v * f64::from(h[n]) * c / 32.0;
            }
        }
    }
    out[..x.len()].iter().map(|&v| v as f32).collect()
}

#[test]
fn mdct_chain_is_transparent_without_quantiser() {
    let x = noise(12_000, 21);
    let y = fake_mp3(&x, 3, 0.0);
    let (mut e, mut p) = (0.0f64, 0.0f64);
    for i in 4000..8000 {
        e += f64::from(x[i] - y[i]).powi(2);
        p += f64::from(x[i]).powi(2);
    }
    let db = 10.0 * (e / p).log10();
    assert!(db < -60.0, "{db} dB");
}

#[test]
fn quantised_mp3_is_found_at_its_granule_grid() {
    use crate::analyze::analyze;
    use crate::model::{AudioInfo, Depth, Family, Segment, Verdict};
    let sr = 44_100usize;
    let src = super::super::tests::music(sr * 3, 77);
    let s0 = 5;
    let coded = fake_mp3(&src, s0, 1.5);
    let rounded: Vec<f32> = coded
        .iter()
        .map(|v| v.round().clamp(-32768.0, 32767.0))
        .collect();
    // Drop the partly overlapped ends; the shifted start must show up in the offset.
    let (trim, extra) = (2000usize, 91u64);
    let part = &rounded[trim..rounded.len() - trim];
    let seg = Segment {
        start: trim as u64 + extra,
        channels: vec![part.iter().map(|v| v / 32768.0).collect()],
    };
    let info = AudioInfo {
        codec: "FLAC".into(),
        lossless: true,
        sample_rate: sr as u32,
        channels: 1,
        bits: Some(16),
        frames: Some(part.len() as u64),
    };
    let r = analyze(&info, &[seg], Depth::Quick);
    let g = r.grid.expect("grid ran");
    assert_eq!(g.family, Family::Mp3, "score {}", g.score);
    assert!(g.score >= 6.5, "score {}", g.score);
    assert_eq!(g.offset as u64, (32 * s0 as u64 + extra) % OFFSETS as u64);
    assert_eq!(r.verdict, Verdict::Fake);
}
