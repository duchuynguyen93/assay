//! Chips: plain tone chip, filter chip with a live count, and the verdict badge.

use gpui_kit::prelude::*;
use gpui_kit::*;

use super::parts::{Handler, icon};
use crate::theme::{self, Role, StyledExt, Tone};

/// Small non-interactive label in a tone colour.
#[derive(IntoElement)]
pub struct Chip {
    text: SharedString,
    tone: Tone,
    mono: bool,
}

impl Chip {
    pub fn new(tone: Tone, text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            tone,
            mono: false,
        }
    }

    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .h(theme::H24)
            .px(theme::S8)
            .flex()
            .items_center()
            .flex_none()
            .rounded(theme::R4)
            .bg(self.tone.wash())
            .text_role(if self.mono { Role::Mono } else { Role::Caption })
            .text_color(self.tone.fg())
            .whitespace_nowrap()
            .child(self.text)
    }
}

/// Verdict as icon plus word, in its tone. `large` is the detail-pane headline.
#[derive(IntoElement)]
pub struct VerdictBadge {
    tone: Tone,
    glyph: SharedString,
    label: SharedString,
    size: BadgeSize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BadgeSize {
    Small,
    Medium,
    Large,
}

impl VerdictBadge {
    pub fn new(tone: Tone, glyph: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            tone,
            glyph: glyph.into(),
            label: label.into(),
            size: BadgeSize::Small,
        }
    }

    pub fn large(mut self) -> Self {
        self.size = BadgeSize::Large;
        self
    }

    /// Compact headline: 20 px icon, 15 px text.
    pub fn medium(mut self) -> Self {
        self.size = BadgeSize::Medium;
        self
    }
}

impl RenderOnce for VerdictBadge {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let fg = self.tone.fg();
        let (size, gap, role) = match self.size {
            BadgeSize::Large => (theme::ICON_XL, theme::S12, Role::Verdict),
            BadgeSize::Medium => (theme::ICON_L, theme::S8, Role::Title),
            BadgeSize::Small => (theme::ICON_S, theme::S6, Role::Caption),
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .gap(gap)
            .child(icon(&self.glyph, size, fg))
            .child(
                div()
                    .text_role(role)
                    .text_color(fg)
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(self.label),
            )
    }
}

/// Clickable filter with a live count. Selected state is a gold border plus a heavier weight, not
/// colour alone.
#[derive(IntoElement)]
pub struct FilterChip {
    id: ElementId,
    label: SharedString,
    count: usize,
    glyph: Option<(SharedString, Tone)>,
    selected: bool,
    on_click: Option<Handler>,
}

impl FilterChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, count: usize) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            count,
            glyph: None,
            selected: false,
            on_click: None,
        }
    }

    pub fn glyph(mut self, name: impl Into<SharedString>, tone: Tone) -> Self {
        self.glyph = Some((name.into(), tone));
        self
    }

    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for FilterChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let sel = self.selected;
        let el = div()
            .id(self.id)
            .h(theme::H26)
            .px(theme::S8)
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .gap(theme::S6)
            .rounded(theme::R8)
            .border_1()
            .border_color(if sel { theme::signal() } else { theme::line() })
            .bg(if sel {
                theme::signal_wash()
            } else {
                theme::paper()
            })
            .cursor_pointer()
            .tab_index(0)
            .focus_visible(|s| s.border_color(theme::text()))
            .hover(|s| s.bg(theme::wash_strong()))
            .when_some(self.glyph, |d, (name, tone)| {
                d.child(icon(&name, theme::ICON_S, tone.fg()))
            })
            .child(
                div()
                    .text_role(Role::Caption)
                    .text_color(theme::text())
                    .when(sel, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .whitespace_nowrap()
                    .child(self.label),
            )
            .child(
                div()
                    .text_role(Role::Mono)
                    .text_color(theme::text_muted())
                    .child(self.count.to_string()),
            );
        match self.on_click {
            Some(h) => el.on_click(h),
            None => el,
        }
    }
}
