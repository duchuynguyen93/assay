//! Shared data types: what a file is, what was measured, and the verdict.

/// Lossy codec family whose frame grid can be recognised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Mp3,
    /// AAC (long block 2048, sine or KBD window).
    Aac,
    Vorbis,
}

/// Facts read from the container, before any analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioInfo {
    /// Display name of the codec, e.g. "FLAC", "ALAC", "AAC".
    pub codec: String,
    /// True when the codec stores samples exactly (FLAC, ALAC, PCM, APE...).
    pub lossless: bool,
    pub sample_rate: u32,
    pub channels: u16,
    /// Stated bits per sample, if the format has one.
    pub bits: Option<u32>,
    /// Total frames, if known.
    pub frames: Option<u64>,
}

impl AudioInfo {
    pub fn seconds(&self) -> Option<f64> {
        self.frames
            .map(|f| f as f64 / f64::from(self.sample_rate.max(1)))
    }
}

/// A run of decoded audio. Samples are in -1.0..1.0; 24-bit input is exact in f32.
#[derive(Clone, Debug, Default)]
pub struct Segment {
    /// Absolute index of the first frame in the file.
    pub start: u64,
    /// One Vec per channel, all the same length.
    pub channels: Vec<Vec<f32>>,
}

/// Sharp shelf in the average spectrum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cutoff {
    pub hz: f32,
    /// Level drop across the shelf, dB.
    pub drop_db: f32,
}

/// Best frame-grid match.
#[derive(Clone, Debug, PartialEq)]
pub struct GridHit {
    pub family: Family,
    /// Robust z-score of the best offset (clean audio stays below ~5).
    pub score: f32,
    /// Winning offset, absolute, modulo the hop (576 or 1024).
    pub offset: u32,
    /// Combined score for every offset, for the plot in the detail view.
    pub curve: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Verdict {
    /// The samples came out of a lossy decoder.
    Fake,
    /// Hi-res on the label only: upsampled, or 16-bit padded to 24.
    Upscaled,
    /// Shelf like a lossy encoder, but no frame grid to prove it.
    Suspect,
    /// No trace of lossy coding found.
    Clean,
    /// The file itself is a lossy format (MP3, AAC, Vorbis...).
    Lossy,
    /// Too quiet or too short to judge.
    Unknown,
}

/// Everything measured about one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub info: AudioInfo,
    pub verdict: Verdict,
    /// Strongest grid match, kept even below the threshold (shown as evidence).
    pub grid: Option<GridHit>,
    pub cutoff: Option<Cutoff>,
    /// Older sample rate the content fits in, when it looks upsampled.
    pub upsampled_from: Option<u32>,
    /// Bits really used, when lower than stated.
    pub real_bits: Option<u32>,
    /// Average spectrum in dBFS, bin 0 = 0 Hz, last bin = Nyquist.
    pub spectrum: Vec<f32>,
}

/// Version of the detector. Raise it whenever thresholds or the algorithm change verdicts:
/// results remembered from an older version are no longer used.
pub const DETECTOR_VERSION: u32 = 1;

/// How much audio to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Depth {
    #[default]
    Quick,
    Deep,
}
