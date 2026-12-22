//! The spectrogram card: image with a kHz axis on the left (linear, 0 to Nyquist), a time axis
//! below, the dB legend, a dashed line at the cutoff, a crosshair readout, and next to it the
//! narrow average-spectrum curve that shares the same vertical axis.

use std::rc::Rc;
use std::sync::Arc;

use assay_core::Report;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::plot_paint as pp;
use crate::spec::{DB_MAX, DB_MIN, SpecImage, SpecStatus};
use crate::state::Assay;
use crate::texts;
use assay_ui::Card;
use assay_ui::colormap;
use assay_ui::theme::{self, Role, StyledExt};

/// Legend swatches (a gradient built from this many bars).
const LEGEND_STEPS: usize = 48;
/// Label spacing target, in pixels.
/// More dashes than any plot width needs; the line clips the extra ones.
const DASHES: usize = 240;
const TICK_SPACING_Y: f32 = 44.0;
const TICK_SPACING_X: f32 = 84.0;

impl Assay {
    pub fn render_spectrogram(
        &self,
        report: Option<&Arc<Report>>,
        plot_h: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = texts::t();
        let ready = match &self.spec.status {
            SpecStatus::Ready(img) => Some(Arc::clone(img)),
            _ => None,
        };
        let rate = report
            .map(|r| r.info.sample_rate)
            .or_else(|| ready.as_ref().map(|i| i.sample_rate));
        let seconds = ready
            .as_ref()
            .map(|i| i.seconds)
            .or_else(|| report.and_then(|r| r.info.seconds()));
        let nyquist = rate.map(|r| f64::from(r) / 2.0);

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::S8)
            .child(
                div()
                    .w(theme::AXIS_W)
                    .flex_none()
                    .text_role(Role::Caption)
                    .text_right()
                    .child("kHz"),
            )
            .child(
                div()
                    .flex_1()
                    .text_role(Role::CardHeading)
                    .child(t.spectrogram),
            )
            .child(
                div()
                    .w(theme::AVG_W)
                    .flex_none()
                    .text_role(Role::Caption)
                    .child(t.avg_spectrum),
            );

        let plot = self
            .plot_area(ready.as_ref(), report, nyquist, seconds, cx)
            .into_any_element();
        let main = div()
            .flex()
            .flex_row()
            .gap(theme::S8)
            .h(plot_h)
            .child(y_axis(nyquist, f32::from(plot_h)))
            .child(plot)
            .child(avg_panel(report.cloned(), nyquist));

        let time_row = div()
            .flex()
            .flex_row()
            .gap(theme::S8)
            .h(theme::AXIS_H)
            .child(div().w(theme::AXIS_W).flex_none())
            .child(x_axis(seconds))
            .child(db_scale());
        let legend_row = div().flex().flex_row().justify_end().child(legend());

