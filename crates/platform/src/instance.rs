//! "Assay is running" marker for the Windows installer. Copied from duchuynguyen93/timbre (MIT),
//! but this is NOT single-instance enforcement: any number of windows may run. The installer only
//! waits until no process holds the mutex any more. No-op on other systems.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(windows))]
mod unported;
#[cfg(not(windows))]
use unported as imp;

pub use imp::RunningGuard;

/// Hold the returned guard for the whole life of the process. Several processes may hold it.
pub fn running_mutex() -> RunningGuard {
    imp::running_mutex()
}
