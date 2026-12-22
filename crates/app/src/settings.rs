//! Settings saved as JSON in `dirs::config_dir()/assay/settings.json`. A missing or broken file
//! means defaults; it never stops the app.

use std::path::{Path, PathBuf};

use assay_core::Depth;
use serde::{Deserialize, Serialize};

/// Language chosen by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LangPref {
    Vi,
    En,
    /// Follow the system locale. Must be last for `serde(other)`.
    #[default]
    #[serde(other)]
    Auto,
}

/// Colour mode chosen by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    Dark,
    Light,
    #[default]
    #[serde(other)]
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DepthPref {
    Deep,
    #[default]
    #[serde(other)]
    Quick,
}

impl From<DepthPref> for Depth {
    fn from(d: DepthPref) -> Self {
        match d {
            DepthPref::Quick => Self::Quick,
            DepthPref::Deep => Self::Deep,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LangPref,
    pub theme: ThemePref,
    pub depth: DepthPref,
    /// Look for a new version a few seconds after start (at most once a day).
    pub auto_update: bool,
    /// Keep results and the list between runs.
    pub remember: bool,
    /// Unix time (seconds) of the last successful update check; 0 = never.
    pub last_update_check: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LangPref::default(),
            theme: ThemePref::default(),
            depth: DepthPref::default(),
            auto_update: true,
            remember: true,
            last_update_check: 0,
        }
    }
}

/// `<config dir>/assay/settings.json`; the current directory when the OS gives no config dir.
/// `data_dir` (`--data-dir`) overrides the folder.
pub fn settings_path(data_dir: Option<&Path>) -> PathBuf {
    match data_dir {
        Some(dir) => dir.join("settings.json"),
        None => dirs::config_dir()
            .unwrap_or_default()
            .join("assay")
            .join("settings.json"),
    }
}

/// `<local data dir>/Assay/results.db`, or in `data_dir`. `None` when the OS names no folder:
/// then nothing is remembered.
pub fn results_path(data_dir: Option<&Path>) -> Option<PathBuf> {
    match data_dir {
        Some(dir) => Some(dir.join("results.db")),
        None => dirs::data_local_dir().map(|d| d.join("Assay").join("results.db")),
    }
}

impl Settings {
    /// Read the file; any problem gives defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Write through a temp file so a crash cannot leave half a file. Failures are only logged
    /// to stderr by the caller; losing a preference is not worth a dialog.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("assay-settings-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn round_trip() {
        let path = tmp("rt");
        let s = Settings {
            language: LangPref::Vi,
            theme: ThemePref::Light,
            depth: DepthPref::Deep,
            auto_update: false,
            remember: false,
            last_update_check: 1_700_000_000,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }

    #[test]
    fn broken_or_missing_file_gives_defaults() {
        let path = tmp("broken");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert_eq!(
            Settings::load(&path.with_file_name("nope.json")),
            Settings::default()
        );
        std::fs::write(&path, r#"{"language":"klingon","theme":"dark","extra":1}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!((s.language, s.theme), (LangPref::Auto, ThemePref::Dark));
    }
}
