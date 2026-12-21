//! Bridge between the worker threads and the UI. Workers (folder walkers, the scan pool, deep
//! checks) only send [`Msg`] into a channel; the UI drains it in batches and applies it through
//! [`Scanner`] methods, so the UI thread never waits on them and never gets one wake-up per file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use assay_core::{Depth, Report};
use assay_media::{MediaError, ScanEvent};

use crate::model::{EntryState, List};

/// A message from a worker thread. `epoch` ties it to one "list generation": clearing the list
/// bumps it, and anything older is dropped.
pub enum Msg {
    /// A folder walk finished with these files.
    Found(u64, Vec<PathBuf>),
    /// Progress of scan run `run`.
    Event(u64, ScanEvent),
    /// A deep check of one entry finished.
    Deep(u64, usize, Result<Report, MediaError>),
}

struct Run {
    id: u64,
    cancel: Arc<AtomicBool>,
    /// Position in this run's file list to entry index.
    map: Vec<usize>,
}

pub struct Scanner {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    epoch: u64,
    next_run: u64,
    /// Folder walks still going.
    walking: usize,
    run: Option<Run>,
    /// Entries added while a run was going; they form the next run.
    waiting: Vec<usize>,
    /// Files in the current burst of work, and how many are finished (for the progress text).
    pub total: usize,
    pub done: usize,
    pub stopped: bool,
    deep_busy: Vec<usize>,
}

impl Default for Scanner {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            epoch: 0,
            next_run: 0,
            walking: 0,
            run: None,
            waiting: Vec::new(),
            total: 0,
            done: 0,
            stopped: false,
            deep_busy: Vec::new(),
        }
    }
}

impl Scanner {
    /// Something is still walking or scanning.
    pub fn busy(&self) -> bool {
        self.walking > 0 || self.run.is_some()
    }

    /// Worker messages may still arrive (scan, walk or deep check), so the UI must keep draining.
    pub fn pending(&self) -> bool {
        self.busy() || !self.deep_busy.is_empty()
    }

    pub fn walking(&self) -> bool {
        self.walking > 0
    }

    pub fn deep_running(&self, idx: usize) -> bool {
        self.deep_busy.contains(&idx)
    }

    /// Take every message that has arrived.
    pub fn drain(&self) -> Vec<Msg> {
        self.rx.try_iter().collect()
    }

