//! Frame-grid detector: a lossy encoder quantised MDCT coefficients on a fixed frame grid, so
//! redoing the same transform at that offset collapses many coefficients to about zero.
//! Reference: `docs/proto/grid.py`, `docs/proto/t3.py`.
mod confirm;
mod fastmath;
mod mdct;
mod mp3;
mod score;

use crate::model::{Depth, Family, GridHit, Segment};
use mdct::MdctScan;
use mp3::Mp3Scan;
use score::{Accum, BANDS, comb};

/// Seconds of audio scanned per segment.
const WINDOW_SECS: f64 = 1.2;
/// A window quieter than this (RMS, 16-bit LSB) carries nothing to measure.
const SILENT_RMS: f32 = 2.0;
/// Search stage reads this many MDCT frames / MP3 granules per offset (full: 24 / 90).
const S1_FRAMES: usize = 8;
const S1_GRANULES: usize = 30;
/// Candidates per kind from the aligned search curve, and the spacing between them.
const CANDS_PER_KIND: usize = 3;
const EXCLUDE: usize = 32;
/// Beyond the single best candidate, a candidate needs at least this search z.
const CAND_MIN_Z: f32 = 4.0;
/// A single window peak at or above this is a candidate too.
const SINGLE_CAND_Z: f32 = 10.0;
const MAX_CANDIDATES: usize = 6;
/// Offsets each side of a candidate used as its null (MDCT).
const NEIGHBOURS: usize = 32;
/// Null spread of the summed band z, per kind (measured on clean files).
const NORM_MDCT: f32 = 1.0;
const NORM_MP3: f32 = 1.3;
/// Vorbis window is only tried on a KBD/sine winner at least this strong (it only labels the
/// family; KBD and sine already respond to a Vorbis grid).
const VORBIS_TEST_MIN: f32 = 5.0;
/// Highest sample rate the grid is run for (resampling destroys it above).
pub const MAX_RATE: u32 = 48_000;

/// Curve kinds, in tie-break order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mp3,
    Kbd,
    Sine,
    Vorbis,
}

const KINDS: [Kind; 4] = [Kind::Mp3, Kind::Kbd, Kind::Sine, Kind::Vorbis];

impl Kind {
    fn family(self) -> Family {
        match self {
            Self::Mp3 => Family::Mp3,
            Self::Kbd | Self::Sine => Family::Aac,
            Self::Vorbis => Family::Vorbis,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Index of the MDCT window shape, `None` for MP3.
    fn window(self) -> Option<usize> {
        self.index().checked_sub(1)
    }
}

/// Search settings: how much of each window the first stage reads, and which window shapes.
#[derive(Clone, Copy)]
pub struct Search {
    pub frames: usize,
    pub granules: usize,
    /// MDCT window shapes scanned (0 KBD, 1 sine, 2 Vorbis).
    pub shapes: &'static [usize],
}

/// Cheap search used by Quick, with a confirm stage on other audio.
pub const SEARCH_QUICK: Search = Search {
    frames: S1_FRAMES,
    granules: S1_GRANULES,
    shapes: &[0, 1],
};
/// Full-size search (Deep, and the single-stage fallback with all three shapes).
pub const SEARCH_DEEP: Search = Search {
    frames: mdct::MAX_FRAMES,
    granules: mp3::MAX_GRANULES,
    shapes: &[0, 1],
};
pub const SEARCH_SINGLE: Search = Search {
    frames: mdct::MAX_FRAMES,
    granules: mp3::MAX_GRANULES,
    shapes: &[0, 1, 2],
};

/// A place the search found worth confirming.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub kind: Kind,
    /// Absolute offset modulo the hop.
    pub offset: u32,
    /// Search z-score.
    pub z: f32,
}

/// Stage-2 result for the best candidate.
#[derive(Clone, Copy, Debug)]
pub struct Confirmed {
    pub kind: Kind,
    /// Kind of the search curve that proposed the offset.
    pub from: Kind,
    pub offset: u32,
    pub score: f32,
}

/// Collects grid evidence window by window (stage 1), then confirms candidates (stage 2).
pub struct Grid {
    mp3: Mp3Scan,
    mdct: MdctScan,
    shapes: &'static [usize],
    acc: [Accum; 4],
}

impl Grid {
    pub fn new(s: Search) -> Self {
        Self {
            mp3: Mp3Scan::new(s.granules),
            mdct: MdctScan::new(s.frames),
            shapes: s.shapes,
            acc: [
                Accum::new(mp3::OFFSETS),
                Accum::new(mdct::HOP),
                Accum::new(mdct::HOP),
                Accum::new(mdct::HOP),
            ],
        }
    }

    /// Search one channel window (16-bit LSB units) that starts at absolute frame `start`.
    pub fn add(&mut self, x: &[f32], start: u64) {
        if let Some(stats) = self.mp3.scan(x) {
            self.acc[0].add(&comb(&stats, mp3::OFFSETS), start);
        }
        if let Some(sets) = self.mdct.scan(x, self.shapes) {
            for (&w, stats) in self.shapes.iter().zip(&sets) {
                self.acc[1 + w].add(&comb(stats, mdct::HOP), start);
            }
        }
    }

