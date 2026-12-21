//! CSV export. One small function so the call into the media crate lives in one place.

use std::path::PathBuf;

use assay_core::Report;
use assay_media::MediaError;

pub fn csv_text(rows: &[(PathBuf, Result<Report, MediaError>)]) -> String {
    assay_media::to_csv(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::List;

    /// Demo rows (all states) through the real export function into a file; the folder comes from
    /// `ASSAY_TEST_OUT_DIR` so a run can leave the file somewhere to inspect.
    #[test]
    fn exports_every_finished_row_to_a_file() {
        let mut list = List::default();
        crate::demo::fill(&mut list);
        list.rebuild();
        let rows = list.finished();
        assert!(!rows.is_empty() && rows.len() < list.len());
        let text = csv_text(&rows);
        // Header plus one line per row (names have no newlines).
        assert_eq!(text.lines().count(), rows.len() + 1, "{text}");
        assert!(text.contains("Neon Rain.flac"));
        assert!(text.to_lowercase().contains("fake"));
        let dir = std::env::var_os("ASSAY_TEST_OUT_DIR")
            .map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        let file = dir.join("assay-export-test.csv");
        std::fs::write(&file, &text).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}