    /// Walk folders off the UI thread; the files arrive as [`Msg::Found`].
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if !self.busy() {
            self.total = 0;
            self.done = 0;
        }
        self.stopped = false;
        self.walking += 1;
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        let spawned = std::thread::Builder::new()
            .name("assay-walk".into())
            .spawn(move || {
                let files = assay_media::collect(&paths);
                // The receiver is gone only when the app is closing.
                tx.send(Msg::Found(epoch, files)).ok();
            });
        if spawned.is_err() {
            self.walking -= 1;
        }
    }

    /// A walk finished: queue its files. `epoch_ok` is false for a walk started before Clear.
    fn found(&mut self, epoch_ok: bool, files: Vec<PathBuf>, list: &mut List, depth: Depth) {
        self.walking = self.walking.saturating_sub(1);
        if !epoch_ok {
            return;
        }
        let new = list.add(files);
        self.total += new.len();
        if self.stopped {
            // The user pressed Stop while this folder was still being walked.
            for idx in new {
                list.set_state(idx, EntryState::Stopped);
            }
            return;
        }
        self.waiting.extend(new);
        self.start_next(list, depth);
    }

    /// Apply one message. Returns true when the list changed.
    pub fn apply(&mut self, msg: Msg, list: &mut List, depth: Depth) -> bool {
        match msg {
            Msg::Found(epoch, files) => {
                let ok = epoch == self.epoch;
                let before = list.len();
                self.found(ok, files, list, depth);
                list.len() != before
            }
            Msg::Event(run, ev) => self.on_event(run, ev, list, depth),
            Msg::Deep(epoch, idx, res) => {
                self.deep_busy.retain(|i| *i != idx);
                if epoch != self.epoch {
                    return false;
                }
                if let Ok(report) = res {
                    list.set_state(idx, EntryState::Done(Arc::new(report)));
                    list.mark_deep(idx);
                }
                true
            }
        }
    }

    fn on_event(&mut self, run_id: u64, ev: ScanEvent, list: &mut List, depth: Depth) -> bool {
        let Some(run) = self.run.as_ref().filter(|r| r.id == run_id) else {
            return false;
        };
        match ev {
            ScanEvent::Started(i) => {
                if let Some(&idx) = run.map.get(i) {
                    list.set_state(idx, EntryState::Scanning);
                }
            }
            ScanEvent::Done(i, res) => {
                if let Some(&idx) = run.map.get(i) {
                    let state = match res {
                        Ok(r) => EntryState::Done(Arc::new(*r)),
                        Err(e) => EntryState::Failed(e),
                    };
                    list.set_state(idx, state);
                    self.done += 1;
                }
            }
            ScanEvent::Finished { cancelled } => {
                let map = std::mem::take(&mut self.run)
                    .map(|r| r.map)
                    .unwrap_or_default();
                if cancelled {
                    Self::mark_stopped(list, &map);
                }
                // Files added after Stop wait here and go out as the next run.
                self.start_next(list, depth);
            }
        }
        true
    }

    /// Entries that were never reached become "stopped".
    fn mark_stopped(list: &mut List, ids: &[usize]) {
        for &idx in ids {
            let open = list
                .entry(idx)
                .is_some_and(|e| matches!(e.state, EntryState::Queued | EntryState::Scanning));
            if open {
                list.set_state(idx, EntryState::Stopped);
            }
        }
    }

    /// Start a run over whatever is waiting, if no run is going.
    fn start_next(&mut self, list: &List, depth: Depth) {
        if self.run.is_some() || self.waiting.is_empty() {
            return;
        }
        let map = std::mem::take(&mut self.waiting);
        let files: Vec<PathBuf> = map
            .iter()
            .filter_map(|i| list.path(*i).map(PathBuf::from))
            .collect();
        self.next_run += 1;
        let id = self.next_run;
        let cancel = Arc::new(AtomicBool::new(false));
        let tx = self.tx.clone();
        assay_media::scan(files, depth, Arc::clone(&cancel), move |ev| {
            tx.send(Msg::Event(id, ev)).ok();
        });
        self.run = Some(Run { id, cancel, map });
    }

    /// Stop scanning. Files not yet reached become "stopped" when the workers report back.
    pub fn stop(&mut self, list: &mut List) {
        self.stopped = true;
        if let Some(run) = &self.run {
            run.cancel.store(true, Ordering::Relaxed);
        }
        let waiting = std::mem::take(&mut self.waiting);
        Self::mark_stopped(list, &waiting);
    }

    /// Queue the files Stop left unscanned and start again.
    pub fn resume(&mut self, list: &mut List, depth: Depth) {
        let idx = list.stopped_indices();
        if idx.is_empty() {
            return;
        }
        if !self.busy() {
            self.done = 0;
            self.total = 0;
        }
        self.stopped = false;
        self.total += idx.len();
        for &i in &idx {
            list.set_state(i, EntryState::Queued);
        }
        self.waiting.extend(idx);
        self.start_next(list, depth);
    }

    /// Forget everything: cancel workers and make their late messages stale.
    pub fn reset(&mut self) {
        if let Some(run) = self.run.take() {
            run.cancel.store(true, Ordering::Relaxed);
        }
        self.epoch += 1;
        self.walking = 0;
        self.waiting.clear();
        self.deep_busy.clear();
        self.total = 0;
        self.done = 0;
        self.stopped = false;
    }

    /// Check one file again with the deep scan.
    pub fn check_deep(&mut self, idx: usize, path: PathBuf) {
        if self.deep_busy.contains(&idx) {
            return;
        }
        self.deep_busy.push(idx);
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        let spawned = std::thread::Builder::new()
            .name("assay-deep".into())
            .spawn(move || {
                let res = assay_media::check_file(&path, Depth::Deep);
                tx.send(Msg::Deep(epoch, idx, res)).ok();
            });
        if spawned.is_err() {
            self.deep_busy.retain(|i| *i != idx);
        }
    }
}
