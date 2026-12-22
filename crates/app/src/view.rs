//! Root view: toolbar, filter chips, then the list and the detail pane (or the empty state).
//! Also the drag-and-drop target and the divider between the two panes.

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::menus::{AddFiles, AddFolder, CheckForUpdates, CloseWindow, ExportCsv, Minimise};
use crate::state::{Assay, DividerDrag};
use crate::texts;
use assay_ui::theme::{self, Role, StyledExt};

impl Render for Assay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.list.is_empty() {
            self.render_empty(cx).into_any_element()
        } else {
            self.render_split(window, cx).into_any_element()
        };
        let root = div()
            .id("assay")
            .group("assay-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::frame())
            .font_family(theme::FONT)
            .text_color(theme::text())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.on_key(ev, window, cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.add_paths(paths.paths().to_vec(), window, cx);
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                this.drag_divider(ev, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.divider = None),
            )
            .child(self.render_toolbar(cx).into_any_element())
            .child(self.render_filters(cx).into_any_element())
            .children(self.render_banner(cx))
            .child(body)
            .child(drop_overlay())
            .children(self.render_menu(cx));
        menu_actions(root, cx)
    }
}

/// What the menu bar and its shortcuts do in this window.
fn menu_actions(root: Stateful<Div>, cx: &mut Context<Assay>) -> Stateful<Div> {
    root.on_action(cx.listener(|this, _: &AddFolder, window, cx| {
        this.prompt_add(true, window, cx);
    }))
    .on_action(cx.listener(|this, _: &AddFiles, window, cx| {
        this.prompt_add(false, window, cx);
    }))
    .on_action(cx.listener(|this, _: &ExportCsv, window, cx| {
        if this.list.has_results() {
            this.export_csv(window, cx);
        }
    }))
    .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
        // The menu panel shows how the check went.
        this.up.menu_open = true;
        this.check_for_update(true, window, cx);
        cx.notify();
    }))
    .on_action(|_: &Minimise, window, _| window.minimize_window())
    .on_action(|_: &CloseWindow, window, _| window.remove_window())
}

/// Highlight over the whole window while files are dragged over it (hidden otherwise).
fn drop_overlay() -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .border(theme::RING_W)
        .border_color(theme::signal())
        .bg(theme::signal_wash())
        .invisible()
        .group_drag_over::<ExternalPaths>("assay-root", |s| s.visible())
        .child(
            div()
                .text_role(Role::Verdict)
                .text_color(theme::signal())
                .child(texts::t().drop_overlay),
        )
}

impl Assay {
    fn render_split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let max_w =
            (f32::from(window.viewport_size().width) - theme::DETAIL_W_MIN).max(theme::LIST_W_MIN);
        let list_w = self.list_w.clamp(theme::LIST_W_MIN, max_w);
        let list = self.render_list(cx).into_any_element();
        let detail = self.render_detail(window, cx).into_any_element();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_row()
            .child(div().w(px(list_w)).flex_none().h_full().child(list))
            .child(
                div()
                    .id("divider")
                    .w(theme::DIVIDER_W)
                    .h_full()
                    .flex_none()
                    .cursor_col_resize()
                    .bg(theme::frame())
                    .hover(|s| s.bg(theme::line_strong()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                            this.divider = Some(DividerDrag {
                                start_x: f32::from(ev.position.x),
                                start_w: list_w,
                            });
                        }),
                    ),
            )
            .child(div().flex_1().min_w_0().h_full().child(detail))
    }

    fn drag_divider(&mut self, ev: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(d) = self.divider else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.divider = None;
            return;
        }
        let max_w =
            (f32::from(window.viewport_size().width) - theme::DETAIL_W_MIN).max(theme::LIST_W_MIN);
        self.list_w =
            (d.start_w + f32::from(ev.position.x) - d.start_x).clamp(theme::LIST_W_MIN, max_w);
        cx.notify();
    }
}
