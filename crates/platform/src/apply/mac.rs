//! Replace the running `.app` bundle with the one inside a downloaded zip.
//!
//! Order matters: unpack and verify entirely in a staging folder next to the app (same volume, so
//! renames are atomic and nothing needs copying), and only then do the two renames. Everything before
//! the swap changes nothing the user can see.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::update::UpdateError;

const BUNDLE_ID: &str = "com.akitostudio.assay";
/// Name of the bundle inside the zip (made with `ditto -c -k --keepParent Assay.app`).
const BUNDLE_NAME: &str = "Assay.app";

fn rejected(msg: impl Into<String>) -> UpdateError {
    UpdateError::Rejected(msg.into())
}

/// Run a system tool with an argument list (no shell); returns its stdout.
fn run(tool: &str, args: &[&Path], flags: &[&str]) -> Result<String, UpdateError> {
    let out = Command::new(tool).args(flags).args(args).output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(rejected(format!("{tool} failed: {}", err.trim())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn plist_value(plist: &Path, key: &str) -> Result<String, UpdateError> {
    run(
        "/usr/bin/plutil",
        &[plist],
        &["-extract", key, "raw", "-o", "-"],
    )
}

/// Check the unpacked bundle: valid signature (ad-hoc is fine; we only need it to be intact),
/// our bundle id, the expected version, and a real executable.
fn verify_bundle(app: &Path, expected_version: &str) -> Result<(), UpdateError> {
    let meta = std::fs::symlink_metadata(app)?;
    if !meta.is_dir() {
        return Err(rejected(format!(
            "{BUNDLE_NAME} is missing from the package"
        )));
    }
    run(
        "/usr/bin/codesign",
        &[app],
        &["--verify", "--deep", "--strict"],
    )
    .map_err(|e| rejected(format!("signature check failed ({e})")))?;
    let plist = app.join("Contents/Info.plist");
    let id = plist_value(&plist, "CFBundleIdentifier")?;
    if id != BUNDLE_ID {
        return Err(rejected(format!("unexpected bundle id {id}")));
    }
    let version = plist_value(&plist, "CFBundleShortVersionString")?;
    if version != expected_version {
        return Err(rejected(format!(
            "package is version {version}, expected {expected_version}"
        )));
    }
    let exe_name = plist_value(&plist, "CFBundleExecutable")?;
    if exe_name.contains('/') || exe_name.is_empty() {
        return Err(rejected("bad CFBundleExecutable"));
    }
    if !app.join("Contents/MacOS").join(exe_name).is_file() {
        return Err(rejected("bundle executable is missing"));
    }
    Ok(())
}

/// Unpack `zip`, verify, then swap it in for `current`. `rename` is injected so tests can fail the
/// middle of the swap; production passes `std::fs::rename`. Does not relaunch.
pub(crate) fn install_bundle(
    zip: &Path,
    expected_version: &str,
    current: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), UpdateError> {
    let parent = current
        .parent()
        .ok_or_else(|| rejected("app has no parent folder"))?;
    // Staging lives beside the app: same volume. Deleted on drop (it ends up holding the old app).
    let staging = tempfile::Builder::new()
        .prefix(".Assay-update-")
        .tempdir_in(parent)?;
    let unpacked = staging.path().join("new");
    std::fs::create_dir(&unpacked)?;
    run("/usr/bin/ditto", &[zip, &unpacked], &["-x", "-k"])?;
    let new_app = unpacked.join(BUNDLE_NAME);
    verify_bundle(&new_app, expected_version)?;

    // Point of no return starts here, and is two renames with a rollback.
    let backup_dir = staging.path().join("old");
    std::fs::create_dir(&backup_dir)?;
    let backup: PathBuf = backup_dir.join(BUNDLE_NAME);
    rename(current, &backup)?; // fails: nothing changed
    if let Err(swap_err) = rename(&new_app, current) {
        if let Err(back_err) = rename(&backup, current) {
            // Worst case: keep the staging folder, it holds the user's only copy.
            let kept = staging.keep();
            return Err(rejected(format!(
                "swap failed ({swap_err}) and rollback failed ({back_err}); previous app is in {}",
                kept.display()
            )));
        }
        return Err(swap_err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt as _;

    /// A tiny signed `Assay.app` in `dir`: the executable is a shell script that prints `marker`.
    fn make_app(dir: &Path, id: &str, version: &str, marker: &str) -> PathBuf {
        let app = dir.join(BUNDLE_NAME);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleExecutable</key><string>assay</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#
            ),
        )
        .unwrap();
        let exe = app.join("Contents/MacOS/assay");
        std::fs::write(&exe, format!("#!/bin/sh\necho {marker}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let st = Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app)
            .output()
            .unwrap();
        assert!(
            st.status.success(),
            "{}",
            String::from_utf8_lossy(&st.stderr)
        );
        app
    }

    fn zip_of(app: &Path, out: &Path) {
        let st = Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(out)
            .status()
            .unwrap();
        assert!(st.success());
    }

    fn marker_of(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/MacOS/assay")).unwrap()
    }

    /// An installed old app (1.0.0) in `home`, and a zip of `new_app` in `pkg`.
    struct Fixture {
        _root: tempfile::TempDir,
        home: PathBuf,
        current: PathBuf,
        zip: PathBuf,
    }

    fn fixture(id: &str, version: &str, tamper: bool) -> Fixture {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("Applications");
        let build = root.path().join("build");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&build).unwrap();
        let current = make_app(&home, BUNDLE_ID, "1.0.0", "OLD");
        let new_app = make_app(&build, id, version, "NEW");
        if tamper {
            // Change the binary after signing: the seal no longer matches.
            std::fs::write(
                new_app.join("Contents/MacOS/assay"),
                "#!/bin/sh\necho EVIL\n",
            )
            .unwrap();
        }
        let zip = root.path().join("Assay.zip");
        zip_of(&new_app, &zip);
        Fixture {
            _root: root,
            home,
            current,
            zip,
        }
    }

    fn real(from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn assert_old_kept(f: &Fixture) {
        assert!(
            marker_of(&f.current).contains("OLD"),
            "old app must survive"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&f.home)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            leftovers,
            vec![BUNDLE_NAME.to_owned()],
            "staging cleaned up"
        );
    }

    #[test]
    fn swaps_in_the_new_app_and_cleans_up() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        install_bundle(&f.zip, "2.0.0", &f.current, &real).unwrap();
        assert!(marker_of(&f.current).contains("NEW"));
        let names: Vec<_> = std::fs::read_dir(&f.home).unwrap().collect();
        assert_eq!(names.len(), 1, "backup and staging are gone");
        // The result is still a valid signed bundle.
        assert!(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&f.current)
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn a_broken_signature_keeps_the_old_app() {
        let f = fixture(BUNDLE_ID, "2.0.0", true);
        let r = install_bundle(&f.zip, "2.0.0", &f.current, &real);
        assert!(matches!(r, Err(UpdateError::Rejected(_))), "{r:?}");
        assert_old_kept(&f);
    }

    #[test]
    fn a_wrong_bundle_id_keeps_the_old_app() {
        let f = fixture("com.example.other", "2.0.0", false);
        let r = install_bundle(&f.zip, "2.0.0", &f.current, &real);
        assert!(
            matches!(&r, Err(UpdateError::Rejected(m)) if m.contains("bundle id")),
            "{r:?}"
        );
        assert_old_kept(&f);
    }

    #[test]
    fn a_wrong_version_keeps_the_old_app() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        let r = install_bundle(&f.zip, "3.0.0", &f.current, &real);
        assert!(
            matches!(&r, Err(UpdateError::Rejected(m)) if m.contains("expected")),
            "{r:?}"
        );
        assert_old_kept(&f);
    }

    #[test]
    fn a_garbage_zip_keeps_the_old_app() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        std::fs::write(&f.zip, b"not a zip").unwrap();
        assert!(install_bundle(&f.zip, "2.0.0", &f.current, &real).is_err());
        assert_old_kept(&f);
    }

    #[test]
    fn a_failure_in_the_middle_rolls_back() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        let calls = Cell::new(0);
        // Rename #1 (current -> backup) works, #2 (new -> current) fails, #3 (rollback) works.
        let flaky = |from: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                Err(io::Error::other("injected"))
            } else {
                std::fs::rename(from, to)
            }
        };
        let r = install_bundle(&f.zip, "2.0.0", &f.current, &flaky);
        assert!(matches!(r, Err(UpdateError::Io(_))), "{r:?}");
        assert_eq!(calls.get(), 3);
        assert_old_kept(&f);
    }

    #[test]
    fn if_even_the_rollback_fails_the_old_app_is_kept_on_disk() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        let calls = Cell::new(0);
        let broken = |from: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() >= 2 {
                Err(io::Error::other("injected"))
            } else {
                std::fs::rename(from, to)
            }
        };
        let r = install_bundle(&f.zip, "2.0.0", &f.current, &broken);
        let Err(UpdateError::Rejected(msg)) = r else {
            panic!("{r:?}")
        };
        assert!(msg.contains("previous app is in"), "{msg}");
        let kept = std::fs::read_dir(&f.home)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".Assay-update-")
            })
            .expect("staging folder kept");
        assert!(marker_of(&kept.join("old").join(BUNDLE_NAME)).contains("OLD"));
    }

    #[test]
    fn unwritable_parent_fails_early() {
        let f = fixture(BUNDLE_ID, "2.0.0", false);
        std::fs::set_permissions(&f.home, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = install_bundle(&f.zip, "2.0.0", &f.current, &real);
        std::fs::set_permissions(&f.home, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(r, Err(UpdateError::Io(_))), "{r:?}");
        assert!(marker_of(&f.current).contains("OLD"));
    }
}
