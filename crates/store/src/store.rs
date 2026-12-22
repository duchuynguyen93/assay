//! The handle the app holds and the thread that owns the database. The file is opened at the
//! first request. Writes are collected and committed together, at most every [`BATCH`].
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use assay_core::Report;
use assay_media::MediaError;
use rusqlite::{Connection, TransactionBehavior};

use crate::db::{self, warn};
use crate::{Cached, Checked, ListRow, Loaded};

const BATCH: Duration = Duration::from_millis(500);
/// The longest [`Store::flush`] waits.
const FLUSH_WAIT: Duration = Duration::from_secs(2);
/// Writes kept while the database stays locked; past this they are dropped.
const PENDING_MAX: usize = 100_000;

enum Write {
    Put {
        path: PathBuf,
        checked: Checked,
        report: Arc<Report>,
        marked: bool,
    },
    List(Vec<ListRow>),
    Error(PathBuf, Option<MediaError>),
    ForgetResults,
    ForgetAll,
    Prune,
}

enum Request {
    Write(Write),
    Flush(Sender<bool>),
    Load(Sender<Vec<Loaded>>),
    Lookup(Vec<PathBuf>, Sender<Vec<Option<Cached>>>),
}

#[derive(Clone)]
pub struct Store {
    /// `None` when the thread could not be started: the app then works without memory.
    tx: Option<Sender<Request>>,
}

impl Store {
    pub fn new(db: PathBuf) -> Self {
        let (tx, rx) = channel();
        let spawned = thread::Builder::new()
            .name("assay-store".into())
            .spawn(move || run(&db, &rx));
        Self {
            tx: spawned.is_ok().then_some(tx),
        }
    }

    fn send(&self, request: Request) {
        if let Some(tx) = &self.tx {
            // Fails only if the store thread died; there is nothing to do about it here.
            tx.send(request).ok();
        }
    }

    pub fn put(&self, path: PathBuf, checked: Checked, report: Arc<Report>, marked: bool) {
        self.send(Request::Write(Write::Put {
            path,
            checked,
            report,
            marked,
        }));
    }

    /// Replace the saved list.
    pub fn set_list(&self, rows: Vec<ListRow>) {
        self.send(Request::Write(Write::List(rows)));
    }

    /// Note how the last check of a listed file ended.
    pub fn set_error(&self, path: PathBuf, error: Option<MediaError>) {
        self.send(Request::Write(Write::Error(path, error)));
    }

    /// Delete every remembered result; the list stays.
    pub fn forget_results(&self) {
        self.send(Request::Write(Write::ForgetResults));
    }

    /// Delete the results and the list.
    pub fn forget_all(&self) {
        self.send(Request::Write(Write::ForgetAll));
    }

    /// Drop old results of files that are not listed.
    pub fn prune(&self) {
        self.send(Request::Write(Write::Prune));
    }

    /// Wait (at most 2 s) until everything queued so far is on disk.
    pub fn flush(&self) -> bool {
        self.flush_within(FLUSH_WAIT)
    }

    fn flush_within(&self, wait: Duration) -> bool {
        let (tx, rx) = channel();
        self.send(Request::Flush(tx));
        rx.recv_timeout(wait).unwrap_or(false)
    }

    /// The saved list with its results. Waits for the store thread.
    pub fn load(&self) -> Vec<Loaded> {
        let (tx, rx) = channel();
        self.send(Request::Load(tx));
        rx.recv().unwrap_or_default()
    }

    /// The remembered result of each file, in the order given. Waits for the store thread.
    pub fn lookup(&self, files: Vec<PathBuf>) -> Vec<Option<Cached>> {
        let n = files.len();
        let (tx, rx) = channel();
        self.send(Request::Lookup(files, tx));
        let mut found = rx.recv().unwrap_or_default();
        found.resize(n, None);
        found
    }
}

enum Db {
    Unopened,
    Open(Connection),
    /// Could not be opened; everything is ignored.
    Off,
}

