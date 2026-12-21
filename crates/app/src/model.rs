//! The file list: entries, the filtered and sorted index list, and the counts. Pure data, no GPUI,
//! so it is unit-tested. The index list is rebuilt by [`List::rebuild`] when something changes,
//! never in `render`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use assay_core::{Report, Verdict};
use assay_media::MediaError;

#[derive(Clone, Debug)]
pub enum EntryState {
    Queued,
    Scanning,
    Done(Arc<Report>),
    Failed(MediaError),
    /// The scan was stopped before this file was reached.
    Stopped,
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
    seen: HashSet<PathBuf>,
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
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, idx: usize) -> Option<&Entry> {
        self.entries.get(idx)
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
            .filter(|(_, e)| matches!(e.state, EntryState::Stopped))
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
            if self.seen.insert(p.clone()) {
                added.push(self.entries.len());
                self.entries.push(Entry::new(p));
            }
        }
        added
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
        self.entries.get(idx).map(|e| e.path.as_path())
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
        self.entries
            .iter()
            .filter_map(|e| match &e.state {
                EntryState::Done(r) => Some((e.path.clone(), Ok(Report::clone(r)))),
                EntryState::Failed(err) => Some((e.path.clone(), Err(err.clone()))),
                _ => None,
            })
            .collect()
    }

    /// True when at least one file has a result.
    pub fn has_results(&self) -> bool {
        self.entries.iter().any(Entry::settled)
    }

    /// Recompute counts and the shown index list.
    pub fn rebuild(&mut self) {
        self.counts = [0; 7];
        self.stopped = 0;
        self.view.clear();
        let filter = self.filter();
        for (i, e) in self.entries.iter().enumerate() {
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
