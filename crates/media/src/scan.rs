//! Thread pool that checks many files and reports progress through a callback.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use assay_core::{Depth, Report};

use crate::check::check_file;
use crate::{FileStamp, MediaError, ScanEvent};

/// Check many files on a thread pool. Returns at once; `on_event` is called from worker threads.
pub fn scan(
    files: Vec<PathBuf>,
    depth: Depth,
    cancel: Arc<AtomicBool>,
    on_event: impl Fn(ScanEvent) + Send + Sync + 'static,
) {
    scan_with(files, cancel, on_event, move |p| check_file(p, depth));
}

/// [`scan`] with the per-file job injected (tests use it to force panics).
pub(crate) fn scan_with(
    files: Vec<PathBuf>,
    cancel: Arc<AtomicBool>,
    on_event: impl Fn(ScanEvent) + Send + Sync + 'static,
    check: impl Fn(&Path) -> Result<Report, MediaError> + Send + Sync + 'static,
) {
    let spawned = thread::Builder::new()
        .name("assay-scan-coordinator".into())
        .spawn(move || {
            let threads =
                thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1));
            let next = AtomicUsize::new(0);
            let worker = || {
                while !cancel.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(i) else { break };
                    on_event(ScanEvent::Started(i));
                    let stamp = FileStamp::of(path).ok();
                    // One bad file must never take the scan down.
                    let result =
                        catch_unwind(AssertUnwindSafe(|| check(path))).unwrap_or_else(|_| {
                            Err(MediaError::Damaged("decoder panicked on this file".into()))
                        });
                    on_event(ScanEvent::Done(i, stamp, result.map(Box::new)));
                }
            };
            // Callback panics must not skip `Finished` either.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                thread::scope(|s| {
                    let mut started = 0;
                    for n in 0..threads.min(files.len()) {
                        let b = thread::Builder::new().name(format!("assay-scan-{n}"));
                        if b.spawn_scoped(s, worker).is_ok() {
                            started += 1;
                        }
                    }
                    if started == 0 {
                        worker();
                    }
                });
            }));
            on_event(ScanEvent::Finished {
                cancelled: cancel.load(Ordering::Relaxed),
            });
        });
    if spawned.is_err() {
        // Cannot happen short of resource exhaustion; nothing left to report to.
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n)
            .map(|i| PathBuf::from(format!("f{i}.flac")))
            .collect()
    }

    fn run(
        files: Vec<PathBuf>,
        cancel: Arc<AtomicBool>,
        check: impl Fn(&Path) -> Result<Report, MediaError> + Send + Sync + 'static,
    ) -> Vec<ScanEvent> {
        let (tx, rx) = mpsc::channel();
        scan_with(files, cancel, move |e| tx.send(e).unwrap(), check);
        let mut events = Vec::new();
        loop {
            let e = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            let last = matches!(e, ScanEvent::Finished { .. });
            events.push(e);
            if last {
                // Nothing may follow Finished.
                assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
                return events;
            }
        }
    }

    #[test]
    fn every_file_started_then_done_finished_last_once() {
        let n = 40;
        let ev = run(paths(n), Arc::default(), |_| Err(MediaError::Unsupported));
        assert!(matches!(
            ev.last(),
            Some(ScanEvent::Finished { cancelled: false })
        ));
        let finished = ev
            .iter()
            .filter(|e| matches!(e, ScanEvent::Finished { .. }))
            .count();
        assert_eq!(finished, 1);
        for i in 0..n {
            let started = ev
                .iter()
                .position(|e| matches!(e, ScanEvent::Started(j) if *j == i));
            let done = ev
                .iter()
                .position(|e| matches!(e, ScanEvent::Done(j, ..) if *j == i));
            assert!(started.unwrap() < done.unwrap(), "file {i}");
        }
        assert_eq!(ev.len(), 2 * n + 1);
    }

    #[test]
    fn panic_in_one_file_is_isolated() {
        let ev = run(paths(10), Arc::default(), |p| {
            assert!(!p.ends_with("f4.flac"), "boom");
            Err(MediaError::Unsupported)
        });
        let results: Vec<_> = ev
            .iter()
            .filter_map(|e| match e {
                ScanEvent::Done(i, _, r) => Some((*i, r.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 10);
        for (i, r) in results {
            match (i, r) {
                (4, Err(MediaError::Damaged(_))) | (_, Err(MediaError::Unsupported)) => {}
                (i, r) => panic!("file {i}: {r:?}"),
            }
        }
        assert!(matches!(
            ev.last(),
            Some(ScanEvent::Finished { cancelled: false })
        ));
    }

    #[test]
    fn cancel_stops_between_files() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let ev = run(paths(500), cancel, move |_| {
            flag.store(true, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(5));
            Err(MediaError::Unsupported)
        });
        let done = ev
            .iter()
            .filter(|e| matches!(e, ScanEvent::Done(..)))
            .count();
        assert!(done < 100, "{done} files checked after cancel");
        let started = ev
            .iter()
            .filter(|e| matches!(e, ScanEvent::Started(_)))
            .count();
        assert_eq!(started, done, "a started file is always finished");
        assert!(matches!(
            ev.last(),
            Some(ScanEvent::Finished { cancelled: true })
        ));
    }

    #[test]
    fn empty_list_still_finishes() {
        let ev = run(Vec::new(), Arc::default(), |_| Err(MediaError::Unsupported));
        assert_eq!(ev.len(), 1);
    }
}
