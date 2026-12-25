//! Things the user can do: add files, stop, clear, export, filter, select, check deeply, reveal.
//! Every method that changes what is shown ends in `cx.notify()`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use assay_core::Depth;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::export;
use crate::model::{Filter, Sort};
use crate::settings::{DepthPref, LangPref};
use crate::state::Assay;
use crate::texts;

/// Worker messages are applied at most this often.
const BATCH: Duration = Duration::from_millis(50);

impl Assay {
    pub fn depth(&self) -> Depth {
        self.settings.depth.into()
    }

    /// Add files or folders; scanning starts at once. Paths already in the list are ignored.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.scanner.add_paths(paths);
        self.ensure_pump(window, cx);
        cx.notify();
    }

    /// Ask for folders (`secondary-O`, toolbar) or files.
    pub fn prompt_add(&mut self, folders: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update_in(cx, |this, window, cx| this.add_paths(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Drain worker messages every `BATCH` while anything is going on, then stop polling.
    pub fn ensure_pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pumping {
            return;
        }
        self.pumping = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(BATCH).await;
                match this.update_in(cx, |this, window, cx| this.pump(window, cx)) {
                    Ok(true) => {}
                    Ok(false) => break,
                    // A failed update must not end the loop while the view lives, or the
                    // worker messages would pile up unseen.
                    Err(_) if this.upgrade().is_none() => break,
                    Err(_) => {}
                }
            }
        })
        .detach();
    }

    /// Apply what the workers sent. Returns whether polling should go on.
    fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let msgs = self.scanner.drain();
        if !msgs.is_empty() {
            let before = self.selected;
            let depth = self.depth();
            let mut changed = false;
            for m in msgs {
                changed |= self.scanner.apply(m, &mut self.list, depth);
            }
            if let Some((name, e)) = self.scanner.deep_error.take() {
                self.notice = Some(texts::deep_failed(&name, &texts::error_reason(&e)));
                cx.notify();
            }
            if changed {
                self.list.rebuild();
                match self.pending_select {
                    Some(n) => {
                        if let Some(idx) = self.list.at(n) {
                            self.pending_select = None;
                            self.select(idx, window, cx);
                        }
                    }
                    None if self.selected.is_none() => {
                        if let Some(first) = self.list.at(0) {
                            self.select(first, window, cx);
                        }
                    }
                    None => {}
                }
                cx.notify();
            }
            self.drop_replaced(before, window, cx);
        }
        let keep = self.scanner.pending();
        if !keep {
            self.pumping = false;
            cx.notify();
        }
        keep
    }

    /// Files that changed under their rows: their spectrograms are out of date.
    fn drop_replaced(
        &mut self,
        before: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut redraw = false;
        for path in std::mem::take(&mut self.scanner.replaced) {
            if let Some(img) = self.spec.cache.remove(&path) {
                cx.drop_image(Arc::clone(&img.image), Some(window));
            }
            redraw |= before.and_then(|i| self.list.path(i)) == Some(path.as_path());
        }
        if redraw {
            self.request_spec(window, cx);
        }
    }

    /// Scan again the rows marked "changed".
    pub fn check_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let depth = self.depth();
        self.notice = None;
        self.scanner.check_again(&mut self.list, depth);
        self.list.rebuild();
        self.drop_replaced(self.selected, window, cx);
        self.ensure_pump(window, cx);
        cx.notify();
    }

    /// Take the selected row out of the list and select its neighbour. The file stays.
    pub fn remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(idx) = self.selected else {
            return false;
        };
        // A row the filter hides is not removed by a key press.
        let Some(pos) = self.list.pos_of(idx) else {
            return false;
        };
        self.scanner.remove(idx, &mut self.list);
        self.list.rebuild();
        self.selected = None;
        let next = pos.min(self.list.view_len().saturating_sub(1));
        match self.list.at(next) {
            Some(n) => self.select(n, window, cx),
            None => self.request_spec(window, cx),
        }
        cx.notify();
        true
    }

    /// The "Remember scan results" setting. Off deletes what was kept and stops writing.
    pub fn toggle_remember(&mut self, cx: &mut Context<Self>) {
        self.settings.remember = !self.settings.remember;
        self.forget_confirm = false;
        if self.settings.remember {
            self.scanner.memory.clone_from(&self.store);
            if let Some(memory) = &self.store {
                memory.set_list(self.list.saved_rows());
                for (path, checked, report, marked) in self.list.results() {
                    memory.put(path, checked, report, marked);
                }
            }
        } else {
            self.scanner.memory = None;
            if let Some(memory) = &self.store {
                memory.forget_all();
            }
        }
        self.save_settings();
        cx.notify();
    }

    /// Delete the remembered results; the visible list stays.
    pub fn forget_results(&mut self, cx: &mut Context<Self>) {
        if let Some(memory) = &self.store {
            memory.forget_results();
        }
        self.forget_confirm = false;
        cx.notify();
    }

    pub fn stop_scan(&mut self, cx: &mut Context<Self>) {
        self.scanner.stop(&mut self.list);
        self.list.rebuild();
        cx.notify();
    }

    /// Developer flag: select the next row every 300 ms, `steps` times.
    pub fn auto_cycle(&mut self, steps: u32, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..steps {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                this.update_in(cx, |this, window, cx| {
                    this.move_selection(Step::By(1), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Scan again what Stop skipped.
    pub fn continue_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let depth = self.depth();
        self.scanner.resume(&mut self.list, depth);
        self.list.rebuild();
        self.ensure_pump(window, cx);
        cx.notify();
    }

    /// Empty the list. Files on disk are never touched.
    pub fn clear_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scanner.reset();
        self.list.clear();
        // The remembered results stay; only the list is emptied.
        if let Some(memory) = &self.scanner.memory {
            memory.set_list(Vec::new());
        }
        self.selected = None;
        self.notice = None;
        self.spec
            .cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.spec.epoch += 1;
        self.spec.status = crate::spec::SpecStatus::Idle;
        for img in self.spec.cache.drain() {
            cx.drop_image(Arc::clone(&img.image), Some(window));
        }
        self.plot.hover = None;
        cx.notify();
    }

    pub fn set_filter(&mut self, f: Filter, cx: &mut Context<Self>) {
        self.list.set_filter(f);
        cx.notify();
    }

    pub fn toggle_sort(&mut self, cx: &mut Context<Self>) {
        let next = match self.list.sort() {
            Sort::Order => Sort::Worst,
            Sort::Worst => Sort::Order,
        };
        self.list.set_sort(next);
        cx.notify();
    }

    pub fn set_depth(&mut self, depth: DepthPref, cx: &mut Context<Self>) {
        self.settings.depth = depth;
        self.save_settings();
        cx.notify();
    }

    pub fn set_lang(&mut self, lang: LangPref, cx: &mut Context<Self>) {
        self.settings.language = lang;
        texts::set_lang(texts::resolve(lang));
        crate::menus::set_menu_bar(cx);
        self.save_settings();
        cx.notify();
    }

    pub fn set_theme(
        &mut self,
        pref: crate::settings::ThemePref,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.theme = pref;
        self.save_settings();
        self.apply_theme(window, cx);
    }

    /// Select an entry by index, scroll it into view and ask for its spectrogram.
    pub fn select(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.entry(idx).is_none() {
            return;
        }
        self.selected = Some(idx);
        self.detail_scroll.set_offset(Point::default());
        if let Some(pos) = self.list.pos_of(idx) {
            self.list_scroll
                .scroll_to_item(pos, ScrollStrategy::Nearest);
        }
        self.request_spec(window, cx);
        cx.notify();
    }

    /// Move the selection by `delta` rows of the shown list, or to an end.
    pub fn move_selection(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.list.view_len();
        if n == 0 {
            return;
        }
        let cur = self.selected.and_then(|i| self.list.pos_of(i));
        let pos = match (step, cur) {
            (Step::Home, _) => 0,
            (Step::End, _) => n - 1,
            (Step::By(d), Some(c)) => c.saturating_add_signed(d).min(n - 1),
            (Step::By(_), None) => 0,
        };
        if let Some(idx) = self.list.at(pos) {
            self.select(idx, window, cx);
        }
    }

    pub fn reveal_selected(&self, cx: &mut Context<Self>) {
        if let Some(path) = self.selected.and_then(|i| self.list.path(i)) {
            cx.reveal_path(path);
        }
    }

    pub fn check_deep(&mut self, cx: &mut Context<Self>, window: &mut Window) {
        let Some(idx) = self.selected else { return };
        let Some(path) = self.list.path(idx).map(PathBuf::from) else {
            return;
        };
        // The message of an earlier failed check would outlive a retry that succeeds.
        self.notice = None;
        self.scanner.check_deep(idx, path);
        self.ensure_pump(window, cx);
        cx.notify();
    }

    pub fn export_csv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = export::csv_text(&self.list.finished());
        let dir = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let rx = cx.prompt_for_new_path(&dir, Some("assay-report.csv"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, text) })
                .await;
            this.update(cx, |this, cx| {
                this.notice = Some(match written {
                    Ok(()) => texts::export_ok(&path.display().to_string()),
                    Err(e) => texts::export_failed(&e.to_string()),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// How a key moves the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    By(isize),
    Home,
    End,
}
