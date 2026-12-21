//! Evidence cards under the spectrogram: frame grid (with a small plot), cutoff, bit depth and
//! sample rate. Each says what was measured and what it means in one sentence.

use std::sync::Arc;

use assay_core::Report;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::plot_paint as pp;
use crate::state::Assay;
use crate::texts;
use assay_ui::Card;
use assay_ui::theme::{self, Role, StyledExt};

/// A clean file's grid score stays below about this; drawn as a dashed reference.
const CLEAN_SCORE: f32 = 4.5;

/// Big value plus one explaining sentence.
fn value_card(title: &'static str, value: String, note: String) -> Card {
    Card::new(title)
        .grow()
        .child(div().text_role(Role::Verdict).child(value))
        .child(div().text_role(Role::Caption).child(note))
}

impl Assay {
    pub fn render_evidence(&self, r: &Arc<Report>) -> impl IntoElement {
        let t = texts::t();
        let (grid_value, grid_note) = texts::grid_card(r);
        let grid = Card::new(t.ev_grid)
            .child(div().text_role(Role::Verdict).child(grid_value))
            .when(
                r.grid.is_some() && r.info.sample_rate <= texts::GRID_MAX_RATE,
                |c| c.child(grid_plot(Arc::clone(r))),
            )
            .child(div().text_role(Role::Caption).child(grid_note));
        let (cv, cn) = texts::cutoff_card(r);
        let (bv, bn) = texts::bits_card(r);
        let (rv, rn) = texts::rate_card(r);
        div().flex().flex_col().gap(theme::S12).child(grid).child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(theme::S12)
                .child(value_card(t.ev_cutoff, cv, cn))
                .child(value_card(t.ev_bits, bv, bn))
                .child(value_card(t.ev_rate, rv, rn)),
        )
    }
}

/// Combined score at every offset; the winning one stands out in gold.
fn grid_plot(r: Arc<Report>) -> impl IntoElement {
    div()
        .w_full()
        .h(theme::GRID_PLOT_H)
        .rounded(theme::R4)
        .overflow_hidden()
        .bg(theme::plot_ink_bg())
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let Some(g) = &r.grid else { return };
                    let n = g.curve.len();
                    if n < 2 {
                        return;
                    }
                    // Scores of clean files sit around 0 and may be negative: the plot spans the
                    // lowest to the highest value, always including 0 and the weak-grid line.
                    let top = g
                        .curve
                        .iter()
                        .copied()
                        .fold(g.score, f32::max)
                        .max(CLEAN_SCORE)
                        * 1.1;
                    let bottom = g.curve.iter().copied().fold(0.0, f32::min);
                    let y = |v: f32| 1.0 - ((v - bottom) / (top - bottom)).clamp(0.0, 1.0);
                    let x = |i: usize| i as f32 / (n - 1) as f32;
                    pp::line(
                        window,
                        bounds,
                        (0.0, y(CLEAN_SCORE)),
                        (1.0, y(CLEAN_SCORE)),
                        theme::LINE_W,
                        theme::plot_grid(),
                        true,
                    );
                    pp::polyline(
                        window,
                        bounds,
                        g.curve.iter().enumerate().map(|(i, v)| (x(i), y(*v))),
                        theme::CURVE_W,
                        theme::plot_ink(),
                    );
                    let win = (g.offset as usize).min(n - 1);
                    pp::line(
                        window,
                        bounds,
                        (x(win), 1.0),
                        (x(win), y(g.curve[win])),
                        theme::RING_W,
                        theme::plot_cutoff(),
                        false,
                    );
                },
            )
            .size_full(),
        )
}
