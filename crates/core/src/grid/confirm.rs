//! Stage 2: the evidence at one fixed offset, from audio the search never saw.
use super::score::BANDS;

/// Lower bound of a band's scale (log2 units), keeps flat bands from exploding.
const SCALE_FLOOR: f32 = 1e-3;

fn median(v: &mut [f32]) -> f32 {
    let mid = v.len() / 2;
    v.select_nth_unstable_by(mid, f32::total_cmp);
    v[mid]
}

/// `stats[i * BANDS + b]` are band stats at offsets that include the candidate (row `centre`).
/// Per band: how far the candidate sits below the median of all rows, in units of their MAD;
/// clipped, summed over bands, divided by `sqrt(BANDS)` and by `norm` (the null spread of the
/// sum, measured on clean files).
pub fn z_at(stats: &[f32], centre: usize, norm: f32) -> f32 {
    let rows = stats.len() / BANDS;
    if rows < 3 || centre >= rows {
        return 0.0;
    }
    let mut col = vec![0.0f32; rows];
    let mut z = 0.0f32;
    for b in 0..BANDS {
        for (i, c) in col.iter_mut().enumerate() {
            *c = stats[i * BANDS + b];
        }
        let v = col[centre];
        let med = median(&mut col);
        for c in &mut col {
            *c = (*c - med).abs();
        }
        let scale = median(&mut col) * 1.482_6 + SCALE_FLOOR;
        z += ((med - v) / scale).clamp(-6.0, 60.0);
    }
    z / (BANDS as f32).sqrt() / norm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dip_scores_high_and_flat_scores_zero() {
        let mut s = vec![0.0f32; 65 * BANDS];
        for (i, v) in s.iter_mut().enumerate() {
            *v = 3.0 + ((i * 7919) % 13) as f32 * 0.01;
        }
        let flat = z_at(&s, 32, 1.0);
        assert!(flat.abs() < 10.0);
        for b in 0..BANDS {
            s[32 * BANDS + b] -= 1.0;
        }
        assert!(z_at(&s, 32, 1.0) > 30.0);
        assert_eq!(z_at(&s[..BANDS], 0, 1.0), 0.0);
    }
}
