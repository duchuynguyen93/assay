//! Texts that describe a verdict, a report or an error, plus the verdict-to-look mapping.

use assay_core::{AudioInfo, Family, Report, Verdict};
use assay_media::MediaError;
use assay_ui::theme::Tone;

use super::{fmt_khz, t, tr};

/// Colour family of a verdict.
pub fn tone(v: Verdict) -> Tone {
    match v {
        Verdict::Fake => Tone::Fake,
        Verdict::Upscaled => Tone::Upscaled,
        Verdict::Suspect => Tone::Suspect,
        Verdict::Clean => Tone::Clean,
        Verdict::Lossy => Tone::Lossy,
        Verdict::Unknown => Tone::Unknown,
    }
}

/// Icon name (always shown together with the word).
pub fn glyph(v: Verdict) -> &'static str {
    match v {
        Verdict::Fake => "circle-x",
        Verdict::Upscaled => "trending-up",
        Verdict::Suspect => "triangle-alert",
        Verdict::Clean => "circle-check",
        Verdict::Lossy => "audio-lines",
        Verdict::Unknown => "circle-help",
    }
}

pub fn verdict_label(v: Verdict) -> &'static str {
    let s = t();
    match v {
        Verdict::Fake => s.verdict_fake,
        Verdict::Upscaled => s.verdict_upscaled,
        Verdict::Suspect => s.verdict_suspect,
        Verdict::Clean => s.verdict_clean,
        Verdict::Lossy => s.verdict_lossy,
        Verdict::Unknown => s.verdict_unknown,
    }
}

/// "a" or "an" before the codec name (an MP3, an AAC, a Vorbis).
fn article(name: &str) -> &'static str {
    if name.starts_with(['A', 'M']) {
        "an"
    } else {
        "a"
    }
}

fn family(f: Family) -> &'static str {
    match f {
        Family::Mp3 => "MP3",
        Family::Aac => "AAC",
        Family::Vorbis => "Vorbis",
    }
}

fn khz_rate(rate: u32) -> String {
    let k = f64::from(rate) / 1000.0;
    if (k - k.round()).abs() < 0.005 {
        format!("{k:.0}")
    } else {
        format!("{k:.1}")
    }
}

/// "FLAC 24/96", or "MP3 44.1 kHz" when the format states no bit depth.
pub fn format_line(info: &AudioInfo) -> String {
    match info.bits {
        Some(b) => format!("{} {b}/{}", info.codec, khz_rate(info.sample_rate)),
        None => format!("{} {} kHz", info.codec, khz_rate(info.sample_rate)),
    }
}

/// Second line of a finished row: format, then the short reason.
pub fn row_detail(r: &Report) -> String {
    format!("{} · {}", format_line(&r.info), reason(r))
}

/// Short second-line reason of a row.
pub fn reason(r: &Report) -> String {
    let s = t();
    match r.verdict {
        Verdict::Fake => match &r.grid {
            Some(g) => tr!(
                format!("Dấu khung {}", family(g.family)),
                format!("{} frame grid", family(g.family))
            ),
            None => s.verdict_fake.to_owned(),
        },
        Verdict::Upscaled => upscaled_reason(r),
        Verdict::Suspect if is_weak_grid(r) => s.reason_weak_grid.to_owned(),
        Verdict::Suspect => match r.cutoff {
            Some(c) => tr!(
                format!("Cắt ở {} kHz", fmt_khz(c.hz)),
                format!("Cuts at {} kHz", fmt_khz(c.hz))
            ),
            None => s.verdict_suspect.to_owned(),
        },
        Verdict::Clean => s.reason_clean.to_owned(),
        Verdict::Lossy => s.reason_lossy.to_owned(),
        Verdict::Unknown => s.reason_unknown.to_owned(),
    }
}

fn upscaled_reason(r: &Report) -> String {
    if let (Some(real), Some(stated)) = (r.real_bits, r.info.bits) {
        return tr!(
            format!("{real} bit trong file {stated} bit"),
            format!("{real}-bit in a {stated}-bit file")
        );
    }
    match r.upsampled_from {
        Some(from) => tr!(
            format!("Nguồn {} kHz", khz_rate(from)),
            format!("{} kHz source", khz_rate(from))
        ),
        None => t().verdict_upscaled.to_owned(),
    }
}

/// Second-line text of a failed row.
pub fn error_reason(e: &MediaError) -> String {
    let s = t();
    match e {
        MediaError::Unsupported => s.err_unsupported.to_owned(),
        MediaError::Damaged(m) => format!("{}: {m}", s.err_damaged),
        MediaError::Io(m) => format!("{}: {m}", s.err_io),
    }
}

