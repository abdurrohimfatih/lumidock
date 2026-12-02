//! Deciding how to give a Windows icon the uniform macOS-like shape.
//! Pure functions over premultiplied BGRA pixels.

/// Pixel rectangle: left, top, right, bottom (exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// The artwork nearly fills its square: round its corners.
    FullBleed,
    /// A free-standing glyph: put it on a tile.
    Glyph,
}

/// Share of nearly opaque pixels needed to call artwork full bleed.
/// A circle covers 0.785 of its square, so circles still get a tile.
const FULL_BLEED_COVERAGE: f32 = 0.86;
const VISIBLE_ALPHA: u8 = 32;
const SOLID_ALPHA: u8 = 200;
/// How far in from each corner of the artwork the corner probes sit, as a share of its size.
/// A rounded square is solid there (even with a large corner radius), whereas a sheet with a
/// badge, a dome or a circle is not: they fill the box but are not full-bleed.
const CORNER_PROBE: f32 = 0.12;

fn alpha(pixels: &[u8], width: u32, x: u32, y: u32) -> u8 {
    pixels[((y * width + x) * 4 + 3) as usize]
}

/// The smallest rectangle holding everything visible; `None` if nothing is.
pub fn bounds(pixels: &[u8], width: u32, height: u32) -> Option<Bounds> {
    let mut found: Option<Bounds> = None;
    for y in 0..height {
        for x in 0..width {
            if alpha(pixels, width, x, y) <= VISIBLE_ALPHA {
                continue;
            }
            let b = found.get_or_insert(Bounds {
                left: x,
                top: y,
                right: x + 1,
                bottom: y + 1,
            });
            b.left = b.left.min(x);
            b.top = b.top.min(y);
            b.right = b.right.max(x + 1);
            b.bottom = b.bottom.max(y + 1);
        }
    }
    found
}

