//! Spectrogram data for the detail pane: dB image to BGRA pixels, the status of the current
//! request, and the small LRU of finished images. No GPUI work here except holding the
//! `RenderImage`; the jobs that fill it live in `spec_jobs.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use assay_core::Spectrogram;
use assay_ui::colormap;
use gpui_kit::RenderImage;

/// Spectrogram size asked from the media crate (time columns x frequency rows).
pub const COLS: usize = 1400;
pub const ROWS: usize = 700;
/// Colour map range, dBFS.
pub const DB_MIN: f32 = -120.0;
pub const DB_MAX: f32 = 0.0;
/// Images kept so going back to a file is instant.
pub const CACHE_MAX: usize = 8;
/// Wait for the selection to settle before decoding a whole file.
pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// Pixels ready to become a texture.
pub struct Bgra {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Colour-map index (0..255) of every pixel, for the dB readout under the pointer.
    pub levels: Vec<u8>,
}

/// A finished spectrogram with its image.
pub struct SpecImage {
    pub image: Arc<RenderImage>,
    pub seconds: f64,
    pub sample_rate: u32,
    width: u32,
    height: u32,
    levels: Vec<u8>,
}

impl SpecImage {
    pub fn from_bgra(b: Bgra, seconds: f64, sample_rate: u32) -> Option<Self> {
        // `image::Frame` is typed RGBA but GPUI reads the bytes as BGRA (as in Loupe).
        let buf = image::RgbaImage::from_raw(b.width, b.height, b.data)?;
        Some(Self {
            image: Arc::new(RenderImage::new(vec![image::Frame::new(buf)])),
            seconds,
            sample_rate,
            width: b.width,
            height: b.height,
            levels: b.levels,
        })
    }

    /// Level under a point given as fractions of the image (x from the left, y from the top).
    pub fn db_at(&self, fx: f32, fy: f32) -> Option<f32> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let x = ((fx * self.width as f32) as usize).min(self.width as usize - 1);
        let y = ((fy * self.height as f32) as usize).min(self.height as usize - 1);
        let level = *self.levels.get(y * self.width as usize + x)?;
        Some(DB_MIN + f32::from(level) / (colormap::LUT_LEN - 1) as f32 * (DB_MAX - DB_MIN))
    }
}

/// dB (column-major, row 0 = 0 Hz) to an image whose top row is Nyquist.
pub fn to_bgra(s: &Spectrogram) -> Bgra {
    let lut = colormap::lut_bgra();
    let (cols, rows) = (s.cols, s.rows);
    let mut data = vec![0u8; cols * rows * 4];
    let mut levels = vec![0u8; cols * rows];
    for y in 0..rows {
        let src_row = rows - 1 - y;
        for x in 0..cols {
            let db = s.db.get(x * rows + src_row).copied().unwrap_or(DB_MIN);
            let t = if db.is_nan() {
                0.0
            } else {
                ((db - DB_MIN) / (DB_MAX - DB_MIN)).clamp(0.0, 1.0)
            };
            let level = (t * (colormap::LUT_LEN - 1) as f32).round() as usize;
            let o = (y * cols + x) * 4;
            data[o..o + 4].copy_from_slice(&lut[level]);
            levels[y * cols + x] = level as u8;
        }
    }
    Bgra {
        width: cols as u32,
        height: rows as u32,
        data,
        levels,
    }
}

pub enum SpecStatus {
    /// Nothing to show (no selection, or a file that cannot be decoded).
    Idle,
    /// Selection changed; waiting out the debounce.
    Waiting,
    /// The file is known not to be there; nothing is decoded.
    Missing,
    Loading,
    Ready(Arc<SpecImage>),
    Failed(String),
}

/// Oldest first; the newest entry is last.
#[derive(Default)]
pub struct Cache {
    items: Vec<(PathBuf, Arc<SpecImage>)>,
}

