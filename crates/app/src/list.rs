//! The left pane: name filter + sort on top, then a virtualised list of two-line rows. Only the
//! visible rows are built; the shown index list is cached in `List` and never rebuilt here.

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::model::{Entry, EntryState, Freshness, Sort};
use crate::state::Assay;
use crate::texts;
use assay_ui::theme::{self, Role, StyledExt, Tone};
use assay_ui::{Button, ButtonKind, TextField, icon};

/// How a row looks: icon, tone, the word next to the name, and the second line.
struct RowLook {
    glyph: &'static str,
    tone: Tone,
    word: String,
    detail: String,
}

/// What to say when the file is not as the row shows it.
pub fn freshness_note(f: Freshness) -> Option<&'static str> {
    match f {
        Freshness::Current => None,
        Freshness::Changed => Some(texts::t().state_changed),
        Freshness::Missing => Some(texts::t().state_missing),
    }
}

fn look(e: &Entry) -> RowLook {
    let t = texts::t();
    let mut look = match &e.state {
        EntryState::Done(r) => RowLook {
            glyph: texts::glyph(r.verdict),
            tone: texts::tone(r.verdict),
            word: texts::verdict_label(r.verdict).to_owned(),
            detail: texts::row_detail(r),
        },
        EntryState::Failed(err) => RowLook {
            glyph: "triangle-alert",
            tone: Tone::Unknown,
            word: t.state_error.to_owned(),
            detail: texts::error_reason(err),
        },
        EntryState::Queued => RowLook {
            glyph: "clock",
            tone: Tone::Unknown,
            word: t.state_queued.to_owned(),
            detail: e.dir.clone(),
        },
        EntryState::Scanning => RowLook {
            glyph: "refresh-cw",
            tone: Tone::Unknown,
            word: t.state_scanning.to_owned(),
            detail: e.dir.clone(),
        },
        EntryState::Stopped => RowLook {
            glyph: "square",
            tone: Tone::Unknown,
            word: t.state_stopped.to_owned(),
            detail: e.dir.clone(),
        },
    };
    if let Some(note) = freshness_note(e.freshness) {
        // In front, so that a narrow list cuts the rest and not this.
        look.detail = texts::noted(note, &look.detail);
    }
    look
}

impl Assay {
    pub fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        let sort_label = match self.list.sort() {
            Sort::Order => t.sort_order,
            Sort::Worst => t.sort_worst,
        };
        let n = self.list.view_len();
        let body = if n == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_role(Role::Caption)
                .child(t.no_matches)
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    uniform_list(
                        "rows",
                        n,
                        cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                            range
                                .map(|pos| this.render_row(pos, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.list_scroll)
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .bottom_0()
                        .w(theme::SCROLLBAR_W)
                        .child(Scrollbar::vertical(&self.list_scroll)),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::paper())
            .child(
                div()
                    .flex_none()
                    .p(theme::S8)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::S8)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(TextField::new(&self.filter_input)),
                    )
                    .child(
                        Button::new("sort", sort_label)
                            .kind(ButtonKind::Ghost)
                            .icon(match self.list.sort() {
                                Sort::Order => "list-ordered",
                                Sort::Worst => "arrow-down-wide-narrow",
                            })
                            .tooltip(t.sort_tip)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_sort(cx))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(theme::S12)
                    .pb(theme::S4)
                    .text_role(Role::Caption)
                    .child(texts::showing_count(n, self.list.len())),
            )
            .child(body)
    }

    fn render_row(&self, pos: usize, cx: &mut Context<Self>) -> AnyElement {
        let idx = self.list.at(pos).unwrap_or_default();
        let selected = self.selected == Some(idx);
        let Some(entry) = self.list.entry(idx) else {
            return div().id(("row", pos)).h(theme::ROW_H).into_any_element();
        };
        let l = look(entry);
        div()
            .id(("row", idx))
            .h(theme::ROW_H)
            .w_full()
            .px(theme::S12)
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::S12)
            .border_l(theme::ROW_MARK_W)
            .border_color(if selected {
                theme::signal()
            } else {
                theme::paper()
            })
            .bg(if selected {
                theme::signal_wash()
            } else {
                theme::paper()
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .on_click(cx.listener(move |this, _, window, cx| this.select(idx, window, cx)))
            .child(icon(l.glyph, theme::ICON_L, l.tone.fg()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::S2)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(theme::S8)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_role(Role::Body)
                                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(entry.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_role(Role::Caption)
                                    .text_color(l.tone.fg())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .whitespace_nowrap()
                                    .child(l.word),
                            ),
                    )
                    .child(
                        div()
                            .text_role(Role::Caption)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(l.detail),
                    ),
            )
            .into_any_element()
    }
}
