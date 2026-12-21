//! Updating Assay through GitHub Releases. Structure copied from duchuynguyen93/timbre (MIT).
//!
//! [`check_latest`] only asks (one GET). [`download_installer`] and [`crate::apply`] run only after the
//! user clicks "Update": download the package of this OS and install kind, check the SHA-256 that GitHub
//! publishes for the asset (`digest`), then install it. Everything runs on the app's background thread;
//! [`check_latest`] blocks at most [`TIMEOUT`].

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::download::{self, Limits, StreamError};
use crate::install_kind::{InstallKind, ManualReason};
use crate::paths;

/// Release page fallback when GitHub sends no valid `html_url`.
pub const RELEASES_PAGE: &str = "https://github.com/duchuynguyen93/assay/releases/latest";
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// Packages above this size (bytes) are refused.
pub const MAX_PACKAGE: u64 = 250 * 1024 * 1024;
/// Time allowed for the whole package download.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// GitHub's answer is a few KB; cap what we read.
const MAX_BODY: u64 = 512 * 1024;

/// Where releases are looked up. Production uses [`Source::GITHUB`]; tests build their own with a
/// local server (never an environment variable, so a release build cannot be redirected).
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub latest_url: &'a str,
    /// `html_url` must start with this, else [`RELEASES_PAGE`] is used.
    pub page_prefix: &'a str,
    /// A valid asset link must start with this.
    pub download_prefix: &'a str,
}

impl Source<'static> {
    pub const GITHUB: Self = Self {
        latest_url: "https://api.github.com/repos/duchuynguyen93/assay/releases/latest",
        page_prefix: "https://github.com/duchuynguyen93/assay/",
        download_prefix: "https://github.com/duchuynguyen93/assay/releases/download/",
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// "x.y.z" (without the `v` prefix).
    pub version: String,
    /// Release page to open in a browser.
    pub url: String,
    /// Verified package we can install in place; `None` means the UI opens the page instead.
    pub installer: Option<Installer>,
    /// Set whenever `installer` is `None`: why this copy cannot update itself.
    pub manual: Option<ManualReason>,
}

/// Kind of package, one per self-updating install kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    /// `Assay-{v}-setup.exe` (Inno Setup).
    WindowsSetup,
    /// `Assay-{v}-macos.zip` (`ditto -c -k --keepParent Assay.app`).
    MacZip,
    /// `Assay-{v}-x86_64.AppImage`.
    AppImage,
}

impl PackageFormat {
    /// Package used by an install kind; `None` for kinds that cannot self-update.
    pub fn for_kind(kind: &InstallKind) -> Option<Self> {
        match kind {
            InstallKind::WindowsInstalled => Some(Self::WindowsSetup),
            InstallKind::MacBundle(_) => Some(Self::MacZip),
            InstallKind::LinuxAppImage(_) => Some(Self::AppImage),
            InstallKind::Manual(_) => None,
        }
    }

    /// Exact asset name in a release.
    pub fn asset_name(self, version: &str) -> String {
        match self {
            Self::WindowsSetup => format!("Assay-{version}-setup.exe"),
            Self::MacZip => format!("Assay-{version}-macos.zip"),
            Self::AppImage => format!("Assay-{version}-x86_64.AppImage"),
        }
    }

    /// Fixed local file name. Chosen by us, never taken from the network.
    pub(crate) fn local_name(self) -> &'static str {
        match self {
            Self::WindowsSetup => "setup.exe",
            Self::MacZip => "Assay.zip",
            Self::AppImage => "Assay.AppImage",
        }
    }
}

/// A package of one release, with what is needed to download and verify it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    /// "x.y.z" the package must contain.
    pub version: String,
    pub format: PackageFormat,
    /// `browser_download_url` (checked to belong to the Assay repo and to end in the asset name).
    pub url: String,
    /// Size in bytes, 1..=[`MAX_PACKAGE`].
    pub size: u64,
    /// Lowercase SHA-256 hex (64 chars) published by GitHub.
    pub sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("network error: {0}")]
    Network(String),
    #[error("unreadable answer: {0}")]
    Parse(String),
    #[error("download is unexpectedly large")]
    TooLarge,
    #[error("download does not match the SHA-256 of the release")]
    HashMismatch,
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cancelled")]
    Cancelled,
    #[error("this install cannot update itself")]
    Unsupported,
    #[error("package rejected: {0}")]
    Rejected(String),
}

