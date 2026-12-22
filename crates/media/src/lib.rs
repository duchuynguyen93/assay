//! Assay media: open, probe and decode audio files, walk folders, run scans.
mod ape;
mod check;
mod csv;
mod error;
mod reader;
mod scan;
mod stamp;
mod sym;
mod walk;
mod wv;

pub use check::{check_file, spectrogram};
pub use csv::to_csv;
pub use reader::Reader;
pub use scan::scan;
pub use stamp::FileStamp;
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
    /// The stamp is the file as it was just before it was checked (`None` if it could not be
    /// read), so a file changed during the check does not pass as checked.
    Done(
        usize,
        Option<FileStamp>,
        Result<Box<assay_core::Report>, MediaError>,
    ),
    /// All workers stopped (`cancelled` when the flag was raised).
    Finished {
        cancelled: bool,
    },
}