/// How sure we are, from the evidence.
fn confidence(r: &Report) -> String {
    let score = r.grid.as_ref().map_or(0.0, |g| g.score.max(0.0));
    match r.verdict {
        Verdict::Fake => {
            let (vi, en) = if score >= VERY_HIGH_SCORE {
                ("rất cao", "very high")
            } else if score >= HIGH_SCORE {
                ("cao", "high")
            } else {
                ("khá cao", "fairly high")
            };
            tr!(
                format!("Độ chắc chắn: {vi} (điểm dấu khung {score:.0})"),
                format!("Confidence: {en} (grid score {score:.0})")
            )
        }
        Verdict::Upscaled => tr!(
            "Độ chắc chắn: cao (kiểm tra chính xác trên mẫu âm thanh).".into(),
            "Confidence: high (exact check on the samples).".into()
        ),
        Verdict::Suspect if is_weak_grid(r) => tr!(
            "Độ chắc chắn: thấp đến vừa. Hãy dùng “Kiểm tra kỹ file này” để chắc hơn.".into(),
            "Confidence: low to moderate. Use “Check this file deeply” to be surer.".into()
        ),
        Verdict::Suspect => tr!(
            "Độ chắc chắn: vừa phải. Một số bản master thật và bộ chuyển đổi cũng cắt dốc như vậy, nên đây chưa phải bằng chứng."
                .into(),
            "Confidence: moderate. Some genuine masters and converters are cut this steeply too, so this is not proof."
                .into()
        ),
        Verdict::Clean => tr!(
            "Đây là kết quả của phép kiểm tra, không phải bằng chứng tuyệt đối về nguồn gốc. Nếu nguồn đã bị nén lossy rồi đổi tần số lấy mẫu (resample), Assay không nhận ra được."
                .into(),
            "This is the result of a test, not absolute proof of the file's origin. A source that was resampled after lossy coding cannot be recognised."
                .into()
        ),
        Verdict::Lossy | Verdict::Unknown => String::new(),
    }
}

/// One plain sentence on what the verdict means, and a line on how sure we are.
pub fn headline(r: &Report) -> (String, String) {
    let what = match r.verdict {
        Verdict::Fake => {
            let fam = r.grid.as_ref().map_or("lossy", |g| family(g.family));
            tr!(
                format!(
                    "Âm thanh này đã đi qua bộ giải mã {fam}, rồi mới được lưu lại dưới dạng lossless."
                ),
                format!(
                    "This audio came out of {} {fam} decoder before it was stored as lossless.",
                    article(fam)
                )
            )
        }
        Verdict::Upscaled => upscaled_sentence(r),
        Verdict::Suspect if is_weak_grid(r) => t().ev_grid_weak.to_owned(),
        Verdict::Suspect => {
            let hz = r.cutoff.map_or(0.0, |c| c.hz);
            tr!(
                format!(
                    "Phổ bị cắt dốc ở {} kHz giống một bộ mã hoá lossy, nhưng không tìm thấy dấu khung để chứng minh.",
                    fmt_khz(hz)
                ),
                format!(
                    "The spectrum is cut steeply at {} kHz like a lossy encoder does, but no frame grid was found to prove it.",
                    fmt_khz(hz)
                )
            )
        }
        Verdict::Clean => tr!(
            "Không thấy dấu vết mã hoá lossy nào trong file này.".into(),
            "No trace of lossy coding found in this file.".into()
        ),
        Verdict::Lossy => tr!(
            format!(
                "File này vốn là định dạng lossy ({}), nên không có gì để kiểm tra.",
                r.info.codec
            ),
            format!(
                "This file is a lossy format ({}) by nature, so there is nothing to verify.",
                r.info.codec
            )
        ),
        Verdict::Unknown => tr!(
            "File quá nhỏ hoặc quá ngắn để kết luận.".into(),
            "The file is too quiet or too short to judge.".into()
        ),
    };
    (what, confidence(r))
}

fn upscaled_sentence(r: &Report) -> String {
    let (mut vi, mut en) = (Vec::new(), Vec::new());
    if let Some(from) = r.upsampled_from {
        vi.push(format!(
            "chỉ vừa trong băng tần của nguồn {} kHz",
            khz_rate(from)
        ));
        en.push(format!(
            "only fits the band of a {} kHz source",
            khz_rate(from)
        ));
    }
    if let Some(bits) = r.real_bits {
        vi.push(format!("thật ra chỉ dùng {bits} bit"));
        en.push(format!("really uses only {bits} bits"));
    }
    tr!(
        format!("Được ghi là hi-res, nhưng nội dung {}.", vi.join(" và ")),
        format!("Labelled hi-res, but the content {}.", en.join(" and "))
    )
}

// ---- evidence cards ----

/// Grid score from which the confidence reads "very high" and "high".
const VERY_HIGH_SCORE: f32 = 12.0;
const HIGH_SCORE: f32 = assay_core::FAKE_SCORE;

/// Suspect that comes from a weak frame grid. A shelf at or above `SUSPECT_CUTOFF_HZ` is ordinary
/// and did not cause the verdict, so it must not be given as the reason.
pub fn is_weak_grid(r: &Report) -> bool {
    r.verdict == Verdict::Suspect
        && r.cutoff
            .is_none_or(|c| c.hz >= assay_core::SUSPECT_CUTOFF_HZ)
        && r.grid
            .as_ref()
            .is_some_and(|g| g.score >= assay_core::SUSPECT_SCORE)
}

