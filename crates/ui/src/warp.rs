//! The minimize/restore animations, drawn on the CPU one scanline at a time.
//!
//! Both effects map every destination row to one horizontal span showing one source row,
//! so a frame is cheap to compute, the edges can be anti-aliased exactly, and no GPU
//! device has to be created (and waited for) each time a window is minimized.
//!
//! Coordinates are screen pixels; pixels are premultiplied `0xAARRGGBB`.

/// A rectangle in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Frame {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn union(&self, other: &Frame) -> Frame {
        Frame {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The window is poured into the icon.
    Genie,
    /// The window shrinks into the icon.
    Scale,
}

/// What one destination row shows.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub left: f32,
    pub right: f32,
    /// Which source row, from 0 (top) to 1 (bottom).
    pub v: f32,
    /// Opacity, which also anti-aliases the top and bottom edges.
    pub alpha: f32,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The row of pixels starting at `y`, at time `t` (0 = the window, 1 = gone into `icon`).
pub fn row(effect: Effect, window: Frame, icon: Frame, t: f32, y: f32) -> Option<Row> {
    let t = t.clamp(0.0, 1.0);
    // Vertical extent and how far each edge has moved sideways at height `yc`.
    let (top, bottom, fade) = match effect {
        Effect::Genie => {
            // First the lower part reaches for the icon, then everything slides into it.
            let slide = smooth((t - 0.25) / 0.75);
            let target = (icon.top + icon.bottom) / 2.0;
            let shift = slide * (target - window.top);
            // A window reaching below the icon is not cut off at the first frame.
            let floor = lerp(window.bottom.max(target), target, smooth(t / 0.45));
            (window.top + shift, (window.bottom + shift).min(floor), 1.0)
        }
        Effect::Scale => {
            let s = smooth(t);
            (
                lerp(window.top, icon.top, s),
                lerp(window.bottom, icon.bottom, s),
                1.0 - smooth((t - 0.75) / 0.25),
            )
        }
    };
    let coverage = (y + 1.0).min(bottom) - y.max(top);
    let alpha = coverage.clamp(0.0, 1.0) * fade;
    if alpha <= 0.0 {
        return None;
    }
    let yc = (y + 0.5).max(top).min(bottom);
    let (left, right, v) = match effect {
        Effect::Genie => {
            let slide = smooth((t - 0.25) / 0.75);
            let target = (icon.top + icon.bottom) / 2.0;
            let down = smooth((yc - window.top) / (target - window.top).max(1.0));
            let pull = smooth(t / 0.45) * down;
            (
                lerp(window.left, icon.left, pull),
                lerp(window.right, icon.right, pull),
                (yc - window.top - slide * (target - window.top)) / window.height().max(1.0),
            )
        }
        Effect::Scale => {
            let s = smooth(t);
            (
                lerp(window.left, icon.left, s),
                lerp(window.right, icon.right, s),
                (yc - top) / (bottom - top).max(1.0),
            )
        }
    };
    Some(Row {
        left,
        right,
        v: v.clamp(0.0, 1.0),
        alpha,
    })
}

struct Level {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

/// A captured window, with smaller copies so that narrow rows do not shimmer.
pub struct Picture {
    levels: Vec<Level>,
}

impl Picture {
    /// `pixels` holds `width * height` premultiplied pixels, top row first.
    pub fn new(width: usize, height: usize, pixels: Vec<u32>) -> Option<Self> {
        if width == 0 || height == 0 || pixels.len() != width * height {
            return None;
        }
        let mut levels = vec![Level {
            width,
            height,
            pixels,
        }];
        while let Some(last) = levels.last()
            && last.width >= 64
            && last.height >= 64
        {
            let (w, h) = (last.width / 2, last.height / 2);
            let mut half = Vec::with_capacity(w * h);
            for y in 0..h {
                let upper = &last.pixels[2 * y * last.width..][..2 * w];
                let lower = &last.pixels[(2 * y + 1) * last.width..][..2 * w];
                for (a, b) in upper
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(lower.as_chunks::<2>().0)
                {
                    half.push(mix(mix(a[0], a[1], 128), mix(b[0], b[1], 128), 128));
                }
            }
            levels.push(Level {
                width: w,
                height: h,
                pixels: half,
            });
        }
        Some(Self { levels })
    }

    pub fn size(&self) -> (usize, usize) {
        (self.levels[0].width, self.levels[0].height)
    }

