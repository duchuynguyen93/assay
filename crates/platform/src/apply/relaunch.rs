//! Detached helper that waits for this process to exit and then starts the new copy. Paths and the
//! pid are passed as shell positional arguments, never spliced into the script text.

use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

/// Wait up to 60 s for `$1` (pid) to exit; if it never does, give up without starting a second copy.
const WAIT: &str = "n=0; while kill -0 \"$1\" 2>/dev/null && [ \"$n\" -lt 300 ]; do sleep 0.2; n=$((n+1)); done; \
if kill -0 \"$1\" 2>/dev/null; then exit 1; fi; ";
#[cfg(target_os = "macos")]
pub(crate) const MAC_TAIL: &str = "exec /usr/bin/open \"$2\"";
pub(crate) const LINUX_TAIL: &str = "exec \"$2\"";

/// Run `sh -c '<WAIT><tail>' assay-relaunch <pid> <target>` in its own process group.
pub(crate) fn spawn(pid: u32, tail: &str, target: &Path) -> std::io::Result<()> {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(format!("{WAIT}{tail}"))
        .arg("assay-relaunch")
        .arg(pid.to_string())
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // These describe the AppImage that is about to be replaced; the new runtime sets its own.
    for var in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        cmd.env_remove(var);
    }
    cmd.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn waits_for_the_pid_then_runs_the_tail_with_a_hostile_path() {
        let dir = tempfile::tempdir().unwrap();
        // A name with spaces, quotes and a dollar sign must survive untouched.
        let target = dir.path().join("a b'c\"$(touch pwned).txt");
        let mut child = Command::new("sleep").arg("1").spawn().unwrap();
        spawn(child.id(), "exec /usr/bin/touch \"$2\"", &target).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!target.exists(), "must not run before the pid exits");
        child.wait().unwrap();
        let t0 = Instant::now();
        while !target.exists() && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(target.exists(), "helper ran after the pid exited");
        assert!(!dir.path().join("pwned").exists());
    }
}
