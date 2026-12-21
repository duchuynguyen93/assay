//! CSV export of scan results (UTF-8 BOM, RFC 4180, safe to open in a spreadsheet).
use std::fmt::Write;
use std::path::{Path, PathBuf};

use assay_core::Report;

use crate::MediaError;

const HEADER: &str =
    "file,folder,verdict,codec,sample_rate,bits,seconds,cutoff_hz,evidence,grid_score";

/// One row per file. Failed files get the error kind as verdict and the message as evidence.
pub fn to_csv(rows: &[(PathBuf, Result<Report, MediaError>)]) -> String {
    let mut out = String::from('\u{feff}');
    out.push_str(HEADER);
    out.push_str("\r\n");
    for (path, res) in rows {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = path.parent().map(Path::to_string_lossy).unwrap_or_default();
        let cells: [String; 10] = match res {
            Ok(r) => [
                file,
                folder.into_owned(),
                format!("{:?}", r.verdict),
                r.info.codec.clone(),
                r.info.sample_rate.to_string(),
                r.info.bits.map(|b| b.to_string()).unwrap_or_default(),
                r.info
                    .seconds()
                    .map(|s| format!("{s:.1}"))
                    .unwrap_or_default(),
                r.cutoff.map(|c| format!("{:.0}", c.hz)).unwrap_or_default(),
                evidence(r),
                r.grid
                    .as_ref()
                    .map(|g| format!("{:.2}", g.score))
                    .unwrap_or_default(),
            ],
            Err(e) => {
                let kind = match e {
                    MediaError::Unsupported => "Unsupported",
                    MediaError::Damaged(_) => "Damaged",
                    MediaError::Io(_) => "Error",
                };
                let mut c: [String; 10] = Default::default();
                c[0] = file;
                c[1] = folder.into_owned();
                c[2] = kind.into();
                c[8] = e.to_string();
                c
            }
        };
        let line: Vec<String> = cells.iter().map(|c| cell(c)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Human-readable list of what was found.
fn evidence(r: &Report) -> String {
    let mut parts = Vec::new();
    if let Some(g) = &r.grid {
        parts.push(format!(
            "{:?} frame grid score {:.1} at offset {}",
            g.family, g.score, g.offset
        ));
    }
    if let Some(c) = r.cutoff {
        parts.push(format!("shelf at {:.0} Hz ({:.0} dB)", c.hz, c.drop_db));
    }
    if let Some(hz) = r.upsampled_from {
        parts.push(format!("content fits {hz} Hz"));
    }
    if let Some(b) = r.real_bits {
        parts.push(format!("only {b} bits used"));
    }
    let mut s = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            s.push_str("; ");
        }
        let _ = write!(s, "{p}");
    }
    s
}

/// Quote per RFC 4180 and defuse spreadsheet formulas (`=`, `+`, `-`, `@`, tab, CR first).
fn cell(raw: &str) -> String {
    let danger = raw.starts_with(['=', '+', '-', '@', '\t', '\r']) && raw.parse::<f64>().is_err();
    let text = if danger {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use assay_core::{AudioInfo, Verdict};

    fn report(codec: &str) -> Report {
        Report {
            info: AudioInfo {
                codec: codec.into(),
                lossless: true,
                sample_rate: 44100,
                channels: 2,
                bits: Some(16),
                frames: Some(44100 * 3),
            },
            verdict: Verdict::Clean,
            grid: None,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            spectrum: Vec::new(),
        }
    }

    #[test]
    fn quoting_and_injection() {
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(cell("@cmd"), "'@cmd");
        assert_eq!(cell("-1+2"), "'-1+2");
        assert_eq!(cell("-12.5"), "-12.5");
        assert_eq!(cell("+3"), "+3");
        assert_eq!(cell("=1,2"), "\"'=1,2\"");
    }

    #[test]
    fn rows() {
        let rows = vec![
            (PathBuf::from("/m/=evil, x.flac"), Ok(report("FLAC"))),
            (
                PathBuf::from("/m/bad.wav"),
                Err(MediaError::Damaged("cut".into())),
            ),
        ];
        let csv = to_csv(&rows);
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[1].starts_with("\"'=evil, x.flac\",/m,Clean,FLAC,44100,16,3.0,"));
        assert!(lines[2].starts_with("bad.wav,/m,Damaged,"));
        assert!(lines[2].contains("damaged: cut"));
    }
}
