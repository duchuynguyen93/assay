//! Design tokens by ROLE, not by value. The only place a colour, text size, radius or spacing
//! may be written as a literal (the app crate has a source check for it).
//!
//! Two palettes: dark (near-black, warm tint, "instrument panel") and light. Choose with
//! [`apply`]. Hover/pressed/disabled are solid colours, never opacity. Accent is gold: an assay is
//! a gold purity test.
//! Pattern copied from duchuynguyen93/timbre theme.rs (MIT), recoloured.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use gpui_kit::{BoxShadow, Hsla, Pixels, Styled, point, px, rgb};

/// Main font family (bundled with the app).
pub const FONT: &str = "Inter";
/// Monospace for numbers: a font that ships with each OS.
pub const FONT_MONO: &str = if cfg!(target_os = "windows") {
    "Cascadia Mono"
} else if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

static SCHEME: AtomicU8 = AtomicU8::new(0);

/// Palette in use (read on every paint).
pub fn scheme() -> Scheme {
    if SCHEME.load(Ordering::Relaxed) == 1 {
        Scheme::Light
    } else {
        Scheme::Dark
    }
}

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident = $dark:literal / $light:literal),* $(,)?) => {
        $(
            $(#[$doc])*
            pub fn $name() -> Hsla {
                match scheme() {
                    Scheme::Dark => rgb($dark).into(),
                    Scheme::Light => rgb($light).into(),
                }
            }
        )*

        /// (token, dark, light) for every colour, for the contrast tests.
        pub const PALETTE: &[(&str, u32, u32)] = &[$((stringify!($name), $dark, $light),)*];
    };
}

colors! {
    // Surfaces, deepest to most raised.
    /// Window background.
    frame = 0x0E0D0C / 0xE9E6E0,
    /// Content area.
    paper = 0x131211 / 0xF4F2EE,
    /// Cards and panels.
    card = 0x191816 / 0xFFFFFF,
    /// Control background (inputs, segmented track).
    surface = 0x211F1D / 0xE8E5DF,
    /// Popovers and tooltips.
    overlay = 0x252320 / 0xFFFFFF,

    // Lines.
    line = 0x2B2926 / 0xD9D5CD,
    line_strong = 0x3B3834 / 0xB9B4AA,

    // Text.
    text = 0xECEAE6 / 0x1B1A17,
    text_muted = 0xA19D95 / 0x55524B,
    text_subtle = 0x8F8B83 / 0x615E56,
    text_disabled = 0x5A5750 / 0xA29E94,

    // Accent: gold (the light palette is a darker gold so text and icons keep contrast).
    signal = 0xD8B04A / 0x85600C,
    on_signal = 0x1A1305 / 0xFFFFFF,
    accent_hover = 0xE5BF5E / 0x956E12,
    accent_pressed = 0xC29B38 / 0x6E4F08,
    /// Soft gold wash (selected row, drop highlight).
    signal_wash = 0x2A2312 / 0xF7ECCF,

    // Control states.
    wash = 0x211F1D / 0xEFEDE8,
    wash_strong = 0x2D2A26 / 0xDEDAD3,
    fill_disabled = 0x1B1A18 / 0xEDEBE6,

    // Verdicts. Always shown with an icon and a word, never colour alone.
    clean = 0x4FD18B / 0x15774A,
    clean_wash = 0x13271D / 0xDDF1E6,
    fake = 0xF2605A / 0xC02A2A,
    fake_wash = 0x2D1716 / 0xFBE4E2,
    suspect = 0xF5A03A / 0x8A4B00,
    suspect_wash = 0x2C2013 / 0xFBEBD3,
    upscaled = 0xB799F7 / 0x6A3FC4,
    upscaled_wash = 0x211A31 / 0xECE4FA,
    lossy = 0x8FA7C2 / 0x405E7E,
    lossy_wash = 0x181F29 / 0xE0E8F1,
    unknown = 0xA3A19C / 0x5A5955,
    unknown_wash = 0x222120 / 0xE6E4DF,

    // Spectrogram overlays sit on the (always dark) image, so they are the same in both palettes.
    plot_ink = 0xFFFFFF / 0xFFFFFF,
    plot_ink_bg = 0x0B0A09 / 0x0B0A09,
    /// Dashed cutoff line and its label, bright gold because the image is always dark.
    plot_cutoff = 0xF5C542 / 0xF5C542,
    /// Empty plot background (before the image arrives).
    plot_empty = 0x0B0A09 / 0x16140F,
}

/// Faint grid lines over a plot.
pub fn plot_grid() -> Hsla {
    Hsla {
        a: 0.16,
        ..plot_ink()
    }
}

/// Verdict family, independent of `assay-core` (the app maps its `Verdict` onto this).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Clean,
    Fake,
    Suspect,
    Upscaled,
    Lossy,
    Unknown,
}

