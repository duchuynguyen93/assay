//! Shared download stream. Adapted from duchuynguyen93/timbre (MIT). Writes through a `*.part`
//! file, hashes while streaming, enforces a byte ceiling, can be cancelled and reports progress.
//! It knows nothing about what the file means; the caller decides whether the hash is acceptable.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

#[derive(Debug)]
pub(crate) enum StreamError {
    Network(String),
    TooLarge,
    Cancelled,
    Io(std::io::Error),
}

impl From<std::io::Error> for StreamError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Limits of one download.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    /// Hard ceiling in bytes: `Content-Length` or the bytes really received above it = `TooLarge`.
    pub max_bytes: u64,
    /// Total shown when the server sends no `Content-Length`.
    pub fallback_total: u64,
    /// Time allowed for the whole download.
    pub global_timeout: Duration,
}

/// What came in: byte count and SHA-256 (lowercase hex) computed while streaming.
#[derive(Debug)]
pub(crate) struct Fetched {
    pub bytes: u64,
    pub sha256: String,
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// SHA-256 (lowercase hex) of a file, read in chunks.
pub(crate) fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

pub(crate) fn agent(global: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(format!("Assay/{}", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_global(Some(global))
        // native-tls: SChannel on Windows, Security.framework on macOS, OpenSSL on Linux.
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .build(),
        )
        .build()
        .into()
}

/// Download `url` to `dest` (through `dest.part`, renamed when complete). `dest` and the part file
/// must not exist yet. Error or cancel removes the part file. `progress(done, total)`.
pub(crate) fn download_to(
    url: &str,
    dest: &Path,
    limits: Limits,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<Fetched, StreamError> {
    let mut part_name = dest.as_os_str().to_owned();
    part_name.push(".part");
    let part = PathBuf::from(part_name);
    match stream_to(url, &part, limits, progress, cancel) {
        Ok(fetched) => {
            fs::rename(&part, dest)?;
            Ok(fetched)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn stream_to(
    url: &str,
    part: &Path,
    limits: Limits,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<Fetched, StreamError> {
    let response = agent(limits.global_timeout)
        .get(url)
        .call()
        .map_err(|e| StreamError::Network(e.to_string()))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if total.is_some_and(|t| t > limits.max_bytes) {
        return Err(StreamError::TooLarge);
    }
    let shown_total = total.unwrap_or(limits.fallback_total);
    // into_reader() has no size limit: the ceiling lives in the loop below.
    let mut body = response.into_body().into_reader();
    // create_new: never write through a pre-planted file or symlink.
    let mut out = OpenOptions::new().write(true).create_new(true).open(part)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    progress(0, shown_total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(StreamError::Cancelled);
        }
        let n = body
            .read(&mut buf)
            .map_err(|e| StreamError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > limits.max_bytes {
            return Err(StreamError::TooLarge);
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        progress(done, shown_total.max(done));
    }
    out.sync_all()?;
    Ok(Fetched {
        bytes: done,
        sha256: to_hex(&hasher.finalize()),
    })
}
