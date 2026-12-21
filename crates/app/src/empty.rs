//! Empty state: a large drop target that says what Assay does and which formats it reads.

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::state::Assay;
use crate::texts;
use assay_ui::theme::{self, Role, StyledExt};
use assay_ui::{Button, ButtonKind, icon};

impl Assay {
    pub fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::paper())
            .child(
                div()
                    .w(theme::EMPTY_DROP_W)
                    .h(theme::EMPTY_DROP_H)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::S12)
                    .px(theme::S24)
                    .rounded(theme::R12)
                    .border_2()
                    .border_dashed()
                    .border_color(theme::line_strong())
                    .bg(theme::card())
                    .child(icon("folder-plus", theme::ICON_HERO, theme::signal()))
                    .child(
                        div()
                            .text_role(Role::PageTitle)
                            .text_center()
                            .child(t.drop_title),
                    )
                    .child(
                        div()
                            .text_role(Role::Body)
                            .text_color(theme::text_muted())
                            .text_center()
                            .child(t.drop_sub),
                    )
                    .child(
                        div()
                            .text_role(Role::Mono)
                            .text_center()
                            .child(texts::formats_line()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(theme::S8)
                            .pt(theme::S8)
                            .child(
                                Button::new("empty-folder", t.add_folder)
                                    .kind(ButtonKind::Primary)
                                    .icon("folder-plus")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.prompt_add(true, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("empty-files", t.add_files)
                                    .icon("file-plus")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.prompt_add(false, window, cx);
                                    })),
                            ),
                    ),
            )
    }
}
