//! How this copy of Assay was installed, which decides whether it can update itself in place.
//! The classifiers are pure over an [`Fs`] probe so every platform's rules are testable anywhere.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Where the running copy lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// Windows, set up by the installer (`unins000.exe` next to the exe).
    WindowsInstalled,
    /// macOS app bundle in a place we can replace (path of the `.app`).
    MacBundle(PathBuf),
    /// Linux AppImage whose file and folder we can write (path of the `.AppImage`).
    LinuxAppImage(PathBuf),
    /// Cannot replace itself; the UI should explain why and open the release page.
    Manual(ManualReason),
}

/// Why a copy cannot update itself. The UI maps each to a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualReason {
    /// Windows portable zip.
    WindowsPortable,
    /// macOS binary not inside a `.app` (cargo run, bare executable).
    MacNotBundle,
    /// macOS app opened straight from the mounted DMG: drag it to Applications first.
    MacDiskImage,
    /// macOS App Translocation path (quarantined app run in place): move it to Applications first.
    MacTranslocated,
    /// macOS: no write permission on the folder holding the app.
    MacNotWritable,
    /// Linux: not an AppImage (deb, tar.gz, cargo).
    LinuxNotAppImage,
    /// Linux AppImage whose file or folder is read-only.
    LinuxNotWritable,
    /// No release asset exists for this CPU.
    UnsupportedArch,
    /// The release has no usable package (missing, wrong name or url, no sha256 digest, too big).
    AssetUnavailable,
}

/// File system questions the classifiers ask. Fake in tests.
pub trait Fs {
    fn exists(&self, p: &Path) -> bool;
    fn is_file(&self, p: &Path) -> bool;
    /// Can this existing file be opened for writing (without changing it)?
    fn file_writable(&self, p: &Path) -> bool;
    /// Can a new file be created in this folder?
    fn dir_writable(&self, p: &Path) -> bool;
}

pub struct RealFs;

impl Fs for RealFs {
    fn exists(&self, p: &Path) -> bool {
        p.exists()
    }
    fn is_file(&self, p: &Path) -> bool {
        p.is_file()
    }
    fn file_writable(&self, p: &Path) -> bool {
        std::fs::OpenOptions::new().write(true).open(p).is_ok()
    }
    fn dir_writable(&self, p: &Path) -> bool {
        tempfile::Builder::new()
            .prefix(".assay-probe-")
            .tempfile_in(p)
            .is_ok()
    }
}

impl InstallKind {
    /// Classify the running process.
    pub fn detect() -> Self {
        let Ok(exe) = std::env::current_exe() else {
            return Self::Manual(ManualReason::AssetUnavailable);
        };
        let exe = exe.canonicalize().unwrap_or(exe);
        if cfg!(windows) {
            if !cfg!(target_arch = "x86_64") {
                return Self::Manual(ManualReason::UnsupportedArch);
            }
            classify_windows(&exe, &RealFs)
        } else if cfg!(target_os = "macos") {
            classify_mac(&exe, &RealFs)
        } else {
            if !cfg!(target_arch = "x86_64") {
                return Self::Manual(ManualReason::UnsupportedArch);
            }
            // Canonical like `exe`, so that a symlinked temp folder still matches.
            let appdir = std::env::var_os("APPDIR")
                .map(PathBuf::from)
                .map(|d| d.canonicalize().unwrap_or(d));
            classify_linux(
                &exe,
                std::env::var_os("APPIMAGE"),
                appdir.as_deref(),
                &RealFs,
            )
        }
    }

    /// `Some` when this copy cannot update itself.
    pub fn manual_reason(&self) -> Option<ManualReason> {
        match self {
            Self::Manual(r) => Some(*r),
            _ => None,
        }
    }
}

pub fn classify_windows(exe: &Path, fs: &dyn Fs) -> InstallKind {
    let installed = exe
        .parent()
        .is_some_and(|dir| fs.exists(&dir.join("unins000.exe")));
    if installed {
        InstallKind::WindowsInstalled
    } else {
        InstallKind::Manual(ManualReason::WindowsPortable)
    }
}

pub fn classify_mac(exe: &Path, fs: &dyn Fs) -> InstallKind {
    let Some(bundle) = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
    else {
        return InstallKind::Manual(ManualReason::MacNotBundle);
    };
    if bundle
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return InstallKind::Manual(ManualReason::MacTranslocated);
    }
    let Some(parent) = bundle.parent() else {
        return InstallKind::Manual(ManualReason::MacNotBundle);
    };
    if !fs.dir_writable(parent) {
        // A mounted DMG is read-only; an ordinary read-only folder is a permissions problem.
        return InstallKind::Manual(if bundle.starts_with("/Volumes") {
            ManualReason::MacDiskImage
        } else {
            ManualReason::MacNotWritable
        });
    }
    InstallKind::MacBundle(bundle.to_owned())
}

/// `$APPIMAGE` is inherited by every child of any AppImage, so it only counts when this executable
/// lives inside that image's mount (`$APPDIR`). Otherwise an update would overwrite another
/// program's file.
fn runs_from_appdir(exe: &Path, appdir: Option<&Path>) -> bool {
    // An empty path is a prefix of every path.
    appdir.is_some_and(|dir| !dir.as_os_str().is_empty() && exe.starts_with(dir))
}

