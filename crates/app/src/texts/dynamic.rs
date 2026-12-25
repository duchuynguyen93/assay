//! Strings with parameters that do not depend on a verdict.

use super::tr;

/// `m:ss.s` for a time position, `h:mm:ss` past an hour.
pub fn fmt_time(secs: f64) -> String {
    let secs = secs.max(0.0);
    let total = secs as u64;
    if total >= 3600 {
        format!("{}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
    } else {
        format!("{}:{:04.1}", total / 60, secs % 60.0)
    }
}

/// Frequency in kHz with one decimal.
pub fn fmt_khz(hz: f32) -> String {
    format!("{:.1}", hz / 1000.0)
}

/// Supported extensions as "FLAC · M4A · ...", straight from the folder walker.
pub fn formats_line() -> String {
    assay_media::EXTENSIONS
        .iter()
        .map(|e| e.to_uppercase())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn progress_walking() -> String {
    tr!("Đang tìm file…".into(), "Looking for files…".into())
}

pub fn progress_running(done: usize, total: usize) -> String {
    tr!(
        format!("Đang quét {done}/{total}"),
        format!("Scanning {done} of {total}")
    )
}

pub fn progress_stopped(done: usize, total: usize) -> String {
    tr!(
        format!("Đã dừng · {done}/{total}"),
        format!("Stopped · {done} of {total}")
    )
}

pub fn progress_done(total: usize, remembered: usize) -> String {
    let done = tr!(
        format!("Xong · {total} file"),
        format!("Done · {total} files")
    );
    if remembered == 0 {
        return done;
    }
    let known = tr!(
        format!("{remembered} đã nhớ"),
        format!("{remembered} remembered")
    );
    format!("{done} ({known})")
}

/// A row's second line with a note in front of it.
pub fn noted(note: &str, detail: &str) -> String {
    format!("{note} · {detail}")
}

pub fn check_again(n: usize) -> String {
    tr!(
        format!("Kiểm lại {n} file"),
        if n == 1 {
            "Check 1 file again".to_owned()
        } else {
            format!("Check {n} files again")
        }
    )
}

/// Crosshair readout over the spectrogram.
pub fn readout(secs: f64, khz: f32, db: f32) -> String {
    format!("{} · {khz:.1} kHz · {db:.0} dB", fmt_time(secs))
}

pub fn spec_failed(err: &str) -> String {
    tr!(
        format!("Không vẽ được quang phổ: {err}"),
        format!("Could not draw the spectrogram: {err}")
    )
}

pub fn deep_failed(name: &str, err: &str) -> String {
    tr!(
        format!("Không kiểm tra kỹ được {name}: {err}"),
        format!("Could not check {name} deeply: {err}")
    )
}

pub fn export_ok(path: &str) -> String {
    tr!(format!("Đã xuất {path}"), format!("Exported {path}"))
}

pub fn export_failed(err: &str) -> String {
    tr!(
        format!("Không ghi được file CSV: {err}"),
        format!("Could not write the CSV file: {err}")
    )
}

pub fn showing_count(shown: usize, total: usize) -> String {
    tr!(
        format!("{shown} / {total} file"),
        format!("{shown} of {total} files")
    )
}

pub fn check_failed(err: &str) -> String {
    tr!(
        format!("Không kiểm tra được bản mới: {err}"),
        format!("Could not check for updates: {err}")
    )
}

pub fn up_available(version: &str) -> String {
    tr!(
        format!("Có bản {version}"),
        format!("Version {version} is available")
    )
}

pub fn up_downloading(pct: u32) -> String {
    tr!(
        format!("Đang tải bản mới… {pct}%"),
        format!("Downloading the update… {pct}%")
    )
}

pub fn menu_version(v: &str) -> String {
    tr!(format!("Assay bản {v}"), format!("Assay version {v}"))
}

/// Why the failed update did not go through, and that the current version still works.
pub fn up_failed(kind: assay_platform::UpdateFail) -> String {
    use assay_platform::UpdateFail::{Disk, Mismatch, Network, Other, Rejected};
    let what = match kind {
        Network => tr!(
            "Không tải được bản mới, hãy kiểm tra kết nối mạng.",
            "Could not download the update; check your network connection."
        ),
        Mismatch => tr!(
            "File tải về không khớp mã kiểm tra nên đã bị bỏ.",
            "The download did not match its checksum and was discarded."
        ),
        Rejected => tr!(
            "Bản tải về không đạt bước kiểm tra an toàn nên không được cài.",
            "The download failed the safety checks and was not installed."
        ),
        Disk => tr!(
            "Không ghi được file; hãy kiểm tra quyền ghi và dung lượng ổ đĩa.",
            "Could not write the file; check write permission and free disk space."
        ),
        Other => tr!("Cập nhật không thành công.", "The update did not succeed."),
    };
    format!("{what} {}", super::t().up_still_works)
}

/// Why this copy cannot update itself; the banner then opens the download page instead.
pub fn manual_reason(r: assay_platform::ManualReason) -> &'static str {
    use assay_platform::ManualReason::{
        AssetUnavailable, LinuxNotAppImage, LinuxNotWritable, MacDiskImage, MacNotBundle,
        MacNotWritable, MacTranslocated, UnsupportedArch, WindowsPortable,
    };
    match r {
        WindowsPortable => tr!(
            "Bản portable (zip) không tự cập nhật được. Hãy tải bộ cài mới từ trang tải.",
            "The portable (zip) copy cannot update itself. Get the new installer from the download page."
        ),
        MacNotBundle => tr!(
            "Assay đang chạy ngoài gói ứng dụng nên không tự cập nhật được. Hãy tải bản mới từ trang tải.",
            "Assay is running outside an app bundle and cannot update itself. Get the new version from the download page."
        ),
        MacDiskImage => tr!(
            "Assay đang chạy trực tiếp từ ổ đĩa DMG: hãy kéo Assay vào Applications trước, rồi mở lại.",
            "Assay is running straight from the disk image: drag Assay into Applications first, then open it again."
        ),
        MacTranslocated => tr!(
            "macOS đang chạy Assay từ vị trí tạm: hãy kéo Assay vào Applications trước, rồi mở lại.",
            "macOS is running Assay from a temporary location: drag Assay into Applications first, then open it again."
        ),
        MacNotWritable => tr!(
            "Không có quyền ghi vào thư mục chứa Assay nên không tự cập nhật được. Hãy tải bản mới từ trang tải.",
            "There is no write permission on the folder holding Assay, so it cannot update itself. Get the new version from the download page."
        ),
        LinuxNotAppImage => tr!(
            "Bản này không phải AppImage (deb hoặc tar.gz) nên không tự cập nhật được. Hãy tải bản mới từ trang tải.",
            "This copy is not an AppImage (deb or tar.gz) and cannot update itself. Get the new version from the download page."
        ),
        LinuxNotWritable => tr!(
            "Không có quyền ghi vào file AppImage hoặc thư mục chứa nó. Hãy tải bản mới từ trang tải.",
            "There is no write permission on the AppImage or its folder. Get the new version from the download page."
        ),
        UnsupportedArch => tr!(
            "Chưa có bản dựng sẵn cho loại CPU của máy này. Hãy xem trang tải.",
            "There is no prebuilt package for this CPU yet. See the download page."
        ),
        AssetUnavailable => tr!(
            "Bản phát hành này chưa có gói cài phù hợp. Hãy mở trang tải.",
            "This release has no suitable package yet. Open the download page."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts::{Lang, set_lang};
    use assay_platform::ManualReason::{
        AssetUnavailable, LinuxNotAppImage, LinuxNotWritable, MacDiskImage, MacNotBundle,
        MacNotWritable, MacTranslocated, UnsupportedArch, WindowsPortable,
    };

    /// One test: the language is a process-wide global (see also texts::verdict tests).
    #[test]
    fn every_manual_reason_has_distinct_text_in_both_languages() {
        let all = [
            WindowsPortable,
            MacNotBundle,
            MacDiskImage,
            MacTranslocated,
            MacNotWritable,
            LinuxNotAppImage,
            LinuxNotWritable,
            UnsupportedArch,
            AssetUnavailable,
        ];
        for lang in [Lang::Vi, Lang::En] {
            set_lang(lang);
            let texts: Vec<_> = all.iter().map(|r| manual_reason(*r)).collect();
            assert!(texts.iter().all(|t| t.len() > 20));
            let mut sorted = texts.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), all.len(), "{lang:?}");
        }
        set_lang(Lang::Vi);
        assert!(manual_reason(MacTranslocated).contains("Applications"));
        set_lang(Lang::En);
        assert!(manual_reason(MacDiskImage).contains("Applications"));
    }
}
