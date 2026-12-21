//! Reader tests: exact samples, accurate seeking, truncated files.
#![allow(clippy::unwrap_used, reason = "test helpers")]
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use assay_media::{MediaError, Reader};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Deterministic pseudo-random i32 in `-(2^(bits-1))..2^(bits-1)`.
fn noise(n: usize, bits: u32, seed: u64) -> Vec<i32> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((x >> 33) as i64 % (1i64 << (bits - 1))) as i32
        })
        .collect()
}

/// Canonical PCM WAV, interleaved samples.
fn write_wav(path: &Path, rate: u32, ch: u16, bits: u16, samples: &[i32]) {
    let width = usize::from(bits / 8);
    let data_len = samples.len() * width;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + data_len as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(ch.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * u32::from(ch) * width as u32).to_le_bytes());
    b.extend((ch * (bits / 8)).to_le_bytes());
    b.extend(bits.to_le_bytes());
    b.extend(b"data");
    b.extend((data_len as u32).to_le_bytes());
    for s in samples {
        b.extend(&s.to_le_bytes()[..width]);
    }
    std::fs::write(path, b).unwrap();
}

fn decode_all(r: &mut Reader) -> Vec<Vec<f32>> {
    let mut all: Vec<Vec<f32>> = Vec::new();
    r.for_each_block(&AtomicBool::new(false), |b| {
        all.resize_with(b.len(), Vec::new);
        for (d, s) in all.iter_mut().zip(b) {
            d.extend_from_slice(s);
        }
    })
    .unwrap();
    all
}

/// Every offset checked is compared with the same slice of a full decode.
fn check_segments(path: &Path, offsets: &[(u64, usize)]) {
    let mut r = Reader::open(path).unwrap();
    let full = decode_all(&mut r);
    let total = full[0].len();
    for &(start, len) in offsets {
        let seg = r.read_segment(start, len).unwrap();
        assert_eq!(seg.start, start, "{path:?} start {start}");
        let want = len.min(total.saturating_sub(start as usize));
        assert_eq!(seg.channels.len(), full.len());
        for (c, got) in seg.channels.iter().enumerate() {
            assert_eq!(got.len(), want, "{path:?} len at {start}");
            assert!(
                got[..] == full[c][start as usize..start as usize + want],
                "{path:?} channel {c} differs at {start}"
            );
        }
    }
}

const OFFSETS: &[(u64, usize)] = &[
    (0, 1000),
    (1, 4096),
    (4095, 3),
    (4096, 4096),
    (4097, 100),
    (5000, 2000),
    (7000, 5000),
    (7999, 10),
];

#[test]
fn wav_16_and_24_exact_and_seekable() {
    let dir = tempfile::tempdir().unwrap();
    for bits in [16u16, 24] {
        let n = 30_000;
        let samples = noise(n * 2, u32::from(bits), 9);
        let p = dir.path().join(format!("t{bits}.wav"));
        write_wav(&p, 44100, 2, bits, &samples);
        let mut r = Reader::open(&p).unwrap();
        let info = r.info().clone();
        assert!(info.lossless);
        assert_eq!(info.codec, "PCM");
        assert_eq!(
            (info.bits, info.channels, info.frames),
            (Some(u32::from(bits)), 2, Some(n as u64))
        );
        let scale = 2f64.powi(i32::from(bits) - 1);
        let full = decode_all(&mut r);
        for (i, s) in samples.iter().enumerate() {
            let want = (f64::from(*s) / scale) as f32;
            assert_eq!(full[i % 2][i / 2], want, "sample {i} at {bits} bits");
        }
        check_segments(
            &p,
            &[(0, 777), (1, 4096), (12_345, 6789), (29_990, 100), (17, 1)],
        );
    }
}