impl From<StreamError> for UpdateError {
    fn from(e: StreamError) -> Self {
        match e {
            StreamError::Network(m) => Self::Network(m),
            StreamError::TooLarge => Self::TooLarge,
            StreamError::Cancelled => Self::Cancelled,
            StreamError::Io(e) => Self::Io(e),
        }
    }
}

/// "v1.2.3" or "1.2.3" -> (1, 2, 3). Pre-release suffixes ("1.2.3-beta.1") or missing parts -> `None`.
/// Build metadata ("+abc") is ignored.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let s = s.split('+').next()?;
    if s.contains('-') {
        return None;
    }
    let mut parts = s.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((major, minor, patch))
}

/// `candidate` is a stable release newer than `current`. Unreadable versions count as not newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(c), Some(cur)) => c > cur,
        _ => false,
    }
}

/// Read the JSON of `releases/latest`. `None` for drafts, prereleases and tags that are not x.y.z.
pub fn parse_latest(
    json: &str,
    src: &Source<'_>,
    kind: &InstallKind,
) -> Result<Option<Release>, UpdateError> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    let flag = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    if flag("draft") || flag("prerelease") {
        return Ok(None);
    }
    let tag = v
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| UpdateError::Parse("missing tag_name".to_owned()))?;
    let Some((major, minor, patch)) = parse_version(tag) else {
        return Ok(None);
    };
    // Only open real GitHub links; anything else falls back to the default release page.
    let url = v
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .filter(|u| u.starts_with(src.page_prefix))
        .unwrap_or(RELEASES_PAGE);
    let version = format!("{major}.{minor}.{patch}");
    let (installer, manual) = match PackageFormat::for_kind(kind) {
        None => (None, kind.manual_reason()),
        Some(format) => match parse_installer(&v, &version, format, src) {
            Some(i) => (Some(i), None),
            None => (None, Some(ManualReason::AssetUnavailable)),
        },
    };
    Ok(Some(Release {
        version,
        url: url.to_owned(),
        installer,
        manual,
    }))
}

/// `digest` as "sha256:<64 hex>" -> lowercase hex. Anything else -> `None`.
fn parse_digest(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

/// Find the asset of `format` and check name, link, size and digest. Anything missing or wrong ->
/// `None` (no guessing).
fn parse_installer(
    release: &serde_json::Value,
    version: &str,
    format: PackageFormat,
    src: &Source<'_>,
) -> Option<Installer> {
    let want = format.asset_name(version);
    let asset = release
        .get("assets")?
        .as_array()?
        .iter()
        .find(|a| a.get("name").and_then(serde_json::Value::as_str) == Some(want.as_str()))?;
    let url = asset
        .get("browser_download_url")?
        .as_str()
        .filter(|u| u.starts_with(src.download_prefix) && u.ends_with(&format!("/{want}")))?;
    let size = asset
        .get("size")?
        .as_u64()
        .filter(|s| (1..=MAX_PACKAGE).contains(s))?;
    let sha256 = parse_digest(asset.get("digest")?.as_str()?)?;
    Some(Installer {
        version: version.to_owned(),
        format,
        url: url.to_owned(),
        size,
        sha256,
    })
}

/// Ask GitHub for the latest release; `Some` only when newer than `current`. A 404 (no release yet) is
/// "nothing new", not an error. The package is chosen for the running install kind.
pub fn check_latest(current: &str) -> Result<Option<Release>, UpdateError> {
    check_with(&Source::GITHUB, current, &InstallKind::detect())
}

/// [`check_latest`] with an explicit source and install kind (tests, and a UI that already detected).
pub fn check_with(
    src: &Source<'_>,
    current: &str,
    kind: &InstallKind,
) -> Result<Option<Release>, UpdateError> {
    let response = match download::agent(TIMEOUT)
        .get(src.latest_url)
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(UpdateError::Network(e.to_string())),
    };
    let body = response
        .into_body()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    Ok(parse_latest(&body, src, kind)?.filter(|r| is_newer(&r.version, current)))
}

/// A verified package on disk, in a private folder created for this download only.
#[derive(Debug, Clone)]
pub struct Downloaded {
    pub(crate) path: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) sha256: String,
    pub(crate) version: String,
    pub(crate) format: PackageFormat,
}

