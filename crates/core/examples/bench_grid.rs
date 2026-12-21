//! Times `analyze` on 3 x 3 s of stereo noise (Quick), the worst case: no early exit.
#![allow(clippy::print_stdout, reason = "bench output")]
use std::time::Instant;

use assay_core::{AudioInfo, Depth, Segment, analyze};

fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 8) as f32 / 8_388_608.0 - 1.0) * 0.1
        })
        .collect()
}

fn main() {
    let sr = 44_100u32;
    let n = sr as usize * 3;
    let segs: Vec<Segment> = (0..3)
        .map(|i| Segment {
            start: i * 1_000_000,
            channels: vec![noise(n, 1 + i as u32), noise(n, 9 + i as u32)],
        })
        .collect();
    let info = AudioInfo {
        codec: "FLAC".into(),
        lossless: true,
        sample_rate: sr,
        channels: 2,
        bits: Some(16),
        frames: None,
    };
    for depth in [Depth::Quick, Depth::Deep] {
        let t = Instant::now();
        let r = analyze(&info, &segs, depth);
        let g = r.grid.as_ref();
        println!(
            "{depth:?}: {:.3} s, verdict {:?}, score {:.2}",
            t.elapsed().as_secs_f64(),
            r.verdict,
            g.map_or(0.0, |g| g.score)
        );
    }
}
