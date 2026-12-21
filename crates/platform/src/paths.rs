//! Local data folder of Assay. Pattern copied from duchuynguyen93/timbre (MIT).

use std::path::PathBuf;

/// `%LOCALAPPDATA%\Assay`, `~/Library/Application Support/Assay`, `~/.local/share/Assay`.
pub fn local_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Assay")
}
