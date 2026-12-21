//! Pure rules of the update flow: when to check, and which banner to show. No GPUI, no network, so
//! they are unit-tested.

use assay_platform::{ManualReason, Release, UpdateFail, UpdateState};

/// Seconds between automatic checks.
pub const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

/// An automatic check is due when it is on and the last successful one is over a day old (or the
/// clock went backwards, or there was none).
pub fn should_auto_check(enabled: bool, last: u64, now: u64) -> bool {
    enabled && (last == 0 || last > now || now - last >= CHECK_EVERY_SECS)
}

/// What the slim banner under the toolbar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Banner {
    None,
    Available { version: String },
    Downloading { pct: u32 },
    Installing,
    Ready { version: String },
    Failed(UpdateFail),
    Manual(ManualReason),
}

pub fn percent(done: u64, total: u64) -> u32 {
    (done.min(total) * 100).checked_div(total).unwrap_or(0) as u32
}

/// The job state wins while something is happening; "later" hides only the calm banners.
pub fn banner_for(release: Option<&Release>, job: UpdateState, dismissed: Option<&str>) -> Banner {
    match job {
        UpdateState::Downloading { done, total } => {
            return Banner::Downloading {
                pct: percent(done, total),
            };
        }
        UpdateState::Installing | UpdateState::Launched => return Banner::Installing,
        UpdateState::Failed(kind) => return Banner::Failed(kind),
        UpdateState::Idle | UpdateState::Ready => {}
    }
    let Some(rel) = release else {
        return Banner::None;
    };
    if dismissed == Some(rel.version.as_str()) {
        return Banner::None;
    }
    if job == UpdateState::Ready {
        return Banner::Ready {
            version: rel.version.clone(),
        };
    }
    match (&rel.installer, rel.manual) {
        (Some(_), _) => Banner::Available {
            version: rel.version.clone(),
        },
        (None, reason) => Banner::Manual(reason.unwrap_or(ManualReason::AssetUnavailable)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assay_platform::{Installer, PackageFormat};

    const DAY: u64 = CHECK_EVERY_SECS;

    fn release(installer: bool) -> Release {
        Release {
            version: "0.2.0".into(),
            url: "https://github.com/duchuynguyen93/assay/releases/tag/v0.2.0".into(),
            installer: installer.then(|| Installer {
                version: "0.2.0".into(),
                format: PackageFormat::MacZip,
                url: "https://example.invalid/x.zip".into(),
                size: 10,
                sha256: "0".repeat(64),
            }),
            manual: (!installer).then_some(ManualReason::MacTranslocated),
        }
    }

    #[test]
    fn auto_check_runs_once_a_day() {
        let now = 1_800_000_000;
        assert!(should_auto_check(true, 0, now));
        assert!(!should_auto_check(true, now - DAY + 1, now));
        assert!(should_auto_check(true, now - DAY, now));
        assert!(
            should_auto_check(true, now + 5, now),
            "clock went backwards"
        );
        assert!(!should_auto_check(false, 0, now), "switched off");
    }

    #[test]
    fn banner_follows_the_job_then_the_release() {
        let r = release(true);
        let idle = UpdateState::Idle;
        assert_eq!(banner_for(None, idle, None), Banner::None);
        assert_eq!(
            banner_for(Some(&r), idle, None),
            Banner::Available {
                version: "0.2.0".into()
            }
        );
        assert_eq!(banner_for(Some(&r), idle, Some("0.2.0")), Banner::None);
        let dl = UpdateState::Downloading {
            done: 50,
            total: 200,
        };
        assert_eq!(
            banner_for(Some(&r), dl, Some("0.2.0")),
            Banner::Downloading { pct: 25 }
        );
        assert_eq!(
            banner_for(Some(&r), UpdateState::Ready, None),
            Banner::Ready {
                version: "0.2.0".into()
            }
        );
        assert_eq!(
            banner_for(Some(&r), UpdateState::Ready, Some("0.2.0")),
            Banner::None
        );
        assert_eq!(
            banner_for(
                Some(&r),
                UpdateState::Failed(UpdateFail::Network),
                Some("0.2.0")
            ),
            Banner::Failed(UpdateFail::Network)
        );
        assert_eq!(
            banner_for(Some(&release(false)), idle, None),
            Banner::Manual(ManualReason::MacTranslocated)
        );
    }

    #[test]
    fn percent_is_clamped() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(300, 200), 100);
    }
}
