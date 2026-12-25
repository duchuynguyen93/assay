//! Bridge between the worker threads and the UI. Workers (folder walkers, the scan pool, deep
//! checks) only send [`Msg`] into a channel; the UI drains it in batches and applies it through
//! [`Scanner`] methods, so the UI thread never waits on them and never gets one wake-up per file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use assay_core::{DETECTOR_VERSION, Depth, Report};
use assay_media::{MediaError, ScanEvent};
use assay_store::{Checked, FileStamp, Loaded, Store};

use crate::model::{EntryState, Found, List};

/// The stat pass after loading reports at least this often.
const STAT_BATCH: Duration = Duration::from_millis(200);
/// Missing files are looked for again at most this often when the window comes to the front.
const MISSING_RECHECK: Duration = Duration::from_secs(30);

/// A message from a worker thread. `epoch` ties it to one "list generation": clearing the list
/// bumps it, and anything older is dropped.
pub enum Msg {
    /// A folder walk finished with these files.
    Found(u64, Vec<Found>),
    /// Progress of scan run `run`.
    Event(u64, ScanEvent),
    /// A deep check of one entry finished.
    Deep(u64, usize, Option<FileStamp>, Result<Report, MediaError>),
    /// The saved list.
    Loaded(u64, Vec<Loaded>),
    /// Stats of loaded rows: entry index and stamp, `None` for a file that is not there.
    Stats(u64, Vec<(usize, Option<FileStamp>)>),
    /// The stat pass is over.
    StatsDone(u64),
}

struct Run {
    id: u64,
    /// What this run computes, whatever the setting says by now.
    depth: Depth,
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
    /// Where results and the list are kept; `None` while nothing is remembered.
    pub memory: Option<Store>,
    loading: bool,
    /// Paths added while the saved list was still loading.
    held: Vec<PathBuf>,
    statting: bool,
    last_recheck: Option<Instant>,
    /// Files of the current burst that needed no scan.
    pub remembered: usize,
    /// Files that changed, went or came back, for the app to drop what it drew from them.
    pub replaced: Vec<PathBuf>,
    /// A deep check that failed (file name and why), for the app to show.
    pub deep_error: Option<(String, MediaError)>,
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
            memory: None,
            loading: false,
            held: Vec::new(),
            statting: false,
            last_recheck: None,
            remembered: 0,
            replaced: Vec::new(),
            deep_error: None,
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
        self.busy() || !self.deep_busy.is_empty() || self.loading || self.statting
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

    /// Load the saved list on a background thread, then stat its files there.
    pub fn load_saved(&mut self) {
        let Some(memory) = self.memory.clone() else {
            return;
        };
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        let spawned = std::thread::Builder::new()
            .name("assay-load".into())
            .spawn(move || {
                let rows = memory.load();
                memory.prune();
                let paths: Vec<(usize, PathBuf)> = rows
                    .iter()
                    .map(|r| r.row.path.clone())
                    .enumerate()
                    .collect();
                // The receiver is gone only when the app is closing.
                tx.send(Msg::Loaded(epoch, rows)).ok();
                stat_pass(&paths, epoch, &tx);
            });
        self.loading = spawned.is_ok();
        self.statting = spawned.is_ok();
    }

    /// Stat the missing rows again, off the UI thread. Returns whether a pass started.
    pub fn recheck_missing(&mut self, list: &List) -> bool {
        if self.statting
            || self
                .last_recheck
                .is_some_and(|t| t.elapsed() < MISSING_RECHECK)
        {
            return false;
        }
        let rows = list.missing();
        if rows.is_empty() {
            return false;
        }
        self.last_recheck = Some(Instant::now());
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        let spawned = std::thread::Builder::new()
            .name("assay-stat".into())
            .spawn(move || stat_pass(&rows, epoch, &tx));
        self.statting = spawned.is_ok();
        self.statting
    }

