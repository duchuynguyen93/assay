//! Bundled resources: Lucide icons (ISC, see assets/icons/LICENSE-LUCIDE.txt), the Inter font
//! (OFL, see assets/fonts/OFL-Inter.txt), then gpui-kit's default bundle as a fallback.
//! Pattern copied from duchuynguyen93/timbre assets.rs (MIT).

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"),
               include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice())),*
        ];
    };
}

icons!(
    "arrow-down-wide-narrow",
    "audio-lines",
    "check",
    "circle-check",
    "circle-help",
    "circle-x",
    "clock",
    "download",
    "ellipsis",
    "external-link",
    "file-plus",
    "folder-plus",
    "info",
    "list-ordered",
    "monitor",
    "moon",
    "refresh-cw",
    "scan-search",
    "search",
    "square",
    "sun",
    "trash-2",
    "trending-up",
    "triangle-alert",
    "x",
);

/// Main font (Inter, OFL).
pub const FONTS: [(&str, &[u8]); 1] = [("Inter", include_bytes!("../assets/fonts/Inter.ttf"))];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, data)) = ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(data)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect();
        out.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(out)
    }
}