    /// Width, height and pixels worth keeping for later: half size for large pictures,
    /// which only shows during the fraction of a second a restore takes.
    pub fn compact(&self) -> (usize, usize, &[u32]) {
        let level = match self.levels.get(1) {
            Some(half) if self.levels[0].width > 1000 => half,
            _ => &self.levels[0],
        };
        (level.width, level.height, &level.pixels)
    }

    /// The full size pixels.
    pub fn pixels(&self) -> &[u32] {
        &self.levels[0].pixels
    }

    /// The copy closest to, but not smaller than, a row `width` pixels wide.
    fn level(&self, width: f32) -> &Level {
        let mut best = &self.levels[0];
        for level in &self.levels[1..] {
            if (level.width as f32) < width {
                break;
            }
            best = level;
        }
        best
    }
}

/// `a` towards `b` by `f`/256, all four channels at once.
#[inline]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    const PAIR: u32 = 0x00FF_00FF;
    let g = 256 - f;
    let rb = (((a & PAIR) * g + (b & PAIR) * f) >> 8) & PAIR;
    let ag = (((a >> 8) & PAIR) * g + ((b >> 8) & PAIR) * f) & !PAIR;
    rb | ag
}

/// The drawing surface: `width * height` pixels whose first one is at `origin`.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    pub origin: (i32, i32),
    /// Columns written in each row by the previous frame, to be cleared.
    pub dirty: &'a mut Vec<(usize, usize)>,
}

/// Below this many pixels, starting threads costs more than they save.
const WORTH_SHARING: usize = 300_000;

/// Draws one frame, replacing the previous one. Large canvases are shared out between a
/// few cores, each taking a band of rows.
pub fn draw(
    canvas: &mut Canvas,
    picture: &Picture,
    effect: Effect,
    window: Frame,
    icon: Frame,
    t: f32,
) {
    canvas.dirty.resize(canvas.height, (0, 0));
    let (width, origin) = (canvas.width, canvas.origin);
    if width == 0 || canvas.height == 0 {
        return;
    }
    let cores = if width * canvas.height < WORTH_SHARING {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
    };
    let rows = canvas.height.div_ceil(cores);
    let paint = |first: usize, pixels: &mut [u32], dirty: &mut [(usize, usize)]| {
        for (line, (pixels, dirty)) in pixels.chunks_exact_mut(width).zip(dirty).enumerate() {
            let y = (origin.1 + (first + line) as i32) as f32;
            let (from, to) = std::mem::take(dirty);
            pixels[from..to].fill(0);
            if let Some(row) = row(effect, window, icon, t, y) {
                *dirty = scanline(pixels, picture, row, origin.0 as f32);
            }
        }
    };
    let pixels = &mut canvas.pixels[..width * canvas.height];
    let mut bands = pixels
        .chunks_mut(width * rows)
        .zip(canvas.dirty.chunks_mut(rows))
        .enumerate();
    let own = bands.next();
    std::thread::scope(|scope| {
        for (band, (pixels, dirty)) in bands {
            scope.spawn(move || paint(band * rows, pixels, dirty));
        }
        if let Some((_, (pixels, dirty))) = own {
            paint(0, pixels, dirty);
        }
    });
}