impl Tone {
    pub fn fg(self) -> Hsla {
        match self {
            Self::Clean => clean(),
            Self::Fake => fake(),
            Self::Suspect => suspect(),
            Self::Upscaled => upscaled(),
            Self::Lossy => lossy(),
            Self::Unknown => unknown(),
        }
    }

    pub fn wash(self) -> Hsla {
        match self {
            Self::Clean => clean_wash(),
            Self::Fake => fake_wash(),
            Self::Suspect => suspect_wash(),
            Self::Upscaled => upscaled_wash(),
            Self::Lossy => lossy_wash(),
            Self::Unknown => unknown_wash(),
        }
    }
}

// Spacing: multiples of 4.
pub const S2: Pixels = px(2.);
pub const S4: Pixels = px(4.);
pub const S6: Pixels = px(6.);
pub const S8: Pixels = px(8.);
pub const S12: Pixels = px(12.);
pub const S16: Pixels = px(16.);
pub const S20: Pixels = px(20.);
pub const S24: Pixels = px(24.);
pub const S32: Pixels = px(32.);

// Control heights.
pub const H24: Pixels = px(24.);
pub const H26: Pixels = px(26.);
pub const H30: Pixels = px(30.);
pub const H32: Pixels = px(32.);

// Radii: control <= 24 -> 4; 26..32, rows, cards -> 8; floating -> 12.
pub const R4: Pixels = px(4.);
pub const R8: Pixels = px(8.);
pub const R12: Pixels = px(12.);
pub const R_FULL: Pixels = px(999.);

pub const LINE_W: Pixels = px(1.);
pub const RING_W: Pixels = px(2.);

// Icon sizes.
pub const ICON_S: Pixels = px(14.);
pub const ICON_M: Pixels = px(16.);
pub const ICON_L: Pixels = px(20.);
pub const ICON_XL: Pixels = px(32.);
pub const ICON_HERO: Pixels = px(56.);

// Layout.
/// One list row (two lines of text).
pub const ROW_H: Pixels = px(52.);
pub const LIST_W_DEFAULT: f32 = 460.0;
pub const LIST_W_MIN: f32 = 320.0;
/// The detail pane never gets narrower than this when dragging the divider.
pub const DETAIL_W_MIN: f32 = 520.0;
/// Hit area of the divider between list and detail.
pub const DIVIDER_W: Pixels = px(6.);
pub const FILTER_INPUT_W: Pixels = px(200.);
pub const SCROLLBAR_W: Pixels = px(10.);
pub const TOOLBAR_H: Pixels = px(48.);
/// Popover menu width and the height of its licence text box.
pub const MENU_W: Pixels = px(340.);
pub const LICENCES_H: Pixels = px(180.);
pub const PROGRESS_W: Pixels = px(160.);
pub const PROGRESS_H: Pixels = px(6.);
pub const BANNER_MIN_H: Pixels = px(40.);
/// Height of the filter-chip row.
pub const FILTER_ROW_H: Pixels = px(40.);
/// macOS: room for the traffic lights at the left of the toolbar, and their vertical position.
pub const TRAFFIC_PAD: Pixels = px(84.);
pub const TRAFFIC_Y: Pixels = px(17.);
/// Left strip of a selected row.
pub const ROW_MARK_W: Pixels = px(3.);

// Plot geometry.
/// kHz labels left of the spectrogram.
pub const AXIS_W: Pixels = px(52.);
/// Height of the time labels under the spectrogram.
pub const AXIS_H: Pixels = px(20.);
/// Width of the narrow average-spectrum plot.
pub const AVG_W: Pixels = px(120.);
pub const PLOT_MIN_H: Pixels = px(260.);
pub const LEGEND_W: Pixels = px(160.);
pub const LEGEND_H: Pixels = px(10.);
pub const GRID_PLOT_H: Pixels = px(72.);
pub const CARD_MIN_W: Pixels = px(220.);
pub const TICK_LEN: Pixels = px(4.);
/// Width of a centred time label.
pub const TICK_LABEL_W: Pixels = px(48.);
pub const DASH_LEN: Pixels = px(6.);
pub const DASH_GAP: Pixels = px(4.);
pub const CROSSHAIR_W: Pixels = px(1.);
pub const CURVE_W: Pixels = px(1.5);
pub const READOUT_OFFSET: Pixels = px(12.);
pub const EMPTY_DROP_W: Pixels = px(560.);
pub const EMPTY_DROP_H: Pixels = px(300.);

/// Motion: tooltips, small state changes.
pub const FAST: Duration = Duration::from_millis(120);

/// Text roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 24 semibold.
    PageTitle,
    /// 15 semibold (app name).
    Title,
    /// 20 semibold, used for the big verdict.
    Verdict,
    /// 13 semibold, muted.
    CardHeading,
    /// 14.
    Body,
    /// 12, muted.
    Caption,
    /// 12 monospace (numbers).
    Mono,
}

