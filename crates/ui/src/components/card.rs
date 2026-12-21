//! Card: small heading plus content. Adapted from duchuynguyen93/timbre card.rs (MIT).

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{self, Role, StyledExt};

#[derive(IntoElement)]
pub struct Card {
    title: Option<SharedString>,
    trailing: Option<AnyElement>,
    tint: Option<Hsla>,
    grow: bool,
    children: Vec<AnyElement>,
}

impl Card {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: Some(title.into()),
            trailing: None,
            tint: None,
            grow: false,
            children: Vec::new(),
        }
    }

    pub fn untitled() -> Self {
        Self {
            title: None,
            trailing: None,
            tint: None,
            grow: false,
            children: Vec::new(),
        }
    }

    /// Element at the right end of the heading.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    /// Share a row with other cards, each at least `CARD_MIN_W` wide.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// Coloured border.
    pub fn tint(mut self, color: Hsla) -> Self {
        self.tint = Some(color);
        self
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .when(self.grow, |d| d.flex_1().min_w(theme::CARD_MIN_W))
            .when(!self.grow, |d| d.w_full())
            .p(theme::S16)
            .flex()
            .flex_col()
            .gap(theme::S8)
            .rounded(theme::R8)
            .bg(theme::card())
            .border_1()
            .border_color(self.tint.unwrap_or_else(theme::line))
            .when(self.title.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .min_h(theme::H24)
                        .child(div().text_role(Role::CardHeading).children(self.title))
                        .children(self.trailing),
                )
            })
            .children(self.children)
    }
}
