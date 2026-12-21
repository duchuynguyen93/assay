//! Spectrogram image built while the file is decoded: O(1) memory besides the output.
use std::f32::consts::PI;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

/// FFT size; bins = `FFT / 2 + 1`.
const FFT: usize = 4096;
const BINS: usize = FFT / 2 + 1;
/// Frames averaged per column, at most.
const FRAMES_PER_COL: usize = 4;
/// Channels mixed (by power).
const MIX_CHANNELS: usize = 2;
/// dB of a silent bin.
const FLOOR_DB: f32 = -120.0;

/// Column-major dB image: `db[col * rows + row]`, row 0 = 0 Hz, last row = Nyquist.
#[derive(Clone, Debug)]
pub struct Spectrogram {
    pub cols: usize,
    pub rows: usize,
    pub db: Vec<f32>,
    pub sample_rate: u32,
    pub seconds: f64,
}

/// Streaming builder: push decoded blocks in order, then `finish`.
pub struct SpectrogramBuilder {
    out: Spectrogram,
    fft: Arc<dyn RealToComplex<f32>>,
    win: Vec<f32>,
    /// Power of a full-scale sine in one bin.
    gain: f32,
    /// Length the layout is planned for, in frames.
    plan_total: u64,
    per_col: usize,
    /// Rolling input: `buf[c]` holds frames `buf_start..` of channel `c`.
    buf: Vec<Vec<f32>>,
    buf_start: u64,
    pushed: u64,
    /// Next frame to compute: column and index within the column.
    col: usize,
    j: usize,
    power: Vec<f32>,
    taken: usize,
    time: Vec<f32>,
    spec: Vec<realfft::num_complex::Complex<f32>>,
    scratch: Vec<realfft::num_complex::Complex<f32>>,
    fixed_total: bool,
}

impl SpectrogramBuilder {
    /// `total_frames` of 0 means unknown: one frame per column is planned and `seconds` is set
    /// from what was pushed.
    pub fn new(sample_rate: u32, total_frames: u64, cols: usize, rows: usize) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
        let win: Vec<f32> = (0..FFT)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / FFT as f32).cos())
            .collect();
        let gain = (win.iter().sum::<f32>() / 2.0).powi(2);
        let seconds = total_frames as f64 / f64::from(sample_rate.max(1));
        let fixed_total = total_frames > 0;
        let plan_total = if fixed_total {
            total_frames
        } else {
            (cols * FFT) as u64
        };
        let span = plan_total as f64 / cols.max(1) as f64;
        let per_col = ((span / FFT as f64) as usize).clamp(1, FRAMES_PER_COL);
        let (time, spec, scratch) = (
            fft.make_input_vec(),
            fft.make_output_vec(),
            fft.make_scratch_vec(),
        );
        Self {
            out: Spectrogram {
                cols,
                rows,
                db: vec![FLOOR_DB; cols * rows],
                sample_rate,
                seconds,
            },
            fft,
            win,
            gain,
            plan_total,
            per_col,
            buf: Vec::new(),
            buf_start: 0,
            pushed: 0,
            col: 0,
            j: 0,
            power: vec![0.0; BINS],
            taken: 0,
            time,
            spec,
            scratch,
            fixed_total,
        }
    }

    /// First frame of FFT frame `j` of column `col`, centred in its slice of the column.
    fn frame_start(&self, col: usize, j: usize) -> u64 {
        let span = self.plan_total as f64 / self.out.cols as f64;
        let centre = (col as f64 + (j as f64 + 0.5) / self.per_col as f64) * span;
        let start = (centre - FFT as f64 / 2.0).max(0.0) as u64;
        start.min(self.plan_total.saturating_sub(FFT as u64))
    }

    /// `block` holds one slice per channel.
    pub fn push(&mut self, block: &[Vec<f32>]) {
        let n = block.iter().map(Vec::len).min().unwrap_or(0);
        if n == 0 || self.col >= self.out.cols || self.out.rows == 0 {
            return;
        }
        if self.buf.is_empty() {
            self.buf = vec![Vec::new(); block.len().min(MIX_CHANNELS)];
        }
        // Frames beyond the planned length are never read.
        for (b, c) in self.buf.iter_mut().zip(block) {
            b.extend_from_slice(&c[..n]);
        }
        self.pushed += n as u64;
        self.drain(false);
    }

    /// Compute every frame whose input is complete (all of them at the end, zero-padded).
    fn drain(&mut self, last: bool) {
        while self.col < self.out.cols {
            let start = self.frame_start(self.col, self.j);
            let end = start + FFT as u64;
            if end > self.pushed && !last {
                break;
            }
            self.compute(start);
            self.j += 1;
            if self.j == self.per_col {
                self.finish_column();
            }
            // Drop what no later frame can need (starts never decrease).
            let keep_from = self.frame_start(
                self.col.min(self.out.cols - 1),
                self.j.min(self.per_col - 1),
            );
            if keep_from > self.buf_start {
                let cut = (keep_from - self.buf_start) as usize;
                for b in &mut self.buf {
                    let cut = cut.min(b.len());
                    b.drain(..cut);
                }
                self.buf_start = keep_from;
            }
        }
    }

    fn compute(&mut self, start: u64) {
        let off = start.saturating_sub(self.buf_start) as usize;
        let chans = self.buf.len().max(1);
        for c in 0..self.buf.len() {
            let src = &self.buf[c];
            for (i, t) in self.time.iter_mut().enumerate() {
                *t = src.get(off + i).copied().unwrap_or(0.0) * self.win[i];
            }
            if self
                .fft
                .process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch)
                .is_ok()
            {
                for (p, v) in self.power.iter_mut().zip(&self.spec) {
                    *p += v.norm_sqr() / chans as f32;
                }
            }
        }
        self.taken += 1;
    }

    fn finish_column(&mut self) {
        let (rows, col) = (self.out.rows, self.col);
        let inv = 1.0 / (self.taken.max(1) as f32 * self.gain);
        let db: Vec<f32> = self
            .power
            .iter()
            .map(|&p| (10.0 * (p * inv).max(1e-12).log10()).max(FLOOR_DB))
            .collect();
        map_rows(&db, &mut self.out.db[col * rows..(col + 1) * rows]);
        self.power.fill(0.0);
        self.taken = 0;
        self.j = 0;
        self.col += 1;
    }

    pub fn finish(mut self) -> Spectrogram {
        if self.out.cols > 0 && self.out.rows > 0 {
            self.drain(true);
        }
        if !self.fixed_total {
            self.out.seconds = self.pushed as f64 / f64::from(self.out.sample_rate.max(1));
        }
        self.out
    }
}

