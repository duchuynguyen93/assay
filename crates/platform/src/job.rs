//! One-click update as a background job (moved from duchuynguyen93/timbre update_install.rs, MIT).
//! Two separate steps: [`UpdateJob::start_download`] fetches and verifies the package, then the UI
//! asks the user, and only [`UpdateJob::install`] replaces the app (a restart stops whatever it is doing).
//! Progress goes through atomics; the UI timer calls [`UpdateJob::poll`] and repaints.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::apply::apply;
use crate::install_kind::InstallKind;
use crate::paths;
use crate::update::{Downloaded, Installer, UpdateError, download_into};

/// Failure class, enough to pick the sentence to show (technical detail goes to the log only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateFail {
    Network,
    /// Download does not match the published SHA-256.
    Mismatch,
    /// Package failed verification (signature, bundle id, version, shape).
    Rejected,
    /// Could not read or write files (permissions, full disk).
    Disk,
    Other,
}

impl From<&UpdateError> for UpdateFail {
    fn from(e: &UpdateError) -> Self {
        match e {
            UpdateError::Network(_) | UpdateError::TooLarge => Self::Network,
            UpdateError::HashMismatch => Self::Mismatch,
            UpdateError::Rejected(_) => Self::Rejected,
            UpdateError::Io(_) => Self::Disk,
            _ => Self::Other,
        }
    }
}

/// What the UI shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Downloading {
        done: u64,
        total: u64,
    },
    /// Downloaded and verified; waiting for the user to confirm [`UpdateJob::install`].
    Ready,
    Installing,
    /// Installed (or the Windows installer is running): save and quit now.
    Launched,
    /// Failed; the installed app is untouched. Call [`UpdateJob::reset`] to dismiss.
    Failed(UpdateFail),
}

enum Phase {
    Idle,
    Downloading,
    Ready(Downloaded, InstallKind),
    Installing,
    Launched,
    Failed(UpdateFail),
}

struct Inner {
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
    phase: Mutex<Phase>,
}

#[derive(Clone)]
pub struct UpdateJob {
    inner: Arc<Inner>,
}

