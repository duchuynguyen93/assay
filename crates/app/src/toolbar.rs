//! Toolbar (top row) and the filter chips under it.

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::model::Filter;
use crate::settings::DepthPref;
use crate::state::Assay;
use crate::texts;
use assay_ui::theme::{self, Role, StyledExt, Tone};
use assay_ui::{Button, ButtonKind, FilterChip, IconButton, Segmented};

/// The custom title bar only exists on macOS; Windows and Linux keep the native one.
pub const MAC: bool = cfg!(target_os = "macos");

impl Assay {
    /// Empty toolbar area that moves the window (and zooms it on a double click) on macOS.
    fn drag_strip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("drag-strip")
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .when(MAC, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, window, _| {
                        if ev.click_count >= 2 {
                            window.titlebar_double_click();
                        } else {
                            this.drag_armed = true;
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|this, _, window, _| {
                    if std::mem::take(&mut this.drag_armed) {
                        window.start_window_move();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.drag_armed = false),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.drag_armed = false),
                )
            })
    }

    /// Text about the scan next to the Stop button.
    fn progress_text(&self) -> Option<String> {
        let s = &self.scanner;
        if s.walking() && s.total == 0 {
            Some(texts::progress_walking())
        } else if s.busy() {
            Some(texts::progress_running(s.done, s.total))
        } else if let Some(n) = &self.notice {
            Some(n.clone())
        } else if s.stopped {
            Some(texts::progress_stopped(s.done, s.total))
        } else if s.total > 0 {
            Some(texts::progress_done(s.total, s.remembered))
        } else {
            None
        }
    }

    pub fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        let busy = self.scanner.busy();
        let can_export = self.list.has_results();
        let has_rows = !self.list.is_empty();
        let progress = self.progress_text();
        let depth = match self.settings.depth {
            DepthPref::Quick => 0,
            DepthPref::Deep => 1,
        };
        div()
            .h(theme::TOOLBAR_H)
            .flex_none()
            .when(MAC, |d| d.pr(theme::S12))
            .when(!MAC, |d| d.px(theme::S12))
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::S8)
            .bg(theme::paper())
            .border_b_1()
            .border_color(theme::line())
            .when(!MAC, |d| {
                d.child(
                    div()
                        .text_role(Role::Title)
                        .text_color(theme::signal())
                        .pr(theme::S4)
                        .child(texts::APP_NAME),
                )
            })
            .when(MAC, |d| {
                d.child(self.drag_strip(cx).w(theme::TRAFFIC_PAD).flex_none())
            })
            .child(
                Button::new("add-folder", t.add_folder)
                    .kind(ButtonKind::Primary)
                    .icon("folder-plus")
                    .on_click(cx.listener(|this, _, window, cx| this.prompt_add(true, window, cx))),
            )
            .child(
                Button::new("add-files", t.add_files)
                    .icon("file-plus")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.prompt_add(false, window, cx)),
                    ),
            )
            .child(
                div()
                    .id("depth-wrap")
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(texts::t().mode_tip)
                            .build(window, cx)
                    })
                    .child(
                        Segmented::new(
                            "depth",
                            vec![t.mode_quick.into(), t.mode_deep.into()],
                            depth,
                        )
                        .height(theme::H30)
                        .on_select(cx.processor(
                            |this, i: usize, _window, cx| {
                                this.set_depth(
                                    if i == 1 {
                                        DepthPref::Deep
                                    } else {
                                        DepthPref::Quick
                                    },
                                    cx,
                                );
                            },
                        )),
                    ),
            )
            .child(
                self.drag_strip(cx)
                    .flex_1()
                    .min_w_0()
                    .gap(theme::S8)
                    .when_some(progress, |d, text| {
                        d.child(
                            div()
                                .min_w_0()
                                .text_role(Role::Caption)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(text),
                        )
                    })
                    .when(!busy && self.list.stopped() > 0, |d| {
                        d.child(
                            Button::new("continue", t.cont_scan)
                                .icon("refresh-cw")
                                .height(theme::H26)
                                .tooltip(t.cont_scan_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.continue_scan(window, cx);
                                })),
                        )
                    })
                    .when(!busy && self.list.changed() > 0, |d| {
                        d.child(
                            Button::new("check-again", texts::check_again(self.list.changed()))
                                .icon("refresh-cw")
                                .height(theme::H26)
                                .tooltip(t.check_again_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.check_again(window, cx);
                                })),
                        )
                    })
                    .when(busy, |d| {
                        d.child(
                            Button::new("stop", t.stop)
                                .icon("square")
                                .height(theme::H26)
                                .on_click(cx.listener(|this, _, _, cx| this.stop_scan(cx))),
                        )
                    }),
            )
            .child(
                Button::new("export", t.export_csv)
                    .icon("download")
                    .disabled(!can_export)
                    .tooltip(if can_export { "CSV" } else { t.export_tip_none })
                    .on_click(cx.listener(|this, _, window, cx| this.export_csv(window, cx))),
            )
            .child(
                Button::new("clear", t.clear_list)
                    .icon("trash-2")
                    .kind(ButtonKind::Ghost)
                    .disabled(!has_rows)
                    .tooltip(t.clear_tip)
                    .on_click(cx.listener(|this, _, window, cx| this.clear_list(window, cx))),
            )
            .child(
                IconButton::new("menu", "ellipsis", t.menu_tip)
                    .selected(self.up.menu_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.up.menu_open = !this.up.menu_open;
                        this.forget_confirm = false;
                        cx.notify();
                    })),
            )
    }

    pub fn render_filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = texts::t();
        let current = self.list.filter();
        let chip = |f: Filter| {
            let (label, glyph, tone) = match f {
                Filter::All => (t.filter_all, None, Tone::Unknown),
                Filter::Fake => (t.filter_fake, Some("circle-x"), Tone::Fake),
                Filter::Upscaled => (t.filter_upscaled, Some("trending-up"), Tone::Upscaled),
                Filter::Suspect => (t.filter_suspect, Some("triangle-alert"), Tone::Suspect),
                Filter::Clean => (t.filter_clean, Some("circle-check"), Tone::Clean),
                Filter::Lossy => (t.filter_lossy, Some("audio-lines"), Tone::Lossy),
                Filter::Unknown => (t.filter_unknown, Some("circle-help"), Tone::Unknown),
            };
            let mut c = FilterChip::new(("filter", f as usize), label, self.list.count(f))
                .selected(f == current)
                .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx)));
            if let Some(g) = glyph {
                c = c.glyph(g, tone);
            }
            c
        };
        div()
            .h(theme::H32 + theme::S8)
            .flex_none()
            .px(theme::S12)
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::S8)
            .bg(theme::paper())
            .border_b_1()
            .border_color(theme::line())
            .children(Filter::ALL.map(chip))
    }
}
