//! Install a downloaded package. Contract for every platform: `Ok(())` means the app must save and
//! quit now (Windows: the installer is running and waits for us; macOS/Linux: the new copy is already
//! in place and a detached helper relaunches it once this process is gone). Every step before the
//! point of no return is free of side effects on the installed app: on any error the user keeps the
//! app they had.

#[cfg(unix)]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(unix)]
mod relaunch;

use crate::install_kind::InstallKind;
use crate::update::{Downloaded, PackageFormat, UpdateError, verify_file};

/// Install `pkg` over the running copy described by `kind`. See the module docs for the contract.
pub fn apply(pkg: &Downloaded, kind: &InstallKind) -> Result<(), UpdateError> {
    // The download folder is user-writable: re-check the hash right before use.
    verify_file(&pkg.path, &pkg.sha256)?;
    match (pkg.format, kind) {
        (PackageFormat::WindowsSetup, InstallKind::WindowsInstalled) => windows_setup(&pkg.path),
        #[cfg(target_os = "macos")]
        (PackageFormat::MacZip, InstallKind::MacBundle(current)) => {
            mac::install_bundle(&pkg.path, &pkg.version, current, &|from, to| {
                std::fs::rename(from, to)
            })?;
            pkg.discard();
            relaunch_after_swap(relaunch::MAC_TAIL, current);
            Ok(())
        }
        #[cfg(unix)]
        (PackageFormat::AppImage, InstallKind::LinuxAppImage(current)) => {
            linux::install_appimage(&pkg.path, &pkg.sha256, current)?;
            pkg.discard();
            relaunch_after_swap(relaunch::LINUX_TAIL, current);
            Ok(())
        }
        _ => Err(UpdateError::Unsupported),
    }
}

/// The new copy is already in place: a failed relaunch must not be reported as a failed update (the
/// user would be told the installed app is untouched). Log it; the app quits and they open it again.
#[cfg(unix)]
fn relaunch_after_swap(tail: &str, current: &std::path::Path) {
    if let Err(e) = relaunch::spawn(std::process::id(), tail, current) {
        log::warn!("update installed, but the relaunch helper did not start: {e}");
    }
}

/// Start the Inno Setup installer silently: no admin (per-user), not waited for. It waits itself for
/// the `Local\Assay.Running` mutex, then relaunches the app.
#[cfg(windows)]
fn windows_setup(path: &std::path::Path) -> Result<(), UpdateError> {
    std::process::Command::new(path)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn windows_setup(_path: &std::path::Path) -> Result<(), UpdateError> {
    Err(UpdateError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn pkg(path: PathBuf, sha: &str, format: PackageFormat) -> Downloaded {
        Downloaded {
            dir: path.parent().unwrap().to_owned(),
            path,
            sha256: sha.to_owned(),
            version: "9.9.9".into(),
            format,
        }
    }

    #[test]
    fn apply_refuses_a_tampered_package_before_anything_else() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("setup.exe");
        std::fs::write(&p, b"tampered").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let d = pkg(p, sha, PackageFormat::WindowsSetup);
        let r = apply(&d, &InstallKind::WindowsInstalled);
        assert!(matches!(r, Err(UpdateError::HashMismatch)), "{r:?}");
    }

    #[test]
    fn mismatched_format_and_kind_is_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Assay.zip");
        std::fs::write(&p, b"abc").unwrap();
        let sha = crate::download::sha256_file(&p).unwrap();
        let d = pkg(p, &sha, PackageFormat::MacZip);
        let kind = InstallKind::Manual(crate::install_kind::ManualReason::MacNotBundle);
        let r = apply(&d, &kind);
        assert!(matches!(r, Err(UpdateError::Unsupported)), "{r:?}");
    }
}
