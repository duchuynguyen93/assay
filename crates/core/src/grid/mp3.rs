//! MP3 scan: 32-band polyphase analysis at 32 phases, 36-point MDCT at 18 slot offsets,
//! frequency inversion and alias butterflies. 576 offsets in all.
//!
//! Only subbands 1..=24 are computed: bins 40..440 plus the neighbours the butterflies read.
use std::f64::consts::PI;

use super::fastmath::sum_log2;
use super::score::BANDS;

/// Offsets scanned: 32 phases x 18 slot offsets.
pub const OFFSETS: usize = 576;
/// Granules (576 samples) averaged per offset, at most.
pub const MAX_GRANULES: usize = 90;
const BIN0: usize = 40;
const BIN1: usize = 440;
/// First computed subband and how many.
const SB0: usize = 1;
const LANES: usize = 24;
/// Coefficient scale from the prototype.
const NORM: f32 = 1.0 / 17.0;

const CS: [f32; 8] = [
    0.8574929, 0.881742, 0.94962865, 0.9833146, 0.9955178, 0.9991606, 0.9998992, 0.99999315,
];
const CA: [f32; 8] = [
    0.51449573, 0.47173196, 0.31337744, 0.1819132, 0.09457419, 0.04096558, 0.01419856, 0.00369997,
];

/// First 257 taps of the 513-tap polyphase prototype times 65536, signs included.
/// Source table: g_win in minimp3 (CC0); layout as in `docs/proto/grid.py`, `proto()`.
const H_HALF: [i32; 257] = [
    0, -1, -1, -1, -1, -1, -1, -2, -2, -2, -2, -3, -3, -4, -4, -5, -5, -6, -7, -7, -8, -9, -10,
    -11, -13, -14, -16, -17, -19, -21, -24, -26, -29, -31, -35, -38, -41, -45, -49, -53, -58, -63,
    -68, -73, -79, -85, -91, -97, -104, -111, -117, -125, -132, -139, -147, -154, -161, -169, -176,
    -183, -190, -196, -202, -208, -213, -218, -222, -225, -227, -228, -228, -227, -224, -221, -215,
    -208, -200, -189, -177, -163, -146, -127, -106, -83, -57, -29, 2, 36, 72, 111, 153, 197, 244,
    294, 347, 401, 459, 519, 581, 645, 711, 779, 848, 919, 991, 1064, 1137, 1210, 1283, 1356, 1428,
    1498, 1567, 1634, 1698, 1759, 1817, 1870, 1919, 1962, 2001, 2032, 2057, 2075, 2085, 2087, 2080,
    2063, 2037, 2000, 1952, 1893, 1822, 1739, 1644, 1535, 1414, 1280, 1131, 970, 794, 605, 402,
    185, -45, -288, -545, -814, -1095, -1388, -1692, -2006, -2330, -2663, -3004, -3351, -3705,
    -4063, -4425, -4788, -5153, -5517, -5879, -6237, -6589, -6935, -7271, -7597, -7910, -8209,
    -8491, -8755, -8998, -9219, -9416, -9585, -9727, -9838, -9916, -9959, -9966, -9935, -9863,
    -9750, -9592, -9389, -9139, -8840, -8492, -8092, -7640, -7134, -6574, -5959, -5288, -4561,
    -3776, -2935, -2037, -1082, -70, 998, 2122, 3300, 4533, 5818, 7154, 8540, 9975, 11455, 12980,
    14548, 16155, 17799, 19478, 21189, 22929, 24694, 26482, 28289, 30112, 31947, 33791, 35640,
    37489, 39336, 41176, 43006, 44821, 46617, 48390, 50137, 51853, 53534, 55178, 56778, 58333,
    59838, 61289, 62684, 64019, 65290, 66494, 67629, 68692, 69679, 70590, 71420, 72169, 72835,
    73415, 73908, 74313, 74630, 74856, 74992, 75038,
];

/// The 512-tap analysis window (tap 512 is zero and dropped).
pub fn window() -> Vec<f32> {
    (0..512)
        .map(|n| {
            let i = if n <= 256 { n } else { 512 - n };
            H_HALF[i] as f32 / 65536.0
        })
        .collect()
}

type Lane = [f32; LANES];

/// Precomputed matrices.
pub struct Mp3Scan {
    /// `wq[q][j]` = `(-1)^q h[j + 64 q]`: the 512 taps folded to 64.
    wq: [[f32; 64]; 8],
    /// Cosine matrix 64 -> subbands `SB0..SB0 + LANES`.
    cos: Vec<Lane>,
    /// Sine window, 36 taps.
    sw: [f32; 36],
    /// DCT-IV 18x18: `dct[k][i]`.
    dct: [[f32; 18]; 18],
    granules: usize,
}

