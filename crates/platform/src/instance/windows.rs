use std::ptr::null;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// `Local\` = per logon session. Must equal `RunningMutex` in installer/assay.iss.
const MUTEX_NAME: &str = "Local\\Assay.Running";

/// Holds the named mutex until dropped (or the process exits).
pub struct RunningGuard(HANDLE);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: valid handle from CreateMutexW, closed once here.
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub fn running_mutex() -> RunningGuard {
    let name: Vec<u16> = MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; null attributes = defaults.
    // An already existing mutex is fine: we get another handle to it.
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() {
        log::warn!("cannot create the running mutex; the installer will not wait for this window");
    }
    RunningGuard(handle)
}