/// The frame-grid test does not run above this sample rate.
pub const GRID_MAX_RATE: u32 = 48_000;

/// (headline value, explanation) of the frame-grid card.
pub fn grid_card(r: &Report) -> (String, String) {
    if r.info.sample_rate > GRID_MAX_RATE {
        return (super::NO_DATA.to_owned(), t().ev_grid_hires.to_owned());
    }
    let Some(g) = r.grid.as_ref() else {
        return (super::NO_DATA.to_owned(), t().ev_grid_none.to_owned());
    };
    let score = g.score.max(0.0);
    let value = format!("{} · {score:.1}", family(g.family));
    let note = tr!(
        format!(
            "Điểm {:.1} tại vị trí {} (file sạch thường quanh 0 và dưới 4,5). {}",
            score,
            g.offset,
            t().ev_grid_hint
        ),
        format!(
            "Score {:.1} at offset {} (clean files sit around 0 and below 4.5). {}",
            score,
            g.offset,
            t().ev_grid_hint
        )
    );
    (value, note)
}

pub fn cutoff_card(r: &Report) -> (String, String) {
    match r.cutoff {
        Some(c) => (
            format!("{} kHz", fmt_khz(c.hz)),
            tr!(
                format!("Mức giảm {:.0} dB ngay tại vách cắt.", c.drop_db),
                format!("The level drops {:.0} dB across the shelf.", c.drop_db)
            ),
        ),
        None => (super::NO_DATA.to_owned(), t().ev_cutoff_none.to_owned()),
    }
}

pub fn bits_card(r: &Report) -> (String, String) {
    match (r.info.bits, r.real_bits) {
        (Some(stated), Some(real)) => (
            format!("{real} / {stated} bit"),
            tr!(
                format!(
                    "Khai báo {stated} bit nhưng các bit thấp luôn bằng 0: thật ra chỉ có {real} bit."
                ),
                format!(
                    "Stated {stated}-bit, but the low bits are always zero: really only {real} bits."
                )
            ),
        ),
        (Some(stated), None) => (format!("{stated} bit"), t().ev_bits_ok.to_owned()),
        (None, _) => (super::NO_DATA.to_owned(), t().ev_bits_unknown.to_owned()),
    }
}

pub fn rate_card(r: &Report) -> (String, String) {
    let value = format!("{} kHz", khz_rate(r.info.sample_rate));
    let note = match r.upsampled_from {
        Some(from) => tr!(
            format!(
                "Nội dung dừng ở mức của nguồn {} kHz cũ hơn.",
                khz_rate(from)
            ),
            format!(
                "The content stops where an older {} kHz source would.",
                khz_rate(from)
            )
        ),
        None => t().ev_rate_ok.to_owned(),
    };
    (value, note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts::{Lang, set_lang};

    fn report(verdict: Verdict) -> Report {
        Report {
            info: AudioInfo {
                codec: "FLAC".into(),
                lossless: true,
                sample_rate: 44100,
                channels: 2,
                bits: Some(16),
                frames: Some(44100),
            },
            verdict,
            grid: None,
            cutoff: None,
            upsampled_from: None,
            real_bits: None,
            spectrum: Vec::new(),
        }
    }

    #[test]
    fn weak_grid_is_the_reason_unless_a_low_shelf_is() {
        let mut r = report(Verdict::Suspect);
        r.grid = Some(assay_core::GridHit {
            family: Family::Mp3,
            score: 5.0,
            offset: 0,
            curve: Vec::new(),
        });
        assert!(is_weak_grid(&r));
        let mut shelf = assay_core::Cutoff {
            hz: 20_900.0,
            drop_db: 25.0,
        };
        r.cutoff = Some(shelf);
        assert!(is_weak_grid(&r));
        shelf.hz = 18_000.0;
        r.cutoff = Some(shelf);
        assert!(!is_weak_grid(&r));
    }

    #[test]
    fn clean_never_claims_proof_and_says_no_trace() {
        // One test: the language is a process-wide global.
        for l in [Lang::Vi, Lang::En] {
            set_lang(l);
            let (what, sure) = headline(&report(Verdict::Clean));
            let all = format!("{what} {sure}").to_lowercase();
            assert!(
                !all.contains("proven") && !all.contains("đã chứng minh"),
                "{all}"
            );
        }
        set_lang(Lang::En);
        let (what, _) = headline(&report(Verdict::Clean));
        assert!(
            what.to_lowercase()
                .contains("no trace of lossy coding found")
        );
    }

    #[test]
    fn format_line_examples() {
        let mut r = report(Verdict::Clean);
        r.info.bits = Some(24);
        r.info.sample_rate = 96000;
        assert_eq!(format_line(&r.info), "FLAC 24/96");
        r.info.bits = None;
        r.info.sample_rate = 44100;
        assert_eq!(format_line(&r.info), "FLAC 44.1 kHz");
    }
}