impl Db {
    fn get(&mut self, path: &Path) -> Option<&mut Connection> {
        if matches!(self, Self::Unopened) {
            *self = match db::open(path) {
                Ok(conn) => Self::Open(conn),
                Err(e) => {
                    warn(&format!("results will not be remembered: {e:?}"));
                    Self::Off
                }
            };
        }
        match self {
            Self::Open(conn) => Some(conn),
            _ => None,
        }
    }
}

fn run(path: &Path, rx: &Receiver<Request>) {
    let mut db = Db::Unopened;
    let mut pending: Vec<Write> = Vec::new();
    let mut due: Option<Instant> = None;
    loop {
        let request = match due {
            None => rx.recv().map_err(|_closed| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match request {
            Ok(Request::Write(w)) => {
                // Forgetting is not left waiting.
                let now = matches!(w, Write::ForgetResults | Write::ForgetAll);
                pending.push(w);
                let at = Instant::now();
                due = Some(if now { at } else { due.unwrap_or(at + BATCH) });
                if due.is_some_and(|d| d <= Instant::now()) {
                    due = commit(&mut db, path, &mut pending);
                }
            }
            Ok(Request::Flush(reply)) => {
                due = commit(&mut db, path, &mut pending);
                reply.send(pending.is_empty()).ok();
            }
            Ok(Request::Load(reply)) => {
                due = commit(&mut db, path, &mut pending);
                let rows = db.get(path).map(|c| db::load(c));
                reply.send(answer(rows)).ok();
            }
            Ok(Request::Lookup(files, reply)) => {
                due = commit(&mut db, path, &mut pending);
                let found = db.get(path).map(|c| db::lookup(c, &files));
                reply.send(answer(found)).ok();
            }
            Err(RecvTimeoutError::Timeout) => due = commit(&mut db, path, &mut pending),
            Err(RecvTimeoutError::Disconnected) => {
                commit(&mut db, path, &mut pending);
                return;
            }
        }
    }
}

fn answer<T: Default>(result: Option<rusqlite::Result<T>>) -> T {
    match result {
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            warn(&format!("could not read the remembered results: {e}"));
            T::default()
        }
        None => T::default(),
    }
}

/// Write everything pending in one transaction. On failure (another process holds the lock) the
/// writes stay and the time to try again is returned.
fn commit(db: &mut Db, path: &Path, pending: &mut Vec<Write>) -> Option<Instant> {
    if pending.is_empty() {
        return None;
    }
    let Some(conn) = db.get(path) else {
        pending.clear();
        return None;
    };
    let forgot = pending
        .iter()
        .any(|w| matches!(w, Write::ForgetResults | Write::ForgetAll));
    match apply(conn, pending) {
        Ok(()) => {
            pending.clear();
            if forgot {
                // So that what was deleted does not linger in the write-ahead log.
                conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                    .ok();
            }
            None
        }
        Err(e) => {
            warn(&format!("could not save results, will try again: {e}"));
            if pending.len() > PENDING_MAX {
                pending.clear();
                return None;
            }
            Some(Instant::now() + BATCH)
        }
    }
}

fn apply(conn: &mut Connection, writes: &[Write]) -> rusqlite::Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let now = db::now();
    for w in writes {
        match w {
            Write::Put {
                path,
                checked,
                report,
                marked,
            } => db::put(&tx, path, *checked, report, *marked, now)?,
            Write::List(rows) => db::set_list(&tx, rows)?,
            Write::Error(path, error) => db::set_error(&tx, path, error.as_ref())?,
            Write::ForgetResults => {
                tx.execute("DELETE FROM results", [])?;
            }
            Write::ForgetAll => {
                tx.execute("DELETE FROM results", [])?;
                tx.execute("DELETE FROM list", [])?;
            }
            Write::Prune => db::prune(&tx, now)?,
        }
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use assay_core::Depth;

    use super::*;
    use crate::codec::tests::sample;
    use crate::{FileStamp, codec};

    /// Creating a database can take seconds on a busy CI disk.
    const SLOW_DISK: Duration = Duration::from_secs(60);

    fn checked(size: u64) -> Checked {
        Checked {
            stamp: FileStamp { size, mtime_ns: -5 },
            detector: 1,
            depth: Depth::Deep,
        }
    }

    fn row(p: &str) -> ListRow {
        ListRow {
            path: p.into(),
            error: None,
        }
    }

    fn put(store: &Store, p: impl Into<PathBuf>, size: u64) {
        store.put(p.into(), checked(size), Arc::new(sample(64, 8)), true);
    }

    fn temp() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sub/results.db");
        (dir, db)
    }

    #[test]
    fn list_order_results_and_errors_survive_a_second_open() {
        let (_dir, db) = temp();
        let store = Store::new(db.clone());
        put(&store, "/m/b.flac", 2);
        let mut failed = row("/m/a.flac");
        failed.error = Some(MediaError::Damaged("cut off".into()));
        store.set_list(vec![row("/m/z.flac"), failed.clone(), row("/m/b.flac")]);
        store.set_error("/m/z.flac".into(), Some(MediaError::Unsupported));
        assert!(store.flush_within(SLOW_DISK));
        drop(store);

        let store = Store::new(db.clone());
        let loaded = store.load();
        let paths: Vec<_> = loaded.iter().map(|l| l.row.path.clone()).collect();
        assert_eq!(
            paths,
            ["/m/z.flac", "/m/a.flac", "/m/b.flac"].map(PathBuf::from)
        );
        assert_eq!(loaded[0].row.error, Some(MediaError::Unsupported));
        assert_eq!(loaded[1].row, failed);
        assert!(loaded[0].cached.is_none());
        let cached = loaded[2].cached.clone().unwrap();
        assert_eq!(cached.checked, checked(2));
        assert!(cached.marked);
        assert_eq!(
            cached.report,
            codec::decode(&codec::encode(&sample(64, 8))).unwrap()
        );
        let found = store.lookup(vec!["/m/b.flac".into(), "/m/none.flac".into()]);
        assert_eq!(found, [Some(cached), None]);
        assert!(!db.with_file_name("results.db.bad").exists());
    }

    #[test]
    fn flush_puts_queued_writes_on_disk_at_once() {
        let (_dir, db) = temp();
        let store = Store::new(db.clone());
        for i in 0..200 {
            put(&store, format!("/m/{i}.flac"), i);
        }
        assert!(store.flush_within(SLOW_DISK));
        // Seen by another connection while the store is still alive.
        let conn = Connection::open(&db).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM results", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 200);
    }

    #[test]
    fn forgetting() {
        let (_dir, db) = temp();
        let store = Store::new(db);
        put(&store, "/m/a.flac", 1);
        store.set_list(vec![row("/m/a.flac")]);
        store.forget_results();
        let loaded = store.load();
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].cached.is_none());
        put(&store, "/m/a.flac", 1);
        store.forget_all();
        assert!(store.load().is_empty());
        assert_eq!(store.lookup(vec!["/m/a.flac".into()]), [None]);
    }

    #[test]
    fn prune_drops_only_old_results_outside_the_list() {
        let (_dir, db) = temp();
        let mut conn = db::open(&db).unwrap();
        let day = 24 * 60 * 60;
        let now = db::now();
        for (name, age) in [("listed", 400), ("old", 181), ("recent", 179)] {
            db::put(
                &conn,
                Path::new(name),
                checked(1),
                &sample(8, 0),
                false,
                now - age * day,
            )
            .unwrap();
        }
        apply(&mut conn, &[Write::List(vec![row("listed")]), Write::Prune]).unwrap();
        let found = db::lookup(&conn, &["listed", "old", "recent"].map(PathBuf::from)).unwrap();
        assert_eq!(
            found.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, true]
        );
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let (_dir, db) = temp();
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        std::fs::write(&db, b"this is not a database, not at all".repeat(200)).unwrap();
        let store = Store::new(db.clone());
        assert!(store.load().is_empty());
        put(&store, "/m/a.flac", 1);
        store.set_list(vec![row("/m/a.flac")]);
        assert_eq!(store.load().len(), 1);
        let bad = std::fs::read(db.with_file_name("results.db.bad")).unwrap();
        assert!(bad.starts_with(b"this is not"));
    }

    #[test]
    fn newer_or_foreign_schema_is_moved_aside() {
        for sql in [
            "PRAGMA user_version = 99; CREATE TABLE list(x);",
            "CREATE TABLE something(x);",
            "PRAGMA user_version = 1; CREATE TABLE list(x);",
        ] {
            let (_dir, db) = temp();
            std::fs::create_dir_all(db.parent().unwrap()).unwrap();
            Connection::open(&db).unwrap().execute_batch(sql).unwrap();
            let store = Store::new(db.clone());
            put(&store, "/m/a.flac", 1);
            assert!(store.flush_within(SLOW_DISK), "{sql}");
            assert_eq!(store.lookup(vec!["/m/a.flac".into()]).len(), 1);
            assert!(db.with_file_name("results.db.bad").exists(), "{sql}");
        }
    }

    #[test]
    fn database_that_cannot_be_opened_means_no_memory() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be.
        let db = dir.path().join("results.db");
        std::fs::create_dir(&db).unwrap();
        let store = Store::new(db.clone());
        put(&store, "/m/a.flac", 1);
        assert!(store.flush_within(SLOW_DISK));
        assert!(store.load().is_empty());
        assert_eq!(store.lookup(vec!["/m/a.flac".into()]), [None]);
        assert!(db.is_dir(), "left alone");
    }

    #[cfg(unix)]
    #[test]
    fn name_that_is_not_utf8_survives() {
        use std::os::unix::ffi::OsStringExt;
        let (_dir, db) = temp();
        let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/m/\xff\xfe.flac".to_vec()));
        let store = Store::new(db);
        put(&store, odd.clone(), 7);
        store.set_list(vec![ListRow {
            path: odd.clone(),
            error: None,
        }]);
        let loaded = store.load();
        assert_eq!(loaded[0].row.path, odd);
        assert!(loaded[0].cached.is_some());
    }

    #[test]
    fn two_stores_on_one_file_merge_results_and_the_last_list_wins() {
        let (_dir, db) = temp();
        let a = Store::new(db.clone());
        let b = Store::new(db);
        put(&a, "/m/a.flac", 1);
        a.set_list(vec![row("/m/a.flac")]);
        assert!(a.flush_within(SLOW_DISK));
        put(&b, "/m/b.flac", 2);
        b.set_list(vec![row("/m/b.flac")]);
        assert!(b.flush_within(SLOW_DISK));
        let loaded = a.load();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].row.path, PathBuf::from("/m/b.flac"));
        let both = a.lookup(vec!["/m/a.flac".into(), "/m/b.flac".into()]);
        assert!(both.iter().all(Option::is_some));
    }

    /// `cargo test --release -p assay-store -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn load_ten_thousand_rows() {
        let (_dir, db) = temp();
        let store = Store::new(db.clone());
        let report = Arc::new(sample(4097, 1024));
        let paths: Vec<PathBuf> = (0..10_000)
            .map(|i| {
                format!(
                    "/Users/someone/Music/Artist {}/Album/{i:05} Track.flac",
                    i / 100
                )
                .into()
            })
            .collect();
        for p in &paths {
            store.put(p.clone(), checked(1), Arc::clone(&report), false);
        }
        store.set_list(
            paths
                .into_iter()
                .map(|path| ListRow { path, error: None })
                .collect(),
        );
        while !store.flush_within(SLOW_DISK) {}
        drop(store);
        let start = Instant::now();
        let loaded = Store::new(db.clone()).load();
        let took = start.elapsed();
        assert_eq!(loaded.len(), 10_000);
        println!(
            "10000 rows: open + load {took:?}, file {} KB",
            std::fs::metadata(db).unwrap().len() / 1024
        );
        assert!(took < Duration::from_secs(1));
    }
}
