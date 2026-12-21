//! AppImage self-replacement as plain file operations (testable on any Unix).

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use crate::download::sha256_file;
use crate::update::UpdateError;

/// ELF header plus the AppImage type-2 marker `AI\x02` at offset 8.
fn looks_like_appimage(path: &Path) -> std::io::Result<bool> {
    let mut head = [0u8; 11];
    let mut f = File::open(path)?;
    Ok(
        f.read_exact(&mut head).is_ok()
            && head.starts_with(b"\x7fELF")
            && &head[8..11] == b"AI\x02",
    )
}

/// Copy `package` next to `current`, make it executable, re-check hash and shape, then rename it over
/// `current` (atomic on one volume; the running old file keeps working until it exits). Any failure
/// before the rename leaves `current` untouched and the staging file is removed.
pub(crate) fn install_appimage(
    package: &Path,
    sha256: &str,
    current: &Path,
) -> Result<(), UpdateError> {
    let parent = current
        .parent()
        .ok_or_else(|| UpdateError::Rejected("AppImage has no folder".into()))?;
    if !looks_like_appimage(package)? {
        return Err(UpdateError::Rejected("not an AppImage".into()));
    }
    // Same folder = same volume, so the final rename is atomic. Exclusive create, random name.
    let mut staged = tempfile::Builder::new()
        .prefix(".Assay-update-")
        .tempfile_in(parent)?;
    std::io::copy(&mut File::open(package)?, staged.as_file_mut())?;
    staged.as_file_mut().flush()?;
    staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    staged.as_file().sync_all()?;
    // Hash the copy we are about to install, not the source that may have changed meanwhile.
    if !sha256_file(staged.path())?.eq_ignore_ascii_case(sha256) {
        return Err(UpdateError::HashMismatch);
    }
    if !looks_like_appimage(staged.path())? {
        return Err(UpdateError::Rejected("not an AppImage".into()));
    }
    staged.persist(current).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fake_appimage(marker: &str) -> Vec<u8> {
        let mut v = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        v.extend_from_slice(marker.as_bytes());
        v
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("Assay.AppImage");
        std::fs::write(&current, fake_appimage("old")).unwrap();
        std::fs::set_permissions(&current, std::fs::Permissions::from_mode(0o755)).unwrap();
        let pkgdir = tempfile::tempdir_in(dir.path()).unwrap().keep();
        (dir, current, pkgdir)
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn replaces_the_file_keeps_it_executable_and_leaves_no_staging() {
        let (dir, current, pkgdir) = setup();
        let pkg = pkgdir.join("Assay.AppImage");
        let bytes = fake_appimage("new");
        std::fs::write(&pkg, &bytes).unwrap();
        let sha = sha256_file(&pkg).unwrap();
        install_appimage(&pkg, &sha, &current).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), bytes);
        let mode = std::fs::metadata(&current).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        let names = entries(dir.path());
        assert_eq!(
            names.len(),
            2,
            "{names:?}: only the app and the package folder"
        );
    }

    #[test]
    fn wrong_hash_or_shape_keeps_the_old_file() {
        let (dir, current, pkgdir) = setup();
        let pkg = pkgdir.join("Assay.AppImage");
        std::fs::write(&pkg, fake_appimage("new")).unwrap();
        let r = install_appimage(&pkg, &"0".repeat(64), &current);
        assert!(matches!(r, Err(UpdateError::HashMismatch)), "{r:?}");
        std::fs::write(&pkg, b"#!/bin/sh\necho hi\n").unwrap();
        let sha = sha256_file(&pkg).unwrap();
        let r = install_appimage(&pkg, &sha, &current);
        assert!(matches!(r, Err(UpdateError::Rejected(_))), "{r:?}");
        assert_eq!(std::fs::read(&current).unwrap(), fake_appimage("old"));
        assert_eq!(entries(dir.path()).len(), 2, "staging file removed");
    }

    #[test]
    fn unwritable_folder_fails_without_touching_the_old_file() {
        let (dir, current, pkgdir) = setup();
        let pkg = pkgdir.join("Assay.AppImage");
        std::fs::write(&pkg, fake_appimage("new")).unwrap();
        let sha = sha256_file(&pkg).unwrap();
        // The package lives in a subfolder; make the app folder read-only.
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = install_appimage(&pkg, &sha, &current);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root ignores directory modes; only assert when the write really was refused.
        if r.is_err() {
            assert_eq!(std::fs::read(&current).unwrap(), fake_appimage("old"));
        }
    }
}