#[test]
fn flac_and_alac_are_exact_and_agree() {
    for (flac, alac, bits) in [("s16.flac", "s16.m4a", 16), ("s24.flac", "s24.m4a", 24)] {
        let mut f = Reader::open(&fixture(flac)).unwrap();
        let mut a = Reader::open(&fixture(alac)).unwrap();
        assert_eq!(
            (f.info().codec.as_str(), f.info().bits),
            ("FLAC", Some(bits))
        );
        assert_eq!(
            (a.info().codec.as_str(), a.info().lossless, a.info().bits),
            ("ALAC", true, Some(bits))
        );
        assert_eq!(f.info().frames, Some(8000));
        assert_eq!(a.info().frames, Some(8000));
        let (df, da) = (decode_all(&mut f), decode_all(&mut a));
        assert_eq!(
            df, da,
            "same source in two lossless codecs must decode identically"
        );
        let scale = 2f32.powi(bits as i32 - 1);
        for v in df.iter().flatten() {
            let x = *v * scale;
            assert_eq!(x, x.round(), "{flac}: {v} is not a whole number of LSBs");
        }
        // Not silent, uses the full width.
        assert!(df[0].iter().any(|v| v.abs() > 0.2));
        check_segments(&fixture(flac), OFFSETS);
        check_segments(&fixture(alac), OFFSETS);
    }
}

#[test]
fn segment_past_end_is_empty_not_error() {
    let mut r = Reader::open(&fixture("s16.flac")).unwrap();
    let seg = r.read_segment(9000, 100).unwrap();
    assert!(seg.channels.first().is_none_or(Vec::is_empty));
}

#[test]
fn truncated_flac_returns_what_decodes() {
    let src = std::fs::read(fixture("s16.flac")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("cut.flac");
    std::fs::write(&p, &src[..src.len() * 6 / 10]).unwrap();
    let mut r = Reader::open(&p).unwrap();
    let got = decode_all(&mut r);
    assert!(
        got[0].len() > 1000 && got[0].len() < 8000,
        "got {}",
        got[0].len()
    );
    let seg = r.read_segment(100, 500).unwrap();
    assert_eq!(seg.channels[0].len(), 500);
}

#[test]
fn nothing_decodable_is_an_error() {
    let src = std::fs::read(fixture("s16.flac")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    // Only the header: opens or fails, but never panics and never claims success with audio.
    let p = dir.path().join("head.flac");
    std::fs::write(&p, &src[..80]).unwrap();
    match Reader::open(&p) {
        Err(_) => {}
        Ok(mut r) => {
            let mut n = 0;
            let res = r.for_each_block(&AtomicBool::new(false), |b| n += b[0].len());
            assert!(
                n == 0 && matches!(res, Err(MediaError::Damaged(_))),
                "n={n} res={res:?}"
            );
        }
    }
    let junk = dir.path().join("junk.flac");
    std::fs::write(&junk, b"this is not audio at all, just text").unwrap();
    assert!(Reader::open(&junk).is_err());
    let fake_ape = dir.path().join("x.ape");
    std::fs::write(&fake_ape, b"MAC \x00\x00\x00\x00 garbage").unwrap();
    assert!(Reader::open(&fake_ape).is_err());
    assert!(matches!(
        Reader::open(&dir.path().join("missing.wav")),
        Err(MediaError::Io(_))
    ));
}

#[test]
fn wavpack_roundtrip_and_segments() {
    let n = 30_000;
    let samples = noise(n * 2, 16, 3);
    let params = wavicle::EncodeParams {
        channels: 2,
        sample_rate: 44100,
        bits_per_sample: 16,
    };
    let bytes = wavicle::encode_int(params, &samples).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.wv");
    std::fs::write(&p, &bytes).unwrap();
    let mut r = Reader::open(&p).unwrap();
    let info = r.info().clone();
    assert_eq!(
        (info.codec.as_str(), info.lossless, info.bits),
        ("WavPack", true, Some(16))
    );
    assert_eq!(info.frames, Some(n as u64));
    let full = decode_all(&mut r);
    for (i, s) in samples.iter().enumerate() {
        assert_eq!(full[i % 2][i / 2], f32::from(*s as i16) / 32768.0);
    }
    check_segments(&p, &[(0, 100), (1, 4096), (12_345, 6789), (29_990, 100)]);
}
