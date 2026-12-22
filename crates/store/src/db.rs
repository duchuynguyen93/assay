//! The database file: schema, recovery from a file that cannot be used, and the queries. Only
//! the store thread calls into this.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use assay_core::{Depth, Report};
use assay_media::MediaError;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};

use crate::{Cached, Checked, FileStamp, ListRow, Loaded, codec, path};

pub(crate) const SCHEMA: i64 = 1;
/// How long to wait for another Assay process before giving up for now.
const BUSY: Duration = Duration::from_secs(1);
/// Results that are not in the list are kept this long.
const KEEP_SECS: i64 = 180 * 24 * 60 * 60;

/// Why the file could not be used.
#[derive(Debug)]
pub(crate) enum OpenError {
    /// Damaged, or written by a schema this version does not know.
    Unusable(String),
    /// Cannot be opened now (permissions, disk, locked). The file is left alone.
    Other(String),
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => {
                Self::Unusable(e.to_string())
            }
            _ => Self::Other(e.to_string()),
        }
    }
}

/// Open, moving an unusable file out of the way and starting an empty one.
pub(crate) fn open(db: &Path) -> Result<Connection, OpenError> {
    if let Some(dir) = db.parent() {
        std::fs::create_dir_all(dir).map_err(|e| OpenError::Other(e.to_string()))?;
    }
    match try_open(db) {
        Err(OpenError::Unusable(why)) => {
            warn(&format!(
                "{} cannot be used ({why}); starting empty",
                db.display()
            ));
            move_aside(db).map_err(|e| OpenError::Other(e.to_string()))?;
            try_open(db)
        }
        other => other,
    }
}

#[expect(clippy::print_stderr, reason = "no logger in this app")]
pub(crate) fn warn(message: &str) {
    eprintln!("assay: {message}");
}

fn try_open(db: &Path) -> Result<Connection, OpenError> {
    let mut conn = Connection::open(db)?;
    conn.busy_timeout(BUSY)?;
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(OpenError::Unusable(check));
    }
    let version = |c: &Connection| c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    if version(&conn)? == 0 {
        // Immediate, then look again: two processes may arrive here at once.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if version(&tx)? == 0 {
            let tables: i64 =
                tx.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
            if tables != 0 {
                return Err(OpenError::Unusable("not an Assay database".into()));
            }
            tx.execute_batch(
                "CREATE TABLE results(
                     path BLOB PRIMARY KEY NOT NULL,
                     size INTEGER NOT NULL,
                     mtime_ns INTEGER NOT NULL,
                     detector INTEGER NOT NULL,
                     depth INTEGER NOT NULL,
                     marked INTEGER NOT NULL,
                     report BLOB NOT NULL,
                     saved_at INTEGER NOT NULL
                 );
                 CREATE TABLE list(
                     position INTEGER PRIMARY KEY,
                     path BLOB NOT NULL,
                     err_kind INTEGER,
                     err_msg TEXT
                 );
                 CREATE INDEX list_path ON list(path);",
            )?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        }
        tx.commit()?;
    }
    let found = version(&conn)?;
    if found != SCHEMA {
        return Err(OpenError::Unusable(format!("unknown schema {found}")));
    }
    // A table or column missing under the right version number is damage too.
    for probe in [
        "SELECT path, size, mtime_ns, detector, depth, marked, report, saved_at FROM results",
        "SELECT position, path, err_kind, err_msg FROM list",
    ] {
        if let Err(e) = conn.prepare(probe) {
            return Err(match OpenError::from(e) {
                OpenError::Other(why) if why.contains("no such") => OpenError::Unusable(why),
                other => other,
            });
        }
    }
    conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    // What the user asks to forget is overwritten, not only unlinked.
    conn.query_row("PRAGMA secure_delete=ON", [], |_| Ok(()))?;
    Ok(conn)
}