impl Mp3Scan {
    pub fn new(granules: usize) -> Self {
        let h = window();
        let mut wq = [[0.0; 64]; 8];
        for (q, row) in wq.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = if q % 2 == 0 {
                    h[j + 64 * q]
                } else {
                    -h[j + 64 * q]
                };
            }
        }
        let cos = (0..64)
            .map(|j| {
                std::array::from_fn(|l| {
                    let sb = (SB0 + l) as f64;
                    ((2.0 * sb + 1.0) * (j as f64 - 16.0) * PI / 64.0).cos() as f32
                })
            })
            .collect();
        let sw = std::array::from_fn(|n| (PI / 36.0 * (n as f64 + 0.5)).sin() as f32);
        let dct = std::array::from_fn(|k| {
            std::array::from_fn(|i| (PI / 18.0 * (i as f64 + 0.5) * (k as f64 + 0.5)).cos() as f32)
        });
        Self {
            wq,
            cos,
            sw,
            dct,
            granules: granules.clamp(1, MAX_GRANULES),
        }
    }

    /// Subband samples for one phase, `slots` slots. `rev` is the input reversed.
    /// Returns slots x lanes; `class` 0/1 variants differ in the frequency-inversion sign.
    fn subbands(&self, rev: &[f32], phase: usize, slots: usize, out: &mut [Vec<Lane>; 2]) {
        let len = rev.len();
        for v in out.iter_mut() {
            v.clear();
        }
        for t in 0..slots {
            let base = len - 512 - phase - 32 * t;
            let seg = &rev[base..base + 512];
            let mut z = [0.0f32; 64];
            for (q, wq) in self.wq.iter().enumerate() {
                let s = &seg[64 * q..64 * q + 64];
                for j in 0..64 {
                    z[j] += wq[j] * s[j];
                }
            }
            let mut lane = [0.0f32; LANES];
            for (zj, c) in z.iter().zip(&self.cos) {
                for l in 0..LANES {
                    lane[l] += zj * c[l];
                }
            }
            out[0].push(inverted(lane, t, 0));
            out[1].push(inverted(lane, t, 1));
        }
    }

    /// `stats[o * BANDS + b]` for the 576 offsets; `None` when `x` is too short.
    pub fn scan(&self, x: &[f32]) -> Option<Vec<f32>> {
        self.scan_masked(x, &[true; OFFSETS])
    }

    /// Like `scan`, but only the offsets flagged in `wanted` are computed (others stay zero).
    pub fn scan_masked(&self, x: &[f32], wanted: &[bool; OFFSETS]) -> Option<Vec<f32>> {
        if x.len() < 512 + 32 * 36 + 32 {
            return None;
        }
        let rev: Vec<f32> = x.iter().rev().copied().collect();
        let mut stats = vec![0.0f32; OFFSETS * BANDS];
        let mut count = [0usize; OFFSETS];
        let mut sub: [Vec<Lane>; 2] = [Vec::new(), Vec::new()];
        let mut tmp = [0.0f32; BIN1 - BIN0];
        for phase in 0..32 {
            if !(0..18).any(|g| wanted[phase + 32 * g]) {
                continue;
            }
            let total = (x.len() - phase - 512) / 32 + 1;
            let slots = total.min(18 * self.granules + 35);
            self.subbands(&rev, phase, slots, &mut sub);
            for s in 0..slots.saturating_sub(35).min(18 * self.granules) {
                let o = phase + 32 * (s % 18);
                if !wanted[o] {
                    continue;
                }
                let coef = self.granule(&sub[s & 1][s..s + 36]);
                spread(&coef, &mut tmp);
                count[o] += 1;
                for b in 0..BANDS {
                    let w = (BIN1 - BIN0) / BANDS;
                    stats[o * BANDS + b] += sum_log2(&tmp[b * w..(b + 1) * w], NORM);
                }
            }
        }
        let w = ((BIN1 - BIN0) / BANDS) as f32;
        for o in 0..OFFSETS {
            let k = count[o].max(1) as f32 * w;
            for b in 0..BANDS {
                stats[o * BANDS + b] /= k;
            }
        }
        Some(stats)
    }

    /// 36 slots (already sign-corrected) -> 18 coefficients x lanes, after the alias butterflies.
    fn granule(&self, y: &[Lane]) -> [Lane; 18] {
        let sw = &self.sw;
        let mut u = [[0.0f32; LANES]; 18];
        for i in 0..9 {
            let (a, b) = (26 - i, 27 + i);
            for l in 0..LANES {
                u[i][l] = -sw[a] * y[a][l] - sw[b] * y[b][l];
            }
            let (a, b) = (i, 17 - i);
            for l in 0..LANES {
                u[9 + i][l] = sw[a] * y[a][l] - sw[b] * y[b][l];
            }
        }
        let mut x = [[0.0f32; LANES]; 18];
        for (xk, dk) in x.iter_mut().zip(&self.dct) {
            for (ui, &d) in u.iter().zip(dk) {
                for l in 0..LANES {
                    xk[l] += d * ui[l];
                }
            }
        }
        for i in 0..8 {
            let (lo, hi) = (i, 17 - i);
            for l in 1..LANES {
                let (up, dn) = (x[lo][l], x[hi][l - 1]);
                x[lo][l] = up * CS[i] + dn * CA[i];
                x[hi][l - 1] = dn * CS[i] - up * CA[i];
            }
        }
        x
    }
}

/// Frequency inversion: odd subbands, odd slots (counted from the frame start).
fn inverted(mut lane: Lane, t: usize, class: usize) -> Lane {
    if (t + class) % 2 == 1 {
        for (l, v) in lane.iter_mut().enumerate() {
            if (SB0 + l) % 2 == 1 {
                *v = -*v;
            }
        }
    }
    lane
}

/// Lay coefficients out by bin, keeping bins `BIN0..BIN1`.
fn spread(coef: &[Lane; 18], out: &mut [f32; BIN1 - BIN0]) {
    for (k, row) in coef.iter().enumerate() {
        for (l, &v) in row.iter().enumerate() {
            let bin = (SB0 + l) * 18 + k;
            if (BIN0..BIN1).contains(&bin) {
                out[bin - BIN0] = v;
            }
        }
    }
}

#[cfg(test)]
mod tests;
