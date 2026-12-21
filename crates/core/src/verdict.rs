//! The decision rule. Grid evidence wins over everything but a file that is lossy by format.
use crate::model::{AudioInfo, Cutoff, GridHit, Verdict};

/// Grid score from which a file counts as decoded from a lossy source.
pub const FAKE_SCORE: f32 = 6.5;
/// Between this and `FAKE_SCORE` the grid is a hint, not a proof (clean files stay below 3.8): often
/// a file that is lossy only in part. Two-stage score only.
pub const SUSPECT_SCORE: f32 = 4.5;
/// Single-stage fallback (no fresh audio to confirm on): the search score is a maximum over
/// every offset, so it must be higher.
pub const FALLBACK_FAKE_SCORE: f32 = 9.0;
/// A shelf under this frequency (rates up to 48 kHz) looks like an encoder lowpass.
pub const SUSPECT_CUTOFF_HZ: f32 = 20_600.0;
/// Rates above this are not grid-scanned and not judged by the shelf alone.
pub const SHELF_MAX_RATE: u32 = 48_000;

/// Everything `decide` looks at.
pub struct Evidence<'a> {
    pub info: &'a AudioInfo,
    pub grid: Option<&'a GridHit>,
    /// Grid score from which the file is Fake: `FAKE_SCORE`, or `FALLBACK_FAKE_SCORE`.
    pub fake_at: f32,
    pub cutoff: Option<&'a Cutoff>,
    pub upsampled_from: Option<u32>,
    pub real_bits: Option<u32>,
    /// At least one window with real audio was examined.
    pub usable: bool,
}

pub fn decide(e: &Evidence) -> Verdict {
    if !e.info.lossless {
        return Verdict::Lossy;
    }
    if e.grid.is_some_and(|g| g.score >= e.fake_at) {
        return Verdict::Fake;
    }
    if e.upsampled_from.is_some() || e.real_bits.is_some() {
        return Verdict::Upscaled;
    }
    if e.info.sample_rate <= SHELF_MAX_RATE && e.cutoff.is_some_and(|c| c.hz < SUSPECT_CUTOFF_HZ) {
        return Verdict::Suspect;
    }
    if e.fake_at <= FAKE_SCORE && e.grid.is_some_and(|g| g.score >= SUSPECT_SCORE) {
        return Verdict::Suspect;
    }
    if !e.usable {
        return Verdict::Unknown;
    }
    Verdict::Clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Family;

    fn info(lossless: bool) -> AudioInfo {
        AudioInfo {
            codec: "FLAC".into(),
            lossless,
            sample_rate: 44_100,
            channels: 2,
            bits: Some(16),
            frames: None,
        }
    }

    fn hit(score: f32) -> GridHit {
        GridHit {
            family: Family::Mp3,
            score,
            offset: 0,
            curve: Vec::new(),
        }
    }

    #[test]
    fn rules_in_order() {
        let i = info(true);
        let mut e = Evidence {
            info: &i,
            grid: None,
            fake_at: FAKE_SCORE,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            usable: true,
        };
        assert_eq!(decide(&e), Verdict::Clean);
        e.usable = false;
        assert_eq!(decide(&e), Verdict::Unknown);
        let c = Cutoff {
            hz: 16_000.0,
            drop_db: 30.0,
        };
        e.cutoff = Some(&c);
        assert_eq!(decide(&e), Verdict::Suspect);
        e.real_bits = Some(16);
        assert_eq!(decide(&e), Verdict::Upscaled);
        let g = hit(7.0);
        e.grid = Some(&g);
        assert_eq!(decide(&e), Verdict::Fake);
        let lossy = info(false);
        e.info = &lossy;
        assert_eq!(decide(&e), Verdict::Lossy);
        let hint = hit(5.0);
        let i3 = info(true);
        let mut e3 = Evidence {
            info: &i3,
            grid: Some(&hint),
            fake_at: FAKE_SCORE,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            usable: true,
        };
        assert_eq!(decide(&e3), Verdict::Suspect);
        // A single-stage score is a maximum over all offsets: 5 means nothing there.
        e3.fake_at = FALLBACK_FAKE_SCORE;
        assert_eq!(decide(&e3), Verdict::Clean);
        let weak = hit(3.0);
        let i2 = info(true);
        let e2 = Evidence {
            info: &i2,
            grid: Some(&weak),
            fake_at: FAKE_SCORE,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            usable: true,
        };
        assert_eq!(decide(&e2), Verdict::Clean);
    }
}
