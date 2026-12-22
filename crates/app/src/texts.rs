//! Every UI string, in two languages (Tiếng Việt, English).
//!
//! Static strings are declared once in `strings!` with BOTH versions, so a missing translation is
//! a compile error. Strings with parameters live in `texts/dynamic.rs` and `texts/verdict.rs` as
//! `tr!` matches on [`Lang`]. The language is a global: `render` calls `texts::t().name` and a
//! language change repaints at once.
//! Pattern copied from duchuynguyen93/timbre texts.rs (MIT).

mod dynamic;
mod verdict;

use std::sync::atomic::{AtomicU8, Ordering};

pub use dynamic::*;
pub use verdict::*;

use crate::settings::LangPref;

pub const APP_NAME: &str = "Assay";
pub const NO_DATA: &str = "—";
/// Language switch labels (same in both languages).
pub const LANG_VI: &str = "VI";
pub const LANG_EN: &str = "EN";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Vi,
    En,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Vi
    }
}

pub fn set_lang(l: Lang) {
    LANG.store(u8::from(l == Lang::En), Ordering::Relaxed);
}

/// `vi*` is Tiếng Việt, any other (or unreadable) locale is English.
pub fn lang_from_locale(locale: Option<&str>) -> Lang {
    match locale {
        Some(l) if l.trim().to_ascii_lowercase().starts_with("vi") => Lang::Vi,
        _ => Lang::En,
    }
}

/// The language to use for the saved preference (and the system locale when set to auto).
pub fn resolve(pref: LangPref) -> Lang {
    match pref {
        LangPref::Vi => Lang::Vi,
        LangPref::En => Lang::En,
        LangPref::Auto => lang_from_locale(sys_locale::get_locale().as_deref()),
    }
}

/// Pick the expression for the current language; only that one is evaluated.
macro_rules! tr {
    ($vi:expr, $en:expr) => {
        match $crate::texts::lang() {
            $crate::texts::Lang::Vi => $vi,
            $crate::texts::Lang::En => $en,
        }
    };
}
pub(crate) use tr;

macro_rules! strings {
    ($($name:ident: $vi:expr, $en:expr;)*) => {
        /// Static strings of one language.
        pub struct Texts {
            $(pub $name: &'static str,)*
        }

        const VI: Texts = Texts { $($name: $vi,)* };
        const EN: Texts = Texts { $($name: $en,)* };

        #[cfg(test)]
        fn all_fields(t: &Texts) -> Vec<(&'static str, &'static str)> {
            vec![$((stringify!($name), t.$name),)*]
        }
    };
}

/// Strings of the current language.
pub fn t() -> &'static Texts {
    match lang() {
        Lang::Vi => &VI,
        Lang::En => &EN,
    }
}

