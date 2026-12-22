//! Assay application crate: the window, the list and the detail pane. `main.rs` only calls [`run`].

#![recursion_limit = "512"]

mod actions;
mod args;
mod assets;
mod demo;
mod detail;
mod empty;
mod evidence;
mod export;
mod keys;
mod list;
mod menus;
mod model;
mod open_bridge;
mod plot;
mod plot_paint;
mod scan;
mod settings;
mod spec;
mod spec_jobs;
mod state;
mod texts;
mod toolbar;
mod update_banner;
mod update_logic;
mod update_ui;
mod urls;
mod view;

#[cfg(test)]
mod source_check;

use std::rc::Rc;

use gpui_kit::*;

use assay_ui::theme;

const DEFAULT_SIZE: (f32, f32) = (1280.0, 820.0);
const MIN_SIZE: (f32, f32) = (960.0, 600.0);
/// Room kept around the first window: the native title bar and borders come on top of the size we
/// ask for, and on a low screen the title bar would end up above its top edge.
const SCREEN_MARGIN: (f32, f32) = (32.0, 80.0);

/// Default window size, smaller when the screen is.
fn first_size(screen: Option<Size<Pixels>>) -> Size<Pixels> {
    let want = size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1));
    screen.map_or(want, |s| {
        want.min(&size(
            (s.width - px(SCREEN_MARGIN.0)).max(px(MIN_SIZE.0)),
            (s.height - px(SCREEN_MARGIN.1)).max(px(MIN_SIZE.1)),
        ))
    })
}

/// Register the bundled font; on failure GPUI falls back to the system font.
#[expect(
    clippy::print_stderr,
    reason = "no logger in this app; startup problems go to stderr"
)]
fn load_fonts(cx: &mut App) {
    for (name, bytes) in assets::FONTS {
        if let Err(e) = cx
            .text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(bytes)])
        {
            eprintln!("assay: could not load font {name}: {e}");
        }
    }
}

/// Entry point called by `main`.
#[expect(
    clippy::print_stderr,
    reason = "no logger in this app; startup problems go to stderr"
)]
pub fn run() {
    let args = args::parse(std::env::args().skip(1));
    let data_dir = args.data_dir.as_deref();
    let mut saved = settings::Settings::load(&settings::settings_path(data_dir));
    let store = settings::results_path(data_dir)
        .filter(|_| !args.demo)
        .map(assay_store::Store::new);
    if let Some(t) = args.theme {
        saved.theme = t;
    }
    let lang = args.lang.unwrap_or_else(|| texts::resolve(saved.language));
    texts::set_lang(lang);
    if args.lang.is_some() {
        saved.language = match lang {
            texts::Lang::Vi => settings::LangPref::Vi,
            texts::Lang::En => settings::LangPref::En,
        };
    }
    // The Windows installer waits for this mutex, so hold it for the whole process (also --demo).
    let _running = assay_platform::running_mutex();
    let bridge: open_bridge::Shared = Rc::default();
    let app = gpui_kit::application().with_assets(assets::Assets);
    let url_bridge = Rc::clone(&bridge);
    app.on_open_urls(move |urls| open_bridge::on_urls(&url_bridge, &urls));
    app.run(move |cx| {
        gpui_kit::init(cx);
        open_bridge::attach_app(&bridge, cx.to_async());
        load_fonts(cx);
        menus::init(cx);
        theme::apply(cx, state::scheme_for(saved.theme, cx.window_appearance()));
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // Every quit ends here (last window closed, the app told to terminate, an update).
        let on_quit = store.clone();
        cx.on_app_quit(move |_| {
            // Waited for here: the returned future only gets a fraction of a second.
            if let Some(s) = &on_quit {
                s.flush();
            }
            std::future::ready(())
        })
        .detach();
        let screen = cx.primary_display().map(|d| d.visible_bounds().size);
        let bounds = Bounds::centered(None, first_size(screen), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(texts::APP_NAME.into()),
                // macOS only: the toolbar takes over the title bar row.
                appears_transparent: toolbar::MAC,
                traffic_light_position: toolbar::MAC.then(|| point(theme::S16, theme::TRAFFIC_Y)),
            }),
            window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| state::Assay::new(&args, saved, store, window, cx))
        });
        match opened {
            Ok((window, view)) => {
                open_bridge::attach_window(&bridge, window, view.downgrade());
            }
            Err(_) => {
                eprintln!("assay: could not open the window");
                cx.quit();
                return;
            }
        }
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_SIZE, MIN_SIZE, first_size};
    use gpui_kit::{px, size};

    #[test]
    fn first_window_fits_a_low_screen() {
        let want = size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1));
        assert_eq!(first_size(None), want);
        assert_eq!(first_size(Some(size(px(2560.), px(1400.)))), want);
        // 1366x768 with a 48 px taskbar: title bar and window stay on screen.
        let low = first_size(Some(size(px(1366.), px(720.))));
        assert_eq!(low, size(px(DEFAULT_SIZE.0), px(640.)));
        // Never under the minimum size.
        let tiny = first_size(Some(size(px(800.), px(500.))));
        assert_eq!(tiny, size(px(MIN_SIZE.0), px(MIN_SIZE.1)));
    }
}
