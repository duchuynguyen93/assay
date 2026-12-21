//! Folder walk: which files are audio we can look at.
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// File extensions (lower case) that [`collect`] treats as audio; the UI lists them from here.
pub const EXTENSIONS: &[&str] = &[
    "flac", "m4a", "mp4", "alac", "wav", "aif", "aiff", "aifc", "caf", "ape", "wv", "mp3", "aac",
    "ogg", "oga",
];

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn is_hidden(name: &OsStr) -> bool {
    name.to_str().is_some_and(|n| n.starts_with('.'))
}

/// Audio files under the given files and folders, sorted, no duplicates.
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for p in paths {
        if p.is_dir() {
            let mut seen = BTreeSet::new();
            walk(p, &mut seen, &mut found);
        } else if is_audio(p) && p.is_file() {
            found.insert(p.clone());
        }
    }
    found.into_iter().collect()
}

/// `seen` holds canonical folders already entered, which breaks symlink loops.
fn walk(dir: &Path, seen: &mut BTreeSet<PathBuf>, found: &mut BTreeSet<PathBuf>) {
    let Ok(canon) = fs::canonicalize(dir) else {
        return;
    };
    if !seen.insert(canon) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if is_hidden(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        // `metadata` follows symlinks, so a link to a folder or file behaves like its target.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            walk(&path, seen, found);
        } else if meta.is_file() && is_audio(&path) {
            found.insert(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn walk_rules() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for f in [
            "b.FLAC",
            "a/x.wav",
            "a/y.txt",
            "a/._x.wav",
            ".hidden/z.flac",
            "a/deep/q.m4a",
            "c.mp3",
        ] {
            touch(&r.join(f));
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(r, r.join("a/loop")).unwrap();
        let got = collect(&[r.to_path_buf(), r.join("b.FLAC"), r.join("a/y.txt")]);
        let names: Vec<_> = got
            .iter()
            .map(|p| p.strip_prefix(r).unwrap().to_owned())
            .collect();
        let expect: Vec<PathBuf> = ["a/deep/q.m4a", "a/x.wav", "b.FLAC", "c.mp3"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(names, expect);
    }

    #[test]
    fn explicit_file_needs_extension() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("n.txt"));
        touch(&dir.path().join("n.ape"));
        assert!(collect(&[dir.path().join("n.txt")]).is_empty());
        assert_eq!(collect(&[dir.path().join("n.ape")]).len(), 1);
    }
}
