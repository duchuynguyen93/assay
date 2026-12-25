//! The file list: entries, the filtered and sorted index list, and the counts. Pure data, no GPUI,
//! so it is unit-tested. The index list is rebuilt by [`List::rebuild`] when something changes,
//! never in `render`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use assay_core::{DETECTOR_VERSION, Depth, Report, Verdict};
use assay_media::MediaError;
use assay_store::{Cached, Checked, FileStamp, ListRow, Loaded, usable};

#[derive(Clone, Debug)]
pub enum EntryState {
    Queued,
    Scanning,
    Done(Arc<Report>),
    Failed(MediaError),
    /// The scan was stopped before this file was reached.
    Stopped,
}

/// How the file on disk compares with what the row shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Freshness {
    #[default]
    Current,
    /// The file or the detector changed since the result; the old result stays visible.
    Changed,
    /// The file is not there.
    Missing,
}

/// A file found by a folder walk, with what is remembered about it.
pub struct Found {
    pub path: PathBuf,
    pub stamp: Option<FileStamp>,
    pub cached: Option<Cached>,
}

/// What [`List::merge`] did and what is left to do.
#[derive(Debug, Default, PartialEq)]
pub struct Merge {
    /// Rows to scan: the new ones, then the listed ones whose result no longer holds.
    pub scan: Vec<usize>,
    /// Rows that took a remembered result.
    pub from_cache: usize,
    /// Listed rows whose result still holds.
    pub kept: usize,
    /// Rows were appended.
    pub added: bool,
    /// Listed files that changed or came back: what was drawn from them is out of date.
    pub replaced: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub dir: String,
    name_lc: String,
    pub state: EntryState,
    /// Checked again with the deep scan from the detail pane.
    pub deep: bool,
    /// What the result in `state` was computed from.
    pub checked: Option<Checked>,
    pub freshness: Freshness,
    /// Taken out of the list. The slot stays so that indices held by workers stay valid.
    removed: bool,
}

impl Entry {
    fn new(path: PathBuf) -> Self {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let dir = path
            .parent()
            .map_or_else(String::new, |p| p.display().to_string());
        Self {
            name_lc: name.to_lowercase(),
            name,
            dir,
            path,
            state: EntryState::Queued,
            deep: false,
            checked: None,
            freshness: Freshness::Current,
            removed: false,
        }
    }

    pub fn report(&self) -> Option<&Arc<Report>> {
        match &self.state {
            EntryState::Done(r) => Some(r),
            _ => None,
        }
    }

    /// True once the scan has nothing more to do with this entry.
    pub fn settled(&self) -> bool {
        !matches!(self.state, EntryState::Queued | EntryState::Scanning)
    }

    fn take_cached(&mut self, cached: Cached) {
        self.state = EntryState::Done(Arc::new(cached.report));
        self.checked = Some(cached.checked);
        self.deep = cached.marked;
        self.freshness = Freshness::Current;
    }

    /// The result shown was computed from the file as `stamp` describes it, by this detector.
    fn holds(&self, stamp: FileStamp) -> bool {
        self.checked
            .is_some_and(|c| c.stamp == stamp && c.detector == DETECTOR_VERSION)
    }
}

/// Filter chips, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Fake,
    Upscaled,
    Suspect,
    Clean,
    Lossy,
    /// Errors, unreadable, unscanned and "unknown" verdicts.
    Unknown,
}

