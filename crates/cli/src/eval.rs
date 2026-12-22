//! `assay-cli eval`: detection table over a labelled corpus. Clean files are `<name>.wav` in the
//! reference folder, transcodes are `<name>@<codec>.wav` in the encoded folder.
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "command line output"
)]
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

use assay_core::{Depth, Verdict};
use assay_media::{MediaError, ScanEvent, scan};

/// Results for one codec tag.
#[derive(Default)]
struct Group {
    fake: usize,
    suspect: usize,
    /// (grid score, file) for every checked file.
    scores: Vec<(f32, PathBuf)>,
}

fn wavs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        .collect();
    v.sort();
    v
}

/// Tag of a file: the text after the last `@` in its stem, or `clean` without one.
fn tag(path: &Path, clean_dir: bool) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match stem.rsplit_once('@') {
        Some((_, t)) if !clean_dir => t.to_string(),
        _ => "clean".to_string(),
    }
}

pub fn run(ref_dir: &Path, enc_dir: &Path, depth: Depth) -> ExitCode {
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    for p in wavs(ref_dir) {
        files.push((p.clone(), tag(&p, true)));
    }
    for p in wavs(enc_dir) {
        files.push((p.clone(), tag(&p, false)));
    }
    if files.is_empty() {
        eprintln!(
            "no .wav files in {} or {}",
            ref_dir.display(),
            enc_dir.display()
        );
        return ExitCode::from(1);
    }
    let (tx, rx) = mpsc::channel();
    let list: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
    scan(list, depth, Arc::new(AtomicBool::new(false)), move |e| {
        let _ = tx.send(e);
    });
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut failed: Vec<(PathBuf, MediaError)> = Vec::new();
    while let Ok(ev) = rx.recv() {
        match ev {
            ScanEvent::Started(_) => {}
            ScanEvent::Done(i, _, Ok(r)) => {
                let (path, t) = &files[i];
                let g = groups.entry(t.clone()).or_default();
                match r.verdict {
                    Verdict::Fake => g.fake += 1,
                    Verdict::Suspect => g.suspect += 1,
                    _ => {}
                }
                g.scores
                    .push((r.grid.as_ref().map_or(0.0, |h| h.score), path.clone()));
            }
            ScanEvent::Done(i, _, Err(e)) => failed.push((files[i].0.clone(), e)),
            ScanEvent::Finished { .. } => break,
        }
    }
    println!("| codec | n | Fake | Suspect | Clean/other | lowest grid | median grid |");
    println!("|---|---:|---:|---:|---:|---:|---:|");
    // `clean` first, then the codecs alphabetically.
    let order = groups
        .keys()
        .filter(|k| *k == "clean")
        .chain(groups.keys().filter(|k| *k != "clean"));
    for k in order {
        let g = &groups[k];
        let mut s: Vec<f32> = g.scores.iter().map(|(v, _)| *v).collect();
        s.sort_by(f32::total_cmp);
        let n = s.len();
        let median = if n == 0 {
            0.0
        } else {
            (s[(n - 1) / 2] + s[n / 2]) / 2.0
        };
        println!(
            "| {k} | {n} | {} | {} | {} | {:.2} | {median:.2} |",
            g.fake,
            g.suspect,
            n - g.fake - g.suspect,
            s.first().copied().unwrap_or(0.0)
        );
    }
    if let Some(top) = groups
        .get("clean")
        .and_then(|g| g.scores.iter().max_by(|a, b| a.0.total_cmp(&b.0)))
    {
        println!(
            "\nclean file with the highest grid score: {:.2}  {}",
            top.0,
            top.1.display()
        );
    }
    for (p, e) in &failed {
        println!("failed: {}: {e}", p.display());
    }
    ExitCode::SUCCESS
}
