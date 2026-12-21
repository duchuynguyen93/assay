//! Buttons. Adapted from duchuynguyen93/timbre button.rs (MIT): gold primary, secondary, ghost,
//! danger, plus an icon-only variant. Keyboard focus shows a gold ring.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::parts::{Handler, icon};
use crate::theme::{self, Role, StyledExt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
}

/// (background, hover, pressed, text, border)
fn palette(kind: ButtonKind) -> (Hsla, Hsla, Hsla, Hsla, Hsla) {
    match kind {
        ButtonKind::Primary => (
            theme::signal(),
            theme::accent_hover(),
            theme::accent_pressed(),
            theme::on_signal(),
            theme::signal(),
        ),
        ButtonKind::Secondary => (
            theme::surface(),
            theme::wash_strong(),
            theme::line(),
            theme::text(),
            theme::line_strong(),
        ),
        ButtonKind::Ghost => (
            theme::paper(),
            theme::wash(),
            theme::wash_strong(),
            theme::text_muted(),
            theme::paper(),
        ),
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    kind: ButtonKind,
    icon: Option<SharedString>,
    height: Pixels,
    disabled: bool,
    tooltip: Option<SharedString>,
    on_click: Option<Handler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: ButtonKind::Secondary,
            icon: None,
            height: theme::H30,
            disabled: false,
            tooltip: None,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn height(mut self, h: Pixels) -> Self {
        self.height = h;
        self
    }

    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }

    /// Hint on hover (also when disabled, to say why).
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (bg, hover, pressed, fg, border) = palette(self.kind);
        let (bg, fg, border) = if self.disabled {
            (
                theme::fill_disabled(),
                theme::text_disabled(),
                theme::fill_disabled(),
            )
        } else {
            (bg, fg, border)
        };
        let enabled = !self.disabled;
        let mut el = div()
            .id(self.id)
            .h(self.height)
            .px(theme::S12)
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(theme::S8)
            .flex_none()
            .rounded(theme::R8)
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .when(enabled, |d| {
                d.cursor_pointer()
                    .tab_index(0)
                    .focus_visible(|s| s.border_color(theme::signal()))
                    .hover(move |s| s.bg(hover))
                    .active(move |s| s.bg(pressed))
            });
        if let (Some(handler), true) = (self.on_click, enabled) {
            el = el.on_click(handler);
        }
        el.when_some(self.tooltip, |d, text| {
            d.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
        })
        .when_some(self.icon, |d, name| d.child(icon(&name, theme::ICON_S, fg)))
        .child(
            div()
                .text_role(Role::Body)
                .text_color(fg)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .child(self.label),
        )
    }
}

/// Icon-only button; `selected` shows it as pressed-in.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    name: SharedString,
    tooltip: SharedString,
    selected: bool,
    on_click: Option<Handler>,
}

impl IconButton {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            tooltip: tooltip.into(),
            selected: false,
            on_click: None,
        }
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

impl RenderOnce for IconButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let tip = self.tooltip;
        let fg = if self.selected {
            theme::signal()
        } else {
            theme::text_muted()
        };
        let el = div()
            .id(self.id)
            .size(theme::H30)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(theme::R8)
            .border_1()
            .border_color(theme::paper())
            .cursor_pointer()
            .tab_index(0)
            .focus_visible(|s| s.border_color(theme::signal()))
            .hover(|s| s.bg(theme::wash()))
            .active(|s| s.bg(theme::wash_strong()))
            .when(self.selected, |d| d.bg(theme::wash_strong()))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .child(icon(&self.name, theme::ICON_M, fg));
        match self.on_click {
            Some(h) => el.on_click(h),
            None => el,
        }
    }
}
