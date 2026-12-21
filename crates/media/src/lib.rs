//! Assay media: open, probe and decode audio files, walk folders, run scans.
mod ape;
mod check;
mod csv;
mod error;
mod reader;
mod scan;
mod sym;
mod walk;
mod wv;

pub use check::{check_file, spectrogram};
pub use csv::to_csv;
pub use reader::Reader;
pub use scan::scan;
pub use walk::{EXTENSIONS, collect};

/// Why a file could not be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaError {
    /// Format or codec this build cannot decode.
    Unsupported,
    /// Damaged or truncated beyond use.
    Damaged(String),
    Io(String),
}

/// Progress of [`scan`]. Index = position in the list passed in.
#[derive(Clone, Debug)]
pub enum ScanEvent {
    Started(usize),
    Done(usize, Result<Box<assay_core::Report>, MediaError>),
    /// All workers stopped (`cancelled` when the flag was raised).
    Finished {
        cancelled: bool,
    },
}