impl Default for UpdateJob {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateJob {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                done: AtomicU64::new(0),
                total: AtomicU64::new(0),
                cancel: AtomicBool::new(false),
                phase: Mutex::new(Phase::Idle),
            }),
        }
    }

    /// Download and verify `installer` on a background thread. Only from `Idle` or `Failed`;
    /// returns whether it started. The job keeps its own copy of `installer` and `kind`, so the UI
    /// changing the banner meanwhile cannot change what is installed.
    pub fn start_download(&self, installer: Installer, kind: InstallKind) -> bool {
        self.start_in(paths::local_data_dir().join("update"), installer, kind)
    }

    pub(crate) fn start_in(&self, root: PathBuf, installer: Installer, kind: InstallKind) -> bool {
        {
            let mut phase = self.inner.phase.lock();
            if !matches!(*phase, Phase::Idle | Phase::Failed(_)) {
                return false;
            }
            *phase = Phase::Downloading;
        }
        let inner = Arc::clone(&self.inner);
        inner.cancel.store(false, Ordering::Relaxed);
        inner.done.store(0, Ordering::Relaxed);
        inner.total.store(installer.size, Ordering::Relaxed);
        let spawned = std::thread::Builder::new()
            .name("update-download".into())
            .spawn({
                let inner = Arc::clone(&inner);
                move || {
                    let progress = |d: u64, t: u64| {
                        inner.done.store(d, Ordering::Relaxed);
                        inner.total.store(t, Ordering::Relaxed);
                    };
                    let result = download_into(&root, &installer, &progress, &inner.cancel);
                    let next = match result {
                        Ok(pkg) if inner.cancel.load(Ordering::Relaxed) => {
                            pkg.discard();
                            Phase::Idle
                        }
                        Ok(pkg) => Phase::Ready(pkg, kind),
                        Err(UpdateError::Cancelled) => Phase::Idle,
                        Err(e) => {
                            log::warn!("update download failed: {e}");
                            Phase::Failed(UpdateFail::from(&e))
                        }
                    };
                    *inner.phase.lock() = next;
                }
            });
        if spawned.is_err() {
            *self.inner.phase.lock() = Phase::Failed(UpdateFail::Other);
            return false;
        }
        true
    }

    /// Replace the app with the downloaded package. Only from `Ready`; returns whether it started.
    /// The state then goes `Installing` -> `Launched` (quit now) or `Failed`.
    pub fn install(&self) -> bool {
        let (pkg, kind) = {
            let mut phase = self.inner.phase.lock();
            match std::mem::replace(&mut *phase, Phase::Installing) {
                Phase::Ready(pkg, kind) => (pkg, kind),
                other => {
                    *phase = other;
                    return false;
                }
            }
        };
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || {
                let next = match apply(&pkg, &kind) {
                    Ok(()) => Phase::Launched,
                    Err(e) => {
                        log::warn!("update install failed: {e}");
                        pkg.discard();
                        Phase::Failed(UpdateFail::from(&e))
                    }
                };
                *inner.phase.lock() = next;
            });
        if spawned.is_err() {
            *self.inner.phase.lock() = Phase::Failed(UpdateFail::Other);
            return false;
        }
        true
    }

    /// Stop a download, or drop a downloaded package that was not installed. No effect once
    /// installing: that step is never interrupted halfway.
    pub fn cancel(&self) {
        self.inner.cancel.store(true, Ordering::Relaxed);
        let mut phase = self.inner.phase.lock();
        if let Phase::Ready(pkg, _) = &*phase {
            pkg.discard();
            *phase = Phase::Idle;
        }
    }

    /// Dismiss a failure.
    pub fn reset(&self) {
        let mut phase = self.inner.phase.lock();
        if matches!(*phase, Phase::Failed(_)) {
            *phase = Phase::Idle;
        }
    }

    pub fn poll(&self) -> UpdateState {
        match &*self.inner.phase.lock() {
            Phase::Idle => UpdateState::Idle,
            Phase::Downloading => UpdateState::Downloading {
                done: self.inner.done.load(Ordering::Relaxed),
                total: self.inner.total.load(Ordering::Relaxed),
            },
            Phase::Ready(..) => UpdateState::Ready,
            Phase::Installing => UpdateState::Installing,
            Phase::Launched => UpdateState::Launched,
            Phase::Failed(k) => UpdateState::Failed(*k),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::download::{sha256_file, to_hex};
    use crate::update::{PackageFormat, testutil};
    use sha2::{Digest as _, Sha256};
    use std::time::{Duration, Instant};

    fn fake_appimage(marker: &str) -> Vec<u8> {
        let mut v = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        v.extend_from_slice(marker.as_bytes());
        v
    }

    fn wait_for(job: &UpdateJob, want: impl Fn(&UpdateState) -> bool) -> UpdateState {
        let t0 = Instant::now();
        loop {
            let s = job.poll();
            if want(&s) {
                return s;
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "timed out in {s:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn installer(base: &str, body: &[u8]) -> Installer {
        Installer {
            version: "2.0.0".into(),
            format: PackageFormat::AppImage,
            url: format!("{base}/pkg"),
            size: body.len() as u64,
            sha256: to_hex(&Sha256::digest(body)),
        }
    }

    #[test]
    fn download_then_install_are_two_separate_steps() {
        let body = fake_appimage("new");
        let base = testutil::serve(vec![("/pkg", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let app_dir = tempfile::tempdir().unwrap();
        let current = app_dir.path().join("Assay.AppImage");
        std::fs::write(&current, fake_appimage("old")).unwrap();
        let kind = InstallKind::LinuxAppImage(current.clone());

        let job = UpdateJob::new();
        assert_eq!(job.poll(), UpdateState::Idle);
        assert!(!job.install(), "nothing to install yet");
        assert!(job.start_in(root.path().into(), installer(&base, &body), kind));
        wait_for(&job, |s| *s == UpdateState::Ready);
        // Downloaded, but the running app is untouched until the user confirms.
        assert_eq!(std::fs::read(&current).unwrap(), fake_appimage("old"));
        assert!(!job.start_in(
            root.path().into(),
            installer(&base, &body),
            InstallKind::WindowsInstalled
        ));

        assert!(job.install());
        wait_for(&job, |s| {
            matches!(s, UpdateState::Launched | UpdateState::Failed(_))
        });
        // On Linux CI this also spawns the relaunch helper, which gives up after 60 s: harmless.
        assert_eq!(job.poll(), UpdateState::Launched);
        assert_eq!(std::fs::read(&current).unwrap(), body);
        assert_eq!(
            sha256_file(&current).unwrap(),
            to_hex(&Sha256::digest(&body))
        );
    }

    #[test]
    fn hash_mismatch_fails_with_mismatch_and_can_be_reset() {
        let body = fake_appimage("new");
        let base = testutil::serve(vec![("/pkg", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let mut i = installer(&base, &body);
        i.sha256 = "0".repeat(64);
        let job = UpdateJob::new();
        assert!(job.start_in(root.path().into(), i, InstallKind::WindowsInstalled));
        let s = wait_for(&job, |s| matches!(s, UpdateState::Failed(_)));
        assert_eq!(s, UpdateState::Failed(UpdateFail::Mismatch));
        job.reset();
        assert_eq!(job.poll(), UpdateState::Idle);
    }

    #[test]
    fn cancel_while_ready_discards_the_package() {
        let body = fake_appimage("new");
        let base = testutil::serve(vec![("/pkg", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let job = UpdateJob::new();
        assert!(job.start_in(
            root.path().into(),
            installer(&base, &body),
            InstallKind::WindowsInstalled
        ));
        wait_for(&job, |s| *s == UpdateState::Ready);
        job.cancel();
        assert_eq!(job.poll(), UpdateState::Idle);
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn failed_install_keeps_the_old_app_and_reports() {
        let body = b"#!/bin/sh\n".to_vec(); // right hash, but not an AppImage
        let base = testutil::serve(vec![("/pkg", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let app_dir = tempfile::tempdir().unwrap();
        let current = app_dir.path().join("Assay.AppImage");
        std::fs::write(&current, fake_appimage("old")).unwrap();
        let job = UpdateJob::new();
        assert!(job.start_in(
            root.path().into(),
            installer(&base, &body),
            InstallKind::LinuxAppImage(current.clone())
        ));
        wait_for(&job, |s| *s == UpdateState::Ready);
        assert!(job.install());
        let s = wait_for(&job, |s| {
            matches!(s, UpdateState::Failed(_) | UpdateState::Launched)
        });
        assert_eq!(s, UpdateState::Failed(UpdateFail::Rejected));
        assert_eq!(std::fs::read(&current).unwrap(), fake_appimage("old"));
    }
}
