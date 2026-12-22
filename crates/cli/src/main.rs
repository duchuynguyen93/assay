//! `assay-cli`: check audio files from the command line.
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "command line output"
)]
mod eval;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use assay_core::{Depth, Report, Verdict};
use assay_media::{MediaError, ScanEvent, collect, scan, to_csv};

const USAGE: &str = "usage: assay-cli [--deep] [--csv out.csv] <paths...>\n       assay-cli eval [--deep] <ref_dir> <enc_dir>";

struct Args {
    depth: Depth,
    csv: Option<PathBuf>,
    paths: Vec<PathBuf>,
}

/// Flags and paths; `Err` carries the message to show.
fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        depth: Depth::Quick,
        csv: None,
        paths: Vec::new(),
    };
    let mut args = args;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--deep" => out.depth = Depth::Deep,
            "--csv" => {
                out.csv = Some(PathBuf::from(args.next().ok_or("--csv needs a file name")?));
            }
            "-h" | "--help" => return Err(String::new()),
            f if f.starts_with("--") => return Err(format!("unknown option {f}")),
            _ => out.paths.push(PathBuf::from(a)),
        }
    }
    Ok(out)
}

fn main() -> ExitCode {
    let mut argv = std::env::args().skip(1).peekable();
    let is_eval = argv.peek().is_some_and(|a| a == "eval");
    if is_eval {
        argv.next();
    }
    let args = match parse(argv) {
        Ok(a) => a,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    if is_eval {
        return match args.paths.as_slice() {
            [r, e] => eval::run(r, e, args.depth),
            _ => {
                eprintln!("{USAGE}");
                ExitCode::from(2)
            }
        };
    }
    check(args)
}

fn check(args: Args) -> ExitCode {
    if args.paths.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let files = collect(&args.paths);
    if files.is_empty() {
        eprintln!("no audio files found");
        return ExitCode::from(1);
    }
    let total = files.len();
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    scan(
        files.clone(),
        args.depth,
        Arc::new(AtomicBool::new(false)),
        move |e| {
            // The receiver lives until Finished; a failed send just means we are shutting down.
            let _ = tx.send(e);
        },
    );
    let mut results: Vec<Option<Result<Box<Report>, MediaError>>> = vec![None; total];
    let mut done = 0;
    while let Ok(ev) = rx.recv() {
        match ev {
            ScanEvent::Started(_) => {}
            ScanEvent::Done(i, _, res) => {
                done += 1;
                println!("[{done}/{total}] {}", line(&files[i], &res));
                results[i] = Some(res);
            }
            ScanEvent::Finished { .. } => break,
        }
    }
    let secs = start.elapsed().as_secs_f64();
    let rows: Vec<_> = files
        .into_iter()
        .zip(results)
        .map(|(p, r)| {
            (
                p,
                r.unwrap_or_else(|| Err(MediaError::Damaged("not checked".into())))
                    .map(|b| *b),
            )
        })
        .collect();
    summary(&rows, secs);
    if let Some(path) = &args.csv {
        match std::fs::write(path, to_csv(&rows)) {
            Ok(()) => println!("wrote {}", path.display()),
            Err(e) => {
                eprintln!("cannot write {}: {e}", path.display());
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}

fn line(path: &std::path::Path, res: &Result<Box<Report>, MediaError>) -> String {
    match res {
        Ok(r) => {
            let i = &r.info;
            let bits = i.bits.map_or(String::new(), |b| format!("/{b}"));
            let score = r
                .grid
                .as_ref()
                .map_or(String::new(), |g| format!(" grid={:.1}", g.score));
            let cut = r
                .cutoff
                .map_or(String::new(), |c| format!(" cutoff={:.0}Hz", c.hz));
            format!(
                "{:<9} {} {}{}{score}{cut}  {}",
                format!("{:?}", r.verdict),
                i.codec,
                i.sample_rate,
                bits,
                path.display()
            )
        }
        Err(e) => format!("{:<9} {e}  {}", "ERROR", path.display()),
    }
}

fn summary(rows: &[(PathBuf, Result<Report, MediaError>)], secs: f64) {
    let mut counts: std::collections::BTreeMap<Verdict, usize> = Default::default();
    let mut errors = 0;
    for (_, r) in rows {
        match r {
            Ok(r) => *counts.entry(r.verdict).or_default() += 1,
            Err(_) => errors += 1,
        }
    }
    println!(
        "\n{} files in {secs:.1} s ({:.1} files/s)",
        rows.len(),
        rows.len() as f64 / secs.max(1e-9)
    );
    for (v, n) in counts {
        println!("  {v:?}: {n}");
    }
    if errors > 0 {
        println!("  errors: {errors}");
    }
}
