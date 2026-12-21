//! Spectrogram colour map: inferno-like, perceptually ordered from dark (quiet) to bright (loud).

use std::sync::OnceLock;

use gpui_kit::{Hsla, rgb};

/// Control points (position, 0xRRGGBB) sampled from matplotlib's inferno.
const STOPS: [(f32, u32); 10] = [
    (0.0, 0x00_00_04),
    (0.125, 0x1B_0C_41),
    (0.25, 0x4A_0C_6B),
    (0.375, 0x78_1C_6D),
    (0.5, 0xA5_2C_60),
    (0.625, 0xCF_44_46),
    (0.75, 0xED_69_25),
    (0.875, 0xFB_9B_06),
    (0.9375, 0xF7_D1_3D),
    (1.0, 0xFC_FF_A4),
];

/// Entries in the lookup table.
pub const LUT_LEN: usize = 256;

fn lerp(a: u32, b: u32, f: f32) -> u8 {
    let (a, b) = (a as f32, b as f32);
    (a + (b - a) * f).round().clamp(0.0, 255.0) as u8
}

fn rgb_at(t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let mut i = 1;
    while i < STOPS.len() - 1 && STOPS[i].0 < t {
        i += 1;
    }
    let (t0, c0) = STOPS[i - 1];
    let (t1, c1) = STOPS[i];
    let f = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
    let ch = |shift: u32| lerp((c0 >> shift) & 255, (c1 >> shift) & 255, f);
    [ch(16), ch(8), ch(0)]
}

/// 256 colours in BGRA byte order (what GPUI reads from a `RenderImage`), alpha 255.
pub fn lut_bgra() -> &'static [[u8; 4]; LUT_LEN] {
    static LUT: OnceLock<[[u8; 4]; LUT_LEN]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut out = [[0u8; 4]; LUT_LEN];
        for (i, px) in out.iter_mut().enumerate() {
            let [r, g, b] = rgb_at(i as f32 / (LUT_LEN - 1) as f32);
            *px = [b, g, r, 255];
        }
        out
    })
}

/// Colour for `t` in 0..1 (legend swatches).
pub fn color(t: f32) -> Hsla {
    let [r, g, b] = rgb_at(t);
    rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(px: [u8; 4]) -> f32 {
        0.2126 * f32::from(px[2]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[0])
    }

    #[test]
    fn brightness_rises_along_the_map() {
        let lut = lut_bgra();
        for w in lut.windows(2) {
            assert!(luma(w[1]) >= luma(w[0]) - 0.5, "not monotonic: {w:?}");
        }
        assert!(luma(lut[0]) < 5.0);
        assert!(luma(lut[LUT_LEN - 1]) > 230.0);
    }

    #[test]
    fn bgra_order_and_opaque() {
        let lut = lut_bgra();
        // Three quarters up the map is orange: red > green > blue, so byte 2 is R and byte 0 is B.
        let orange = lut[LUT_LEN * 3 / 4];
        assert!(orange[2] > orange[1] && orange[1] > orange[0], "{orange:?}");
        assert!(lut.iter().all(|p| p[3] == 255));
    }
}
