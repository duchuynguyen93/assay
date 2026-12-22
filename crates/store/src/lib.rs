//! What Assay remembers between runs: the result of every checked file and the current list, in
//! one SQLite file. No GPUI.
//!
//! All database work happens on one thread behind [`Store`]. Writes only queue a message; the
//! reading calls wait for that thread, so make them from a background thread.

mod codec;
mod db;
mod path;
mod store;

use std::path::PathBuf;

use assay_core::{Depth, Report};
pub use assay_media::FileStamp;
use assay_media::MediaError;

pub use store::Store;

/// What a result was computed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    pub stamp: FileStamp,
    pub detector: u32,
    pub depth: Depth,
}

/// One remembered result.
#[derive(Clone, Debug, PartialEq)]
pub struct Cached {
    pub checked: Checked,
    pub report: Report,
    /// Checked with the "check deeply" button.
    pub marked: bool,
}

/// One row of the list as saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub path: PathBuf,
    /// Why the last check failed, if it did.
    pub error: Option<MediaError>,
}

/// One row of the saved list with what is known about its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub row: ListRow,
    pub cached: Option<Cached>,
}

/// Whether a remembered result can stand in for a new check of the file as it is now.
pub fn usable(cached: &Checked, current: FileStamp, detector: u32, wanted: Depth) -> bool {
    cached.stamp == current
        && cached.detector == detector
        && (cached.depth == Depth::Deep || wanted == Depth::Quick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validity_rule_table() {
        let stamp = FileStamp {
            size: 10,
            mtime_ns: 1000,
        };
        let other_size = FileStamp { size: 11, ..stamp };
        let other_time = FileStamp {
            mtime_ns: 1001,
            ..stamp
        };
        use Depth::{Deep, Quick};
        // (cached depth, current stamp, current detector, wanted depth, usable)
        let table = [
            (Quick, stamp, 1, Quick, true),
            (Deep, stamp, 1, Quick, true),
            (Deep, stamp, 1, Deep, true),
            (Quick, stamp, 1, Deep, false),
            (Quick, other_size, 1, Quick, false),
            (Quick, other_time, 1, Quick, false),
            (Deep, stamp, 2, Quick, false),
        ];
        for (depth, current, detector, wanted, want) in table {
            let cached = Checked {
                stamp,
                detector: 1,
                depth,
            };
            assert_eq!(
                usable(&cached, current, detector, wanted),
                want,
                "{depth:?} {current:?} {detector} {wanted:?}"
            );
        }
    }
}
