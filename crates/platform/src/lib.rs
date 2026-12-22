//! assay-platform: everything Assay needs from the operating system and the network that is not
//! the window itself: online update, install kind detection, the "running" mutex. No GPUI.
//!
//! Update flow for the UI:
//! 1. `update::check_latest(env!("CARGO_PKG_VERSION"))` on a background thread.
//! 2. `Some(release)` with `installer: Some(..)`: show "Update", create an [`UpdateJob`] and call
//!    `start_download(installer, InstallKind::detect())`; poll it from a timer.
//! 3. At `UpdateState::Ready` ask the user (a restart stops whatever is running; the list is lost
//!    only if the app does not keep it), then `install()`.
//! 4. At `UpdateState::Launched` save state and quit; a helper relaunches the new version.
//! 5. `installer: None`: explain `release.manual` and open `release.url`.

mod apply;
mod download;
pub mod install_kind;
pub mod instance;
pub mod job;
pub mod paths;
pub mod update;

pub use apply::apply;
pub use install_kind::{InstallKind, ManualReason};
pub use instance::{RunningGuard, running_mutex};
pub use job::{UpdateFail, UpdateJob, UpdateState};
pub use update::{Downloaded, Installer, PackageFormat, Release, UpdateError};
