//! The tray icon's badge: how many sessions wait on the user, drawn onto the
//! icon at runtime with a system font.
//!
//! On macOS the icon is a template (only alpha counts, the menu bar tints
//! it), so the badge is a solid disc with the number knocked out, set off
//! from the glyph by a transparent gap. Elsewhere it is a red disc with a
//! white number. Without a usable font the disc stays empty.

use std::sync::OnceLock;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont};

/// RGBA pixels, row-major.
pub struct Canvas {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Badge diameter as a fraction of the icon height.
const DIAMETER: f32 = 0.6;
/// Transparent gap around the badge, as a fraction of its diameter.
const GAP: f32 = 0.12;
/// Number height (cap height) as a fraction of the badge diameter.
const DIGIT_HEIGHT: f32 = 0.62;
/// Supersampling per axis for the disc's anti-aliased edge.
const SAMPLES: u32 = 4;
const RED: [u8; 3] = [0xFF, 0x3B, 0x30];

const FONTS: [(&str, u32); 6] = [
    ("/System/Library/Fonts/SFNS.ttf", 0),
    ("/System/Library/Fonts/Helvetica.ttc", 1),
    ("C:\\Windows\\Fonts\\segoeuib.ttf", 0),
    ("C:\\Windows\\Fonts\\arialbd.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
    ("/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf", 0),
];

fn font() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        FONTS.iter().find_map(|(path, index)| {
            let data = std::fs::read(path).ok()?;
            let mut font = FontVec::try_from_vec_and_index(data, *index).ok()?;
            // A variable font (SF) defaults to regular; the badge wants bold.
            font.set_variation(b"wght", 700.0);
            Some(font)
        })
    })
    .as_ref()
}

/// The badge text: the count, or "9+" above nine.
pub fn label(count: usize) -> String {
    if count > 9 {
        "9+".to_string()
    } else {
        count.to_string()
    }
}

/// Fraction of pixel `(x, y)` inside the circle around `(cx, cy)`.
fn disc_coverage(x: u32, y: u32, cx: f32, cy: f32, radius: f32) -> f32 {
    let mut inside = 0;
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32 - cx;
            let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32 - cy;
            if px * px + py * py <= radius * radius {
                inside += 1;
            }
        }
    }
    inside as f32 / (SAMPLES * SAMPLES) as f32
}

/// Coverage (0..=1) of the label, centred on `(cx, cy)`, per pixel.
fn text_coverage(text: &str, width: u32, height: u32, cx: f32, cy: f32, diameter: f32) -> Vec<f32> {
    let mut coverage = vec![0.0; (width * height) as usize];
    let Some(font) = font() else {
        return coverage;
    };
    // Size by cap height so digits look centred; narrow it for "9+".
    let cap = font
        .outline_glyph(font.glyph_id('8').with_scale(PxScale::from(100.0)))
        .map_or(70.0, |glyph| glyph.px_bounds().height());
    let mut px = 100.0 * DIGIT_HEIGHT * diameter / cap;
    let advance = |px: f32| {
        let scaled = font.as_scaled(PxScale::from(px));
        text.chars()
            .map(|c| scaled.h_advance(font.glyph_id(c)))
            .sum::<f32>()
    };
    let room = diameter * 0.78;
    if advance(px) > room {
        px *= room / advance(px);
    }
    let scale = PxScale::from(px);
    let scaled = font.as_scaled(scale);
    let mut x = cx - advance(px) / 2.0;
    let baseline = cy + (cap * px / 100.0) / 2.0;
    for c in text.chars() {
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(x, baseline));
        x += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, value| {
            let px = bounds.min.x as i64 + i64::from(gx);
            let py = bounds.min.y as i64 + i64::from(gy);
            if (0..i64::from(width)).contains(&px) && (0..i64::from(height)).contains(&py) {
                let at = (py * i64::from(width) + px) as usize;
                coverage[at] = (coverage[at] + value).min(1.0);
            }
        });
    }
    coverage
}