pub fn classify_linux(
    exe: &Path,
    appimage_env: Option<OsString>,
    appdir: Option<&Path>,
    fs: &dyn Fs,
) -> InstallKind {
    if !runs_from_appdir(exe, appdir) {
        return InstallKind::Manual(ManualReason::LinuxNotAppImage);
    }
    let Some(path) = appimage_env.map(PathBuf::from).filter(|p| p.is_absolute()) else {
        return InstallKind::Manual(ManualReason::LinuxNotAppImage);
    };
    if !fs.is_file(&path) {
        return InstallKind::Manual(ManualReason::LinuxNotAppImage);
    }
    let dir_ok = path.parent().is_some_and(|d| fs.dir_writable(d));
    if dir_ok && fs.file_writable(&path) {
        InstallKind::LinuxAppImage(path)
    } else {
        InstallKind::Manual(ManualReason::LinuxNotWritable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything exists/writable unless listed.
    struct Fake {
        missing: Vec<&'static str>,
        read_only_dirs: Vec<&'static str>,
        read_only_files: Vec<&'static str>,
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                missing: vec![],
                read_only_dirs: vec![],
                read_only_files: vec![],
            }
        }
    }

    impl Fs for Fake {
        fn exists(&self, p: &Path) -> bool {
            !self.missing.iter().any(|m| p.ends_with(m))
        }
        fn is_file(&self, p: &Path) -> bool {
            self.exists(p)
        }
        fn file_writable(&self, p: &Path) -> bool {
            !self.read_only_files.iter().any(|m| p == Path::new(m))
        }
        fn dir_writable(&self, p: &Path) -> bool {
            !self.read_only_dirs.iter().any(|m| p == Path::new(m))
        }
    }

    #[test]
    fn windows_installed_vs_portable() {
        let exe = Path::new(r"C:\Users\a\AppData\Local\Programs\Assay\assay.exe");
        assert_eq!(
            classify_windows(exe, &Fake::ok()),
            InstallKind::WindowsInstalled
        );
        let no_unins = Fake {
            missing: vec!["unins000.exe"],
            ..Fake::ok()
        };
        assert_eq!(
            classify_windows(exe, &no_unins),
            InstallKind::Manual(ManualReason::WindowsPortable)
        );
    }

    #[test]
    fn mac_rules() {
        let exe = Path::new("/Applications/Assay.app/Contents/MacOS/assay");
        assert_eq!(
            classify_mac(exe, &Fake::ok()),
            InstallKind::MacBundle("/Applications/Assay.app".into())
        );
        let ro = |d| Fake {
            read_only_dirs: vec![d],
            ..Fake::ok()
        };
        assert_eq!(
            classify_mac(exe, &ro("/Applications")),
            InstallKind::Manual(ManualReason::MacNotWritable)
        );
        let dmg = Path::new("/Volumes/Assay/Assay.app/Contents/MacOS/assay");
        assert_eq!(
            classify_mac(dmg, &ro("/Volumes/Assay")),
            InstallKind::Manual(ManualReason::MacDiskImage)
        );
        // A writable external drive is a normal place to install.
        assert!(matches!(
            classify_mac(dmg, &Fake::ok()),
            InstallKind::MacBundle(_)
        ));
        let translocated = Path::new(
            "/private/var/folders/x/T/AppTranslocation/ABC-123/d/Assay.app/Contents/MacOS/assay",
        );
        assert_eq!(
            classify_mac(translocated, &Fake::ok()),
            InstallKind::Manual(ManualReason::MacTranslocated)
        );
        assert_eq!(
            classify_mac(Path::new("/x/target/release/assay"), &Fake::ok()),
            InstallKind::Manual(ManualReason::MacNotBundle)
        );
    }

    #[test]
    fn appimage_env_counts_only_from_its_own_mount() {
        let mount = Path::new("/tmp/.mount_x");
        let own = Path::new("/tmp/.mount_x/usr/bin/assay");
        assert!(runs_from_appdir(own, Some(mount)));
        // A .deb install started from another AppImage inherits that one's variables.
        let installed = Path::new("/usr/bin/assay");
        assert!(!runs_from_appdir(installed, Some(mount)));
        assert!(!runs_from_appdir(installed, None));
        assert!(!runs_from_appdir(installed, Some(Path::new(""))));
    }

    // Unix paths ("/home/a") are not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn linux_rules() {
        let env = || Some(OsString::from("/home/a/Assay.AppImage"));
        let mount = Path::new("/tmp/.mount_x");
        let exe = Path::new("/tmp/.mount_x/usr/bin/assay");
        let classify_linux = |env, fs: &Fake| super::classify_linux(exe, env, Some(mount), fs);
        // Another AppImage's variables, inherited by an installed copy.
        assert_eq!(
            super::classify_linux(Path::new("/usr/bin/assay"), env(), Some(mount), &Fake::ok()),
            InstallKind::Manual(ManualReason::LinuxNotAppImage)
        );
        assert_eq!(
            classify_linux(env(), &Fake::ok()),
            InstallKind::LinuxAppImage("/home/a/Assay.AppImage".into())
        );
        assert_eq!(
            classify_linux(None, &Fake::ok()),
            InstallKind::Manual(ManualReason::LinuxNotAppImage)
        );
        assert_eq!(
            classify_linux(Some("relative.AppImage".into()), &Fake::ok()),
            InstallKind::Manual(ManualReason::LinuxNotAppImage)
        );
        let gone = Fake {
            missing: vec!["Assay.AppImage"],
            ..Fake::ok()
        };
        assert_eq!(
            classify_linux(env(), &gone),
            InstallKind::Manual(ManualReason::LinuxNotAppImage)
        );
        let ro_dir = Fake {
            read_only_dirs: vec!["/home/a"],
            ..Fake::ok()
        };
        assert_eq!(
            classify_linux(env(), &ro_dir),
            InstallKind::Manual(ManualReason::LinuxNotWritable)
        );
        let ro_file = Fake {
            read_only_files: vec!["/home/a/Assay.AppImage"],
            ..Fake::ok()
        };
        assert_eq!(
            classify_linux(env(), &ro_file),
            InstallKind::Manual(ManualReason::LinuxNotWritable)
        );
    }
}