/// `results.db` and its companions become `results.db.bad...`, replacing an older set.
fn move_aside(db: &Path) -> std::io::Result<()> {
    let with = |suffix: &str| {
        let mut s = db.as_os_str().to_owned();
        s.push(suffix);
        PathBuf::from(s)
    };
    for suffix in ["", "-wal", "-shm"] {
        let from = with(suffix);
        let to = with(&format!(".bad{suffix}"));
        std::fs::remove_file(&to).ok();
        if from.exists() {
            std::fs::rename(from, to)?;
        }
    }
    Ok(())
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

pub(crate) fn put(
    conn: &Connection,
    file: &Path,
    checked: Checked,
    report: &Report,
    marked: bool,
    saved_at: i64,
) -> rusqlite::Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO results
         (path, size, mtime_ns, detector, depth, marked, report, saved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        path::to_bytes(file),
        i64::try_from(checked.stamp.size).unwrap_or(i64::MAX),
        checked.stamp.mtime_ns,
        checked.detector,
        i64::from(checked.depth == Depth::Deep),
        marked,
        codec::encode(report),
        saved_at,
    ])?;
    Ok(())
}

fn error_parts(error: Option<&MediaError>) -> (Option<i64>, Option<&str>) {
    match error {
        None => (None, None),
        Some(MediaError::Unsupported) => (Some(0), None),
        Some(MediaError::Damaged(m)) => (Some(1), Some(m)),
        Some(MediaError::Io(m)) => (Some(2), Some(m)),
    }
}

pub(crate) fn set_list(conn: &Connection, rows: &[ListRow]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM list", [])?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO list (position, path, err_kind, err_msg) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (position, row) in rows.iter().enumerate() {
        let (kind, message) = error_parts(row.error.as_ref());
        insert.execute(params![
            position as i64,
            path::to_bytes(&row.path),
            kind,
            message
        ])?;
    }
    Ok(())
}

pub(crate) fn set_error(
    conn: &Connection,
    file: &Path,
    error: Option<&MediaError>,
) -> rusqlite::Result<()> {
    let (kind, message) = error_parts(error);
    conn.prepare_cached("UPDATE list SET err_kind = ?2, err_msg = ?3 WHERE path = ?1")?
        .execute(params![path::to_bytes(file), kind, message])?;
    Ok(())
}

/// The columns `size, mtime_ns, detector, depth, marked, report` starting at `at`. A row that
/// does not parse is no result.
fn cached(row: &Row, at: usize) -> Option<Cached> {
    let size: i64 = row.get(at).ok()?;
    let checked = Checked {
        stamp: FileStamp {
            size: u64::try_from(size).ok()?,
            mtime_ns: row.get(at + 1).ok()?,
        },
        detector: row.get(at + 2).ok()?,
        depth: match row.get::<_, i64>(at + 3).ok()? {
            0 => Depth::Quick,
            1 => Depth::Deep,
            _ => return None,
        },
    };
    Some(Cached {
        checked,
        marked: row.get(at + 4).ok()?,
        report: codec::decode(&row.get::<_, Vec<u8>>(at + 5).ok()?)?,
    })
}

pub(crate) fn load(conn: &Connection) -> rusqlite::Result<Vec<Loaded>> {
    let mut query = conn.prepare(
        "SELECT l.path, l.err_kind, l.err_msg,
                r.size, r.mtime_ns, r.detector, r.depth, r.marked, r.report
         FROM list l LEFT JOIN results r ON r.path = l.path
         ORDER BY l.position",
    )?;
    let rows = query.query_map([], |row| {
        let message = || -> rusqlite::Result<String> {
            Ok(row.get::<_, Option<String>>(2)?.unwrap_or_default())
        };
        let error = match row.get::<_, Option<i64>>(1)? {
            None => None,
            Some(0) => Some(MediaError::Unsupported),
            Some(1) => Some(MediaError::Damaged(message()?)),
            Some(_) => Some(MediaError::Io(message()?)),
        };
        Ok(Loaded {
            row: ListRow {
                path: path::from_bytes(row.get(0)?),
                error,
            },
            cached: cached(row, 3),
        })
    })?;
    rows.collect()
}

pub(crate) fn lookup(
    conn: &Connection,
    files: &[PathBuf],
) -> rusqlite::Result<Vec<Option<Cached>>> {
    let mut query = conn.prepare_cached(
        "SELECT size, mtime_ns, detector, depth, marked, report FROM results WHERE path = ?1",
    )?;
    files
        .iter()
        .map(|f| {
            query
                .query_row([path::to_bytes(f)], |row| Ok(cached(row, 0)))
                .optional()
                .map(Option::flatten)
        })
        .collect()
}

pub(crate) fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM results WHERE saved_at < ?1 AND path NOT IN (SELECT path FROM list)",
        [now - KEEP_SECS],
    )?;
    Ok(())
}
