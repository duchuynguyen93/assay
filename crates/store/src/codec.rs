//! A [`Report`] as a compact versioned blob, about 3 KB. Verdict and measured facts are exact.
//! The average spectrum keeps at most [`SPECTRUM_MAX`] points in 0.5 dB steps, and the grid
//! curve is 16-bit fixed point. A blob that does not parse exactly is not a result.

use assay_core::{AudioInfo, Cutoff, Family, GridHit, Report, Verdict};

const FORMAT: u8 = 1;
pub(crate) const SPECTRUM_MAX: usize = 1024;
/// Lowest level kept; the highest is 0 dBFS.
const DB_FLOOR: f32 = -127.5;
/// Grid scores are z-scores: 1/64 steps reach about +-512.
const CURVE_SCALE: f32 = 64.0;
const CURVE_MAX: usize = 4096;
const CODEC_MAX: usize = 64;

pub(crate) fn encode(r: &Report) -> Vec<u8> {
    let mut b = vec![FORMAT];
    let codec = r.info.codec.as_bytes();
    let codec = &codec[..codec.len().min(CODEC_MAX)];
    b.push(codec.len() as u8);
    b.extend_from_slice(codec);
    b.push(u8::from(r.info.lossless));
    b.extend(r.info.sample_rate.to_le_bytes());
    b.extend(r.info.channels.to_le_bytes());
    put_opt(&mut b, r.info.bits.map(u32::to_le_bytes));
    put_opt(&mut b, r.info.frames.map(u64::to_le_bytes));
    b.push(match r.verdict {
        Verdict::Fake => 0,
        Verdict::Upscaled => 1,
        Verdict::Suspect => 2,
        Verdict::Clean => 3,
        Verdict::Lossy => 4,
        Verdict::Unknown => 5,
    });
    match &r.grid {
        None => b.push(0),
        Some(g) => {
            b.push(1);
            b.push(match g.family {
                Family::Mp3 => 0,
                Family::Aac => 1,
                Family::Vorbis => 2,
            });
            b.extend(g.score.to_le_bytes());
            b.extend(g.offset.to_le_bytes());
            let curve = &g.curve[..g.curve.len().min(CURVE_MAX)];
            b.extend((curve.len() as u16).to_le_bytes());
            for v in curve {
                // `as` saturates and turns NaN into 0.
                b.extend(((v * CURVE_SCALE).round() as i16).to_le_bytes());
            }
        }
    }
    match r.cutoff {
        None => b.push(0),
        Some(c) => {
            b.push(1);
            b.extend(c.hz.to_le_bytes());
            b.extend(c.drop_db.to_le_bytes());
        }
    }
    put_opt(&mut b, r.upsampled_from.map(u32::to_le_bytes));
    put_opt(&mut b, r.real_bits.map(u32::to_le_bytes));
    let spectrum = reduce(&r.spectrum);
    b.extend((spectrum.len() as u16).to_le_bytes());
    b.extend(spectrum.iter().map(|db| {
        // NaN ends up as 0, the floor.
        ((db.clamp(DB_FLOOR, 0.0) - DB_FLOOR) * 2.0).round() as u8
    }));
    b
}

fn put_opt<const N: usize>(b: &mut Vec<u8>, v: Option<[u8; N]>) {
    match v {
        None => b.push(0),
        Some(bytes) => {
            b.push(1);
            b.extend(bytes);
        }
    }
}