        Card::untitled()
            .child(header)
            .child(main)
            .child(time_row)
            .child(legend_row)
    }

    /// The image (or a status message), gridlines, cutoff line and crosshair.
    fn plot_area(
        &self,
        img: Option<&Arc<SpecImage>>,
        report: Option<&Arc<Report>>,
        nyquist: Option<f64>,
        seconds: Option<f64>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bounds_cell = Rc::clone(&self.plot.bounds);
        let cutoff_frac = report
            .and_then(|r| r.cutoff)
            .zip(nyquist)
            .map(|(c, ny)| (f64::from(c.hz) / ny).clamp(0.0, 1.0) as f32);
        let grid_fracs: Vec<f32> = nyquist
            .map(|ny| {
                pp::ticks(ny / 1000.0, 8)
                    .iter()
                    .map(|k| (k * 1000.0 / ny) as f32)
                    .collect()
            })
            .unwrap_or_default();
        let mut area = div()
            .id("plot")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .rounded(theme::R4)
            .bg(theme::plot_empty())
            .cursor_crosshair();
        match (img, &self.spec.status) {
            (Some(img), _) => {
                area = area.child(
                    gpui_kit::img(ImageSource::Render(Arc::clone(&img.image)))
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                );
            }
            (None, status) => {
                let text = match status {
                    SpecStatus::Loading => t_loading(),
                    SpecStatus::Failed(e) => e.clone(),
                    SpecStatus::Waiting => texts::t().spec_waiting.to_owned(),
                    SpecStatus::Missing => texts::t().state_missing.to_owned(),
                    _ => texts::t().spec_unavailable.to_owned(),
                };
                area = area.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(theme::S16)
                        .text_role(Role::Caption)
                        .text_color(theme::text_subtle())
                        .child(text),
                );
            }
        }
        // Bounds are captured by an empty canvas. Lines are plain divs because paths painted by a
        // canvas end up under the image sprite.
        let paint_cell = bounds_cell;
        area = area.child(
            canvas(move |bounds, _, _| paint_cell.set(bounds), |_, (), _, _| {})
                .absolute()
                .size_full(),
        );
        for f in &grid_fracs {
            area = area.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(relative(1.0 - f))
                    .h(theme::LINE_W)
                    .bg(theme::plot_grid()),
            );
        }
        if let Some(f) = cutoff_frac {
            area = area.child(dashed_line(f));
        }
        if let Some(f) = cutoff_frac {
            let khz = report
                .and_then(|r| r.cutoff)
                .map(|c| texts::fmt_khz(c.hz))
                .unwrap_or_default();
            // Above the line, or below it when the line is near the top edge.
            let below = f > 0.9;
            area = area.child(
                div()
                    .absolute()
                    .right(theme::S8)
                    .top(relative(1.0 - f))
                    .mt(if below {
                        theme::S4
                    } else {
                        -theme::H24 - theme::S4
                    })
                    .h(theme::H24)
                    .px(theme::S8)
                    .flex()
                    .items_center()
                    .rounded(theme::R4)
                    .bg(theme::plot_ink_bg())
                    .text_role(Role::Mono)
                    .text_color(theme::plot_cutoff())
                    .child(format!("{} {khz} kHz", texts::t().cutoff_label)),
            );
        }
        if let (Some((fx, fy)), Some(ny), Some(secs)) = (self.plot.hover, nyquist, seconds) {
            area = area
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(fx))
                        .w(theme::CROSSHAIR_W)
                        .bg(theme::plot_ink()),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(relative(fy))
                        .h(theme::CROSSHAIR_W)
                        .bg(theme::plot_ink()),
                );
            let db = img.and_then(|i| i.db_at(fx, fy));
            let text = texts::readout(
                f64::from(fx) * secs,
                (f64::from(1.0 - fy) * ny / 1000.0) as f32,
                db.unwrap_or(DB_MIN),
            );
            let mut tip = div()
                .absolute()
                .h(theme::H24)
                .px(theme::S8)
                .flex()
                .items_center()
                .rounded(theme::R4)
                .bg(theme::plot_ink_bg())
                .text_role(Role::Mono)
                .text_color(theme::plot_ink())
                .whitespace_nowrap();
            tip = if fx > 0.6 {
                tip.right(relative(1.0 - fx)).mr(theme::READOUT_OFFSET)
            } else {
                tip.left(relative(fx)).ml(theme::READOUT_OFFSET)
            };
            tip = if fy > 0.85 {
                tip.bottom(relative(1.0 - fy)).mb(theme::READOUT_OFFSET)
            } else {
                tip.top(relative(fy)).mt(theme::READOUT_OFFSET)
            };
            area = area.child(tip.child(text));
        }
        area.on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
            let b = this.plot.bounds.get();
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            if w > 0.0 && h > 0.0 {
                let fx = (f32::from(ev.position.x - b.origin.x) / w).clamp(0.0, 1.0);
                let fy = (f32::from(ev.position.y - b.origin.y) / h).clamp(0.0, 1.0);
                this.plot.hover = Some((fx, fy));
                cx.notify();
            }
        }))
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if !hovered && this.plot.hover.take().is_some() {
                cx.notify();
            }
        }))
    }
}

/// Dashed horizontal line across the plot at `f` of the height from the bottom.
fn dashed_line(f: f32) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(relative(1.0 - f))
        .h(theme::RING_W)
        .overflow_hidden()
        .flex()
        .flex_row()
        .gap(theme::DASH_GAP)
        .children((0..DASHES).map(|_| {
            div()
                .w(theme::DASH_LEN)
                .h_full()
                .flex_none()
                .bg(theme::plot_cutoff())
        }))
}

fn t_loading() -> String {
    texts::t().spec_loading.to_owned()
}