strings! {
    add_folder: "Thêm thư mục…", "Add folder…";
    add_files: "Thêm file…", "Add files…";
    mode_quick: "Nhanh", "Quick";
    mode_deep: "Kỹ", "Deep";
    mode_tip: "Nhanh đọc một đoạn ngắn mỗi file; Kỹ đọc nhiều đoạn và kiểm cả hai kênh, chậm hơn.", "Quick reads a short stretch of each file; Deep reads more and checks both channels, but is slower.";
    stop: "Dừng", "Stop";
    cont_scan: "Quét tiếp", "Continue scan";
    cont_scan_tip: "Quét lại các file chưa quét do đã dừng", "Scan again the files skipped when you stopped";
    export_csv: "Xuất CSV", "Export CSV";
    export_tip_none: "Chưa có kết quả để xuất", "No results to export yet";
    clear_list: "Xoá danh sách", "Clear list";
    clear_tip: "Chỉ bỏ khỏi danh sách, không đụng vào file nào", "Only empties the list; no file is touched";
    filter_placeholder: "Lọc theo tên", "Filter by name";
    sort_order: "Thứ tự thêm", "List order";
    sort_worst: "Xấu nhất trước", "Worst first";
    sort_tip: "Đổi cách sắp xếp danh sách", "Change how the list is sorted";

    filter_all: "Tất cả", "All";
    filter_fake: "Giả", "Fake";
    filter_upscaled: "Hi-Res giả", "Upscaled";
    filter_suspect: "Đáng ngờ", "Suspect";
    filter_clean: "Sạch", "Clean";
    filter_lossy: "Lossy", "Lossy";
    filter_unknown: "Lỗi / Chưa rõ", "Errors / Unknown";

    verdict_fake: "Lossless giả", "Fake lossless";
    verdict_upscaled: "Hi-Res giả", "Upscaled";
    verdict_suspect: "Đáng ngờ", "Suspect";
    verdict_clean: "Sạch", "Clean";
    verdict_lossy: "Định dạng lossy", "Lossy format";
    verdict_unknown: "Chưa rõ", "Unknown";
    state_queued: "Đang chờ", "Queued";
    state_scanning: "Đang quét…", "Scanning…";
    state_stopped: "Chưa quét (đã dừng)", "Not scanned (stopped)";
    state_error: "Không đọc được", "Cannot read";
    state_missing: "Không tìm thấy file", "File not found";
    state_changed: "Đã đổi, nên kiểm lại", "Changed, check again";
    check_again_tip: "Quét lại những file đã đổi từ lần kiểm trước", "Scan again the files that changed since they were checked";
    remove_row: "Bỏ khỏi danh sách", "Remove from list";
    remove_row_tip: "Chỉ bỏ dòng này khỏi danh sách, file vẫn còn nguyên (phím Delete)", "Only removes this row from the list; the file is not touched (Delete key)";
    reason_weak_grid: "Dấu khung yếu", "Weak frame-grid trace";
    reason_clean: "Không thấy dấu vết lossy", "No trace of lossy coding";
    reason_lossy: "File vốn là lossy", "The file is lossy by nature";
    reason_unknown: "Quá nhỏ hoặc quá ngắn để kết luận", "Too quiet or too short to judge";
    err_unsupported: "Định dạng chưa hỗ trợ", "Unsupported format";
    err_damaged: "File hỏng", "Damaged file";
    err_io: "Lỗi đọc file", "File read error";

    drop_title: "Thả thư mục hoặc file nhạc vào đây", "Drop folders or music files here";
    drop_sub: "Assay kiểm tra xem file “lossless” có thật sự làm từ nguồn lossless hay không.", "Assay checks whether a “lossless” file really came from a lossless source.";
    drop_overlay: "Thả để thêm vào danh sách", "Drop to add to the list";
    no_matches: "Không có file nào khớp bộ lọc", "No files match the filter";
    pick_one: "Chọn một file trong danh sách để xem chi tiết", "Pick a file in the list to see its details";

    spectrogram: "Quang phổ", "Spectrogram";
    avg_spectrum: "Phổ trung bình", "Average spectrum";
    spec_waiting: "Đang chờ…", "Waiting…";
    spec_loading: "Đang vẽ quang phổ…", "Drawing the spectrogram…";
    spec_unavailable: "Chưa có quang phổ cho file này", "No spectrogram for this file";
    cutoff_label: "Cắt", "Cut";
    legend_db: "dB", "dB";
    show_in_manager: if cfg!(target_os = "macos") { "Hiện trong Finder" } else if cfg!(target_os = "windows") { "Hiện trong Explorer" } else { "Hiện trong trình quản lý file" },
        if cfg!(target_os = "macos") { "Show in Finder" } else if cfg!(target_os = "windows") { "Show in Explorer" } else { "Show in file manager" };
    check_deep: "Kiểm tra kỹ file này", "Check this file deeply";
    check_deep_busy: "Đang kiểm tra kỹ…", "Checking deeply…";
    check_deep_tip: "Đọc nhiều đoạn hơn và cả hai kênh để chắc chắn hơn", "Reads more of the file and both channels to be surer";
    deep_done: "Đã kiểm tra kỹ", "Checked deeply";

    ev_grid: "Dấu khung nén", "Frame grid";
    ev_cutoff: "Tần số cắt", "Cutoff";
    ev_bits: "Độ sâu bit", "Bit depth";
    ev_rate: "Tần số lấy mẫu", "Sample rate";
    ev_grid_weak: "Dấu khung yếu, có thể chỉ bị nén một phần. Hãy bấm “Kiểm tra kỹ file này” để chắc hơn.", "Weak frame-grid trace; the file may only have been partly lossy-coded. Use “Check this file deeply” to be surer.";
    ev_grid_none: "Chưa đo được dấu khung cho file này.", "No frame grid was measured for this file.";
    ev_grid_hires: "Phép thử dấu khung chỉ chạy cho file đến 48 kHz; file có tần số lấy mẫu cao hơn không được thử theo cách này.", "The frame-grid test only runs up to 48 kHz; files with a higher sample rate are not tested this way.";
    ev_cutoff_none: "Không có vách cắt dốc trong phổ.", "No sharp cutoff in the spectrum.";
    ev_bits_ok: "Dùng đủ số bit khai báo.", "Uses all the bits it states.";
    ev_bits_unknown: "Định dạng không khai báo độ sâu bit.", "The format does not state a bit depth.";
    ev_rate_ok: "Nội dung trải đến sát tần số Nyquist.", "The content reaches up to the Nyquist limit.";
    menu_tip: "Cài đặt và thông tin", "Settings and about";
    bar_file: "Tệp", "File";
    bar_edit: "Sửa", "Edit";
    bar_window: "Cửa sổ", "Window";
    bar_check: "Kiểm tra bản mới…", "Check for updates…";
    bar_quit: "Thoát Assay", "Quit Assay";
    bar_export: "Xuất CSV…", "Export CSV…";
    bar_cut: "Cắt", "Cut";
    bar_copy: "Chép", "Copy";
    bar_paste: "Dán", "Paste";
    bar_select_all: "Chọn tất cả", "Select all";
    bar_minimise: "Thu nhỏ", "Minimise";
    bar_close: "Đóng cửa sổ", "Close window";
    menu_language: "Ngôn ngữ", "Language";
    menu_theme: "Giao diện", "Theme";
    theme_auto_short: "Tự động", "Auto";
    theme_dark_short: "Tối", "Dark";
    theme_light_short: "Sáng", "Light";
    menu_check: "Kiểm tra bản mới", "Check for updates";
    menu_checking: "Đang kiểm tra…", "Checking…";
    menu_up_to_date: "Đang dùng bản mới nhất", "You have the latest version";
    menu_auto: "Tự kiểm tra bản mới", "Check for updates automatically";
    menu_remember: "Nhớ kết quả quét", "Remember scan results";
    menu_remember_tip: "Giữ danh sách và kết quả cho lần mở sau. Tắt đi thì xoá những gì đã lưu.", "Keeps the list and the results for next time. Turning it off deletes what was saved.";
    menu_forget: "Quên mọi kết quả đã nhớ", "Forget all remembered results";
    forget_confirm: "Xoá mọi kết quả đã lưu trên máy? Danh sách đang hiện vẫn giữ nguyên.", "Delete every saved result on this computer? The list shown now stays.";
    forget_yes: "Xoá kết quả", "Delete results";
    menu_project: "Trang dự án trên GitHub", "Project page on GitHub";
    menu_licences: "Giấy phép mã nguồn mở", "Open source licences";
    up_update: "Cập nhật", "Update";
    up_later: "Để sau", "Later";
    up_cancel: "Huỷ", "Cancel";
    up_restart: "Khởi động lại và cập nhật", "Restart and update";
    up_retry: "Thử lại", "Try again";
    up_open_page: "Mở trang tải", "Open download page";
    up_installing: "Đang cài bản mới…", "Installing the update…";
    up_ready: "Đã tải xong. Khởi động lại để cập nhật?", "Download finished. Restart to update?";
    up_ready_lose_list: "Danh sách hiện tại sẽ mất, xuất CSV trước nếu cần.", "The current list will be lost; export a CSV first if you need it.";
    up_ready_stops_scan: "Đang quét dở, việc quét sẽ dừng lại.", "A scan is running and will be stopped.";
    up_ready_stops_scan_kept: "Đang quét dở, việc quét sẽ dừng lại; mở lại rồi bấm “Quét tiếp” để quét nốt.", "A scan is running and will be stopped; after the restart, “Continue scan” finishes it.";
    up_still_works: "Bản hiện tại vẫn dùng bình thường.", "The current version still works.";
    ev_grid_hint: "Bộ mã hoá lossy cắt âm thanh thành khung ở các vị trí cố định. Một đỉnh nhô hẳn lên nghĩa là file từng đi qua bộ mã hoá đó.", "A lossy encoder cuts audio into frames at fixed positions. A clear spike means the file once went through such an encoder.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_are_filled_and_vietnamese_has_diacritics() {
        let (vi, en) = (all_fields(&VI), all_fields(&EN));
        for ((name, v), (_, e)) in vi.iter().zip(&en) {
            assert!(!v.is_empty() && !e.is_empty(), "{name} is empty");
        }
        // Vietnamese sentences cannot be pure ASCII (full diacritics); allow a few loan words.
        let plain: Vec<_> = vi
            .iter()
            .filter(|(n, v)| {
                v.is_ascii() && v.split(' ').count() > 2 && !n.starts_with("drop_formats")
            })
            .collect();
        assert!(plain.is_empty(), "Vietnamese without diacritics: {plain:?}");
    }

    #[test]
    fn locale_mapping() {
        assert_eq!(lang_from_locale(Some("vi-VN")), Lang::Vi);
        assert_eq!(lang_from_locale(Some("en-US")), Lang::En);
        assert_eq!(lang_from_locale(None), Lang::En);
    }
}