/// `.text_role(Role::Body)` sets size, weight, colour and font in one go.
pub trait StyledExt: Styled + Sized {
    fn text_role(self, role: Role) -> Self {
        use gpui_kit::{FontWeight, SharedString};
        match role {
            Role::PageTitle => self
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text()),
            Role::Title => self
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text()),
            Role::Verdict => self
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text()),
            Role::CardHeading => self
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_muted()),
            Role::Body => self.text_size(px(14.)).text_color(text()),
            Role::Caption => self.text_size(px(12.)).text_color(text_muted()),
            Role::Mono => self
                .text_size(px(12.))
                .font_family(SharedString::from(FONT_MONO))
                .text_color(text_muted()),
        }
    }
}

impl<T: Styled + Sized> StyledExt for T {}

/// Shadow of a floating surface.
pub fn elev_float() -> Vec<BoxShadow> {
    let alpha = match scheme() {
        Scheme::Dark => 0.55,
        Scheme::Light => 0.28,
    };
    vec![BoxShadow {
        color: Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: alpha,
        },
        offset: point(px(0.), px(8.)),
        blur_radius: px(24.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// Pick the palette and map gpui-component's theme (input, tooltip, scrollbar) onto the tokens.
/// Call again on every light/dark change; views that `notify` afterwards paint the new colours.
pub fn apply(cx: &mut gpui_kit::App, scheme: Scheme) {
    use gpui_kit::component::theme::{Theme, ThemeMode};

    SCHEME.store(u8::from(scheme == Scheme::Light), Ordering::Relaxed);
    Theme::change(
        match scheme {
            Scheme::Dark => ThemeMode::Dark,
            Scheme::Light => ThemeMode::Light,
        },
        None,
        cx,
    );
    Theme::update(cx, |t| {
        t.background = frame();
        t.foreground = text();
        t.muted_foreground = text_subtle();
        t.border = line();
        t.input = line();
        t.popover = overlay();
        t.popover_foreground = text();
        t.secondary = wash_strong();
        t.muted = wash_strong();
        t.primary = signal();
        t.ring = signal();
        t.font_family = FONT.into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(c: u32) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(hex: u32) -> f64 {
        0.2126 * channel(hex >> 16 & 255)
            + 0.7152 * channel(hex >> 8 & 255)
            + 0.0722 * channel(hex & 255)
    }

    /// WCAG 2.x contrast ratio.
    fn contrast(a: u32, b: u32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn hex(name: &str, light: bool) -> u32 {
        let (_, d, l) = PALETTE.iter().find(|(n, _, _)| *n == name).expect(name);
        if light { *l } else { *d }
    }

    /// (text, surface) pairs that really occur in the UI, all needing 4.5:1.
    fn pairs() -> Vec<(String, String)> {
        let s = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let mut v = Vec::new();
        for bg in [
            "frame",
            "paper",
            "card",
            "surface",
            "overlay",
            "wash",
            "signal_wash",
        ] {
            v.push(s("text", bg));
            v.push(s("text_muted", bg));
        }
        for bg in ["frame", "paper", "card"] {
            v.push(s("text_subtle", bg));
        }
        for (fg, bg) in [
            ("on_signal", "signal"),
            ("on_signal", "accent_hover"),
            ("on_signal", "accent_pressed"),
            ("signal", "card"),
            ("signal", "paper"),
            ("signal", "surface"),
            ("signal", "signal_wash"),
            ("plot_ink", "plot_ink_bg"),
            ("plot_cutoff", "plot_ink_bg"),
        ] {
            v.push(s(fg, bg));
        }
        for tone in ["clean", "fake", "suspect", "upscaled", "lossy", "unknown"] {
            for bg in ["paper", "card", "signal_wash"] {
                v.push(s(tone, bg));
            }
            v.push(s(tone, &format!("{tone}_wash")));
        }
        v
    }

    #[test]
    fn text_pairs_meet_wcag_aa_in_both_palettes() {
        let mut bad = Vec::new();
        for light in [false, true] {
            for (fg, bg) in pairs() {
                let r = contrast(hex(&fg, light), hex(&bg, light));
                if r < 4.5 {
                    bad.push(format!(
                        "{} {fg} on {bg}: {r:.2} < 4.5",
                        if light { "light" } else { "dark" }
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "low contrast:\n{}", bad.join("\n"));
    }

    #[test]
    fn palettes_differ_for_surfaces() {
        assert_ne!(hex("card", false), hex("card", true));
        assert!(luminance(hex("paper", true)) > luminance(hex("paper", false)));
    }

    #[test]
    fn verdict_colours_are_distinct() {
        for light in [false, true] {
            let tones = ["clean", "fake", "suspect", "upscaled", "lossy", "unknown"];
            for (i, a) in tones.iter().enumerate() {
                for b in &tones[i + 1..] {
                    assert_ne!(hex(a, light), hex(b, light), "{a} == {b}");
                }
            }
        }
    }
}
