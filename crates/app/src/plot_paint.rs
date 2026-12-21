//! Drawing helpers for the plots (lines on a canvas) and the axis tick maths. Pure functions where
//! possible so the tick choice is unit-tested.

use gpui_kit::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, point};

use assay_ui::theme;

/// Smallest "nice" step (1, 2 or 5 times a power of ten) that gives at most `max_ticks` ticks.
pub fn nice_step(range: f64, max_ticks: usize) -> f64 {
    if range <= 0.0 || max_ticks == 0 {
        return 1.0;
    }
    let mut mag = 10f64.powf((range / max_ticks as f64).log10().floor());
    loop {
        for m in [1.0, 2.0, 5.0] {
            if range / (m * mag) <= max_ticks as f64 {
                return m * mag;
            }
        }
        mag *= 10.0;
    }
}

/// Tick values from 0 up to and including `range` (the last one only when it is not crowded).
pub fn ticks(range: f64, max_ticks: usize) -> Vec<f64> {
    let step = nice_step(range, max_ticks);
    let mut out = Vec::new();
    let mut v = 0.0;
    while v <= range + step * 1e-6 {
        out.push(v);
        v += step;
    }
    out
}

/// Label for a frequency tick in kHz.
pub fn khz_label(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// Time steps worth using (seconds), so labels land on round minutes.
pub fn time_ticks(seconds: f64, max_ticks: usize) -> Vec<f64> {
    const STEPS: [f64; 14] = [
        1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0,
    ];
    let step = STEPS
        .iter()
        .copied()
        .find(|s| seconds / s <= max_ticks as f64)
        .unwrap_or(7200.0);
    let mut out = Vec::new();
    let mut v = 0.0;
    while v <= seconds {
        out.push(v);
        v += step;
    }
    out
}

fn pt(bounds: Bounds<Pixels>, fx: f32, fy: f32) -> Point<Pixels> {
    point(
        bounds.origin.x + bounds.size.width * fx,
        bounds.origin.y + bounds.size.height * fy,
    )
}

/// Straight line from (x0,y0) to (x1,y1) given as fractions of `bounds`.
pub fn line(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    from: (f32, f32),
    to: (f32, f32),
    width: Pixels,
    color: Hsla,
    dashed: bool,
) {
    let mut b = PathBuilder::stroke(width);
    if dashed {
        b = b.dash_array(&[theme::DASH_LEN, theme::DASH_GAP]);
    }
    b.move_to(pt(bounds, from.0, from.1));
    b.line_to(pt(bounds, to.0, to.1));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

/// Connected line through points given as fractions of `bounds`.
pub fn polyline(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    points: impl Iterator<Item = (f32, f32)>,
    width: Pixels,
    color: Hsla,
) {
    let mut b = PathBuilder::stroke(width);
    let mut first = true;
    for (fx, fy) in points {
        let p = pt(bounds, fx, fy);
        if first {
            b.move_to(p);
            first = false;
        } else {
            b.line_to(p);
        }
    }
    if first {
        return;
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(22.05, 8), 5.0);
        assert_eq!(nice_step(48.0, 8), 10.0);
        assert_eq!(nice_step(11.0, 8), 2.0);
        assert!(nice_step(0.0, 8) > 0.0);
    }

    #[test]
    fn tick_lists_start_at_zero_and_stay_in_range() {
        let t = ticks(22.05, 6);
        assert_eq!(t[0], 0.0);
        assert!(t.iter().all(|v| *v <= 22.05 + 1e-9));
        assert!(t.len() >= 3 && t.len() <= 7);
        assert_eq!(khz_label(5.0), "5");
        assert_eq!(khz_label(2.5), "2.5");
    }

    #[test]
    fn time_ticks_use_round_numbers() {
        assert_eq!(
            time_ticks(215.0, 8),
            vec![0.0, 30.0, 60.0, 90.0, 120.0, 150.0, 180.0, 210.0]
        );
        assert_eq!(time_ticks(3.0, 8).len(), 4);
    }
}