/// At most [`SPECTRUM_MAX`] points spanning the same 0 Hz to Nyquist: output `k` is the mean (in
/// dB) of the input bins nearest to its frequency.
fn reduce(spectrum: &[f32]) -> Vec<f32> {
    let n = spectrum.len();
    if n <= SPECTRUM_MAX {
        return spectrum.to_vec();
    }
    let scale = (SPECTRUM_MAX - 1) as f64 / (n - 1) as f64;
    let mut sum = vec![0.0f64; SPECTRUM_MAX];
    let mut count = vec![0u32; SPECTRUM_MAX];
    for (i, db) in spectrum.iter().enumerate() {
        let k = ((i as f64 * scale).round() as usize).min(SPECTRUM_MAX - 1);
        // Clamped first so that one -inf bin cannot drag its whole group down.
        sum[k] += f64::from(db.max(DB_FLOOR));
        count[k] += 1;
    }
    sum.iter()
        .zip(count)
        .map(|(s, c)| (s / f64::from(c.max(1))) as f32)
        .collect()
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    fn u8(&mut self) -> Option<u8> {
        self.array::<1>().map(|a| a[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn f32(&mut self) -> Option<f32> {
        self.array().map(f32::from_le_bytes)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn opt<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        if self.flag()? {
            f(self).map(Some)
        } else {
            Some(None)
        }
    }
}

/// `None` for anything this version did not write.
pub(crate) fn decode(blob: &[u8]) -> Option<Report> {
    let mut r = Reader(blob);
    if r.u8()? != FORMAT {
        return None;
    }
    let len = usize::from(r.u8()?);
    if len > CODEC_MAX {
        return None;
    }
    let codec = String::from_utf8_lossy(r.bytes(len)?).into_owned();
    let info = AudioInfo {
        codec,
        lossless: r.flag()?,
        sample_rate: r.u32()?,
        channels: r.u16()?,
        bits: r.opt(Reader::u32)?,
        frames: r.opt(Reader::u64)?,
    };
    let verdict = match r.u8()? {
        0 => Verdict::Fake,
        1 => Verdict::Upscaled,
        2 => Verdict::Suspect,
        3 => Verdict::Clean,
        4 => Verdict::Lossy,
        5 => Verdict::Unknown,
        _ => return None,
    };
    let grid = r.opt(|r| {
        let family = match r.u8()? {
            0 => Family::Mp3,
            1 => Family::Aac,
            2 => Family::Vorbis,
            _ => return None,
        };
        let score = r.f32()?;
        let offset = r.u32()?;
        let len = usize::from(r.u16()?);
        if len > CURVE_MAX {
            return None;
        }
        let curve = r
            .bytes(len * 2)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| f32::from(i16::from_le_bytes(*c)) / CURVE_SCALE)
            .collect();
        Some(GridHit {
            family,
            score,
            offset,
            curve,
        })
    })?;
    let cutoff = r.opt(|r| {
        Some(Cutoff {
            hz: r.f32()?,
            drop_db: r.f32()?,
        })
    })?;
    let upsampled_from = r.opt(Reader::u32)?;
    let real_bits = r.opt(Reader::u32)?;
    let len = usize::from(r.u16()?);
    if len > SPECTRUM_MAX {
        return None;
    }
    let spectrum = r
        .bytes(len)?
        .iter()
        .map(|v| f32::from(*v) / 2.0 + DB_FLOOR)
        .collect();
    r.0.is_empty().then_some(Report {
        info,
        verdict,
        grid,
        cutoff,
        upsampled_from,
        real_bits,
        spectrum,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample(bins: usize, curve: usize) -> Report {
        Report {
            info: AudioInfo {
                codec: "FLAC".into(),
                lossless: true,
                sample_rate: 96_000,
                channels: 2,
                bits: Some(24),
                frames: Some(123_456_789),
            },
            verdict: Verdict::Fake,
            grid: Some(GridHit {
                family: Family::Vorbis,
                score: 37.123_45,
                offset: 1011,
                curve: (0..curve).map(|i| (i as f32 * 0.37).sin() * 9.0).collect(),
            }),
            cutoff: Some(Cutoff {
                hz: 19_987.5,
                drop_db: 41.3,
            }),
            upsampled_from: Some(44_100),
            real_bits: Some(16),
            spectrum: (0..bins).map(|i| -130.0 * i as f32 / bins as f32).collect(),
        }
    }

    #[test]
    fn round_trip_keeps_facts_exact_and_curves_close() {
        let a = sample(4097, 1024);
        let blob = encode(&a);
        assert!(blob.len() < 3200, "{} bytes", blob.len());
        let b = decode(&blob).unwrap();
        assert_eq!(b.info, a.info);
        assert_eq!(b.verdict, a.verdict);
        assert_eq!(b.cutoff, a.cutoff);
        assert_eq!(b.upsampled_from, a.upsampled_from);
        assert_eq!(b.real_bits, a.real_bits);
        let (ga, gb) = (a.grid.unwrap(), b.grid.unwrap());
        assert_eq!(
            (gb.family, gb.score, gb.offset),
            (ga.family, ga.score, ga.offset)
        );
        assert_eq!(gb.curve.len(), ga.curve.len());
        for (x, y) in ga.curve.iter().zip(&gb.curve) {
            assert!((x - y).abs() <= 1.0 / 128.0, "{x} {y}");
        }
        assert_eq!(b.spectrum.len(), SPECTRUM_MAX);
        // A straight line stays on its place in frequency: compare at the same fraction of
        // Nyquist, away from the floor and the half-width groups at both ends.
        let n = a.spectrum.len();
        for k in 2..SPECTRUM_MAX - 2 {
            let f = k as f32 / (SPECTRUM_MAX - 1) as f32;
            let want = -130.0 * (f * (n - 1) as f32) / n as f32;
            if want > -126.0 {
                let got = b.spectrum[k];
                assert!((got - want).abs() <= 0.35, "point {k}: {got} {want}");
            }
        }
    }

    #[test]
    fn short_spectrum_is_only_quantised_and_extremes_saturate() {
        let mut a = sample(5, 3);
        a.spectrum = vec![0.0, -12.3, f32::NEG_INFINITY, 6.0, f32::NAN];
        a.grid.as_mut().unwrap().curve = vec![1e9, -1e9, f32::NAN];
        let b = decode(&encode(&a)).unwrap();
        assert_eq!(b.spectrum, [0.0, -12.5, -127.5, 0.0, -127.5]);
        assert_eq!(
            b.grid.unwrap().curve,
            [32767.0 / CURVE_SCALE, -32768.0 / CURVE_SCALE, 0.0]
        );
    }

    #[test]
    fn absent_parts_stay_absent() {
        let mut a = sample(0, 0);
        a.grid = None;
        a.cutoff = None;
        a.upsampled_from = None;
        a.real_bits = None;
        a.info.bits = None;
        a.info.frames = None;
        assert_eq!(decode(&encode(&a)).unwrap(), a);
    }

    #[test]
    fn malformed_blobs_are_rejected_without_panic() {
        let blob = encode(&sample(2048, 576));
        for cut in 0..blob.len() {
            assert!(decode(&blob[..cut]).is_none(), "cut at {cut}");
        }
        let mut longer = blob.clone();
        longer.push(0);
        assert!(decode(&longer).is_none());
        let mut newer = blob.clone();
        newer[0] = FORMAT + 1;
        assert!(decode(&newer).is_none());
        // Any damaged byte must give a result or nothing, never a panic.
        for i in 0..blob.len() {
            let mut bad = blob.clone();
            bad[i] = 0xFF;
            let _ = decode(&bad);
        }
        assert!(decode(&[FORMAT, 200]).is_none());
    }
}
