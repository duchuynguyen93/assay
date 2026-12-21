//! `--demo`: about 40 fake rows of every state and a synthetic spectrogram, no disk access.
//! Used for screenshots and for trying the UI without a music folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use assay_core::{AudioInfo, Cutoff, Family, GridHit, Report, Spectrogram, Verdict};
use assay_media::MediaError;

use crate::model::{EntryState, List};

const ROWS_TOTAL: usize = 40;
const SPECTRUM_BINS: usize = 513;
const SECONDS: f64 = 215.0;

/// What one demo row is.
struct Profile {
    ext: &'static str,
    codec: &'static str,
    bits: Option<u32>,
    rate: u32,
    verdict: Verdict,
    cutoff: Option<f32>,
    real_bits: Option<u32>,
    from: Option<u32>,
    grid: Option<(Family, f32)>,
}

impl Profile {
    fn new(
        ext: &'static str,
        codec: &'static str,
        bits: Option<u32>,
        rate: u32,
        verdict: Verdict,
    ) -> Self {
        Self {
            ext,
            codec,
            bits,
            rate,
            verdict,
            cutoff: None,
            real_bits: None,
            from: None,
            grid: None,
        }
    }
}

fn profile(i: usize) -> Profile {
    let flac = |bits, rate, v| Profile::new("flac", "FLAC", Some(bits), rate, v);
    match i % 10 {
        0 => flac(16, 44100, Verdict::Clean),
        1 => Profile {
            cutoff: Some(16_000.0),
            ..flac(16, 44100, Verdict::Suspect)
        },
        2 => Profile {
            cutoff: Some(20_000.0),
            grid: Some((Family::Mp3, 38.0)),
            ..flac(16, 44100, Verdict::Fake)
        },
        3 => Profile {
            real_bits: Some(16),
            ..flac(24, 96000, Verdict::Upscaled)
        },
        4 => flac(24, 96000, Verdict::Clean),
        5 => Profile {
            cutoff: Some(16_000.0),
            ..Profile::new("mp3", "MP3", None, 44100, Verdict::Lossy)
        },
        6 => Profile {
            cutoff: Some(17_500.0),
            grid: Some((Family::Aac, 14.0)),
            ..Profile::new("m4a", "ALAC", Some(16), 44100, Verdict::Fake)
        },
        7 => flac(16, 44100, Verdict::Unknown),
        8 => Profile::new("dsf", "DSD", None, 2_822_400, Verdict::Unknown),
        _ => Profile::new("m4a", "ALAC", Some(24), 48000, Verdict::Clean),
    }
}

fn title(i: usize) -> &'static str {
    const T: [&str; 10] = [
        "Opening Night",
        "Glass Harbour",
        "Neon Rain",
        "Hollow Crown",
        "Slow Light",
        "Paper Moon",
        "Tidal Wire",
        "Quiet Room",
        "Old Tape",
        "Amber Road",
    ];
    T[i % 10]
}

fn file_name(i: usize, ext: &str) -> String {
    format!("{:02} - {}.{ext}", i + 1, title(i))
}

/// Profile of the row whose file name starts with the number `NN - `.
fn profile_of(path: &Path) -> Profile {
    let n = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.split(' ').next())
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1);
    profile(n.saturating_sub(1))
}

fn spectrum(rate: u32, cutoff: Option<f32>) -> Vec<f32> {
    let nyquist = rate as f32 / 2.0;
    (0..SPECTRUM_BINS)
        .map(|b| {
            let hz = nyquist * b as f32 / (SPECTRUM_BINS - 1) as f32;
            let base = -28.0 - 62.0 * (hz / nyquist.min(24_000.0)).clamp(0.0, 1.0).powf(0.6);
            match cutoff {
                Some(c) if hz > c => base - 55.0,
                _ => base,
            }
        })
        .collect()
}

fn grid_curve(hop: usize, win: usize, score: f32) -> Vec<f32> {
    (0..hop)
        .map(|o| {
            let noise = ((o * 7919 + 13) % 97) as f32 / 97.0 * 3.0;
            if o == win { score } else { noise }
        })
        .collect()
}

