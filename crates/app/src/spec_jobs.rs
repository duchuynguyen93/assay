//! Spectrogram jobs for the selected file: debounce, decode on a background thread, cancel on a new
//! selection, drop stale results, keep a small cache and release textures that fall out of it.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;

use crate::model::Freshness;
use crate::spec::{self, COLS, ROWS, SpecImage, SpecStatus};
use crate::state::Assay;
use crate::{demo, texts};

/// What the worker hands back: pixels, not a texture (textures are made on the UI thread).
struct Computed {
    bgra: spec::Bgra,
    seconds: f64,
    sample_rate: u32,
}

fn compute(path: &Path, demo_mode: bool, cancel: &AtomicBool) -> Result<Option<Computed>, String> {
    let s = if demo_mode {
        Some(demo::synthetic(path, COLS, ROWS))
    } else {
        assay_media::spectrogram(path, COLS, ROWS, cancel).map_err(|e| texts::error_reason(&e))?
    };
    Ok(s.map(|s| Computed {
        seconds: s.seconds,
        sample_rate: s.sample_rate,
        bgra: spec::to_bgra(&s),
    }))
}

impl Assay {
    /// The selection changed: cancel what is running and start over for the new file.
    pub fn request_spec(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spec.cancel.store(true, Ordering::Relaxed);
        self.spec.epoch += 1;
        self.plot.hover = None;
        let epoch = self.spec.epoch;
        let Some(entry) = self.selected.and_then(|i| self.list.entry(i)) else {
            self.spec.status = SpecStatus::Idle;
            return;
        };
        if entry.freshness == Freshness::Missing {
            self.spec.status = SpecStatus::Missing;
            return;
        }
        let path = entry.path.clone();
        if let Some(img) = self.spec.cache.get(&path) {
            self.spec.status = SpecStatus::Ready(img);
            return;
        }
        self.spec.status = SpecStatus::Waiting;
        let cancel = Arc::new(AtomicBool::new(false));
        self.spec.cancel = Arc::clone(&cancel);
        let demo_mode = self.demo;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(spec::DEBOUNCE).await;
            let still_wanted = this
                .update(cx, |this, cx| {
                    let wanted = this.spec.epoch == epoch;
                    if wanted {
                        this.spec.status = SpecStatus::Loading;
                        cx.notify();
                    }
                    wanted
                })
                .unwrap_or(false);
            if !still_wanted {
                return;
            }
            let job_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { compute(&job_path, demo_mode, &cancel) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.spec_finished(epoch, path, result, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn spec_finished(
        &mut self,
        epoch: u64,
        path: std::path::PathBuf,
        result: Result<Option<Computed>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if epoch != self.spec.epoch {
            // The selection moved on; nothing was uploaded, so there is nothing to release.
            return;
        }
        self.spec.status = match result {
            Ok(Some(c)) => match SpecImage::from_bgra(c.bgra, c.seconds, c.sample_rate) {
                Some(img) => {
                    let img = Arc::new(img);
                    for old in self.spec.cache.insert(path, Arc::clone(&img)) {
                        cx.drop_image(Arc::clone(&old.image), Some(window));
                    }
                    SpecStatus::Ready(img)
                }
                None => SpecStatus::Failed(texts::spec_failed("image")),
            },
            Ok(None) => SpecStatus::Idle,
            Err(e) => SpecStatus::Failed(texts::spec_failed(&e)),
        };
        cx.notify();
    }
}