    fn best(&self) -> Option<(Kind, f32, u32, Vec<f32>)> {
        let mut best: Option<(Kind, f32, u32, Vec<f32>)> = None;
        for (k, acc) in KINDS.iter().zip(&self.acc) {
            if let Some((s, o, c)) = acc.result()
                && best.as_ref().is_none_or(|b| s > b.1)
            {
                best = Some((*k, s, o, c));
            }
        }
        best
    }

    /// Single-stage result: the strongest search match, kept even when weak.
    pub fn hit(&self) -> Option<GridHit> {
        self.best().map(|(k, score, offset, curve)| GridHit {
            family: k.family(),
            score,
            offset,
            curve,
        })
    }

    /// Places worth confirming: the best offsets of each kind's aligned curve, and any offset a
    /// single window liked a lot (a file may be lossy only in part). Best first, at most
    /// `MAX_CANDIDATES`.
    pub fn candidates(&self) -> Vec<Candidate> {
        let mut all: Vec<Candidate> = Vec::new();
        let mut extra: Vec<Candidate> = Vec::new();
        for kind in [Kind::Mp3, Kind::Kbd, Kind::Sine] {
            let acc = &self.acc[kind.index()];
            for (z, offset) in acc.top_offsets(CANDS_PER_KIND, EXCLUDE) {
                all.push(Candidate { kind, offset, z });
            }
            for &(z, offset) in acc.window_peaks() {
                if z >= SINGLE_CAND_Z {
                    extra.push(Candidate { kind, offset, z });
                }
            }
        }
        // The best one is always confirmed (it gives the file a real score); the rest only when
        // strong enough.
        let top = all.iter().map(|c| c.z).fold(f32::MIN, f32::max);
        let mut out: Vec<Candidate> = Vec::new();
        for c in all.into_iter().filter(|c| c.z >= CAND_MIN_Z || c.z >= top) {
            if !out.iter().any(|o| o.kind == c.kind && o.offset == c.offset) {
                out.push(c);
            }
        }
        for c in extra {
            if !out.iter().any(|o| o.kind == c.kind && o.offset == c.offset) {
                out.push(c);
            }
        }
        out.sort_by(|a, b| b.z.total_cmp(&a.z));
        out.truncate(MAX_CANDIDATES);
        out
    }

    /// Stage 2: score every candidate on `fresh` windows (absolute start, 16-bit LSB samples) and
    /// return the best. `None` without usable fresh audio.
    pub fn confirm(&self, cands: &[Candidate], fresh: &[(u64, Vec<f32>)]) -> Option<Confirmed> {
        let mut c2 = Confirmer::new(fresh);
        let mut best: Option<Confirmed> = None;
        for c in cands {
            let Some(score) = c2.score(c.kind, c.offset) else {
                continue;
            };
            if best.is_none_or(|b| score > b.score) {
                best = Some(Confirmed {
                    kind: c.kind,
                    from: c.kind,
                    offset: c.offset,
                    score,
                });
            }
        }
        let b = best?;
        // Vorbis shares KBD/sine offsets: let its window decide between the two families.
        if b.kind.window().is_some()
            && b.score >= VORBIS_TEST_MIN
            && let Some(v) = c2.score(Kind::Vorbis, b.offset)
            && v > b.score
        {
            return Some(Confirmed {
                kind: Kind::Vorbis,
                from: b.from,
                offset: b.offset,
                score: v,
            });
        }
        Some(b)
    }

    /// Report for a confirmed candidate: the search curve of the kind that proposed it (the
    /// confirmed score is plotted at the offset so a UI can highlight it).
    pub fn hit_confirmed(&self, c: &Confirmed) -> Option<GridHit> {
        let (_, _, mut curve) = self.acc[c.from.index()].result()?;
        let at = c.offset as usize % curve.len();
        curve[at] = curve[at].max(c.score);
        Some(GridHit {
            family: c.kind.family(),
            score: c.score,
            offset: c.offset,
            curve,
        })
    }
}

/// Stage-2 evaluator over a fixed set of fresh windows.
struct Confirmer<'a> {
    fresh: &'a [(u64, Vec<f32>)],
    mp3: Mp3Scan,
    mdct: MdctScan,
}

impl<'a> Confirmer<'a> {
    fn new(fresh: &'a [(u64, Vec<f32>)]) -> Self {
        Self {
            fresh,
            mp3: Mp3Scan::new(mp3::MAX_GRANULES),
            mdct: MdctScan::new(mdct::MAX_FRAMES),
        }
    }

    /// Sum over windows of the offset's z, divided by sqrt(windows).
    fn score(&mut self, kind: Kind, offset: u32) -> Option<f32> {
        let (mut sum, mut n) = (0.0f32, 0usize);
        for (start, x) in self.fresh {
            let z = match kind.window() {
                None => self.z_mp3(x, *start, offset),
                Some(w) => self.z_mdct(x, *start, offset, w),
            };
            if let Some(z) = z {
                sum += z;
                n += 1;
            }
        }
        (n > 0).then(|| sum / (n as f32).sqrt())
    }