/// Windows centres an icon that has no large version on a big canvas, inside a faint
/// frame. Such a picture is mostly empty: a thin outline with something small within.
pub fn is_framed_small_icon(pixels: &[u8], width: u32, height: u32) -> bool {
    let Some(outer) = bounds(pixels, width, height) else {
        return false;
    };
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    // Anything thicker than this is artwork, not a frame.
    let edge = (width / 64).max(2);
    if w * 2 < width || h * 2 < height || w <= 4 * edge || h <= 4 * edge {
        return false;
    }
    let inside = (outer.top + edge..outer.bottom - edge)
        .flat_map(|y| (outer.left + edge..outer.right - edge).map(move |x| (x, y)))
        .filter(|&(x, y)| alpha(pixels, width, x, y) > VISIBLE_ALPHA);
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (x, y) in inside {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    right > left && (right - left) * 2 < w && (bottom - top) * 2 < h
}

/// Whether the artwork is solid near all four corners of its bounds.
fn corners_solid(pixels: &[u8], width: u32, area: Bounds) -> bool {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let inset = |size: u32| {
        ((size as f32 * CORNER_PROBE).round() as u32).clamp(1, size.saturating_sub(1) / 2)
    };
    let (dx, dy) = (inset(w), inset(h));
    [
        (area.left + dx, area.top + dy),
        (area.right - 1 - dx, area.top + dy),
        (area.left + dx, area.bottom - 1 - dy),
        (area.right - 1 - dx, area.bottom - 1 - dy),
    ]
    .into_iter()
    .all(|(x, y)| alpha(pixels, width, x, y) >= SOLID_ALPHA)
}

pub fn classify(pixels: &[u8], width: u32, area: Bounds) -> Shape {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    // Long thin artwork would be distorted by filling a square.
    if w.min(h) * 10 < w.max(h) * 9 {
        return Shape::Glyph;
    }
    let solid = (area.top..area.bottom)
        .flat_map(|y| (area.left..area.right).map(move |x| (x, y)))
        .filter(|&(x, y)| alpha(pixels, width, x, y) >= SOLID_ALPHA)
        .count();
    if solid as f32 >= FULL_BLEED_COVERAGE * (w * h) as f32 && corners_solid(pixels, width, area) {
        Shape::FullBleed
    } else {
        Shape::Glyph
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(size: u32, opaque: impl Fn(f32, f32) -> bool) -> Vec<u8> {
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        for y in 0..size {
            for x in 0..size {
                if opaque(x as f32 + 0.5, y as f32 + 0.5) {
                    pixels[((y * size + x) * 4 + 3) as usize] = 255;
                }
            }
        }
        pixels
    }

    fn shape_of(pixels: &[u8]) -> Shape {
        classify(pixels, 64, bounds(pixels, 64, 64).unwrap())
    }

    #[test]
    fn bounds_ignore_transparent_margins() {
        let pixels = picture(64, |x, y| {
            (10.0..20.0).contains(&x) && (30.0..50.0).contains(&y)
        });
        assert_eq!(
            bounds(&pixels, 64, 64),
            Some(Bounds {
                left: 10,
                top: 30,
                right: 20,
                bottom: 50
            })
        );
        assert_eq!(bounds(&picture(64, |_, _| false), 64, 64), None);
    }

    #[test]
    fn squares_are_full_bleed_and_circles_are_not() {
        let square = picture(64, |x, y| {
            (4.0..60.0).contains(&x) && (4.0..60.0).contains(&y)
        });
        assert_eq!(shape_of(&square), Shape::FullBleed);
        let circle = picture(64, |x, y| (x - 32.0).hypot(y - 32.0) <= 30.0);
        assert_eq!(shape_of(&circle), Shape::Glyph);
    }

    #[test]
    fn rounded_squares_stay_full_bleed_but_free_standing_shapes_do_not() {
        let rounded = |radius: f32| {
            move |x: f32, y: f32| {
                let (cx, cy) = (
                    x.clamp(4.0 + radius, 60.0 - radius),
                    y.clamp(4.0 + radius, 60.0 - radius),
                );
                (4.0..60.0).contains(&x)
                    && (4.0..60.0).contains(&y)
                    && (x - cx).hypot(y - cy) <= radius
            }
        };
        assert_eq!(shape_of(&picture(64, rounded(12.0))), Shape::FullBleed);
        assert_eq!(shape_of(&picture(64, rounded(16.0))), Shape::FullBleed);
        // A sheet with a badge sticking out at the lower left, as in the Office icons: the
        // box is nearly full but its upper left is empty.
        let sheet = picture(64, |x, y| {
            let body = (14.0..60.0).contains(&x) && (4.0..60.0).contains(&y);
            let badge = (4.0..24.0).contains(&x) && (34.0..58.0).contains(&y);
            body || badge
        });
        assert_eq!(shape_of(&sheet), Shape::Glyph);
        // A stopwatch: round on top, flat below.
        let watch = picture(64, |x, y| {
            (y >= 32.0 && (4.0..60.0).contains(&x) && y < 60.0)
                || (x - 32.0).hypot(y - 32.0) <= 28.0
        });
        assert_eq!(shape_of(&watch), Shape::Glyph);
    }

    #[test]
    fn wide_artwork_is_a_glyph() {
        let bar = picture(64, |_, y| (20.0..40.0).contains(&y));
        assert_eq!(shape_of(&bar), Shape::Glyph);
    }

    #[test]
    fn spots_a_small_icon_inside_a_frame() {
        let frame = |x: f32, y: f32| {
            let on = |v: f32| !(5.0..59.0).contains(&v) && (4.0..60.0).contains(&v);
            (on(x) && (4.0..60.0).contains(&y)) || (on(y) && (4.0..60.0).contains(&x))
        };
        let small = |x: f32, y: f32| (28.0..36.0).contains(&x) && (28.0..36.0).contains(&y);
        let framed = picture(64, |x, y| frame(x, y) || small(x, y));
        assert!(is_framed_small_icon(&framed, 64, 64));
        let filled = picture(64, |x, y| {
            (4.0..60.0).contains(&x) && (4.0..60.0).contains(&y)
        });
        assert!(!is_framed_small_icon(&filled, 64, 64));
        let ring = picture(64, |x, y| {
            (20.0..=30.0).contains(&(x - 32.0).hypot(y - 32.0))
        });
        assert!(!is_framed_small_icon(&ring, 64, 64));
        assert!(!is_framed_small_icon(&picture(64, small), 64, 64));
    }
}