impl Cache {
    /// Look up and mark as most recently used.
    pub fn get(&mut self, path: &Path) -> Option<Arc<SpecImage>> {
        let i = self.items.iter().position(|(p, _)| p == path)?;
        let item = self.items.remove(i);
        let img = Arc::clone(&item.1);
        self.items.push(item);
        Some(img)
    }

    /// Insert; returns images pushed out, whose textures the caller must release.
    pub fn insert(&mut self, path: PathBuf, img: Arc<SpecImage>) -> Vec<Arc<SpecImage>> {
        let mut out = Vec::new();
        if let Some(i) = self.items.iter().position(|(p, _)| *p == path) {
            out.push(self.items.remove(i).1);
        }
        self.items.push((path, img));
        while self.items.len() > CACHE_MAX {
            out.push(self.items.remove(0).1);
        }
        out
    }

    /// Forget one file's image; the caller releases its texture.
    pub fn remove(&mut self, path: &Path) -> Option<Arc<SpecImage>> {
        let i = self.items.iter().position(|(p, _)| p == path)?;
        Some(self.items.remove(i).1)
    }

    pub fn drain(&mut self) -> Vec<Arc<SpecImage>> {
        self.items.drain(..).map(|(_, i)| i).collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// State of the spectrogram of the selected file.
pub struct SpecState {
    pub status: SpecStatus,
    pub cache: Cache,
    /// Bumped on every request; results carrying an older number are dropped.
    pub epoch: u64,
    pub cancel: Arc<AtomicBool>,
}

impl Default for SpecState {
    fn default() -> Self {
        Self {
            status: SpecStatus::Idle,
            cache: Cache::default(),
            epoch: 0,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(cols: usize, rows: usize, f: impl Fn(usize, usize) -> f32) -> Spectrogram {
        let mut db = vec![0.0; cols * rows];
        for c in 0..cols {
            for r in 0..rows {
                db[c * rows + r] = f(c, r);
            }
        }
        Spectrogram {
            cols,
            rows,
            db,
            sample_rate: 44100,
            seconds: 1.0,
        }
    }

    #[test]
    fn low_frequencies_are_at_the_bottom_and_loud_is_bright() {
        // Loud at row 0 (0 Hz), silent elsewhere.
        let s = small(2, 4, |_, r| if r == 0 { 0.0 } else { -120.0 });
        let b = to_bgra(&s);
        assert_eq!((b.width, b.height), (2, 4));
        let px = |x: usize, y: usize| &b.data[(y * 2 + x) * 4..(y * 2 + x) * 4 + 4];
        let bottom = px(0, 3);
        let top = px(0, 0);
        assert!(
            u32::from(bottom[2]) > 200,
            "loud pixel should be bright: {bottom:?}"
        );
        assert!(
            u32::from(top[2]) < 10,
            "silent pixel should be near black: {top:?}"
        );
        assert_eq!(bottom[3], 255);
    }

    #[test]
    fn nan_and_out_of_range_do_not_panic() {
        let s = small(2, 2, |c, _| if c == 0 { f32::NAN } else { 500.0 });
        let b = to_bgra(&s);
        assert_eq!(b.data.len(), 16);
    }

    fn img() -> Arc<SpecImage> {
        let b = Bgra {
            width: 1,
            height: 1,
            data: vec![0, 0, 0, 255],
            levels: vec![0],
        };
        Arc::new(SpecImage::from_bgra(b, 1.0, 44100).unwrap())
    }

    #[test]
    fn cache_keeps_eight_and_evicts_least_recently_used() {
        let mut c = Cache::default();
        for i in 0..CACHE_MAX {
            assert!(c.insert(PathBuf::from(format!("/a/{i}")), img()).is_empty());
        }
        // Touch the oldest so the second oldest goes first.
        assert!(c.get(Path::new("/a/0")).is_some());
        let out = c.insert(PathBuf::from("/a/new"), img());
        assert_eq!(out.len(), 1);
        assert_eq!(c.len(), CACHE_MAX);
        assert!(c.get(Path::new("/a/1")).is_none());
        assert!(c.get(Path::new("/a/0")).is_some());
    }
}
