//! Quick Look: a look at a file without opening it. A window in the middle of the screen shows
//! what the file looks like (its picture, the first page of a PDF, a frame of a video, its
//! icon) or, for text, what it says; under it the name, the kind and the size.
//!
//! It never takes the keyboard focus and does not take the pointer: whoever asked for it (a
//! stack, Spotlight) keeps both, and tells it to show another file or to go away. The file is
//! read and its picture made on a thread of its own; the window changes when that is done, and
//! shows the old file until then.

pub mod content;

/// What others ask of the Quick Look.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Look at the file at this path.
    Show(String),
    Hide,
}

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use shell::apps::{self, Image};
use shell::monitors::Monitor;
use system::Notify;
use ui::anim;
use ui::gfx::{Align, Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{CompositionBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

const FADE: Duration = Duration::from_millis(110);
/// The side of the picture asked of the shell, in pixels.
const PICTURE: u32 = 1024;
/// The side of an icon asked of the shell, and the side it is shown at (logical).
const ICON: u32 = 256;
const ICON_SHOWN: f32 = 160.0;

/// What the file turned out to be.
enum Body {
    /// What the file looks like: a photo, a page, a frame.
    Picture(Image),
    /// Only the icon of its kind: there is nothing of its own to see.
    Icon(Image),
    Text(String),
}

struct Loaded {
    /// The request this answers; an older one is not wanted any more.
    epoch: u32,
    name: String,
    detail: String,
    body: Option<Body>,
}

/// Where the window is to stand: the screen it is on and that screen's scale.
#[derive(Debug, Clone, Copy)]
struct Place {
    screen: RECT,
    scale: f32,
}

/// The pointer goes through the window to whatever lies under it (a stack keeps choosing).
extern "system" fn quicklook_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

// ----- where everything lies -----

/// Left, top, width and height in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// The window and what is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    width: f32,
    height: f32,
    content: Rect,
    caption: Rect,
}

const PAD: f32 = 16.0;
const CAPTION: f32 = 52.0;
/// The narrowest window, so that a small picture still has room for its name.
const MIN_WIDTH: f32 = 340.0;
/// Text: the size of the page it is shown on.
const TEXT_WIDTH: f32 = 640.0;
const TEXT_HEIGHT: f32 = 420.0;
/// The font of a text preview: how wide a letter is and how high a line, in logical pixels,
/// and the least height of its page.
const TEXT_CHAR: f32 = 6.7;
const TEXT_LINE: f32 = 16.5;
const TEXT_LEAST: f32 = 120.0;
/// Of the screen, what a picture may take at the most.
const BOX_WIDTH: f32 = 0.70;
const BOX_HEIGHT: f32 = 0.62;

fn frame_around(content_w: f32, content_h: f32, scale: f32) -> Frame {
    let px = |logical: f32| (logical * scale).round();
    let (pad, caption) = (px(PAD), px(CAPTION));
    let width = content_w.max(px(MIN_WIDTH) - 2.0 * pad) + 2.0 * pad;
    let height = pad + content_h + caption;
    Frame {
        width,
        height,
        content: Rect {
            x: ((width - content_w) / 2.0).round(),
            y: pad,
            width: content_w,
            height: content_h,
        },
        caption: Rect {
            x: pad,
            y: pad + content_h,
            width: width - 2.0 * pad,
            height: caption,
        },
    }
}

/// A picture of `w` x `h` pixels, as large as the screen allows but never larger than it is.
fn picture_frame(w: u32, h: u32, screen: RECT, scale: f32) -> Frame {
    let px = |logical: f32| (logical * scale).round();
    let (screen_w, screen_h) = (
        (screen.right - screen.left) as f32,
        (screen.bottom - screen.top) as f32,
    );
    let room_w = screen_w * BOX_WIDTH - 2.0 * px(PAD);
    let room_h = screen_h * BOX_HEIGHT - px(CAPTION) - px(PAD);
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let shrink = (room_w / w).min(room_h / h).min(1.0);
    frame_around(
        (w * shrink).round().max(1.0),
        (h * shrink).round().max(1.0),
        scale,
    )
}

/// How many lines `text` takes on a page `width` pixels wide, in a font whose letters are
/// `char_width` pixels wide: each line that is longer than the page takes more than one.
fn lines_on_page(text: &str, width: f32, char_width: f32) -> usize {
    let columns = ((width / char_width).floor() as usize).max(1);
    text.lines()
        .map(|line| line.chars().count().div_ceil(columns).max(1))
        .sum()
}

/// A page of text, as high as its lines need and no higher than the screen allows.
fn text_frame(text: &str, screen: RECT, scale: f32) -> Frame {
    let px = |logical: f32| (logical * scale).round();
    let (screen_w, screen_h) = (
        (screen.right - screen.left) as f32,
        (screen.bottom - screen.top) as f32,
    );
    let width = px(TEXT_WIDTH).min(screen_w * BOX_WIDTH - 2.0 * px(PAD));
    let most = px(TEXT_HEIGHT).min(screen_h * BOX_HEIGHT - px(CAPTION) - px(PAD));
    let lines = lines_on_page(text, width, TEXT_CHAR * scale);
    let needed = lines as f32 * (TEXT_LINE * scale) + 2.0 * px(8.0);
    let height = needed.max(px(TEXT_LEAST)).min(most);
    frame_around(width.max(1.0), height.max(1.0), scale)
}

/// The window's top left corner: in the middle of the screen across, a little above the middle
/// down.
fn stand(frame: &Frame, screen: RECT) -> (i32, i32) {
    let (screen_w, screen_h) = (
        (screen.right - screen.left) as f32,
        (screen.bottom - screen.top) as f32,
    );
    (
        screen.left + ((screen_w - frame.width) / 2.0) as i32,
        screen.top + ((screen_h - frame.height) * 0.45).max(0.0) as i32,
    )
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

pub struct QuickLook {
    window: GlassWindow,
    background: SpriteVisual,
    layers: ContainerVisual,
    theme: Theme,
    /// Counts the requests, so that a late answer to an old one can be told.
    epoch: u32,
    place: Option<Place>,
    inbox: Option<Receiver<Loaded>>,
    background_for: (f32, f32),
    open: bool,
    notify: Notify,
}

impl QuickLook {
    pub fn new(gfx: &Gfx, theme: Theme, notify: Notify) -> Result<Self> {
        let window = GlassWindow::new(gfx, w!("Lumidock.QuickLook"), Some(quicklook_proc))?;
        window.set_edge_visible(false)?;
        let background = gfx.compositor.CreateSpriteVisual()?;
        let layers = gfx.compositor.CreateContainerVisual()?;
        let children = window.content().Children()?;
        children.InsertAtTop(&background)?;
        children.InsertAtTop(&layers)?;
        Ok(Self {
            window,
            background,
            layers,
            theme,
            epoch: 0,
            place: None,
            inbox: None,
            background_for: (0.0, 0.0),
            open: false,
            notify,
        })
    }

    /// Looks at the file at `path`, on `monitor`. What is shown stays until this is ready.
    pub fn show(&mut self, theme: Theme, path: &str, monitor: &Monitor) {
        self.theme = theme;
        self.epoch = self.epoch.wrapping_add(1);
        self.place = Some(Place {
            screen: monitor.rect,
            scale: monitor.scale(),
        });
        let (sender, inbox) = channel();
        self.inbox = Some(inbox);
        let (epoch, path, notify) = (self.epoch, path.to_string(), self.notify);
        let spawned = std::thread::Builder::new()
            .name("quick-look".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread, balanced below.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                let (name, detail) = content::describe(Path::new(&path));
                let body = match content::read_text(Path::new(&path)) {
                    Some(text) => Some(Body::Text(text)),
                    None => apps::thumbnail(&path, PICTURE)
                        .map(Body::Picture)
                        .or_else(|| apps::icon(&path, ICON).map(Body::Icon)),
                };
                if com {
                    unsafe { CoUninitialize() };
                }
                let loaded = Loaded {
                    epoch,
                    name,
                    detail,
                    body,
                };
                if sender.send(loaded).is_ok() {
                    notify.post(0);
                }
            });
        if let Err(e) = spawned {
            log::warn!("no thread for a quick look: {e}");
            self.inbox = None;
        }
    }

    /// Goes away; the answer to a request still on its way is not wanted.
    pub fn hide(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.inbox = None;
        if std::mem::take(&mut self.open) {
            self.window.set_visible(false);
        }
    }

    /// A thread has finished: put what it found in the window.
    pub fn loaded(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(inbox) = &self.inbox else {
            return Ok(());
        };
        let mut latest = None;
        while let Ok(loaded) = inbox.try_recv() {
            if loaded.epoch == self.epoch {
                latest = Some(loaded);
            }
        }
        match latest {
            Some(loaded) => self.present(gfx, loaded),
            None => Ok(()),
        }
    }

    fn present(&mut self, gfx: &Gfx, loaded: Loaded) -> Result<()> {
        let Some(place) = self.place else {
            return Ok(());
        };
        let scale = place.scale;
        let frame = match &loaded.body {
            Some(Body::Picture(image)) => {
                picture_frame(image.width, image.height, place.screen, scale)
            }
            Some(Body::Icon(_)) => {
                let side = (ICON_SHOWN * scale).round();
                frame_around(side, side, scale)
            }
            Some(Body::Text(text)) => text_frame(text, place.screen, scale),
            // Nothing to show of it: its name alone, in a window of the least size.
            None => frame_around(0.0, 0.0, scale),
        };
        let (left, top) = stand(&frame, place.screen);
        let theme = self.theme;
        self.window.set_window(RECT {
            left,
            top,
            right: left + frame.width as i32,
            bottom: top + frame.height as i32,
        })?;
        let radius = (18.0 * scale).round();
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: frame.width,
                height: frame.height,
            },
            radius,
        )?;
        self.window.set_theme(&theme)?;
        self.background.SetSize(Vector2 {
            X: frame.width,
            Y: frame.height,
        })?;
        if self.background_for != (frame.width, frame.height) {
            self.background_for = (frame.width, frame.height);
            self.background.SetBrush(&gfx.round_rect(
                frame.width,
                frame.height,
                radius,
                with_alpha(theme.tint, 205),
            )?)?;
        }

        let children = self.layers.Children()?;
        children.RemoveAll()?;
        let put = |brush: &CompositionBrush, rect: Rect| -> Result<()> {
            let sprite = gfx.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(brush)?;
            sprite.SetOffset(Vector3 {
                X: rect.x.round(),
                Y: rect.y.round(),
                Z: 0.0,
            })?;
            sprite.SetSize(Vector2 {
                X: rect.width,
                Y: rect.height,
            })?;
            children.InsertAtTop(&sprite)
        };
        let font = |face, size: f32, bold| Font {
            face,
            px: size * scale,
            bold,
        };
        match &loaded.body {
            Some(Body::Picture(image)) => {
                let brush = gfx.picture(
                    Pixels {
                        width: image.width,
                        height: image.height,
                        bgra: &image.pixels,
                    },
                    frame.content.width,
                    frame.content.height,
                )?;
                put(&brush.cast()?, frame.content)?;
            }
            Some(Body::Icon(image)) => {
                let brush = gfx.picture(
                    Pixels {
                        width: image.width,
                        height: image.height,
                        bgra: &image.pixels,
                    },
                    frame.content.width,
                    frame.content.height,
                )?;
                put(&brush.cast()?, frame.content)?;
            }
            Some(Body::Text(text)) => {
                let brush = gfx.text_block(
                    text,
                    font(Face::Mono, 12.0, false),
                    theme.text,
                    frame.content.width,
                    frame.content.height,
                )?;
                put(&brush.cast()?, frame.content)?;
            }
            None => {}
        }
        // The name, and under it what it is.
        let line = frame.caption.height / 2.0;
        let name = Rect {
            height: line,
            y: frame.caption.y + (frame.caption.height - 2.0 * line) / 2.0 + scale.round(),
            ..frame.caption
        };
        let detail = Rect {
            y: name.y + line - (4.0 * scale).round(),
            ..name
        };
        let brush = gfx.text(
            &shorten(&loaded.name, 60),
            font(Face::Text, 14.0, true),
            theme.text,
            name.width,
            name.height,
            Align::Center,
        )?;
        put(&brush.cast()?, name)?;
        let brush = gfx.text(
            &loaded.detail,
            font(Face::Text, 11.5, false),
            with_alpha(theme.text, 150),
            detail.width,
            detail.height,
            Align::Center,
        )?;
        put(&brush.cast()?, detail)?;

        let first = !self.open;
        self.open = true;
        self.window.set_visible(true);
        if first {
            anim::fade_in(&gfx.compositor, &self.window.content().cast()?, FADE)?;
        }
        Ok(())
    }
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    // Names are long at the end (the extension matters): keep the beginning and the end.
    let head = max * 2 / 3;
    let tail = max - head - 1;
    let chars: Vec<char> = text.chars().collect();
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}\u{2026}{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn a_small_picture_is_shown_as_it_is_in_a_window_no_narrower_than_the_least() {
        let frame = picture_frame(100, 80, SCREEN, 1.0);
        assert_eq!((frame.content.width, frame.content.height), (100.0, 80.0));
        assert_eq!(frame.width, MIN_WIDTH);
        // It is in the middle across, below the padding; the name is below it.
        assert_eq!(frame.content.x, ((MIN_WIDTH - 100.0) / 2.0).round());
        assert_eq!(frame.content.y, PAD);
        assert_eq!(frame.caption.y, PAD + 80.0);
        assert_eq!(frame.height, PAD + 80.0 + CAPTION);
    }

    #[test]
    fn a_large_picture_is_shrunk_to_the_room_with_its_proportions() {
        let frame = picture_frame(4000, 2000, SCREEN, 1.0);
        let room_w = 1920.0 * BOX_WIDTH - 2.0 * PAD;
        assert!(frame.content.width <= room_w + 0.5);
        assert!(frame.height <= 1080.0 * BOX_HEIGHT + 0.5);
        // Two to one, as it was.
        assert!((frame.content.width / frame.content.height - 2.0).abs() < 0.01);
        // A tall one is held by the height instead.
        let tall = picture_frame(1000, 4000, SCREEN, 1.0);
        assert!(tall.content.height > tall.content.width);
        assert!(tall.height <= 1080.0 * BOX_HEIGHT + 0.5);
    }

    #[test]
    fn the_window_stays_on_the_screen_at_any_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (w, h) in [(10, 10), (1920, 1080), (8000, 300), (300, 8000)] {
                let frame = picture_frame(w, h, SCREEN, scale);
                let (left, top) = stand(&frame, SCREEN);
                assert!(left >= 0 && top >= 0, "{w}x{h} at {scale}");
                assert!(left as f32 + frame.width <= 1920.0, "{w}x{h} at {scale}");
                assert!(top as f32 + frame.height <= 1080.0, "{w}x{h} at {scale}");
            }
        }
    }

    #[test]
    fn it_stands_in_the_middle_across_and_a_little_above_the_middle_down() {
        let frame = text_frame("one line", SCREEN, 1.0);
        let (left, top) = stand(&frame, SCREEN);
        assert_eq!(left as f32, ((1920.0 - frame.width) / 2.0).floor());
        let below = 1080.0 - top as f32 - frame.height;
        assert!(top as f32 <= below, "{top} {below}");
        // On a screen that is not at the origin (a second monitor), relative to it.
        let second = RECT {
            left: 1920,
            top: -200,
            right: 3840,
            bottom: 880,
        };
        let (left, top) = stand(&frame, second);
        assert!(left >= 1920 && top >= -200);
    }

    #[test]
    fn a_page_of_text_is_as_high_as_its_lines_need_and_no_higher_than_the_screen_allows() {
        let few = text_frame(
            "a
b
c", SCREEN, 1.0,
        );
        assert_eq!(few.content.width, TEXT_WIDTH);
        assert_eq!(few.content.height, TEXT_LEAST);
        let some = "line
"
        .repeat(12);
        let twelve = text_frame(&some, SCREEN, 1.0);
        assert!(twelve.content.height > few.content.height);
        assert_eq!(twelve.content.height, 12.0 * TEXT_LINE + 16.0);
        let lots = "line
"
        .repeat(200);
        let most = text_frame(&lots, SCREEN, 1.0);
        assert_eq!(most.content.height, TEXT_HEIGHT);
        // A small screen cuts the page down.
        let small = RECT {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        };
        let frame = text_frame(&lots, small, 1.0);
        assert!(frame.content.width < TEXT_WIDTH);
        assert!(frame.content.height < TEXT_HEIGHT);
        assert!(frame.width <= 800.0 && frame.height <= 600.0);
    }

    #[test]
    fn a_line_wider_than_the_page_takes_more_than_one() {
        // 100 columns on the page.
        assert_eq!(lines_on_page("short", 670.0, 6.7), 1);
        assert_eq!(lines_on_page(&"x".repeat(100), 670.0, 6.7), 1);
        assert_eq!(lines_on_page(&"x".repeat(101), 670.0, 6.7), 2);
        assert_eq!(
            lines_on_page(
                "a

b", 670.0, 6.7
            ),
            3
        );
        assert_eq!(lines_on_page("", 670.0, 6.7), 0);
    }

    #[test]
    fn a_file_with_nothing_to_show_still_has_its_name() {
        let frame = frame_around(0.0, 0.0, 1.0);
        assert_eq!(frame.width, MIN_WIDTH);
        assert_eq!(frame.height, PAD + CAPTION);
    }

    #[test]
    fn a_long_name_keeps_its_beginning_and_its_end() {
        assert_eq!(shorten("photo.png", 60), "photo.png");
        let long = format!("{}.docx", "a".repeat(100));
        let shown = shorten(&long, 30);
        assert_eq!(shown.chars().count(), 30);
        assert!(shown.starts_with("aaaa") && shown.ends_with(".docx"));
        assert!(shown.contains('\u{2026}'));
    }
}
