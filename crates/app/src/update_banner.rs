//! The slim banner under the toolbar for the update flow, and the popover menu behind the toolbar's
//! "..." button (version, update check, language, theme, links, licences).

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::settings::{LangPref, ThemePref};
use crate::state::Assay;
use crate::texts::{self, Lang};
use crate::update_logic::Banner;
use crate::update_ui::{PROJECT_URL, THIRD_PARTY};
use assay_ui::theme::{self, Role, StyledExt};
use assay_ui::{Button, ButtonKind, Segmented};

impl Assay {
    /// `None` when there is nothing to say.
    pub fn render_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = texts::t();
        let banner = self.banner();
        let busy_note = || {
            let kept = self.scanner.memory.is_some();
            if self.scanner.busy() {
                Some(if kept {
                    t.up_ready_stops_scan_kept
                } else {
                    t.up_ready_stops_scan
                })
            } else if !kept && self.list.has_results() {
                Some(t.up_ready_lose_list)
            } else {
                None
            }
        };
        let (glyph, text, note, actions): (&str, String, Option<&str>, Vec<AnyElement>) =
            match banner {
                Banner::None => return None,
                Banner::Available { version } => (
                    "download",
                    texts::up_available(&version),
                    None,
                    vec![
                        self.bn_button(
                            "up-go",
                            t.up_update,
                            ButtonKind::Primary,
                            cx,
                            |this, window, cx| {
                                this.start_update(window, cx);
                            },
                        ),
                        self.bn_button(
                            "up-later",
                            t.up_later,
                            ButtonKind::Ghost,
                            cx,
                            |this, _, cx| {
                                this.dismiss_update(cx);
                            },
                        ),
                    ],
                ),
                Banner::Downloading { pct } => (
                    "download",
                    texts::up_downloading(pct),
                    None,
                    vec![
                        progress_bar(pct),
                        self.bn_button(
                            "up-cancel",
                            t.up_cancel,
                            ButtonKind::Secondary,
                            cx,
                            |this, _, cx| {
                                this.cancel_update(cx);
                            },
                        ),
                    ],
                ),
                Banner::Installing => ("refresh-cw", t.up_installing.to_owned(), None, Vec::new()),
                Banner::Ready { .. } => (
                    "circle-check",
                    t.up_ready.to_owned(),
                    busy_note(),
                    vec![
                        self.bn_button(
                            "up-restart",
                            t.up_restart,
                            ButtonKind::Primary,
                            cx,
                            |this, window, cx| {
                                this.confirm_install(window, cx);
                            },
                        ),
                        self.bn_button(
                            "up-later",
                            t.up_later,
                            ButtonKind::Ghost,
                            cx,
                            |this, _, cx| {
                                this.dismiss_update(cx);
                            },
                        ),
                    ],
                ),
                Banner::Failed(kind) => (
                    "triangle-alert",
                    texts::up_failed(kind),
                    None,
                    vec![
                        self.bn_button(
                            "up-retry",
                            t.up_retry,
                            ButtonKind::Primary,
                            cx,
                            |this, window, cx| {
                                this.retry_update(window, cx);
                            },
                        ),
                        self.bn_button(
                            "up-page",
                            t.up_open_page,
                            ButtonKind::Secondary,
                            cx,
                            |this, _, cx| {
                                this.open_release_page(cx);
                            },
                        ),
                    ],
                ),
                Banner::Manual(reason) => (
                    "info",
                    texts::manual_reason(reason).to_owned(),
                    None,
                    vec![
                        self.bn_button(
                            "up-page",
                            t.up_open_page,
                            ButtonKind::Primary,
                            cx,
                            |this, _, cx| {
                                this.open_release_page(cx);
                            },
                        ),
                        self.bn_button(
                            "up-later",
                            t.up_later,
                            ButtonKind::Ghost,
                            cx,
                            |this, _, cx| {
                                this.dismiss_update(cx);
                            },
                        ),
                    ],
                ),
            };
        Some(
            div()
                .flex_none()
                .min_h(theme::BANNER_MIN_H)
                .px(theme::S12)
                .py(theme::S4)
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::S12)
                .bg(theme::signal_wash())
                .border_b_1()
                .border_color(theme::signal())
                .child(assay_ui::icon(glyph, theme::ICON_M, theme::signal()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_role(Role::Body).child(text))
                        .when_some(note, |d, n| {
                            d.child(div().text_role(Role::Caption).child(n))
                        }),
                )
                .children(actions)
                .into_any_element(),
        )
    }

    fn bn_button(
        &self,
        id: &'static str,
        label: &'static str,
        kind: ButtonKind,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        Button::new(id, label)
            .kind(kind)
            .height(theme::H26)
            .on_click(cx.listener(move |this, _, window, cx| f(this, window, cx)))
            .into_any_element()
    }

    /// Popover from the toolbar's "..." button, with a backdrop that closes it.
    pub fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.up.menu_open {
            return None;
        }
        let t = texts::t();
        let lang_index = usize::from(texts::lang() == Lang::En);
        let theme_index = match self.settings.theme {
            ThemePref::Auto => 0,
            ThemePref::Dark => 1,
            ThemePref::Light => 2,
        };
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(theme::S8)
                .child(div().text_role(Role::Body).child(label))
                .child(control)
        };
        let panel = div()
            .id("menu")
            .absolute()
            .top(theme::TOOLBAR_H)
            .right(theme::S8)
            .w(theme::MENU_W)
            .p(theme::S12)
            .flex()
            .flex_col()
            .gap(theme::S8)
            .rounded(theme::R12)
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::overlay())
            .shadow(theme::elev_float())
            .occlude()
            .child(
                div()
                    .text_role(Role::CardHeading)
                    .child(texts::menu_version(env!("CARGO_PKG_VERSION"))),
            )
            .child(row(
                t.menu_language,
                Segmented::new(
                    "menu-lang",
                    vec![texts::LANG_VI.into(), texts::LANG_EN.into()],
                    lang_index,
                )
                .height(theme::H26)
                .on_select(cx.processor(|this, i: usize, _window, cx| {
                    this.set_lang(if i == 0 { LangPref::Vi } else { LangPref::En }, cx);
                }))
                .into_any_element(),
            ))
            .child(row(
                t.menu_theme,
                Segmented::new(
                    "menu-theme",
                    vec![
                        t.theme_auto_short.into(),
                        t.theme_dark_short.into(),
                        t.theme_light_short.into(),
                    ],
                    theme_index,
                )
                .height(theme::H26)
                .on_select(cx.processor(|this, i: usize, window, cx| {
                    let pref = [ThemePref::Auto, ThemePref::Dark, ThemePref::Light][i.min(2)];
                    this.set_theme(pref, window, cx);
                }))
                .into_any_element(),
            ))
            .child(
                Button::new(
                    "menu-check",
                    if self.up.checking {
                        t.menu_checking
                    } else {
                        t.menu_check
                    },
                )
                .icon("refresh-cw")
                .disabled(self.up.checking)
                .on_click(
                    cx.listener(|this, _, window, cx| this.check_for_update(true, window, cx)),
                ),
            )
            .when_some(self.up.status.clone(), |d, s| {
                d.child(div().text_role(Role::Caption).child(s))
            })
            .child(
                Button::new("menu-auto", t.menu_auto)
                    .kind(ButtonKind::Ghost)
                    .icon(if self.settings.auto_update {
                        "circle-check"
                    } else {
                        "square"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_auto_update(cx))),
            )
            .child(
                Button::new("menu-remember", t.menu_remember)
                    .kind(ButtonKind::Ghost)
                    .icon(if self.settings.remember {
                        "circle-check"
                    } else {
                        "square"
                    })
                    .tooltip(t.menu_remember_tip)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_remember(cx))),
            )
            .child(
                Button::new("menu-forget", t.menu_forget)
                    .kind(ButtonKind::Ghost)
                    .icon("trash-2")
                    .disabled(self.store.is_none())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.forget_confirm = !this.forget_confirm;
                        cx.notify();
                    })),
            )
            .when(self.forget_confirm, |d| {
                d.child(div().text_role(Role::Caption).child(t.forget_confirm))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(theme::S8)
                            .child(self.bn_button(
                                "forget-no",
                                t.up_cancel,
                                ButtonKind::Ghost,
                                cx,
                                |this, _, cx| {
                                    this.forget_confirm = false;
                                    cx.notify();
                                },
                            ))
                            .child(self.bn_button(
                                "forget-yes",
                                t.forget_yes,
                                ButtonKind::Secondary,
                                cx,
                                |this, _, cx| this.forget_results(cx),
                            )),
                    )
            })
            .child(
                Button::new("menu-project", t.menu_project)
                    .kind(ButtonKind::Ghost)
                    .icon("external-link")
                    .tooltip(PROJECT_URL)
                    .on_click(cx.listener(|_, _, _, cx| cx.open_url(PROJECT_URL))),
            )
            .child(
                Button::new("menu-licences", t.menu_licences)
                    .kind(ButtonKind::Ghost)
                    .icon("info")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.up.licences_open = !this.up.licences_open;
                        cx.notify();
                    })),
            )
            .when(self.up.licences_open, |d| {
                d.child(
                    div()
                        .id("licences")
                        .max_h(theme::LICENCES_H)
                        .overflow_y_scroll()
                        .p(theme::S8)
                        .rounded(theme::R8)
                        .bg(theme::surface())
                        .text_role(Role::Caption)
                        .child(THIRD_PARTY),
                )
            });
        Some(
            div()
                .absolute()
                .inset_0()
                // Keeps the press from also reaching the "..." button, which would open it again.
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.up.menu_open = false;
                        this.forget_confirm = false;
                        cx.notify();
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}

fn progress_bar(pct: u32) -> AnyElement {
    div()
        .w(theme::PROGRESS_W)
        .h(theme::PROGRESS_H)
        .flex_none()
        .rounded(theme::R_FULL)
        .bg(theme::surface())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(pct as f32 / 100.0))
                .bg(theme::signal()),
        )
        .into_any_element()
}