    /// Local offset in a window that starts at absolute `start`, for the absolute `offset`.
    fn local(offset: u32, start: u64, hop: usize) -> usize {
        ((offset as u64 + hop as u64 - start % hop as u64) % hop as u64) as usize
    }

    fn z_mdct(&mut self, x: &[f32], start: u64, offset: u32, w: usize) -> Option<f32> {
        let o = Self::local(offset, start, mdct::HOP);
        let offs: Vec<usize> = (0..=2 * NEIGHBOURS)
            .map(|i| (o + mdct::HOP + i - NEIGHBOURS) % mdct::HOP)
            .collect();
        let stats = self.mdct.stats_at(x, w, &offs)?;
        Some(confirm::z_at(&stats, NEIGHBOURS, NORM_MDCT))
    }

    /// MP3 neighbours are the other granule offsets of the same polyphase phase.
    fn z_mp3(&mut self, x: &[f32], start: u64, offset: u32) -> Option<f32> {
        let o = Self::local(offset, start, mp3::OFFSETS);
        let (phase, g) = (o % 32, o / 32);
        let mut wanted = [false; mp3::OFFSETS];
        let mut rows = Vec::new();
        for gi in 0..mp3::OFFSETS / 32 {
            wanted[phase + 32 * gi] = true;
        }
        let stats = self.mp3.scan_masked(x, &wanted)?;
        for gi in 0..mp3::OFFSETS / 32 {
            let at = (phase + 32 * gi) * BANDS;
            rows.extend_from_slice(&stats[at..at + BANDS]);
        }
        Some(confirm::z_at(&rows, g, NORM_MP3))
    }
}

/// Two disjoint 1.2 s windows of a segment: the search window (the one with more high-frequency
/// energy) and, when the segment is long enough, a fresh one for the confirm stage.
pub struct Windows {
    pub search: usize,
    pub fresh: Option<usize>,
    pub len: usize,
}

/// Pick windows of a segment by second-difference energy on the first channel. `None` when the
/// segment is shorter than one window.
pub fn pick_windows(seg: &Segment, sample_rate: u32) -> Option<Windows> {
    let len = (WINDOW_SECS * f64::from(sample_rate)) as usize;
    let x = seg.channels.first()?;
    if len < 64 || x.len() < len {
        return None;
    }
    // Prefix sums of the squared second difference.
    let mut pre = vec![0.0f64; x.len() + 1];
    for i in 0..x.len() {
        let d = if i >= 2 {
            f64::from(x[i] - 2.0 * x[i - 1] + x[i - 2])
        } else {
            0.0
        };
        pre[i + 1] = pre[i] + d * d;
    }
    let step = len / 4;
    let starts: Vec<usize> = (0..=x.len() - len).step_by(step).collect();
    let energy = |s: usize| pre[s + len] - pre[s];
    let mut pair: Option<(usize, usize, f64)> = None;
    for &a in &starts {
        for &b in starts.iter().filter(|&&b| b >= a + len) {
            let e = energy(a) + energy(b);
            if pair.is_none_or(|p| e > p.2) {
                pair = Some((a, b, e));
            }
        }
    }
    Some(match pair {
        Some((a, b, _)) if energy(a) >= energy(b) => Windows {
            search: a,
            fresh: Some(b),
            len,
        },
        Some((a, b, _)) => Windows {
            search: b,
            fresh: Some(a),
            len,
        },
        None => {
            let best = starts
                .iter()
                .copied()
                .max_by(|&a, &b| energy(a).total_cmp(&energy(b)));
            Windows {
                search: best.unwrap_or(0),
                fresh: None,
                len,
            }
        }
    })
}

fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Channels to scan for one window, in 16-bit LSB units, silent ones dropped.
/// Quick: L and S. Deep: L, R, M, S. Mono: the channel itself.
pub fn window_channels(seg: &Segment, at: usize, len: usize, depth: Depth) -> Vec<Vec<f32>> {
    const LSB: f32 = 32768.0;
    let scaled = |c: &Vec<f32>| -> Vec<f32> { c[at..at + len].iter().map(|v| v * LSB).collect() };
    let mut out = Vec::new();
    match seg.channels.as_slice() {
        [] => {}
        [l] => out.push(scaled(l)),
        [l, r, ..] => {
            let (l, r) = (scaled(l), scaled(r));
            let mix = |sign: f32| -> Vec<f32> {
                l.iter()
                    .zip(&r)
                    .map(|(a, b)| (a + sign * b) * std::f32::consts::FRAC_1_SQRT_2)
                    .collect()
            };
            let (mid, side) = (mix(1.0), mix(-1.0));
            match depth {
                Depth::Quick => out.extend([l, side]),
                Depth::Deep => out.extend([l, r, mid, side]),
            }
        }
    }
    out.retain(|c| rms(c) >= SILENT_RMS);
    out
}

#[cfg(test)]
mod tests;