impl Filter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Fake,
        Self::Upscaled,
        Self::Suspect,
        Self::Clean,
        Self::Lossy,
        Self::Unknown,
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    fn matches(self, state: &EntryState) -> bool {
        match (self, state) {
            (Self::All, _) => true,
            (Self::Fake, EntryState::Done(r)) => r.verdict == Verdict::Fake,
            (Self::Upscaled, EntryState::Done(r)) => r.verdict == Verdict::Upscaled,
            (Self::Suspect, EntryState::Done(r)) => r.verdict == Verdict::Suspect,
            (Self::Clean, EntryState::Done(r)) => r.verdict == Verdict::Clean,
            (Self::Lossy, EntryState::Done(r)) => r.verdict == Verdict::Lossy,
            (Self::Unknown, EntryState::Done(r)) => r.verdict == Verdict::Unknown,
            (Self::Unknown, EntryState::Failed(_) | EntryState::Stopped) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Order,
    Worst,
}

/// Lower is worse, so it sorts first under "worst first".
fn severity(state: &EntryState) -> u8 {
    match state {
        EntryState::Done(r) => match r.verdict {
            Verdict::Fake => 0,
            Verdict::Upscaled => 1,
            Verdict::Suspect => 2,
            Verdict::Unknown => 4,
            Verdict::Lossy => 6,
            Verdict::Clean => 7,
        },
        EntryState::Failed(_) => 3,
        EntryState::Stopped | EntryState::Queued | EntryState::Scanning => 5,
    }
}

#[derive(Default)]
pub struct List {
    entries: Vec<Entry>,
    /// Listed paths and their entry index.
    seen: HashMap<PathBuf, usize>,
    /// Entries marked [`Freshness::Changed`].
    changed: usize,
    /// Entry indices shown, in display order.
    view: Vec<u32>,
    counts: [usize; 7],
    stopped: usize,
    filter: Option<Filter>,
    sort: Sort,
    /// Lower-cased name query.
    query: String,
}

impl List {
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    pub fn entry(&self, idx: usize) -> Option<&Entry> {
        self.entries.get(idx).filter(|e| !e.removed)
    }

    fn live(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.removed)
    }

    pub fn filter(&self) -> Filter {
        self.filter.unwrap_or(Filter::All)
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    pub fn count(&self, f: Filter) -> usize {
        self.counts[f.index()]
    }

    /// Entries left unscanned by Stop.
    pub fn stopped(&self) -> usize {
        self.stopped
    }

    /// Indices of entries left unscanned by Stop.
    pub fn stopped_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.removed && matches!(e.state, EntryState::Stopped))
            .map(|(i, _)| i)
            .collect()
    }

    /// Entries shown after filtering.
    pub fn view_len(&self) -> usize {
        self.view.len()
    }

    /// Entry index at a position of the shown list.
    pub fn at(&self, pos: usize) -> Option<usize> {
        self.view.get(pos).map(|i| *i as usize)
    }

    /// Position of an entry in the shown list.
    pub fn pos_of(&self, idx: usize) -> Option<usize> {
        self.view.iter().position(|i| *i as usize == idx)
    }

    /// Add paths not seen before; returns the new entry indices. Call `rebuild` afterwards.
    pub fn add(&mut self, paths: Vec<PathBuf>) -> Vec<usize> {
        let mut added = Vec::new();
        for p in paths {
            if !self.seen.contains_key(&p) {
                added.push(self.push(Entry::new(p)));
            }
        }
        added
    }

    fn push(&mut self, entry: Entry) -> usize {
        let idx = self.entries.len();
        self.seen.insert(entry.path.clone(), idx);
        self.entries.push(entry);
        idx
    }

    /// Fill an empty list with the saved one. Rows without a result were not finished.
    pub fn load(&mut self, rows: Vec<Loaded>) {
        for Loaded { row, cached } in rows {
            if self.seen.contains_key(&row.path) {
                continue;
            }
            let mut entry = Entry::new(row.path);
            match (row.error, cached) {
                (Some(e), _) => entry.state = EntryState::Failed(e),
                (None, Some(c)) => entry.take_cached(c),
                (None, None) => entry.state = EntryState::Stopped,
            }
            self.push(entry);
        }
    }

    /// Record what a stat of the file found (`None`: it is not there). True when the row became
    /// missing or stopped being so.
    pub fn set_stamp(&mut self, idx: usize, stamp: Option<FileStamp>) -> bool {
        let Some(e) = self.entries.get_mut(idx) else {
            return false;
        };
        if !e.settled() {
            return false;
        }
        let was_missing = e.freshness == Freshness::Missing;
        e.freshness = match stamp {
            None => Freshness::Missing,
            Some(s) if e.report().is_some() && !e.holds(s) => Freshness::Changed,
            Some(_) => Freshness::Current,
        };
        was_missing != (e.freshness == Freshness::Missing)
    }

    /// Rows whose file was not there when last looked at.
    pub fn missing(&self) -> Vec<(usize, PathBuf)> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.removed && e.freshness == Freshness::Missing)
            .map(|(i, e)| (i, e.path.clone()))
            .collect()
    }

    /// Take in the files of a walk. New rows are appended; listed ones are not duplicated, but a
    /// failed one, or one whose file is no longer the one checked, is to be scanned again.
    pub fn merge(&mut self, found: Vec<Found>, depth: Depth) -> Merge {
        let mut out = Merge::default();
        for f in found {
            let cached = match (f.stamp, f.cached) {
                (Some(s), Some(c)) if usable(&c.checked, s, DETECTOR_VERSION, depth) => Some(c),
                _ => None,
            };
            let Some(&idx) = self.seen.get(&f.path) else {
                let mut entry = Entry::new(f.path);
                let hit = cached.is_some();
                if let Some(c) = cached {
                    entry.take_cached(c);
                }
                let idx = self.push(entry);
                out.added = true;
                if hit {
                    out.from_cache += 1;
                } else {
                    out.scan.push(idx);
                }
                continue;
            };
            let e = &mut self.entries[idx];
            match e.state {
                EntryState::Queued | EntryState::Scanning => {}
                EntryState::Stopped => {
                    if e.freshness == Freshness::Missing {
                        out.replaced.push(f.path);
                    }
                    e.freshness = Freshness::Current;
                }
                EntryState::Failed(_) => {
                    if e.freshness == Freshness::Missing {
                        out.replaced.push(f.path);
                    }
                    out.scan.push(idx);
                }
                EntryState::Done(_) if f.stamp.is_some_and(|s| e.holds(s)) => {
                    // Back again unchanged (a drive plugged in again) is simply current.
                    if e.freshness == Freshness::Missing {
                        out.replaced.push(f.path);
                    }
                    e.freshness = Freshness::Current;
                    out.kept += 1;
                }
                EntryState::Done(_) => {
                    out.replaced.push(f.path);
                    match cached {
                        Some(c) => {
                            e.take_cached(c);
                            out.from_cache += 1;
                        }
                        None => out.scan.push(idx),
                    }
                }
            }
        }
        out
    }

    /// Put a row in line for a scan; its old result goes.
    pub fn queue(&mut self, idx: usize) {
        if let Some(e) = self.entries.get_mut(idx) {
            e.state = EntryState::Queued;
            e.checked = None;
            e.deep = false;
            e.freshness = Freshness::Current;
        }
    }

    /// The row holds a deep result of the file as `stamp` describes it, so a quick result of the
    /// same file must not replace it.
    pub fn deep_outranks(&self, idx: usize, depth: Depth, stamp: Option<FileStamp>) -> bool {
        depth == Depth::Quick
            && self.entry(idx).is_some_and(|e| {
                e.report().is_some()
                    && e.checked.is_some_and(|c| c.depth == Depth::Deep)
                    && stamp.is_some_and(|s| e.holds(s))
            })
    }

    /// A worker picked the row up. A result that arrived while it was waiting stays visible.
    pub fn start_scan(&mut self, idx: usize) {
        if let Some(e) = self.entries.get_mut(idx)
            && matches!(e.state, EntryState::Queued)
        {
            e.state = EntryState::Scanning;
        }
    }

    /// Store the result of a check.
    pub fn set_result(&mut self, idx: usize, report: Arc<Report>, checked: Option<Checked>) {
        if let Some(e) = self.entries.get_mut(idx) {
            e.state = EntryState::Done(report);
            e.checked = checked;
            e.deep = false;
            e.freshness = Freshness::Current;
        }
    }

    /// Take one row out of the list. The file is not touched. Call `rebuild` afterwards.
    pub fn remove(&mut self, idx: usize) {
        if let Some(e) = self.entries.get_mut(idx)
            && !e.removed
        {
            e.removed = true;
            self.seen.remove(&e.path);
        }
    }

    /// Entries marked "changed, check again".
    pub fn changed(&self) -> usize {
        self.changed
    }

    pub fn changed_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.removed && e.settled() && e.freshness == Freshness::Changed)
            .map(|(i, _)| i)
            .collect()
    }

    /// The list as it is saved, in order.
    pub fn saved_rows(&self) -> Vec<ListRow> {
        self.live()
            .map(|e| ListRow {
                path: e.path.clone(),
                error: match &e.state {
                    EntryState::Failed(err) => Some(err.clone()),
                    _ => None,
                },
            })
            .collect()
    }

    /// Every result with what it was computed from: (path, checked, report, deep mark).
    pub fn results(&self) -> impl Iterator<Item = (PathBuf, Checked, Arc<Report>, bool)> + '_ {
        self.live().filter_map(|e| {
            let report = Arc::clone(e.report()?);
            Some((e.path.clone(), e.checked?, report, e.deep))
        })
    }

    pub fn set_state(&mut self, idx: usize, state: EntryState) {
        if let Some(e) = self.entries.get_mut(idx) {
            e.state = state;
        }
    }

    pub fn mark_deep(&mut self, idx: usize) {
        if let Some(e) = self.entries.get_mut(idx) {
            e.deep = true;
        }
    }

    pub fn path(&self, idx: usize) -> Option<&Path> {
        self.entry(idx).map(|e| e.path.as_path())
    }

    pub fn set_filter(&mut self, f: Filter) {
        self.filter = Some(f);
        self.rebuild();
    }

    pub fn set_sort(&mut self, s: Sort) {
        self.sort = s;
        self.rebuild();
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.trim().to_lowercase();
        self.rebuild();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.seen.clear();
        self.rebuild();
    }

    /// Reports of every finished entry, in list order (for CSV export).
    pub fn finished(&self) -> Vec<(PathBuf, Result<Report, MediaError>)> {
        self.live()
            .filter_map(|e| match &e.state {
                EntryState::Done(r) => Some((e.path.clone(), Ok(Report::clone(r)))),
                EntryState::Failed(err) => Some((e.path.clone(), Err(err.clone()))),
                _ => None,
            })
            .collect()
    }

    /// True when at least one file has a result.
    pub fn has_results(&self) -> bool {
        self.live().any(Entry::settled)
    }

    /// Recompute counts and the shown index list.
    pub fn rebuild(&mut self) {
        self.counts = [0; 7];
        self.stopped = 0;
        self.changed = 0;
        self.view.clear();
        let filter = self.filter();
        for (i, e) in self.entries.iter().enumerate() {
            if e.removed {
                continue;
            }
            if e.settled() && e.freshness == Freshness::Changed {
                self.changed += 1;
            }
            if matches!(e.state, EntryState::Stopped) {
                self.stopped += 1;
            }
            for f in Filter::ALL {
                if f.matches(&e.state) {
                    self.counts[f.index()] += 1;
                }
            }
            if filter.matches(&e.state)
                && (self.query.is_empty() || e.name_lc.contains(&self.query))
            {
                self.view.push(i as u32);
            }
        }
        if self.sort == Sort::Worst {
            let entries = &self.entries;
            self.view
                .sort_by_key(|i| severity(&entries[*i as usize].state));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assay_core::AudioInfo;

    fn report(v: Verdict) -> Arc<Report> {
        Arc::new(Report {
            info: AudioInfo {
                codec: "FLAC".into(),
                lossless: true,
                sample_rate: 44100,
                channels: 2,
                bits: Some(16),
                frames: None,
            },
            verdict: v,
            grid: None,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            spectrum: Vec::new(),
        })
    }

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n)
            .map(|i| PathBuf::from(format!("/m/Track {i}.flac")))
            .collect()
    }

    #[test]
    fn same_path_twice_is_ignored() {
        let mut l = List::default();
        assert_eq!(l.add(paths(3)).len(), 3);
        assert!(l.add(paths(3)).is_empty());
        assert_eq!(l.len(), 3);
    }

    fn stamp(size: u64) -> FileStamp {
        FileStamp { size, mtime_ns: 7 }
    }

    fn cached(size: u64, depth: Depth, detector: u32) -> Cached {
        Cached {
            checked: Checked {
                stamp: stamp(size),
                detector,
                depth,
            },
            report: Report::clone(&report(Verdict::Clean)),
            marked: false,
        }
    }

    fn saved(path: &Path, error: Option<MediaError>, cached: Option<Cached>) -> Loaded {
        Loaded {
            row: ListRow {
                path: path.into(),
                error,
            },
            cached,
        }
    }

    fn found(path: &Path, size: u64, cached: Option<Cached>) -> Found {
        Found {
            path: path.into(),
            stamp: Some(stamp(size)),
            cached,
        }
    }

    /// Load the saved list, run the stat pass, then add the same folder again.
    #[test]
    fn load_stat_pass_and_adding_again() {
        let p = paths(9);
        let v = DETECTOR_VERSION;
        let quick = |size| Some(cached(size, Depth::Quick, v));
        let mut l = List::default();
        l.load(vec![
            saved(&p[0], None, quick(10)),
            saved(&p[1], None, quick(10)),
            saved(&p[2], None, Some(cached(10, Depth::Quick, v - 1))),
            saved(&p[3], None, quick(10)),
            saved(&p[4], Some(MediaError::Unsupported), None),
            saved(&p[5], None, None),
            saved(&p[6], None, quick(10)),
        ]);
        assert!(matches!(l.entry(4).unwrap().state, EntryState::Failed(_)));
        assert!(matches!(l.entry(5).unwrap().state, EntryState::Stopped));
        // 0 same, 1 changed, 2 old detector, 3 gone, 6 gone (and back later).
        for (i, s) in [(0, 10), (1, 11), (2, 10), (4, 10), (5, 10)] {
            l.set_stamp(i, Some(stamp(s)));
        }
        l.set_stamp(3, None);
        l.set_stamp(6, None);
        l.rebuild();
        assert_eq!(l.changed_indices(), [1, 2]);
        assert_eq!(l.changed(), 2);
        assert_eq!(l.entry(3).unwrap().freshness, Freshness::Missing);
        assert!(
            l.entry(3).unwrap().report().is_some(),
            "result stays visible"
        );
        assert_eq!(l.stopped(), 1);

        let m = l.merge(
            vec![
                found(&p[0], 10, quick(10)),
                found(&p[1], 11, quick(10)),
                found(&p[2], 10, Some(cached(10, Depth::Quick, v - 1))),
                found(&p[4], 10, quick(10)),
                found(&p[5], 10, None),
                found(&p[6], 10, quick(10)),
                found(&p[7], 10, quick(10)),
                found(&p[8], 10, None),
            ],
            Depth::Quick,
        );
        // 6 was missing and is back unchanged: kept, not scanned.
        assert_eq!(m.scan, [1, 2, 4, 8]);
        assert_eq!((m.from_cache, m.kept, m.added), (1, 2, true));
        assert_eq!(m.replaced, [p[1].clone(), p[2].clone(), p[6].clone()]);
        assert_eq!(l.len(), 9, "no row twice");
        assert_eq!(l.entry(6).unwrap().freshness, Freshness::Current);
    }

    #[test]
    fn missing_rows_come_back_current_or_changed_by_their_stamp() {
        let p = paths(2);
        let quick = Some(cached(10, Depth::Quick, DETECTOR_VERSION));
        let mut l = List::default();
        l.load(vec![
            saved(&p[0], None, quick.clone()),
            saved(&p[1], None, quick.clone()),
        ]);
        assert!(l.set_stamp(0, None));
        assert!(l.set_stamp(1, None));
        assert_eq!(l.missing(), [(0, p[0].clone()), (1, p[1].clone())]);
        assert!(!l.set_stamp(0, None), "still missing");
        assert!(l.set_stamp(0, Some(stamp(10))));
        assert!(l.set_stamp(1, Some(stamp(11))));
        assert!(l.missing().is_empty());
        assert_eq!(l.entry(0).unwrap().freshness, Freshness::Current);
        assert_eq!(l.entry(1).unwrap().freshness, Freshness::Changed);
        // Adding the folder again when it is back with another size scans it.
        assert!(l.set_stamp(0, None));
        let m = l.merge(vec![found(&p[0], 12, quick)], Depth::Quick);
        assert_eq!(m.scan, [0]);
    }

    #[test]
    fn deep_takes_only_deep_results_and_does_not_invalidate_rows() {
        let p = paths(3);
        let v = DETECTOR_VERSION;
        let mut l = List::default();
        l.load(vec![saved(&p[0], None, Some(cached(1, Depth::Quick, v)))]);
        let m = l.merge(
            vec![
                found(&p[0], 1, Some(cached(1, Depth::Quick, v))),
                found(&p[1], 1, Some(cached(1, Depth::Quick, v))),
                found(&p[2], 1, Some(cached(1, Depth::Deep, v))),
            ],
            Depth::Deep,
        );
        assert_eq!((m.kept, m.from_cache), (1, 1));
        assert_eq!(m.scan, [1]);
    }

    #[test]
    fn quick_result_does_not_replace_a_deep_one_of_the_same_file() {
        let mut l = List::default();
        l.add(paths(1));
        l.queue(0);
        assert!(!l.deep_outranks(0, Depth::Quick, Some(stamp(10))));
        // The deep check lands while the row still waits for its quick scan.
        l.set_result(
            0,
            report(Verdict::Fake),
            Some(Checked {
                stamp: stamp(10),
                detector: DETECTOR_VERSION,
                depth: Depth::Deep,
            }),
        );
        l.start_scan(0);
        assert!(l.entry(0).unwrap().report().is_some(), "result stays");
        assert!(l.deep_outranks(0, Depth::Quick, Some(stamp(10))));
        assert!(!l.deep_outranks(0, Depth::Deep, Some(stamp(10))));
        assert!(
            !l.deep_outranks(0, Depth::Quick, Some(stamp(11))),
            "file changed"
        );
        assert!(!l.deep_outranks(0, Depth::Quick, None));
        l.queue(0);
        assert!(!l.deep_outranks(0, Depth::Quick, Some(stamp(10))));
        l.start_scan(0);
        assert!(matches!(l.entry(0).unwrap().state, EntryState::Scanning));
    }

    #[test]
    fn removed_rows_are_gone_everywhere_and_indices_stay() {
        let mut l = List::default();
        l.add(paths(3));
        for i in 0..3 {
            l.set_state(i, EntryState::Done(report(Verdict::Clean)));
        }
        l.remove(1);
        l.rebuild();
        assert_eq!((l.len(), l.view_len(), l.count(Filter::Clean)), (2, 2, 2));
        assert!(l.entry(1).is_none());
        assert_eq!(l.path(2), Some(paths(3)[2].as_path()));
        assert_eq!(l.finished().len(), 2);
        let saved: Vec<_> = l.saved_rows().into_iter().map(|r| r.path).collect();
        assert_eq!(saved, [paths(3)[0].clone(), paths(3)[2].clone()]);
        // Added again it is a new row.
        assert_eq!(l.add(paths(3)), [3]);
        l.remove(0);
        l.remove(2);
        l.remove(3);
        assert!(l.is_empty());
    }

    #[test]
    fn filter_sort_and_counts() {
        let mut l = List::default();
        l.add(paths(5));
        l.set_state(0, EntryState::Done(report(Verdict::Clean)));
        l.set_state(1, EntryState::Done(report(Verdict::Fake)));
        l.set_state(2, EntryState::Failed(MediaError::Unsupported));
        l.set_state(3, EntryState::Done(report(Verdict::Suspect)));
        l.rebuild();
        assert_eq!(l.count(Filter::All), 5);
        assert_eq!(l.count(Filter::Fake), 1);
        assert_eq!(l.count(Filter::Unknown), 1);
        l.set_sort(Sort::Worst);
        assert_eq!(
            (0..5).map(|p| l.at(p).unwrap()).collect::<Vec<_>>(),
            [1, 3, 2, 4, 0]
        );
        l.set_filter(Filter::Fake);
        assert_eq!(l.view_len(), 1);
        l.set_filter(Filter::All);
        l.set_query("TRACK 3");
        assert_eq!(l.view_len(), 1);
        assert_eq!(l.pos_of(3), Some(0));
    }

    #[test]
    fn ten_thousand_rows_rebuild_quickly() {
        let mut l = List::default();
        l.add(paths(10_000));
        l.set_sort(Sort::Worst);
        let t = std::time::Instant::now();
        l.rebuild();
        assert!(t.elapsed().as_millis() < 100);
        assert_eq!(l.view_len(), 10_000);
    }
}
