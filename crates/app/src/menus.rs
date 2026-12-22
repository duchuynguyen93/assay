//! The macOS menu bar, and the shortcuts that go with its items. Other systems have no menu bar
//! and get only the shortcuts.

use gpui_kit::component::input::{Copy as CopyText, Cut, Paste, SelectAll};
use gpui_kit::*;

use crate::texts;

actions!(
    assay,
    [
        Quit,
        CheckForUpdates,
        AddFolder,
        AddFiles,
        ExportCsv,
        Minimise,
        CloseWindow
    ]
);

/// Bind the shortcuts and put up the menu bar.
pub fn init(cx: &mut App) {
    // Quitting runs `on_app_quit`, which flushes what is remembered.
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys(bindings());
    set_menu_bar(cx);
}

/// `KeyBinding` panics on a keystroke it cannot parse, so a test builds these.
fn bindings() -> Vec<KeyBinding> {
    if cfg!(target_os = "macos") {
        vec![
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-o", AddFolder, None),
            KeyBinding::new("cmd-m", Minimise, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
        ]
    } else {
        vec![
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-o", AddFolder, None),
        ]
    }
}

/// (Re)build the menu bar in the current language. macOS only.
pub fn set_menu_bar(cx: &App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let t = texts::t();
    cx.set_menus([
        Menu::new(texts::APP_NAME).items([
            MenuItem::action(t.bar_check, CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action(t.bar_quit, Quit),
        ]),
        Menu::new(t.bar_file).items([
            MenuItem::action(t.add_folder, AddFolder),
            MenuItem::action(t.add_files, AddFiles),
            MenuItem::separator(),
            MenuItem::action(t.bar_export, ExportCsv),
        ]),
        Menu::new(t.bar_edit).items([
            MenuItem::os_action(t.bar_cut, Cut, OsAction::Cut),
            MenuItem::os_action(t.bar_copy, CopyText, OsAction::Copy),
            MenuItem::os_action(t.bar_paste, Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::os_action(t.bar_select_all, SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(t.bar_window).items([
            MenuItem::action(t.bar_minimise, Minimise),
            MenuItem::action(t.bar_close, CloseWindow),
        ]),
    ]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_shortcut_parses() {
        assert!(!super::bindings().is_empty());
    }
}
