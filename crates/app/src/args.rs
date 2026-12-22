//! Command line: optional paths to open, plus hidden developer flags.

use std::path::PathBuf;

use crate::settings::ThemePref;
use crate::texts::Lang;

#[derive(Default, Debug, PartialEq)]
pub struct Args {
    /// Files and folders to add at start.
    pub paths: Vec<PathBuf>,
    /// `--demo`: fake rows of every state and a synthetic spectrogram, no disk access.
    pub demo: bool,
    /// `--select N`: select the Nth shown row.
    pub select: Option<usize>,
    /// `--auto-select-cycle N`: step through the rows N times, one every 300 ms (memory checks).
    pub auto_cycle: Option<u32>,
    /// `--demo-update available|downloading|ready|failed|manual`: fake banner, no network.
    pub demo_update: Option<crate::update_ui::DemoUpdate>,
    /// `--lang vi|en`
    pub lang: Option<Lang>,
    /// `--theme dark|light`
    pub theme: Option<ThemePref>,
    /// `--data-dir <dir>`: keep `settings.json` and `results.db` there instead of the user's
    /// folders (tests).
    pub data_dir: Option<PathBuf>,
}

pub fn parse(args: impl Iterator<Item = String>) -> Args {
    let mut out = Args::default();
    let mut it = args;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--demo" => out.demo = true,
            "--data-dir" => out.data_dir = it.next().map(|d| absolute(PathBuf::from(d))),
            "--select" => out.select = it.next().and_then(|n| n.parse().ok()),
            "--auto-select-cycle" => out.auto_cycle = it.next().and_then(|n| n.parse().ok()),
            "--demo-update" => {
                out.demo_update = it
                    .next()
                    .as_deref()
                    .and_then(crate::update_ui::DemoUpdate::parse);
            }
            "--lang" => {
                out.lang = match it.next().as_deref() {
                    Some("vi") => Some(Lang::Vi),
                    Some("en") => Some(Lang::En),
                    _ => None,
                };
            }
            "--theme" => {
                out.theme = match it.next().as_deref() {
                    Some("dark") => Some(ThemePref::Dark),
                    Some("light") => Some(ThemePref::Light),
                    _ => None,
                };
            }
            s if s.starts_with("--") => {}
            _ => out.paths.push(absolute(PathBuf::from(a))),
        }
    }
    out
}

/// Absolute form so the same file given twice is recognised.
fn absolute(p: PathBuf) -> PathBuf {
    std::fs::canonicalize(&p).unwrap_or(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(s: &str) -> Args {
        parse(s.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn flags_and_paths() {
        let a =
            parse_str("--demo --select 2 --lang vi --theme light /nonexistent/a /nonexistent/b");
        assert!(a.demo);
        assert_eq!(a.select, Some(2));
        assert_eq!(a.lang, Some(Lang::Vi));
        assert_eq!(a.theme, Some(ThemePref::Light));
        assert_eq!(a.paths.len(), 2);
    }

    #[test]
    fn data_dir_takes_its_value() {
        let a = parse_str("--data-dir /nonexistent/d /nonexistent/a");
        assert_eq!(a.data_dir, Some(PathBuf::from("/nonexistent/d")));
        assert_eq!(a.paths, [PathBuf::from("/nonexistent/a")]);
    }

    #[test]
    fn folder_with_spaces_and_vietnamese_is_kept_whole_and_walked() {
        let dir = std::env::temp_dir().join(format!("Thư mục nhạc {}", std::process::id()));
        let sub = dir.join("Album Việt");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("Tay trái chỉ trăng.flac"), b"x").unwrap();
        let a = parse(vec![dir.display().to_string()].into_iter());
        assert_eq!(a.paths.len(), 1);
        let files = assay_media::collect(&a.paths);
        assert_eq!(files.len(), 1, "{files:?}");
        assert!(files[0].ends_with("Album Việt/Tay trái chỉ trăng.flac"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn demo_update_flag() {
        assert_eq!(
            parse_str("--demo-update ready").demo_update,
            Some(crate::update_ui::DemoUpdate::Ready)
        );
        assert_eq!(parse_str("--demo-update nope").demo_update, None);
    }

    #[test]
    fn bad_values_are_ignored() {
        let a = parse_str("--select x --lang fr --theme blue --unknown");
        assert_eq!(a, Args::default());
    }
}
