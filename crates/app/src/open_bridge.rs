//! macOS "Open with" and dropping files on the Dock icon: GPUI hands over `file://` URLs through
//! `Application::on_open_urls`, which has no access to the app. This bridge holds the paths until the
//! window exists and then adds them to the list.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, AsyncApp, WeakEntity};

use crate::state::Assay;
use crate::urls;

#[derive(Default)]
pub struct OpenBridge {
    pending: Vec<PathBuf>,
    target: Option<(AnyWindowHandle, WeakEntity<Assay>)>,
    app: Option<AsyncApp>,
}

pub type Shared = Rc<RefCell<OpenBridge>>;

/// The `on_open_urls` callback.
pub fn on_urls(shared: &Shared, list: &[String]) {
    shared
        .borrow_mut()
        .pending
        .extend(urls::paths_from_urls(list));
    flush(shared);
}

/// Called once from the app's start-up closure.
pub fn attach_app(shared: &Shared, app: AsyncApp) {
    shared.borrow_mut().app = Some(app);
}

/// Called when the window exists; also delivers paths that arrived before it.
pub fn attach_window(shared: &Shared, handle: AnyWindowHandle, view: WeakEntity<Assay>) {
    shared.borrow_mut().target = Some((handle, view));
    flush(shared);
}

fn flush(shared: &Shared) {
    let (paths, handle, view, app) = {
        let mut b = shared.borrow_mut();
        let (Some((handle, view)), Some(app)) = (b.target.clone(), b.app.clone()) else {
            return;
        };
        if b.pending.is_empty() {
            return;
        }
        (std::mem::take(&mut b.pending), handle, view, app)
    };
    app.update(|cx| {
        cx.update_window(handle, |_, window, cx| {
            view.update(cx, |this, cx| this.add_paths(paths, window, cx))
                .ok();
        })
        .ok();
    });
}
