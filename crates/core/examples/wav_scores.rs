//! `wav_scores <file.wav>...`: name, verdict, family, score, offset, cutoff for 16-bit PCM WAVs.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "command-line tool"
)]
use std::fs;

use assay_core::{AudioInfo, Depth, Segment, analyze, segment_plan};

/// Minimal 16-bit PCM parser: (sample rate, one Vec per channel).
fn parse(b: &[u8]) -> Option<(u32, Vec<Vec<f32>>)> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut pos, mut fmt, mut data) = (12, None, None);
    while pos + 8 <= b.len() {
        let size = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body = b.get(pos + 8..(pos + 8 + size).min(b.len()))?;
        match &b[pos..pos + 4] {
            b"fmt " => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        pos += 8 + size + (size & 1);
    }
    let (fmt, data) = (fmt?, data?);
    let channels = u16::from_le_bytes(fmt.get(2..4)?.try_into().ok()?) as usize;
    let rate = u32::from_le_bytes(fmt.get(4..8)?.try_into().ok()?);
    if u16::from_le_bytes(fmt.get(14..16)?.try_into().ok()?) != 16 || channels == 0 {
        return None;
    }
    let mut out = vec![Vec::new(); channels];
    for (i, s) in data.as_chunks::<2>().0.iter().enumerate() {
        out[i % channels].push(f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0);
    }
    Some((rate, out))
}

fn main() {
    let mut deep = false;
    let mut whole = false;
    for path in std::env::args().skip(1) {
        match path.as_str() {
            "--deep" => {
                deep = true;
                continue;
            }
            "--whole" => {
                whole = true;
                continue;
            }
            _ => {}
        }
        let name = path
            .rsplit('/')
            .next()
            .unwrap_or(&path)
            .trim_end_matches(".wav");
        let Some((rate, channels)) = fs::read(&path).ok().and_then(|b| parse(&b)) else {
            eprintln!("{name}: cannot read");
            continue;
        };
        let frames = channels[0].len() as u64;
        let info = AudioInfo {
            codec: "WAV".into(),
            lossless: true,
            sample_rate: rate,
            channels: channels.len() as u16,
            bits: Some(16),
            frames: Some(frames),
        };
        let depth = if deep { Depth::Deep } else { Depth::Quick };
        // Segments as the scanner would decode them (`--whole`: one segment, the old test).
        let plan = if whole {
            vec![(0, frames as usize)]
        } else {
            segment_plan(&info, depth)
        };
        let segs: Vec<Segment> = plan
            .iter()
            .map(|&(start, len)| Segment {
                start,
                channels: channels
                    .iter()
                    .map(|c| c[start as usize..start as usize + len].to_vec())
                    .collect(),
            })
            .collect();
        let t = std::time::Instant::now();
        let r = analyze(&info, &segs, depth);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let (fam, score, off) = r.grid.as_ref().map_or_else(
            || ("-".into(), 0.0, 0),
            |g| (format!("{:?}", g.family), g.score, g.offset),
        );
        let (cut, drop) = r.cutoff.map_or((0.0, 0.0), |c| (c.hz, c.drop_db));
        println!(
            "{name}\t{:?}\t{fam}\t{score:.2}\t{off}\t{cut:.0}\t{drop:.1}\t{ms:.0}",
            r.verdict
        );
    }
}