/// Map `BINS` dB values onto `out.len()` rows: max when shrinking, linear interpolation when growing.
fn map_rows(db: &[f32], out: &mut [f32]) {
    let rows = out.len();
    let last = (db.len() - 1) as f32;
    if rows == 1 {
        out[0] = db.iter().copied().fold(FLOOR_DB, f32::max);
        return;
    }
    let step = last / (rows - 1) as f32;
    for (r, o) in out.iter_mut().enumerate() {
        if step >= 1.0 {
            let lo = (((r as f32 - 0.5) * step).round().max(0.0)) as usize;
            let hi = ((((r as f32 + 0.5) * step).round()) as usize).min(db.len() - 1);
            *o = db[lo.min(hi)..=hi].iter().copied().fold(FLOOR_DB, f32::max);
        } else {
            let pos = r as f32 * step;
            let i = (pos as usize).min(db.len() - 2);
            let t = pos - i as f32;
            *o = db[i] * (1.0 - t) + db[i + 1] * t;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, f: f32, sr: f32) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * f * i as f32 / sr).sin())
            .collect()
    }

    #[test]
    fn tone_shows_in_the_right_row() {
        let sr = 44_100u32;
        let n = sr as usize * 2;
        let f = 100.0 * sr as f32 / FFT as f32; // bin 100
        let mut b = SpectrogramBuilder::new(sr, n as u64, 20, 2049);
        for chunk in tone(n, f, sr as f32).chunks(5000) {
            b.push(&[chunk.to_vec()]);
        }
        let s = b.finish();
        assert_eq!(s.db.len(), 20 * 2049);
        for col in [0, 10, 19] {
            let c = &s.db[col * 2049..(col + 1) * 2049];
            assert!(c[100].abs() < 0.5, "col {col}: {}", c[100]);
            assert!(c[1000] < -60.0);
        }
        assert!((s.seconds - 2.0).abs() < 1e-9);
    }

    #[test]
    fn row_mapping_down_and_up() {
        let mut db = vec![-100.0f32; BINS];
        db[1000] = -10.0;
        let mut few = vec![0.0; 64];
        map_rows(&db, &mut few);
        assert!(few.iter().any(|&v| v == -10.0));
        assert!(few.iter().filter(|&&v| v == -10.0).count() <= 2);
        let mut many = vec![0.0; 5000];
        map_rows(&db, &mut many);
        assert!(many.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn odd_lengths_do_not_panic() {
        let sr = 44_100;
        // Unknown length, tiny input, more and fewer frames than announced, no input at all.
        for (total, pushed) in [
            (0u64, 100_000usize),
            (10, 5),
            (100_000, 10),
            (100_000, 300_000),
            (44_100, 0),
        ] {
            let mut b = SpectrogramBuilder::new(sr, total, 7, 33);
            for chunk in vec![0.3f32; pushed].chunks(1234) {
                b.push(&[chunk.to_vec(), chunk.to_vec()]);
            }
            let s = b.finish();
            assert_eq!(s.db.len(), 7 * 33);
            assert!(s.db.iter().all(|v| v.is_finite()), "{total} {pushed}");
        }
        let s = SpectrogramBuilder::new(sr, 1000, 0, 0).finish();
        assert!(s.db.is_empty());
        let mut b = SpectrogramBuilder::new(sr, 1000, 3, 1);
        b.push(&[vec![0.1; 500]]);
        assert_eq!(b.finish().db.len(), 3);
    }
}
