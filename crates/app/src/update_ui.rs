//! Update flow on the UI side: the automatic and manual check, the download job, the banner state.
//! Network and installer work happens in `assay-platform`; this only drives it and reflects it.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use assay_platform::{InstallKind, Release, UpdateError, UpdateJob, UpdateState, update};
use gpui_kit::*;

use crate::state::Assay;
use crate::texts;
use crate::update_logic::{Banner, banner_for, should_auto_check};

/// Wait this long after start before the automatic check, so start-up stays quiet.
const AUTO_CHECK_DELAY: Duration = Duration::from_secs(5);
/// The download job is polled this often while it works.
const POLL: Duration = Duration::from_millis(200);
/// Project page.
pub const PROJECT_URL: &str = "https://github.com/duchuynguyen93/assay";
/// Licence notices shown in the menu.
pub const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.md");

/// `--demo-update <state>`: show one banner with fake data and no network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoUpdate {
    Available,
    Downloading,
    Ready,
    Failed,
    Manual,
}

impl DemoUpdate {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "available" => Self::Available,
            "downloading" => Self::Downloading,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            "manual" => Self::Manual,
            _ => return None,
        })
    }
}

#[derive(Default)]
pub struct UpdateUi {
    pub release: Option<Release>,
    pub job: UpdateJob,
    pub job_state: Option<UpdateState>,
    /// Version the user put off with "Later"; hidden until the next start.
    pub dismissed: Option<String>,
    pub checking: bool,
    /// Result line of a manual check, shown in the menu.
    pub status: Option<String>,
    pub menu_open: bool,
    /// The user asked while the automatic check was already running: show how that one goes.
    pub asked: bool,
    pub licences_open: bool,
    pub polling: bool,
    /// Banner states are faked (no job polling, no network).
    pub demo: bool,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn fake_release(with_installer: bool) -> Release {
    let installer = assay_platform::Installer {
        version: "0.2.0".into(),
        format: assay_platform::PackageFormat::MacZip,
        url: String::new(),
        size: 1,
        sha256: String::new(),
    };
    Release {
        version: "0.2.0".into(),
        url: PROJECT_URL.into(),
        installer: with_installer.then_some(installer),
        manual: (!with_installer).then_some(if cfg!(target_os = "macos") {
            assay_platform::ManualReason::MacTranslocated
        } else if cfg!(target_os = "windows") {
            assay_platform::ManualReason::WindowsPortable
        } else {
            assay_platform::ManualReason::LinuxNotAppImage
        }),
    }
}

impl Assay {
    /// The banner to draw right now.
    pub fn banner(&self) -> Banner {
        banner_for(
            self.up.release.as_ref(),
            self.up.job_state.unwrap_or(UpdateState::Idle),
            self.up.dismissed.as_deref(),
        )
    }

    /// Put the fake state of `--demo-update` in place.
    pub fn apply_demo_update(&mut self, d: DemoUpdate) {
        self.up.demo = true;
        self.up.release = Some(fake_release(d != DemoUpdate::Manual));
        self.up.job_state = match d {
            DemoUpdate::Downloading => Some(UpdateState::Downloading {
                done: 42,
                total: 100,
            }),
            DemoUpdate::Ready => Some(UpdateState::Ready),
            DemoUpdate::Failed => Some(UpdateState::Failed(assay_platform::UpdateFail::Network)),
            DemoUpdate::Available | DemoUpdate::Manual => None,
        };
    }

    /// Schedule the automatic check a few seconds after start, if it is due.
    pub fn schedule_auto_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.settings;
        if self.up.demo
            || self.demo
            || !should_auto_check(s.auto_update, s.last_update_check, now_secs())
        {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(AUTO_CHECK_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                this.check_for_update(false, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Ask GitHub for the latest release on a worker thread. `manual` shows the outcome in the menu;
    /// the automatic check stays silent when it fails.
    pub fn check_for_update(&mut self, manual: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.up.demo || self.demo {
            return;
        }
        if manual {
            self.up.asked = true;
            self.up.status = Some(texts::t().menu_checking.to_owned());
        }
        if self.up.checking {
            cx.notify();
            return;
        }
        self.up.checking = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { update::check_latest(env!("CARGO_PKG_VERSION")) })
                .await;
            this.update_in(cx, |this, _, cx| this.on_check_result(result, cx))
                .ok();
        })
        .detach();
    }

