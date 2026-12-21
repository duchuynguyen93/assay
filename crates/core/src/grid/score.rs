//! Turns per-offset band statistics into a robust z-score curve, and adds curves up in absolute
//! file offset (see `docs/proto/t3.py`, `comb`).

/// Bands per offset.
pub const BANDS: usize = 10;
/// Sliding-median half width, in offsets.
const MED_HALF: usize = 32;

fn median_of(v: &mut [f32]) -> f32 {
    let mid = v.len() / 2;
    v.select_nth_unstable_by(mid, f32::total_cmp);
    v[mid]
}

/// Median of `|v - median(v)| * 1.4826`, the robust scale of `v`.
fn mad_scale(v: &[f32]) -> f32 {
    let mut t = v.to_vec();
    let m = median_of(&mut t);
    for x in &mut t {
        *x = (*x - m).abs();
    }
    median_of(&mut t) * 1.482_6
}

/// Index into a series of length `n` reflected at both ends (numpy `reflect`, no edge repeat).
fn reflect(i: isize, n: usize) -> usize {
    if n < 2 {
        return 0;
    }
    let period = 2 * (n as isize - 1);
    let m = i.rem_euclid(period);
    (if m < n as isize { m } else { period - m }) as usize
}

/// `stats[o * BANDS + b]` -> one z per offset. Deviation of each band from its sliding median,
/// scaled by the band's MAD, clipped, summed over bands, normalised by its own MAD.
pub fn comb(stats: &[f32], offsets: usize) -> Vec<f32> {
    if offsets == 0 {
        return Vec::new();
    }
    let mut d = vec![0.0f32; offsets * BANDS];
    let mut series = vec![0.0f32; offsets];
    let mut win = vec![0.0f32; 2 * MED_HALF + 1];
    for b in 0..BANDS {
        for (o, s) in series.iter_mut().enumerate() {
            *s = stats[o * BANDS + b];
        }
        for o in 0..offsets {
            for (j, w) in win.iter_mut().enumerate() {
                *w = series[reflect(o as isize + j as isize - MED_HALF as isize, offsets)];
            }
            d[o * BANDS + b] = median_of(&mut win) - series[o];
        }
    }
    let mut z = vec![0.0f32; offsets];
    for b in 0..BANDS {
        for (o, s) in series.iter_mut().enumerate() {
            *s = d[o * BANDS + b].abs();
        }
        let mad = median_of(&mut series) * 1.482_6 + 1e-4;
        for (o, zo) in z.iter_mut().enumerate() {
            *zo += (d[o * BANDS + b] / mad).clamp(-6.0, 60.0);
        }
    }
    let norm = (BANDS as f32).sqrt();
    for v in &mut z {
        *v /= norm;
    }
    normalise(&mut z);
    z
}

/// Divide by the curve's own robust scale.
fn normalise(z: &mut [f32]) {
    let s = mad_scale(z) + 1e-9;
    for v in z {
        *v /= s;
    }
}

fn argmax(z: &[f32]) -> (usize, f32) {
    z.iter()
        .copied()
        .enumerate()
        .fold((0, f32::MIN), |b, (i, v)| if v > b.1 { (i, v) } else { b })
}

/// Sums curves of one kind (codec family and window) over segments and channels.
pub struct Accum {
    hop: usize,
    sum: Vec<f32>,
    n: usize,
    single: f32,
    single_offset: u32,
    /// Best (z, absolute offset) of every window added.
    peaks: Vec<(f32, u32)>,
}

impl Accum {
    pub fn new(hop: usize) -> Self {
        Self {
            hop,
            sum: vec![0.0; hop],
            n: 0,
            single: f32::MIN,
            single_offset: 0,
            peaks: Vec::new(),
        }
    }

    /// Add one window's curve. `start` is the absolute file index of the window's first sample.
    pub fn add(&mut self, curve: &[f32], start: u64) {
        let base = (start % self.hop as u64) as usize;
        let mut top = (f32::MIN, 0u32);
        for (o, &z) in curve.iter().enumerate().take(self.hop) {
            let a = (base + o) % self.hop;
            self.sum[a] += z;
            if z > top.0 {
                top = (z, a as u32);
            }
            if z > self.single {
                self.single = z;
                self.single_offset = a as u32;
            }
        }
        self.peaks.push(top);
        self.n += 1;
    }

    /// Best offset of every window added, as (z, absolute offset).
    pub fn window_peaks(&self) -> &[(f32, u32)] {
        &self.peaks
    }

    /// Up to `k` highest local maxima of the aligned curve, at least `excl` offsets apart
    /// (circular), as (z, absolute offset), best first.
    pub fn top_offsets(&self, k: usize, excl: usize) -> Vec<(f32, u32)> {
        let Some((_, _, mut z)) = self.result() else {
            return Vec::new();
        };
        let n = z.len();
        let mut out = Vec::new();
        for _ in 0..k {
            let (i, v) = argmax(&z);
            if v == f32::MIN {
                break;
            }
            out.push((v, i as u32));
            for d in 0..=2 * excl {
                z[(i + n - excl + d) % n] = f32::MIN;
            }
        }
        out
    }

    /// Best of the aligned sum and the best single curve: (score, absolute offset, aligned curve).
    pub fn result(&self) -> Option<(f32, u32, Vec<f32>)> {
        if self.n == 0 {
            return None;
        }
        let k = (self.n as f32).sqrt();
        let mut z: Vec<f32> = self.sum.iter().map(|v| v / k).collect();
        normalise(&mut z);
        let (i, top) = argmax(&z);
        if self.single > top {
            Some((self.single, self.single_offset, z))
        } else {
            Some((top, i as u32, z))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflect_matches_numpy() {
        let got: Vec<usize> = (-3..8).map(|i| reflect(i, 5)).collect();
        assert_eq!(got, vec![3, 2, 1, 0, 1, 2, 3, 4, 3, 2, 1]);
    }

    #[test]
    fn dip_is_found_and_aligned() {
        let mut stats = vec![0.0f32; 100 * BANDS];
        let mut seed = 7u32;
        for v in &mut stats {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v = 3.0 + (seed >> 8) as f32 / 16_777_216.0 * 0.1;
        }
        for b in 0..BANDS {
            stats[42 * BANDS + b] -= 1.0;
        }
        let z = comb(&stats, 100);
        assert_eq!(argmax(&z).0, 42);
        let mut acc = Accum::new(100);
        acc.add(&z, 10);
        let (score, off, _) = acc.result().unwrap();
        assert_eq!(off, 52);
        assert!(score > 10.0);
        assert!(z.iter().all(|v| v.is_finite()));
    }
}