    /// Walk folders off the UI thread; the files arrive as [`Msg::Found`].
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.loading {
            // They go after the saved rows.
            self.held.extend(paths);
            return;
        }
        if !self.busy() {
            self.total = 0;
            self.done = 0;
            self.remembered = 0;
        }
        self.stopped = false;
        self.walking += 1;
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        let memory = self.memory.clone();
        let spawned = std::thread::Builder::new()
            .name("assay-walk".into())
            .spawn(move || {
                let files = assay_media::collect(&paths);
                let mut cached = memory.map_or_else(Vec::new, |m| m.lookup(files.clone()));
                cached.resize(files.len(), None);
                let found = files
                    .into_iter()
                    .zip(cached)
                    .map(|(path, cached)| Found {
                        stamp: FileStamp::of(&path).ok(),
                        path,
                        cached,
                    })
                    .collect();
                // The receiver is gone only when the app is closing.
                tx.send(Msg::Found(epoch, found)).ok();
            });
        if spawned.is_err() {
            self.walking -= 1;
        }
    }

    /// A walk finished: queue what needs a scan. `epoch_ok` is false for a walk started before
    /// Clear.
    fn found(&mut self, epoch_ok: bool, files: Vec<Found>, list: &mut List, depth: Depth) -> bool {
        self.walking = self.walking.saturating_sub(1);
        if !epoch_ok {
            return false;
        }
        // Listed rows count only in a burst of their own, or they would count twice.
        let first = self.run.is_none() && self.total == 0;
        let merge = list.merge(files, depth);
        let known = merge.from_cache + if first { merge.kept } else { 0 };
        self.total += merge.scan.len() + known;
        self.done += known;
        self.remembered += known;
        let changed = merge.added || known > 0 || !merge.scan.is_empty();
        self.replaced.extend(merge.replaced);
        if merge.added {
            self.save_list(list);
        }
        if self.stopped {
            // The user pressed Stop while this folder was still being walked.
            Self::mark_stopped(list, &merge.scan);
            return changed;
        }
        for &idx in &merge.scan {
            list.queue(idx);
        }
        self.waiting.extend(merge.scan);
        self.start_next(list, depth);
        changed
    }

    fn save_list(&self, list: &List) {
        if let Some(memory) = &self.memory {
            memory.set_list(list.saved_rows());
        }
    }

    /// A check finished: show it and remember it.
    fn finish(
        &self,
        list: &mut List,
        idx: usize,
        stamp: Option<FileStamp>,
        depth: Depth,
        result: Result<Report, MediaError>,
    ) {
        let Some(path) = list.path(idx).map(PathBuf::from) else {
            return;
        };
        // A quick scan that finishes after a deep check of the same file says less.
        if list.deep_outranks(idx, depth, stamp) {
            return;
        }
        match result {
            Ok(report) => {
                let report = Arc::new(report);
                let checked = stamp.map(|stamp| Checked {
                    stamp,
                    detector: DETECTOR_VERSION,
                    depth,
                });
                list.set_result(idx, Arc::clone(&report), checked);
                if let Some(memory) = &self.memory {
                    if let Some(checked) = checked {
                        memory.put(path.clone(), checked, report, false);
                    }
                    memory.set_error(path, None);
                }
            }
            Err(e) => {
                list.set_state(idx, EntryState::Failed(e.clone()));
                if let Some(memory) = &self.memory {
                    memory.set_error(path, Some(e));
                }
            }
        }
    }

    /// Apply one message. Returns true when the list changed.
    pub fn apply(&mut self, msg: Msg, list: &mut List, depth: Depth) -> bool {
        match msg {
            Msg::Found(epoch, files) => {
                let ok = epoch == self.epoch;
                self.found(ok, files, list, depth)
            }
            Msg::Event(run, ev) => self.on_event(run, ev, list, depth),
            Msg::Deep(epoch, idx, stamp, res) => {
                self.deep_busy.retain(|i| *i != idx);
                if epoch != self.epoch {
                    return false;
                }
                match res {
                    Ok(report) => {
                        self.finish(list, idx, stamp, Depth::Deep, Ok(report));
                        list.mark_deep(idx);
                        if let (Some(memory), Some(e)) = (&self.memory, list.entry(idx))
                            && let (Some(checked), Some(report)) = (e.checked, e.report())
                        {
                            memory.put(e.path.clone(), checked, Arc::clone(report), true);
                        }
                    }
                    // The row keeps the result it has; the failure is only told to the user.
                    Err(e) => {
                        self.deep_error = list.entry(idx).map(|row| (row.name.clone(), e));
                    }
                }
                true
            }
            Msg::Loaded(epoch, rows) => {
                if epoch != self.epoch {
                    return false;
                }
                self.loading = false;
                list.load(rows);
                let held = std::mem::take(&mut self.held);
                self.add_paths(held);
                true
            }
            Msg::Stats(epoch, stats) => {
                if epoch != self.epoch {
                    return false;
                }
                for (idx, stamp) in stats {
                    if list.set_stamp(idx, stamp) {
                        self.replaced.extend(list.path(idx).map(PathBuf::from));
                    }
                }
                true
            }
            Msg::StatsDone(epoch) => {
                if epoch == self.epoch {
                    self.statting = false;
                }
                false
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
                    list.start_scan(idx);
                }
            }
            ScanEvent::Done(i, stamp, res) => {
                if let Some(&idx) = run.map.get(i) {
                    let ran = run.depth;
                    self.finish(list, idx, stamp, ran, res.map(|r| *r));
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
        // Rows removed while waiting drop out here, so both lists stay in step.
        let (map, files): (Vec<usize>, Vec<PathBuf>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .filter_map(|i| Some((i, list.path(i)?.to_path_buf())))
            .unzip();
        if map.is_empty() {
            return;
        }
        self.next_run += 1;
        let id = self.next_run;
        let cancel = Arc::new(AtomicBool::new(false));
        let tx = self.tx.clone();
        assay_media::scan(files, depth, Arc::clone(&cancel), move |ev| {
            tx.send(Msg::Event(id, ev)).ok();
        });
        self.run = Some(Run {
            id,
            depth,
            cancel,
            map,
        });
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
        self.queue_again(idx, list, depth);
    }

    /// "Check N files again": the rows whose file or detector changed.
    pub fn check_again(&mut self, list: &mut List, depth: Depth) {
        let idx = list.changed_indices();
        for &i in &idx {
            self.replaced.extend(list.path(i).map(PathBuf::from));
        }
        if !idx.is_empty() {
            self.queue_again(idx, list, depth);
        }
    }

    fn queue_again(&mut self, idx: Vec<usize>, list: &mut List, depth: Depth) {
        if !self.busy() {
            self.done = 0;
            self.total = 0;
            self.remembered = 0;
        }
        self.stopped = false;
        self.total += idx.len();
        for &i in &idx {
            list.queue(i);
        }
        self.waiting.extend(idx);
        self.start_next(list, depth);
    }

    /// Take one row out of the list; the file is not touched.
    pub fn remove(&mut self, idx: usize, list: &mut List) {
        if let Some(at) = self.waiting.iter().position(|i| *i == idx) {
            self.waiting.remove(at);
            self.total = self.total.saturating_sub(1);
        }
        list.remove(idx);
        self.save_list(list);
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
        self.loading = false;
        self.statting = false;
        self.held.clear();
        self.remembered = 0;
        self.replaced.clear();
        self.deep_error = None;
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
                let stamp = FileStamp::of(&path).ok();
                let res = assay_media::check_file(&path, Depth::Deep);
                tx.send(Msg::Deep(epoch, idx, stamp, res)).ok();
            });
        if spawned.is_err() {
            self.deep_busy.retain(|i| *i != idx);
        }
    }
}

/// Stat the files of these rows, in order. A slow drive holds up only this thread. An error other
/// than "not found" says nothing about the file, so the row is left as it is.
fn stat_pass(rows: &[(usize, PathBuf)], epoch: u64, tx: &Sender<Msg>) {
    let mut batch = Vec::new();
    let mut since = Instant::now();
    for &(idx, ref path) in rows {
        match FileStamp::of(path) {
            Ok(stamp) => batch.push((idx, Some(stamp))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => batch.push((idx, None)),
            Err(_) => {}
        }
        if since.elapsed() >= STAT_BATCH {
            tx.send(Msg::Stats(epoch, std::mem::take(&mut batch))).ok();
            since = Instant::now();
        }
    }
    tx.send(Msg::Stats(epoch, batch)).ok();
    tx.send(Msg::StatsDone(epoch)).ok();
}
