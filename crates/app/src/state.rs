//! The application state: one entity that owns the list, the scanner, the selection and the
//! spectrogram jobs. `render` (in `view.rs` and friends) only reads it.

use std::cell::Cell;
use std::rc::Rc;

use assay_store::Store;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::args::Args;
use crate::model::List;
use crate::scan::Scanner;
use crate::settings::{self, Settings, ThemePref};
use crate::spec::SpecState;
use crate::{demo, texts};
use assay_ui::theme;

/// Where the pointer is over the spectrogram, as fractions of the plot (0..1, y from the top).
#[derive(Default)]
pub struct PlotState {
    /// Window-space bounds of the plot, written by its canvas while painting.
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
    pub hover: Option<(f32, f32)>,
}

/// A press on the divider between list and detail.
#[derive(Clone, Copy)]
pub struct DividerDrag {
    pub start_x: f32,
    pub start_w: f32,
}

pub struct Assay {
    pub settings: Settings,
    settings_path: std::path::PathBuf,
    /// The results database; `None` in `--demo`. Used only while remembering is on.
    pub store: Option<Store>,
    /// "Forget all results" was pressed once and waits for the confirmation.
    pub forget_confirm: bool,
    pub list: List,
    pub scanner: Scanner,
    pub selected: Option<usize>,
    pub spec: SpecState,
    pub list_scroll: UniformListScrollHandle,
    /// Scroll position of the detail pane; reset when the selection changes.
    pub detail_scroll: ScrollHandle,
    pub filter_input: Entity<InputState>,
    pub focus: FocusHandle,
    pub list_w: f32,
    pub divider: Option<DividerDrag>,
    pub plot: PlotState,
    /// One-line message shown in the toolbar (export result, errors).
    pub notice: Option<String>,
    pub pumping: bool,
    /// macOS custom title bar: the left button went down on the empty toolbar.
    pub drag_armed: bool,
    /// `--select N` while files are still arriving: applied once row N exists.
    pub pending_select: Option<usize>,
    pub up: crate::update_ui::UpdateUi,
    pub demo: bool,
    _subs: Vec<Subscription>,
}

/// Palette for a preference and the system appearance.
pub fn scheme_for(pref: ThemePref, appearance: WindowAppearance) -> theme::Scheme {
    match pref {
        ThemePref::Dark => theme::Scheme::Dark,
        ThemePref::Light => theme::Scheme::Light,
        ThemePref::Auto => match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => theme::Scheme::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => theme::Scheme::Dark,
        },
    }
}

impl Assay {
    pub fn new(
        args: &Args,
        settings: Settings,
        store: Option<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(texts::t().filter_placeholder));
        let mut subs = vec![
            cx.subscribe(&filter_input, |this, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let q = input.read(cx).value().to_string();
                    this.list.set_query(&q);
                    cx.notify();
                }
            }),
        ];
        subs.push(cx.observe_window_appearance(window, |this, window, cx| {
            if this.settings.theme == ThemePref::Auto {
                this.apply_theme(window, cx);
            }
        }));
        subs.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.scanner.recheck_missing(&this.list) {
                this.ensure_pump(window, cx);
            }
        }));
        let mut this = Self {
            settings,
            settings_path: settings::settings_path(args.data_dir.as_deref()),
            store,
            forget_confirm: false,
            list: List::default(),
            scanner: Scanner::default(),
            selected: None,
            spec: SpecState::default(),
            list_scroll: UniformListScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            filter_input,
            focus: cx.focus_handle(),
            list_w: theme::LIST_W_DEFAULT,
            divider: None,
            plot: PlotState::default(),
            notice: None,
            pumping: false,
            drag_armed: false,
            pending_select: None,
            up: crate::update_ui::UpdateUi::default(),
            demo: args.demo,
            _subs: subs,
        };
        this.apply_theme(window, cx);
        if args.demo {
            demo::fill(&mut this.list);
            this.list.rebuild();
        } else {
            if this.settings.remember {
                this.scanner.memory.clone_from(&this.store);
                this.scanner.load_saved();
                this.ensure_pump(window, cx);
            }
            let paths = args.paths.clone();
            this.add_paths(paths, window, cx);
        }
        if let Some(n) = args.select {
            match this.list.at(n) {
                Some(idx) => this.select(idx, window, cx),
                None => this.pending_select = Some(n),
            }
        }
        if let Some(d) = args.demo_update {
            this.apply_demo_update(d);
        }
        this.schedule_auto_check(window, cx);
        if let Some(n) = args.auto_cycle {
            this.auto_cycle(n, window, cx);
        }
        this.focus.focus(window, cx);
        this
    }

    /// Re-pick the palette from the saved preference and the window appearance.
    pub fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scheme = scheme_for(self.settings.theme, window.appearance());
        theme::apply(cx, scheme);
        cx.notify();
    }

    /// Write the settings; losing them is not worth interrupting the user.
    pub fn save_settings(&self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            #[expect(
                clippy::print_stderr,
                reason = "no logger; a lost preference is only worth a stderr line"
            )]
            {
                eprintln!("assay: could not save settings: {e}");
            }
        }
    }
}
