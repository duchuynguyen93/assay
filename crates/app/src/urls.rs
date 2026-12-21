//! `file://` URLs from the OS ("Open with", dropping on the Dock icon) to paths.

use std::path::PathBuf;

/// Percent-decode `%XX` bytes; `None` when the result is not UTF-8 or an escape is malformed.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Path of a `file://` URL (an absolute path as is; a Windows drive form drops the leading `/`).
pub fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // Optional host: "localhost" or empty.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest.split(['?', '#']).next()?)?;
    let bytes = decoded.as_bytes();
    let drive =
        bytes.len() > 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    let path = if drive {
        &decoded[1..]
    } else {
        decoded.as_str()
    };
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Every URL that is a file URL, as paths; others are ignored.
pub fn paths_from_urls(urls: &[String]) -> Vec<PathBuf> {
    urls.iter().filter_map(|u| file_url_to_path(u)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_spaces_and_vietnamese() {
        let p = file_url_to_path(
            "file:///Users/an/Music/Nh%E1%BA%A1c%20Vi%E1%BB%87t/Tay%20tr%C3%A1i.flac",
        );
        assert_eq!(
            p,
            Some(PathBuf::from("/Users/an/Music/Nhạc Việt/Tay trái.flac"))
        );
    }

    #[test]
    fn host_query_and_bad_input() {
        assert_eq!(
            file_url_to_path("file://localhost/a/b"),
            Some(PathBuf::from("/a/b"))
        );
        assert_eq!(
            file_url_to_path("file:///a/b%3Fc"),
            Some(PathBuf::from("/a/b?c"))
        );
        assert_eq!(
            file_url_to_path("file:///C:/Music/x.flac"),
            Some(PathBuf::from("C:/Music/x.flac"))
        );
        assert_eq!(file_url_to_path("https://example.com/a"), None);
        assert_eq!(file_url_to_path("file:///bad%zz"), None);
        assert_eq!(file_url_to_path("file:///bad%FF"), None);
        assert_eq!(
            paths_from_urls(&["file:///a".into(), "http://x".into()]).len(),
            1
        );
    }
}
