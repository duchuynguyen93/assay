//! Whole-file jobs on top of [`Reader`]: verdict for one file, full spectrogram.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use assay_core::{Depth, Report, Segment, Spectrogram, SpectrogramBuilder, analyze, segment_plan};

use crate::MediaError;
use crate::error::Result;
use crate::reader::Reader;

/// Run a decode job, turning a decoder panic into an error. Callers run on background threads
/// where an unwinding panic would hang the job or abort the app.
pub(crate) fn guarded<T>(job: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(job))
        .unwrap_or_else(|_| Err(MediaError::Damaged("decoder panicked on this file".into())))
}

/// Check one file. Lossy files go through the same path and come back as `Lossy`.
pub fn check_file(path: &Path, depth: Depth) -> Result<Report> {
    guarded(|| check_unguarded(path, depth))
}

fn check_unguarded(path: &Path, depth: Depth) -> Result<Report> {
    let mut reader = Reader::open(path)?;
    let info = reader.info().clone();
    let mut segments: Vec<Segment> = Vec::new();
    let mut first_err = None;
    for (start, len) in segment_plan(&info, depth) {
        match reader.read_segment(start, len) {
            Ok(s) if s.channels.first().is_some_and(|c| !c.is_empty()) => segments.push(s),
            Ok(_) => {}
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    // Some segments past a truncation are fine; none at all is a damaged file.
    match first_err {
        Some(e) if segments.is_empty() => Err(e),
        _ => Ok(analyze(&info, &segments, depth)),
    }
}

/// Decode the whole file into a spectrogram. `Ok(None)` when cancelled.
pub fn spectrogram(
    path: &Path,
    cols: usize,
    rows: usize,
    cancel: &AtomicBool,
) -> Result<Option<Spectrogram>> {
    guarded(|| spectrogram_unguarded(path, cols, rows, cancel))
}

fn spectrogram_unguarded(
    path: &Path,
    cols: usize,
    rows: usize,
    cancel: &AtomicBool,
) -> Result<Option<Spectrogram>> {
    let mut reader = Reader::open(path)?;
    let rate = reader.info().sample_rate;
    let total = match reader.info().frames {
        Some(n) => n,
        // Unknown length: one quick decode pass to count frames.
        None => {
            let mut n = 0u64;
            reader.for_each_block(cancel, |b| n += b.first().map_or(0, Vec::len) as u64)?;
            n
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let mut builder = SpectrogramBuilder::new(rate, total, cols, rows);
    reader.for_each_block(cancel, |b| builder.push(b))?;
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    Ok(Some(builder.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_job_becomes_an_error() {
        let r: Result<()> = guarded(|| panic!("boom"));
        assert_eq!(
            r,
            Err(MediaError::Damaged("decoder panicked on this file".into()))
        );
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }
}
