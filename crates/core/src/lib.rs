//! Assay core: finds traces of lossy coding in decoded audio. Pure computation, no I/O.

mod analyze;
mod exact;
mod grid;
mod model;
mod spectrogram;
mod spectrum;
mod verdict;

pub use analyze::{analyze, segment_plan};
pub use model::*;
pub use spectrogram::{Spectrogram, SpectrogramBuilder};
pub use verdict::{FAKE_SCORE, SUSPECT_CUTOFF_HZ, SUSPECT_SCORE};