fn report(i: usize) -> Report {
    let p = profile(i);
    let hop = match p.grid {
        Some((Family::Aac | Family::Vorbis, _)) => 1024,
        _ => 576,
    };
    Report {
        info: AudioInfo {
            codec: p.codec.into(),
            lossless: p.verdict != Verdict::Lossy,
            sample_rate: p.rate,
            channels: 2,
            bits: p.bits,
            frames: Some((SECONDS * f64::from(p.rate)) as u64),
        },
        verdict: p.verdict,
        grid: p.grid.map(|(family, score)| GridHit {
            family,
            score,
            offset: 211,
            curve: grid_curve(hop, 211, score),
        }),
        cutoff: p.cutoff.map(|hz| Cutoff { hz, drop_db: 54.0 }),
        upsampled_from: p.from,
        real_bits: p.real_bits,
        spectrum: spectrum(p.rate.min(96_000), p.cutoff),
    }
}

/// Fill the list with every kind of row. The caller rebuilds the index.
pub fn fill(list: &mut List) {
    let paths: Vec<PathBuf> = (0..ROWS_TOTAL)
        .map(|i| {
            let ext = if i >= 30 { "flac" } else { profile(i).ext };
            PathBuf::from("/Music/Demo Album").join(file_name(i, ext))
        })
        .collect();
    list.add(paths);
    for i in 0..ROWS_TOTAL {
        let state = match i {
            0..=29 if profile(i).verdict == Verdict::Unknown && profile(i).ext == "dsf" => {
                EntryState::Failed(MediaError::Unsupported)
            }
            0..=29 => EntryState::Done(Arc::new(report(i))),
            30..=32 => EntryState::Queued,
            33 | 34 => EntryState::Scanning,
            35 => EntryState::Failed(MediaError::Damaged("unexpected end of file".into())),
            36 => EntryState::Failed(MediaError::Io("permission denied".into())),
            37 | 38 => EntryState::Stopped,
            _ => {
                let mut r = report(3);
                r.info.sample_rate = 192_000;
                r.info.bits = Some(24);
                r.upsampled_from = Some(48_000);
                r.real_bits = None;
                EntryState::Done(Arc::new(r))
            }
        };
        list.set_state(i, state);
    }
}

/// A made-up spectrogram: harmonic bands over a falling noise floor, shelf at the cutoff.
pub fn synthetic(path: &Path, cols: usize, rows: usize) -> Spectrogram {
    let p = profile_of(path);
    let rate = p.rate.min(96_000);
    let nyquist = rate as f32 / 2.0;
    let cutoff = p.cutoff.unwrap_or(nyquist);
    let mut db = vec![-120.0f32; cols * rows];
    for c in 0..cols {
        let t = c as f32 / cols as f32;
        // Phrases of loud and quiet every few seconds.
        let level = -6.0 - 14.0 * ((t * 23.0).sin() * 0.5 + 0.5);
        for r in 0..rows {
            let f = r as f32 / (rows - 1) as f32;
            let hz = f * nyquist;
            let mut v = level - 8.0 - 70.0 * f.powf(0.55);
            let harmonic = ((hz / (180.0 + 40.0 * (t * 9.0).sin())).fract() - 0.5).abs();
            v += 14.0 * (1.0 - 2.0 * harmonic).max(0.0).powi(4) * (1.0 - f).powi(2);
            v += ((c * 31 + r * 17) % 11) as f32 - 5.0;
            if hz > cutoff {
                v -= 60.0;
            }
            db[c * rows + r] = v.clamp(-120.0, 0.0);
        }
    }
    Spectrogram {
        cols,
        rows,
        db,
        sample_rate: rate,
        seconds: SECONDS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_every_state_and_row_two_is_fake() {
        let mut l = List::default();
        fill(&mut l);
        l.rebuild();
        assert_eq!(l.len(), ROWS_TOTAL);
        let e = l.entry(2).unwrap();
        assert_eq!(e.report().unwrap().verdict, Verdict::Fake);
        let states = (0..ROWS_TOTAL)
            .filter_map(|i| l.entry(i))
            .map(|e| std::mem::discriminant(&e.state))
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(states.len(), 5);
    }

    #[test]
    fn synthetic_spectrogram_has_the_asked_size() {
        let s = synthetic(Path::new("/x/03 - Neon Rain.flac"), 40, 20);
        assert_eq!((s.cols, s.rows, s.db.len()), (40, 20, 800));
    }
}