/// Fills one canvas row, whose first pixel is at `origin`; returns the columns written.
fn scanline(pixels: &mut [u32], picture: &Picture, row: Row, origin: f32) -> (usize, usize) {
    let span = row.right - row.left;
    if span <= 0.0 {
        return (0, 0);
    }
    let left = row.left - origin;
    let right = row.right - origin;
    let first = (left.floor().max(0.0) as usize).min(pixels.len());
    let last = (right.ceil().max(0.0) as usize).min(pixels.len());
    if first >= last {
        return (0, 0);
    }
    let level = picture.level(span);
    let sy = (row.v * level.height as f32 - 0.5).clamp(0.0, (level.height - 1) as f32);
    let upper = &level.pixels[sy as usize * level.width..][..level.width];
    let below = (sy as usize + 1).min(level.height - 1);
    let lower = &level.pixels[below * level.width..][..level.width];
    let fy = (sy.fract() * 256.0) as u32;

    // Source position in 16.16 fixed point.
    let step = level.width as f32 / span;
    let mut at = ((first as f32 + 0.5 - left) * step - 0.5) * 65536.0;
    let advance = step * 65536.0;
    let limit = ((level.width - 1) as f32) * 65536.0;
    let full = (row.alpha * 256.0) as u32;
    for (x, pixel) in pixels[first..last].iter_mut().enumerate() {
        let x = (first + x) as f32;
        let position = at.clamp(0.0, limit) as u32;
        at += advance;
        let sx = (position >> 16) as usize;
        let next = (sx + 1).min(level.width - 1);
        let fx = (position >> 8) & 0xFF;
        let color = mix(
            mix(upper[sx], upper[next], fx),
            mix(lower[sx], lower[next], fx),
            fy,
        );
        // Partial cover of the pixels on the slanted edges.
        let cover = (x + 1.0).min(right) - x.max(left);
        let opacity = if cover >= 1.0 {
            full
        } else {
            (cover.max(0.0) * row.alpha * 256.0) as u32
        };
        *pixel = if opacity >= 256 {
            color
        } else {
            mix(0, color, opacity)
        };
    }
    (first, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Frame = Frame {
        left: 100.0,
        top: 100.0,
        right: 500.0,
        bottom: 400.0,
    };
    const ICON: Frame = Frame {
        left: 700.0,
        top: 900.0,
        right: 750.0,
        bottom: 950.0,
    };

    #[test]
    fn both_effects_start_as_the_window() {
        for effect in [Effect::Genie, Effect::Scale] {
            let top = row(effect, WINDOW, ICON, 0.0, 100.0).unwrap();
            let bottom = row(effect, WINDOW, ICON, 0.0, 399.0).unwrap();
            for r in [top, bottom] {
                assert_eq!((r.left, r.right, r.alpha), (100.0, 500.0, 1.0));
            }
            assert!(top.v < 0.01 && bottom.v > 0.99);
            assert!(row(effect, WINDOW, ICON, 0.0, 99.0).is_none());
            assert!(row(effect, WINDOW, ICON, 0.0, 400.0).is_none());
        }
    }

    #[test]
    fn both_effects_end_with_nothing_visible() {
        for effect in [Effect::Genie, Effect::Scale] {
            assert!((0..1100).all(|y| row(effect, WINDOW, ICON, 1.0, y as f32).is_none()));
        }
    }

    #[test]
    fn genie_pours_into_a_funnel() {
        // Half way: rows get narrower and closer to the icon further down.
        let upper = row(Effect::Genie, WINDOW, ICON, 0.45, 260.0).unwrap();
        let lower = row(Effect::Genie, WINDOW, ICON, 0.45, 530.0).unwrap();
        assert!(lower.right - lower.left < upper.right - upper.left);
        assert!(lower.left > upper.left);
    }

    #[test]
    fn a_window_reaching_below_the_icon_is_whole_at_first() {
        let tall = Frame {
            bottom: 1000.0,
            ..WINDOW
        };
        assert!(row(Effect::Genie, tall, ICON, 0.0, 999.0).is_some());
    }

    #[test]
    fn mixing_keeps_channels_apart() {
        assert_eq!(mix(0xFF00_FF00, 0x00FF_00FF, 0), 0xFF00_FF00);
        assert_eq!(mix(0xFF00_FF00, 0x00FF_00FF, 256), 0x00FF_00FF);
        assert_eq!(mix(0, 0xFFFF_FFFF, 128), 0x7F7F_7F7F);
    }

    #[test]
    fn draws_the_window_and_clears_the_previous_frame() {
        let picture = Picture::new(40, 30, vec![0xFF11_2233; 1200]).unwrap();
        let window = Frame {
            left: 2.0,
            top: 1.0,
            right: 42.0,
            bottom: 31.0,
        };
        let icon = Frame {
            left: 60.0,
            top: 70.0,
            right: 70.0,
            bottom: 80.0,
        };
        let mut pixels = vec![0u32; 80 * 90];
        let mut dirty = Vec::new();
        let mut canvas = Canvas {
            pixels: &mut pixels,
            width: 80,
            height: 90,
            origin: (0, 0),
            dirty: &mut dirty,
        };
        draw(&mut canvas, &picture, Effect::Genie, window, icon, 0.0);
        assert_eq!(canvas.pixels[80 + 2], 0xFF11_2233);
        assert_eq!(canvas.pixels[80 * 30 + 41], 0xFF11_2233);
        assert_eq!(canvas.pixels[0], 0);
        assert_eq!(canvas.pixels.iter().filter(|&&p| p != 0).count(), 1200);
        draw(&mut canvas, &picture, Effect::Genie, window, icon, 1.0);
        assert!(canvas.pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn narrow_rows_use_a_smaller_copy() {
        let picture = Picture::new(512, 256, vec![0; 512 * 256]).unwrap();
        assert_eq!(picture.level(512.0).width, 512);
        assert_eq!(picture.level(200.0).width, 256);
        assert!(picture.level(5.0).width < 128);
    }
}
