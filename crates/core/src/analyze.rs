//! Entry points: which parts of a file to decode, and the verdict from what was decoded.
use crate::exact::{real_bits, upsampled_from};
use crate::grid::{self, Grid};
use crate::model::{AudioInfo, Depth, GridHit, Report, Segment};
use crate::spectrum::{find_cutoff, welch};
use crate::verdict::{Evidence, FAKE_SCORE, FALLBACK_FAKE_SCORE, decide};

/// Seconds per decoded segment.
const SEGMENT_SECS: u64 = 3;
/// Quick: where the segments sit, as a fraction of the file.
const QUICK_AT: [f64; 3] = [0.2, 0.5, 0.8];
/// Deep: number of segments, evenly spread.
const DEEP_SEGMENTS: usize = 8;

/// Parts of the file to decode: (start frame, length in frames). Never empty; never past the end
/// when the length is known. With an unknown length the segments follow each other from the start.
pub fn segment_plan(info: &AudioInfo, depth: Depth) -> Vec<(u64, usize)> {
    let len = u64::from(info.sample_rate.max(1)) * SEGMENT_SECS;
    let want = match depth {
        Depth::Quick => QUICK_AT.len(),
        Depth::Deep => DEEP_SEGMENTS,
    };
    let Some(total) = info.frames else {
        return (0..want as u64).map(|i| (i * len, len as usize)).collect();
    };
    if total <= len {
        return vec![(0, total as usize)];
    }
    // Only as many segments as fit without overlapping.
    let n = want.min((total / len) as usize).max(1);
    (0..n)
        .map(|i| {
            let at = match (depth, n) {
                (Depth::Quick, 3) => QUICK_AT[i],
                _ => (i as f64 + 0.5) / n as f64,
            };
            let start = (at * total as f64 - len as f64 / 2.0).max(0.0) as u64;
            (start.min(total - len), len as usize)
        })
        .collect()
}

/// Frame-grid evidence: (hit, score needed for Fake, whether any audio was usable).
///
/// Two stages when the segments leave fresh audio: search on one window per segment, confirm the
/// few candidate offsets on a second window of each segment. Otherwise one full-size stage.
fn grid_evidence(
    info: &AudioInfo,
    segments: &[Segment],
    depth: Depth,
    scan: bool,
) -> (Option<GridHit>, f32, bool) {
    let sr = info.sample_rate;
    let plans: Vec<_> = segments.iter().map(|s| grid::pick_windows(s, sr)).collect();
    let two_stage = plans.iter().flatten().any(|w| w.fresh.is_some());
    let search = match (two_stage, depth) {
        (false, _) => grid::SEARCH_SINGLE,
        (true, Depth::Quick) => grid::SEARCH_QUICK,
        (true, Depth::Deep) => grid::SEARCH_DEEP,
    };
    let mut grid = Grid::new(search);
    let mut fresh: Vec<(u64, Vec<f32>)> = Vec::new();
    let mut usable = false;
    for (seg, plan) in segments.iter().zip(&plans) {
        let Some(w) = plan else { continue };
        let chans = grid::window_channels(seg, w.search, w.len, depth);
        usable |= !chans.is_empty();
        if scan {
            for c in &chans {
                grid.add(c, seg.start + w.search as u64);
            }
        }
        if let Some(f) = w.fresh {
            let chans = grid::window_channels(seg, f, w.len, depth);
            usable |= !chans.is_empty();
            if scan {
                fresh.extend(chans.into_iter().map(|c| (seg.start + f as u64, c)));
            }
        }
    }
    if !scan {
        return (None, FAKE_SCORE, usable);
    }
    if !two_stage {
        return (grid.hit(), FALLBACK_FAKE_SCORE, usable);
    }
    let hit = grid
        .confirm(&grid.candidates(), &fresh)
        .and_then(|c| grid.hit_confirmed(&c));
    (hit, FAKE_SCORE, usable)
}

/// Measure the segments and decide.
pub fn analyze(info: &AudioInfo, segments: &[Segment], depth: Depth) -> Report {
    let spectrum = welch(segments);
    let cutoff = find_cutoff(&spectrum, info.sample_rate);
    let upsampled = upsampled_from(cutoff.as_ref(), info.sample_rate);
    let bits = real_bits(segments, info.bits);

    // Lossy files are not grid-scanned; neither are rates where resampling hides the grid.
    let scan = info.lossless && info.sample_rate <= grid::MAX_RATE;
    let (hit, fake_at, usable) = grid_evidence(info, segments, depth, scan);
    let verdict = decide(&Evidence {
        info,
        grid: hit.as_ref(),
        fake_at,
        cutoff: cutoff.as_ref(),
        upsampled_from: upsampled,
        real_bits: bits,
        usable,
    });
    Report {
        info: info.clone(),
        verdict,
        grid: hit,
        cutoff,
        upsampled_from: upsampled,
        real_bits: bits,
        spectrum,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(frames: Option<u64>) -> AudioInfo {
        AudioInfo {
            codec: "FLAC".into(),
            lossless: true,
            sample_rate: 44_100,
            channels: 2,
            bits: Some(16),
            frames,
        }
    }

    #[test]
    fn plan_is_sane() {
        let len = 44_100 * 3;
        for depth in [Depth::Quick, Depth::Deep] {
            for total in [
                None,
                Some(0),
                Some(1),
                Some(len as u64 - 1),
                Some(len as u64 * 2 + 5),
                Some(10_000_000),
            ] {
                let plan = segment_plan(&info(total), depth);
                assert!(!plan.is_empty());
                if let Some(t) = total {
                    for (s, l) in &plan {
                        assert!(s + *l as u64 <= t.max(*l as u64), "{total:?} {s} {l}");
                    }
                }
            }
        }
        assert_eq!(segment_plan(&info(Some(10_000_000)), Depth::Quick).len(), 3);
        assert_eq!(segment_plan(&info(Some(10_000_000)), Depth::Deep).len(), 8);
        let p = segment_plan(&info(Some(10_000_000)), Depth::Quick);
        assert!(p[0].0 < p[1].0 && p[1].0 < p[2].0);
    }
}
