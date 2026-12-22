//! Keyboard: up/down/home/end/page move the selection, secondary-F
//! focuses the name filter, Escape clears it, Delete/Backspace take the selected row out of the
//! list. Handled on the root with the key-down event so they
//! work wherever focus is inside the window. Shortcuts that are also
//! menu items (secondary-O, secondary-Q) are bound in `menus.rs`.

use gpui_kit::*;

use crate::actions::Step;
use crate::state::Assay;

/// Rows moved by Page Up / Page Down.
const PAGE: isize = 10;

impl Assay {
    pub fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let key = k.key.as_str();
        let handled = if k.modifiers.secondary(cx) {
            match key {
                "f" => {
                    let handle = self.filter_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    true
                }
                _ => false,
            }
        } else if k.modifiers.number_of_modifiers() == 0 {
            match key {
                "up" => self.step(Step::By(-1), window, cx),
                "down" => self.step(Step::By(1), window, cx),
                "pageup" => self.step(Step::By(-PAGE), window, cx),
                "pagedown" => self.step(Step::By(PAGE), window, cx),
                "home" => self.step(Step::Home, window, cx),
                "end" => self.step(Step::End, window, cx),
                "escape" => self.clear_name_filter(window, cx),
                // Only with the list focused: in the name filter these edit the text.
                "delete" | "backspace" if self.focus.is_focused(window) => {
                    self.remove_selected(window, cx)
                }
                _ => false,
            }
        } else {
            false
        };
        if handled {
            cx.stop_propagation();
        }
    }

    fn step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // While the name filter has focus, Home/End belong to the text field.
        if matches!(step, Step::Home | Step::End) && self.filter_focused(window, cx) {
            return false;
        }
        self.move_selection(step, window, cx);
        true
    }

    fn filter_focused(&self, window: &Window, cx: &App) -> bool {
        self.filter_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }

    /// Escape: empty the filter and give focus back to the list.
    fn clear_name_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let has_text = !self.filter_input.read(cx).value().is_empty();
        if !has_text && !self.filter_focused(window, cx) {
            return false;
        }
        self.filter_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.list.set_query("");
        self.focus.focus(window, cx);
        cx.notify();
        true
    }
}