impl Downloaded {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn format(&self) -> PackageFormat {
        self.format
    }
    /// Delete the private download folder (best effort).
    pub fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Download the package into a fresh private folder under `<data>/Assay/update/`, with a fixed file
/// name (nothing from the URL or the network is used as a path). Checks size and SHA-256 while
/// streaming. Wrong hash or cancel deletes everything. Folders of earlier downloads are swept first.
pub fn download_installer(
    installer: &Installer,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<Downloaded, UpdateError> {
    download_into(
        &paths::local_data_dir().join("update"),
        installer,
        progress,
        cancel,
    )
}

pub(crate) fn download_into(
    root: &Path,
    installer: &Installer,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<Downloaded, UpdateError> {
    if installer.size == 0 || installer.size > MAX_PACKAGE {
        return Err(UpdateError::TooLarge);
    }
    std::fs::create_dir_all(root)?;
    // Old downloads (failed, or from before an update) are never reused.
    if let Ok(entries) = std::fs::read_dir(root) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("dl-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    // Random name, mode 0700 on Unix, created exclusively.
    let dir = tempfile::Builder::new()
        .prefix("dl-")
        .tempdir_in(root)?
        .keep();
    let dest = dir.join(installer.format.local_name());
    let limits = Limits {
        max_bytes: installer.size,
        fallback_total: installer.size,
        global_timeout: DOWNLOAD_TIMEOUT,
    };
    let result = download::download_to(&installer.url, &dest, limits, progress, cancel)
        .map_err(UpdateError::from)
        .and_then(|fetched| {
            // A short download is not a finished one; the hash would catch it too, but say it early.
            if fetched.bytes != installer.size
                || !fetched.sha256.eq_ignore_ascii_case(&installer.sha256)
            {
                return Err(UpdateError::HashMismatch);
            }
            Ok(())
        });
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(Downloaded {
        path: dest,
        dir,
        sha256: installer.sha256.to_ascii_lowercase(),
        version: installer.version.clone(),
        format: installer.format,
    })
}

/// File hash must equal the published one, right before the package is used (the download folder
/// is writable by the user, so it is re-checked and not trusted).
pub(crate) fn verify_file(path: &Path, sha256: &str) -> Result<(), UpdateError> {
    if download::sha256_file(path)?.eq_ignore_ascii_case(sha256) {
        Ok(())
    } else {
        Err(UpdateError::HashMismatch)
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::io::{Read as _, Write as _};

    /// Local server: answers each request with the body of the route whose path matches.
    /// `with_len = false` omits Content-Length. Returns the `http://127.0.0.1:port` base.
    pub fn serve(routes: Vec<(&'static str, Vec<u8>)>, with_len: bool) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(mut s) = conn else { continue };
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let head = String::from_utf8_lossy(&req[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let Some((_, body)) = routes.iter().find(|(p, _)| *p == path) else {
                    let _ = s.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                };
                let h = if with_len {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = s.write_all(h.as_bytes());
                let _ = s.write_all(body);
            }
        });
        format!("http://127.0.0.1:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::to_hex;
    use sha2::{Digest as _, Sha256};
    use std::sync::atomic::Ordering;

    fn sha_of(b: &[u8]) -> String {
        to_hex(&Sha256::digest(b))
    }

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("v0.10.0"), Some((0, 10, 0)));
        assert_eq!(parse_version(" V2.0.1+build5 "), Some((2, 0, 1)));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("1.2.3-beta.1"), None);
        assert_eq!(parse_version("abc"), None);
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.9.9"), "numeric, not string, compare");
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("1.0.0-rc1", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn asset_names_per_format_and_kind() {
        assert_eq!(
            PackageFormat::WindowsSetup.asset_name("1.2.3"),
            "Assay-1.2.3-setup.exe"
        );
        assert_eq!(
            PackageFormat::MacZip.asset_name("1.2.3"),
            "Assay-1.2.3-macos.zip"
        );
        assert_eq!(
            PackageFormat::AppImage.asset_name("1.2.3"),
            "Assay-1.2.3-x86_64.AppImage"
        );
        let f = |k: InstallKind| PackageFormat::for_kind(&k);
        assert_eq!(
            f(InstallKind::WindowsInstalled),
            Some(PackageFormat::WindowsSetup)
        );
        assert_eq!(
            f(InstallKind::MacBundle("/A.app".into())),
            Some(PackageFormat::MacZip)
        );
        assert_eq!(
            f(InstallKind::LinuxAppImage("/a".into())),
            Some(PackageFormat::AppImage)
        );
        assert_eq!(f(InstallKind::Manual(ManualReason::WindowsPortable)), None);
    }

    const SRC: Source<'static> = Source::GITHUB;
    const GOOD_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const DL: &str = "https://github.com/duchuynguyen93/assay/releases/download/v0.3.0/";

    fn release_json(name: &str, url: &str, size: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"v0.3.0","draft":false,"prerelease":false,
            "html_url":"https://github.com/duchuynguyen93/assay/releases/tag/v0.3.0",
            "assets":[
              {{"name":"Assay-0.3.0-windows-portable.zip","size":5,
                "browser_download_url":"{DL}Assay-0.3.0-windows-portable.zip","digest":"sha256:{GOOD_SHA}"}},
              {{"name":"{name}","size":{size},"browser_download_url":"{url}","digest":{digest}}}]}}"#
        )
    }

    fn good_url() -> String {
        format!("{DL}Assay-0.3.0-setup.exe")
    }

    fn installer_of(json: &str) -> Option<Installer> {
        parse_latest(json, &SRC, &InstallKind::WindowsInstalled)
            .unwrap()
            .unwrap()
            .installer
    }

    fn digest(h: &str) -> String {
        format!("\"sha256:{h}\"")
    }

    #[test]
    fn good_asset_gives_an_installer() {
        let json = release_json(
            "Assay-0.3.0-setup.exe",
            &good_url(),
            "1234567",
            &digest(&GOOD_SHA.to_uppercase()),
        );
        let r = parse_latest(&json, &SRC, &InstallKind::WindowsInstalled)
            .unwrap()
            .unwrap();
        let i = r.installer.unwrap();
        assert_eq!(r.manual, None);
        assert_eq!(r.version, "0.3.0");
        assert_eq!(i.url, good_url());
        assert_eq!(i.size, 1_234_567);
        assert_eq!(i.sha256, GOOD_SHA, "hex is lowercased");
        assert_eq!(i.format, PackageFormat::WindowsSetup);
    }

    #[test]
    fn picks_the_asset_for_the_install_kind() {
        let mac = format!("{DL}Assay-0.3.0-macos.zip");
        let json = release_json("Assay-0.3.0-macos.zip", &mac, "100", &digest(GOOD_SHA));
        let kind = InstallKind::MacBundle("/Applications/Assay.app".into());
        let r = parse_latest(&json, &SRC, &kind).unwrap().unwrap();
        assert_eq!(r.installer.unwrap().format, PackageFormat::MacZip);
        // The same release has no AppImage: that kind falls back to the page with a reason.
        let kind = InstallKind::LinuxAppImage("/a/Assay.AppImage".into());
        let r = parse_latest(&json, &SRC, &kind).unwrap().unwrap();
        assert_eq!(r.installer, None);
        assert_eq!(r.manual, Some(ManualReason::AssetUnavailable));
    }

    #[test]
    fn manual_kinds_carry_their_reason() {
        let json = release_json(
            "Assay-0.3.0-setup.exe",
            &good_url(),
            "100",
            &digest(GOOD_SHA),
        );
        let kind = InstallKind::Manual(ManualReason::WindowsPortable);
        let r = parse_latest(&json, &SRC, &kind).unwrap().unwrap();
        assert_eq!(r.installer, None);
        assert_eq!(r.manual, Some(ManualReason::WindowsPortable));
    }

    #[test]
    fn drafts_prereleases_and_odd_tags_are_ignored() {
        let base = release_json(
            "Assay-0.3.0-setup.exe",
            &good_url(),
            "100",
            &digest(GOOD_SHA),
        );
        let k = InstallKind::WindowsInstalled;
        for json in [
            base.replace("\"draft\":false", "\"draft\":true"),
            base.replace("\"prerelease\":false", "\"prerelease\":true"),
            base.replace("v0.3.0\",\"draft", "v0.3.0-beta.2\",\"draft"),
        ] {
            assert_eq!(parse_latest(&json, &SRC, &k).unwrap(), None);
        }
    }

    #[test]
    fn foreign_page_urls_fall_back() {
        let json = release_json(
            "Assay-0.3.0-setup.exe",
            &good_url(),
            "100",
            &digest(GOOD_SHA),
        )
        .replacen(
            "https://github.com/duchuynguyen93/assay/releases/tag",
            "https://evil.example/x",
            1,
        );
        let r = parse_latest(&json, &SRC, &InstallKind::WindowsInstalled)
            .unwrap()
            .unwrap();
        assert_eq!(r.url, RELEASES_PAGE);
    }

    #[test]
    fn malformed_json_is_an_error_not_a_panic() {
        let k = InstallKind::WindowsInstalled;
        assert!(parse_latest("not json", &SRC, &k).is_err());
        assert!(parse_latest("{}", &SRC, &k).is_err());
        assert!(parse_latest("[]", &SRC, &k).is_err());
    }

    #[test]
    fn wrong_name_prefix_digest_or_size_gives_none() {
        for name in [
            "Assay-0.2.9-setup.exe",
            "setup.exe",
            "Assay-0.3.0-setup.exe.zip",
        ] {
            let json = release_json(name, &good_url(), "100", &digest(GOOD_SHA));
            assert_eq!(installer_of(&json), None, "{name}");
        }
        for url in [
            "https://evil.example/duchuynguyen93/assay/releases/download/v0.3.0/Assay-0.3.0-setup.exe",
            "http://github.com/duchuynguyen93/assay/releases/download/v0.3.0/Assay-0.3.0-setup.exe",
            "https://github.com/someone/else/releases/download/v0.3.0/Assay-0.3.0-setup.exe",
            &format!("{DL}other.exe"),
        ] {
            let json = release_json("Assay-0.3.0-setup.exe", url, "100", &digest(GOOD_SHA));
            assert_eq!(installer_of(&json), None, "{url}");
        }
        for d in [
            "null".to_owned(),
            "\"\"".to_owned(),
            format!("\"{GOOD_SHA}\""),
            format!("\"sha1:{GOOD_SHA}\""),
            digest(&GOOD_SHA[..63]),
            digest(&format!("{}g", &GOOD_SHA[..63])),
            "42".to_owned(),
        ] {
            let json = release_json("Assay-0.3.0-setup.exe", &good_url(), "100", &d);
            assert_eq!(installer_of(&json), None, "{d}");
        }
        for size in ["0", "262144001", "-5", "\"12\"", "null"] {
            let json = release_json(
                "Assay-0.3.0-setup.exe",
                &good_url(),
                size,
                &digest(GOOD_SHA),
            );
            assert_eq!(installer_of(&json), None, "{size}");
        }
        let json = release_json(
            "Assay-0.3.0-setup.exe",
            &good_url(),
            "262144000",
            &digest(GOOD_SHA),
        );
        assert!(installer_of(&json).is_some(), "exactly the ceiling is fine");
    }

    #[test]
    fn check_over_http_filters_older_and_missing() {
        let k = InstallKind::WindowsInstalled;
        let json = release_json(
            "Assay-0.3.0-setup.exe",
            "http://x/Assay-0.3.0-setup.exe",
            "100",
            &digest(GOOD_SHA),
        );
        let base = testutil::serve(vec![("/latest", json.into_bytes())], true);
        let latest = format!("{base}/latest");
        let dl = format!("{base}/dl/");
        let src = Source {
            latest_url: &latest,
            page_prefix: "https://github.com/",
            download_prefix: &dl,
        };
        let r = check_with(&src, "0.2.0", &k).unwrap().unwrap();
        assert_eq!(r.version, "0.3.0");
        assert_eq!(r.installer, None, "asset url is outside the test prefix");
        assert_eq!(r.manual, Some(ManualReason::AssetUnavailable));
        assert_eq!(check_with(&src, "0.3.0", &k).unwrap(), None, "same version");
        assert_eq!(
            check_with(&src, "0.4.0", &k).unwrap(),
            None,
            "older release"
        );
        let missing = format!("{base}/nothing");
        let src404 = Source {
            latest_url: &missing,
            ..src
        };
        assert_eq!(
            check_with(&src404, "0.1.0", &k).unwrap(),
            None,
            "404 = no release"
        );
    }

    fn installer_for(url: String, body: &[u8], sha: &str) -> Installer {
        Installer {
            version: "0.3.0".into(),
            format: PackageFormat::WindowsSetup,
            url,
            size: body.len() as u64,
            sha256: sha.to_owned(),
        }
    }

    #[test]
    fn download_good_file_is_verified_in_a_private_folder() {
        let body = vec![9u8; 50_000];
        let base = testutil::serve(vec![("/p", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        // An older download folder is swept.
        std::fs::create_dir_all(root.path().join("dl-old")).unwrap();
        let seen = std::sync::atomic::AtomicU64::new(0);
        let progress = |d: u64, _t: u64| seen.store(d, Ordering::Relaxed);
        let i = installer_for(format!("{base}/p"), &body, &sha_of(&body));
        let d = download_into(root.path(), &i, &progress, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(d.path()).unwrap(), body);
        assert_eq!(
            d.path().file_name().unwrap(),
            "setup.exe",
            "fixed local name"
        );
        assert!(d.path().starts_with(root.path()));
        assert!(!root.path().join("dl-old").exists());
        assert_eq!(seen.load(Ordering::Relaxed), 50_000);
        verify_file(d.path(), &sha_of(&body)).unwrap();
        d.discard();
        assert!(!d.path().exists());
    }

    fn assert_clean(root: &Path) {
        assert_eq!(
            std::fs::read_dir(root).unwrap().count(),
            0,
            "nothing left behind"
        );
    }

    #[test]
    fn hash_mismatch_and_short_download_delete_everything() {
        let body = vec![1u8; 4_000];
        let base = testutil::serve(vec![("/p", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let i = installer_for(format!("{base}/p"), &body, GOOD_SHA);
        let r = download_into(root.path(), &i, &|_, _| {}, &AtomicBool::new(false));
        assert!(matches!(r, Err(UpdateError::HashMismatch)), "{r:?}");
        assert_clean(root.path());
        // Server sends less than the published size.
        let mut i = installer_for(format!("{base}/p"), &body, &sha_of(&body));
        i.size = 5_000;
        let r = download_into(root.path(), &i, &|_, _| {}, &AtomicBool::new(false));
        assert!(matches!(r, Err(UpdateError::HashMismatch)), "{r:?}");
        assert_clean(root.path());
    }

    #[test]
    fn oversize_by_header_or_stream_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        for with_len in [true, false] {
            let base = testutil::serve(vec![("/p", vec![7u8; 200_000])], with_len);
            let mut i = installer_for(format!("{base}/p"), &[0; 100_000], GOOD_SHA);
            i.size = 100_000;
            let r = download_into(root.path(), &i, &|_, _| {}, &AtomicBool::new(false));
            assert!(matches!(r, Err(UpdateError::TooLarge)), "{with_len}: {r:?}");
            assert_clean(root.path());
        }
        let mut i = installer_for("http://127.0.0.1:1/x".into(), &[0], GOOD_SHA);
        i.size = MAX_PACKAGE + 1;
        let r = download_into(root.path(), &i, &|_, _| {}, &AtomicBool::new(false));
        assert!(matches!(r, Err(UpdateError::TooLarge)), "{r:?}");
    }

    #[test]
    fn cancel_stops_and_cleans_up() {
        let body = vec![1u8; 4_000];
        let base = testutil::serve(vec![("/p", body.clone())], true);
        let root = tempfile::tempdir().unwrap();
        let i = installer_for(format!("{base}/p"), &body, &sha_of(&body));
        let r = download_into(root.path(), &i, &|_, _| {}, &AtomicBool::new(true));
        assert!(matches!(r, Err(UpdateError::Cancelled)), "{r:?}");
        assert_clean(root.path());
    }

    #[test]
    fn verify_refuses_a_tampered_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("setup.exe");
        std::fs::write(&p, b"tampered").unwrap();
        assert!(matches!(
            verify_file(&p, GOOD_SHA),
            Err(UpdateError::HashMismatch)
        ));
        assert!(matches!(
            verify_file(&dir.path().join("none"), GOOD_SHA),
            Err(UpdateError::Io(_))
        ));
    }

    /// Real network: `cargo test -p assay-platform -- --ignored update`.
    #[test]
    #[ignore = "uses the network"]
    fn live_check_does_not_error_when_no_release() {
        let r = check_latest("999.0.0");
        assert!(matches!(r, Ok(None)), "{r:?}");
    }
}