    fn on_check_result(
        &mut self,
        result: Result<Option<Release>, UpdateError>,
        cx: &mut Context<Self>,
    ) {
        self.up.checking = false;
        // An automatic check says nothing and leaves an earlier answer alone.
        let asked = std::mem::take(&mut self.up.asked);
        match result {
            Ok(found) => {
                self.settings.last_update_check = now_secs();
                self.save_settings();
                if asked {
                    self.up.status = Some(match &found {
                        Some(r) => texts::up_available(&r.version),
                        None => texts::t().menu_up_to_date.to_owned(),
                    });
                }
                if let Some(rel) = found {
                    // A new check brings the banner back for a version put off earlier.
                    self.up.dismissed = None;
                    self.up.release = Some(rel);
                    // The panel would cover the banner's "Update" button.
                    self.up.menu_open = false;
                }
            }
            Err(e) => {
                if asked {
                    self.up.status = Some(texts::check_failed(&e.to_string()));
                }
            }
        }
        cx.notify();
    }

    /// "Update": download and verify in the background.
    pub fn start_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(installer) = self.up.release.as_ref().and_then(|r| r.installer.clone()) else {
            return;
        };
        if self.up.demo {
            return;
        }
        if self.up.job.start_download(installer, InstallKind::detect()) {
            self.up.job_state = Some(self.up.job.poll());
            self.poll_update(window, cx);
        }
        cx.notify();
    }

    /// Poll the job while it downloads or installs; quit when the installer took over.
    fn poll_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.up.polling {
            return;
        }
        self.up.polling = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let go_on = this
                    .update_in(cx, |this, _, cx| {
                        let state = this.up.job.poll();
                        this.up.job_state = Some(state);
                        cx.notify();
                        match state {
                            UpdateState::Launched => {
                                this.save_settings();
                                if let Some(s) = &this.store {
                                    s.flush();
                                }
                                cx.quit();
                                false
                            }
                            UpdateState::Downloading { .. } | UpdateState::Installing => true,
                            UpdateState::Idle | UpdateState::Ready | UpdateState::Failed(_) => {
                                this.up.polling = false;
                                false
                            }
                        }
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    /// "Restart and update": only after the user confirmed at `Ready`.
    pub fn confirm_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.up.demo {
            return;
        }
        if self.up.job.install() {
            self.up.job_state = Some(self.up.job.poll());
            self.poll_update(window, cx);
        }
        cx.notify();
    }

    pub fn cancel_update(&mut self, cx: &mut Context<Self>) {
        self.up.job.cancel();
        cx.notify();
    }

    /// "Try again" after a failure.
    pub fn retry_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.up.job.reset();
        self.up.job_state = None;
        self.start_update(window, cx);
    }

    /// "Later": hide this version's banner until the next start (the job, if any, keeps its files).
    pub fn dismiss_update(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &self.up.release {
            self.up.dismissed = Some(r.version.clone());
        }
        if matches!(self.up.job_state, Some(UpdateState::Failed(_))) {
            self.up.job.reset();
            self.up.job_state = None;
        }
        cx.notify();
    }

    pub fn open_release_page(&self, cx: &mut Context<Self>) {
        let url = self
            .up
            .release
            .as_ref()
            .map_or(PROJECT_URL, |r| r.url.as_str());
        cx.open_url(url);
    }

    pub fn toggle_auto_update(&mut self, cx: &mut Context<Self>) {
        self.settings.auto_update = !self.settings.auto_update;
        self.save_settings();
        cx.notify();
    }
}
