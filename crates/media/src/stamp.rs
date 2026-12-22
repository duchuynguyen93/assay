//! What tells whether a file is still the one that was checked: its size and modification time.
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub size: u64,
    /// Nanoseconds since the Unix epoch, negative before it.
    pub mtime_ns: i64,
}

impl FileStamp {
    /// Read the stamp. Anything that is not a file is `NotFound`.
    pub fn of(path: &Path) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        if !meta.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let modified = meta.modified()?;
        let ns = |d: std::time::Duration| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX);
        let mtime_ns = match modified.duration_since(UNIX_EPOCH) {
            Ok(after) => ns(after),
            Err(before) => -ns(before.duration()),
        };
        Ok(Self {
            size: meta.len(),
            mtime_ns,
        })
    }
}
