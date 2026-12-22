//! The right pane: compact header (name, format, folder), verdict line with the buttons, one
//! sentence of meaning, the spectrogram, then the evidence cards.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::list::freshness_note;
use crate::model::{Entry, EntryState};
use crate::state::Assay;
use crate::texts;
use assay_ui::theme::{self, Role, StyledExt, Tone};
use assay_ui::{Button, ButtonKind, Chip, VerdictBadge};

/// Share of the pane height the spectrogram card takes.
const PLOT_SHARE: f32 = 0.58;
/// Height of the card around the plot itself (title row, time axis, legend, padding).
const PLOT_CARD_CHROME: f32 = 104.0;
const PLOT_MAX_H: f32 = 620.0;

impl Assay {
    pub fn render_detail(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = div().id("detail").size_full().bg(theme::paper());
        let Some((idx, entry)) = self.selected.and_then(|i| Some((i, self.list.entry(i)?))) else {
            return shell
                .flex()
                .items_center()
                .justify_center()
                .text_role(Role::Body)
                .text_color(theme::text_muted())
                .child(texts::t().pick_one)
                .into_any_element();
        };
        let top = f32::from(theme::TOOLBAR_H) + f32::from(theme::FILTER_ROW_H);
        let pane_h = f32::from(window.viewport_size().height) - top;
        let plot_h = px((pane_h * PLOT_SHARE - PLOT_CARD_CHROME)
            .clamp(f32::from(theme::PLOT_MIN_H), PLOT_MAX_H));
        let report = entry.report().cloned();
        let has_plot = !matches!(entry.state, EntryState::Failed(_));
        shell
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            .child(
                div()
                    .p(theme::S12)
                    .flex()
                    .flex_col()
                    .gap(theme::S12)
                    .child(self.summary(idx, entry, cx).into_any_element())
                    .when(has_plot, |d| {
                        d.child(
                            self.render_spectrogram(report.as_ref(), plot_h, cx)
                                .into_any_element(),
                        )
                    })
                    .when_some(report, |d, r| {
                        d.child(self.render_evidence(&r).into_any_element())
                    }),
            )
            .into_any_element()
    }

    /// Name, format and folder; the verdict with the buttons; the sentence and the confidence.
    fn summary(&self, idx: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        let (badge, what, sure) = match &entry.state {
            EntryState::Done(r) => {
                let (what, sure) = texts::headline(r);
                (
                    VerdictBadge::new(
                        texts::tone(r.verdict),
                        texts::glyph(r.verdict),
                        texts::verdict_label(r.verdict),
                    ),
                    what,
                    sure,
                )
            }
            EntryState::Failed(e) => (
                VerdictBadge::new(Tone::Unknown, "triangle-alert", t.state_error),
                texts::error_reason(e),
                String::new(),
            ),
            EntryState::Queued => (
                VerdictBadge::new(Tone::Unknown, "clock", t.state_queued),
                String::new(),
                String::new(),
            ),
            EntryState::Scanning => (
                VerdictBadge::new(Tone::Unknown, "refresh-cw", t.state_scanning),
                String::new(),
                String::new(),
            ),
            EntryState::Stopped => (
                VerdictBadge::new(Tone::Unknown, "square", t.state_stopped),
                String::new(),
                String::new(),
            ),
        };
        div()
            .flex()
            .flex_col()
            .gap(theme::S4)
            .child(header(entry))
            .child(
                div()
                    .mt(theme::S8)
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(theme::S8)
                    .child(badge.medium())
                    .child(self.actions(idx, entry, cx)),
            )
            .when(!what.is_empty(), |d| {
                d.child(div().text_role(Role::Body).child(what))
            })
            .when(!sure.is_empty(), |d| {
                d.child(div().text_role(Role::Caption).child(sure))
            })
    }

    fn actions(&self, idx: usize, entry: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        let busy = self.scanner.deep_running(idx);
        let label = if busy {
            t.check_deep_busy
        } else {
            t.check_deep
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(theme::S8)
            .when_some(freshness_note(entry.freshness), |d, note| {
                d.child(Chip::new(Tone::Suspect, note))
            })
            .when(entry.deep, |d| d.child(Chip::new(Tone::Clean, t.deep_done)))
            .child(
                Button::new("reveal", t.show_in_manager)
                    .icon("external-link")
                    .height(theme::H26)
                    .on_click(cx.listener(|this, _, _, cx| this.reveal_selected(cx))),
            )
            .child(
                Button::new("deep", label)
                    .icon("scan-search")
                    .height(theme::H26)
                    .disabled(busy)
                    .tooltip(t.check_deep_tip)
                    .on_click(cx.listener(|this, _, window, cx| this.check_deep(cx, window))),
            )
            .child(
                Button::new("remove", t.remove_row)
                    .kind(ButtonKind::Ghost)
                    .icon("x")
                    .height(theme::H26)
                    .tooltip(t.remove_row_tip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.remove_selected(window, cx);
                    })),
            )
    }
}

/// Two tight lines: the file name (ellipsis plus tooltip with the full name) and format + folder.
fn header(entry: &Entry) -> impl IntoElement {
    let format = entry.report().map(|r| texts::format_line(&r.info));
    let full = SharedString::from(entry.path.display().to_string());
    div()
        .flex()
        .flex_col()
        .gap(theme::S2)
        .child(
            div()
                .id("detail-name")
                .text_role(Role::Verdict)
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                .child(entry.name.clone()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(theme::S8)
                .text_role(Role::Caption)
                .when_some(format, |d, f| {
                    d.child(div().text_role(Role::Mono).flex_none().child(f))
                })
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(entry.dir.clone()),
                ),
        )
}