/// kHz labels, linear from 0 (bottom) to Nyquist (top).
fn y_axis(nyquist: Option<f64>, height: f32) -> impl IntoElement {
    let mut col = div().relative().w(theme::AXIS_W).h_full().flex_none();
    if let Some(ny) = nyquist {
        let top_khz = ny / 1000.0;
        let max_ticks = (height / TICK_SPACING_Y).floor().max(2.0) as usize;
        let mut vals = pp::ticks(top_khz, max_ticks);
        // Nyquist itself, unless it would sit on top of the last round tick.
        let step = pp::nice_step(top_khz, max_ticks);
        if vals.last().is_none_or(|l| top_khz - l > step * 0.4) {
            vals.push(top_khz);
        }
        for v in vals {
            let f = (v / top_khz) as f32;
            col = col.child(
                div()
                    .absolute()
                    .right_0()
                    .top(relative(1.0 - f))
                    .mt(-theme::S8)
                    .text_role(Role::Mono)
                    .child(pp::khz_label(v)),
            );
        }
    }
    col
}

/// Time labels under the image.
fn x_axis(seconds: Option<f64>) -> impl IntoElement {
    let mut row = div().relative().flex_1().min_w_0().h_full();
    if let Some(secs) = seconds.filter(|s| *s > 0.0) {
        for v in pp::time_ticks(secs, (720.0 / TICK_SPACING_X) as usize) {
            let f = (v / secs) as f32;
            if f > 0.93 {
                continue;
            }
            row = row.child(
                div()
                    .absolute()
                    .left(relative(f))
                    .ml(-(theme::TICK_LABEL_W / 2.0))
                    .w(theme::TICK_LABEL_W)
                    .text_center()
                    .text_role(Role::Mono)
                    .child(
                        texts::fmt_time(v)
                            .split('.')
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                    ),
            );
        }
    }
    row
}

/// dB labels under the average-spectrum panel.
fn db_scale() -> impl IntoElement {
    div()
        .w(theme::AVG_W)
        .flex_none()
        .flex()
        .flex_row()
        .justify_between()
        .text_role(Role::Mono)
        .child(format!("{DB_MIN:.0}"))
        .child(format!("{DB_MAX:.0} dB"))
}

/// Colour bar from quiet to loud with its dB ends.
fn legend() -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::S6)
        .child(div().text_role(Role::Mono).child(format!("{DB_MIN:.0}")))
        .child(
            div()
                .w(theme::LEGEND_W)
                .h(theme::LEGEND_H)
                .flex()
                .flex_row()
                .rounded(theme::R4)
                .overflow_hidden()
                .children((0..LEGEND_STEPS).map(|i| {
                    div()
                        .flex_1()
                        .h_full()
                        .bg(colormap::color(i as f32 / (LEGEND_STEPS - 1) as f32))
                })),
        )
        .child(
            div()
                .text_role(Role::Mono)
                .child(format!("{DB_MAX:.0} {}", texts::t().legend_db)),
        )
}

/// Average spectrum: level (x, dB) against frequency (y, same axis as the image).
fn avg_panel(report: Option<Arc<Report>>, nyquist: Option<f64>) -> impl IntoElement {
    let cutoff_frac = report
        .as_ref()
        .and_then(|r| r.cutoff)
        .zip(nyquist)
        .map(|(c, ny)| (f64::from(c.hz) / ny).clamp(0.0, 1.0) as f32);
    div()
        .w(theme::AVG_W)
        .flex_none()
        .h_full()
        .rounded(theme::R4)
        .overflow_hidden()
        .bg(theme::plot_ink_bg())
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for db in [-90.0f32, -60.0, -30.0] {
                        let x = (db - DB_MIN) / (DB_MAX - DB_MIN);
                        pp::line(
                            window,
                            bounds,
                            (x, 0.0),
                            (x, 1.0),
                            theme::LINE_W,
                            theme::plot_grid(),
                            false,
                        );
                    }
                    if let Some(f) = cutoff_frac {
                        pp::line(
                            window,
                            bounds,
                            (0.0, 1.0 - f),
                            (1.0, 1.0 - f),
                            theme::LINE_W,
                            theme::plot_cutoff(),
                            true,
                        );
                    }
                    let Some(r) = &report else { return };
                    let n = r.spectrum.len();
                    if n < 2 {
                        return;
                    }
                    let pts = r.spectrum.iter().enumerate().map(|(i, db)| {
                        let x = ((db - DB_MIN) / (DB_MAX - DB_MIN)).clamp(0.0, 1.0);
                        (x, 1.0 - i as f32 / (n - 1) as f32)
                    });
                    pp::polyline(window, bounds, pts, theme::CURVE_W, theme::plot_ink());
                },
            )
            .size_full(),
        )
}