/// The icon with a badge for `count` (> 0) at its top-right corner. A
/// template icon is widened so the badge does not cover the glyph's middle;
/// a coloured one keeps its square shape.
pub fn draw(base: &Canvas, count: usize, template: bool) -> Canvas {
    let height = base.height;
    let diameter = (height as f32 * DIAMETER).round();
    let width = if template {
        base.width + (diameter / 2.0).round() as u32
    } else {
        base.width
    };
    let radius = diameter / 2.0;
    let (cx, cy) = (width as f32 - radius, radius);
    let gap = radius + diameter * GAP;
    let text = text_coverage(&label(count), width, height, cx, cy, diameter);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            let mut pixel = [0.0f32; 4];
            if x < base.width {
                let from = ((y * base.width + x) * 4) as usize;
                for (channel, value) in pixel.iter_mut().zip(&base.rgba[from..from + 4]) {
                    *channel = f32::from(*value) / 255.0;
                }
            }
            // Clear the glyph around the badge, then lay the disc over it.
            let keep = 1.0 - disc_coverage(x, y, cx, cy, gap);
            pixel[3] *= keep;
            let disc = disc_coverage(x, y, cx, cy, radius);
            let number = text[(y * width + x) as usize];
            let ink = number * disc;
            if template {
                // Alpha only: the number is a hole in the disc.
                pixel = [
                    0.0,
                    0.0,
                    0.0,
                    (pixel[3] * (1.0 - disc) + disc - ink).clamp(0.0, 1.0),
                ];
            } else {
                let colour = RED.map(|c| f32::from(c) / 255.0);
                for channel in 0..3 {
                    let badge = colour[channel] * (1.0 - ink / disc.max(f32::EPSILON))
                        + ink / disc.max(f32::EPSILON);
                    pixel[channel] = pixel[channel] * (1.0 - disc) + badge * disc;
                }
                pixel[3] = pixel[3] * (1.0 - disc) + disc;
            }
            for (out, value) in rgba[at..at + 4].iter_mut().zip(pixel) {
                *out = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    Canvas {
        rgba,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(size: u32) -> Canvas {
        Canvas {
            rgba: vec![0; (size * size * 4) as usize],
            width: size,
            height: size,
        }
    }

    #[test]
    fn large_counts_are_capped() {
        assert_eq!(label(3), "3");
        assert_eq!(label(12), "9+");
    }

    #[test]
    fn a_template_badge_widens_the_icon_and_fills_its_corner() {
        let icon = draw(&blank(36), 2, true);
        assert!(icon.width > 36);
        assert_eq!(icon.rgba.len(), (icon.width * 36 * 4) as usize);
        // The disc's left edge, at its vertical centre, is opaque.
        let radius = (36.0 * DIAMETER / 2.0).round() as u32;
        let x = icon.width - 2 * radius + 2;
        let alpha = icon.rgba[((radius * icon.width + x) * 4 + 3) as usize];
        assert!(alpha > 200, "alpha {alpha}");
    }

    #[test]
    fn a_coloured_badge_keeps_the_icon_square() {
        let icon = draw(&blank(32), 1, false);
        assert_eq!((icon.width, icon.height), (32, 32));
    }

    /// Writes sample badges as raw RGBA for a visual check:
    /// `BADGE_DUMP=dir cargo test badge -- --ignored`.
    #[test]
    #[ignore = "writes files for a visual check"]
    fn dump_samples() {
        let Ok(dir) = std::env::var("BADGE_DUMP") else {
            return;
        };
        let image = tauri::include_image!("icons/tray-template.png");
        let base = Canvas {
            rgba: image.rgba().to_vec(),
            width: image.width(),
            height: image.height(),
        };
        for (count, template) in [(1, true), (3, true), (12, true), (2, false)] {
            let icon = draw(&base, count, template);
            let name = format!(
                "{dir}/badge-{count}-{template}-{}x{}.rgba",
                icon.width, icon.height
            );
            std::fs::write(name, &icon.rgba).expect("dump");
        }
    }
}
