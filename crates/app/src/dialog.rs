//! The question asked before restarting, shutting down or signing out, drawn like a macOS
//! alert: a glass card with an icon, a bold question, a line of explanation, and two
//! capsule buttons, the right-hand one (blue) being the default.
//!
//! It does not block: opening returns at once, and the answer arrives later as an
//! [`Outcome`] from [`Dialog::handle`].

use shell::session;
use ui::gfx::{Align, Face, Font, Gfx};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{CompositionBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};

const WM_MOUSELEAVE: u32 = 0x02A3;

/// The blue of the default button, as macOS draws it.
const ACCENT: Color = Color {
    A: 255,
    R: 10,
    G: 132,
    B: 255,
};
const ACCENT_HOVER: Color = Color {
    A: 255,
    R: 52,
    G: 152,
    B: 255,
};

/// What the dialog says for an action; `None` for the ones that need no question.
struct Words {
    title: &'static str,
    message: &'static str,
    confirm: &'static str,
    /// A glyph of the icon font.
    glyph: &'static str,
}

fn words(action: session::Action) -> Option<Words> {
    use session::Action as Session;
    Some(match action {
        Session::Restart => Words {
            title: "Are you sure you want to restart your computer now?",
            message: "Any unsaved changes will be lost.",
            confirm: "Restart",
            glyph: "\u{E72C}",
        },
        Session::ShutDown => Words {
            title: "Are you sure you want to shut down your computer now?",
            message: "Any unsaved changes will be lost.",
            confirm: "Shut Down",
            glyph: "\u{E7E8}",
        },
        Session::SignOut => Words {
            title: "Are you sure you want to sign out?",
            message: "Open apps will be closed and unsaved changes will be lost.",
            confirm: "Sign Out",
            glyph: "\u{E77B}",
        },
        Session::Lock | Session::Sleep => return None,
    })
}

/// Whether the action is asked about first.
pub fn needs_question(action: session::Action) -> bool {
    words(action).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DialogEvent {
    /// Window pixels.
    Move(f32, f32),
    Leave,
    Click(f32, f32),
    Key(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Confirmed(session::Action),
    Cancelled,
}

extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Dialog(event));
    match msg {
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            send(DialogEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(DialogEvent::Leave),
        WM_LBUTTONUP => send(DialogEvent::Click(x, y)),
        WM_KEYDOWN => send(DialogEvent::Key(wp.0 as u16)),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// One of the two buttons: where it is, and how it looks at rest and under the pointer.
struct Button {
    /// Left, top, width and height in window pixels.
    area: (f32, f32, f32, f32),
    fill: SpriteVisual,
    rest: CompositionBrush,
    hover: CompositionBrush,
}

pub struct Dialog {
    window: GlassWindow,
    background: SpriteVisual,
    layers: ContainerVisual,
    /// Cancel first, then the default button.
    buttons: Vec<Button>,
    hovered: Option<usize>,
    action: Option<session::Action>,
    open: bool,
    /// Gets the focus back when the dialog is done.
    previous: isize,
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

impl Dialog {
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Dialog"), Some(dialog_proc))?;
        let background = gfx.compositor.CreateSpriteVisual()?;
        let layers = gfx.compositor.CreateContainerVisual()?;
        let children = window.content().Children()?;
        children.InsertAtTop(&background)?;
        children.InsertAtTop(&layers)?;
        Ok(Self {
            window,
            background,
            layers,
            buttons: Vec::new(),
            hovered: None,
            action: None,
            open: false,
            previous: 0,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Asks about `action`, in the middle of `screen`. Does nothing for an action that
    /// needs no question.
    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: &Theme,
        scale: f32,
        screen: RECT,
        action: session::Action,
    ) -> Result<()> {
        let Some(words) = words(action) else {
            return Ok(());
        };
        let px = |logical: f32| (logical * scale).round();
        let font = |size: f32, bold| Font {
            face: Face::Text,
            px: size * scale,
            bold,
        };

        let width = px(264.0);
        let pad = px(22.0);
        let inner = width - 2.0 * pad;
        let (icon, title_height, message_height, button_height, gap) =
            (px(60.0), px(36.0), px(32.0), px(30.0), px(10.0));
        let height = px(24.0)
            + icon
            + px(12.0)
            + title_height
            + px(4.0)
            + message_height
            + px(18.0)
            + button_height
            + pad;

        let children = self.layers.Children()?;
        children.RemoveAll()?;
        let place = |brush: &CompositionBrush, x: f32, y: f32, w: f32, h: f32| -> Result<()> {
            let sprite = gfx.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(brush)?;
            sprite.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
            sprite.SetSize(Vector2 { X: w, Y: h })?;
            children.InsertAtTop(&sprite)
        };

        // The icon: a rounded tile with a glyph on it.
        let mut top = px(24.0);
        let tile = gfx.round_rect(
            icon,
            icon,
            icon * 0.23,
            Color {
                A: 255,
                R: 62,
                G: 64,
                B: 72,
            },
        )?;
        place(&tile.cast()?, (width - icon) / 2.0, top, icon, icon)?;
        let glyph_font = Font {
            face: Face::Icons,
            px: icon * 0.5,
            bold: false,
        };
        let glyph = gfx.text(
            words.glyph,
            glyph_font,
            Color {
                A: 255,
                R: 255,
                G: 255,
                B: 255,
            },
            icon,
            icon,
            Align::Center,
        )?;
        place(&glyph.cast()?, (width - icon) / 2.0, top, icon, icon)?;
        top += icon + px(12.0);

        let title = gfx.paragraph(
            words.title,
            font(13.0, true),
            theme.text,
            inner,
            title_height,
            Align::Center,
        )?;
        place(&title.cast()?, pad, top, inner, title_height)?;
        top += title_height + px(4.0);
        let message = gfx.paragraph(
            words.message,
            font(11.5, false),
            with_alpha(theme.text, 150),
            inner,
            message_height,
            Align::Center,
        )?;
        place(&message.cast()?, pad, top, inner, message_height)?;
        top += message_height + px(18.0);

        // Two capsules side by side: Cancel, then the default one.
        let each = ((inner - gap) / 2.0).floor();
        self.buttons.clear();
        let looks = [
            (
                "Cancel",
                with_alpha(theme.text, 26),
                with_alpha(theme.text, 46),
                theme.text,
            ),
            (
                words.confirm,
                ACCENT,
                ACCENT_HOVER,
                Color {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            ),
        ];
        for (index, (label, rest, hover, ink)) in looks.into_iter().enumerate() {
            let left = pad + index as f32 * (each + gap);
            let radius = button_height / 2.0;
            let rest = gfx
                .round_rect(each, button_height, radius, rest)?
                .cast::<CompositionBrush>()?;
            let hover = gfx
                .round_rect(each, button_height, radius, hover)?
                .cast::<CompositionBrush>()?;
            let fill = gfx.compositor.CreateSpriteVisual()?;
            fill.SetBrush(&rest)?;
            fill.SetOffset(Vector3 {
                X: left,
                Y: top,
                Z: 0.0,
            })?;
            fill.SetSize(Vector2 {
                X: each,
                Y: button_height,
            })?;
            children.InsertAtTop(&fill)?;
            let text = gfx.text(
                label,
                font(13.0, index == 1),
                ink,
                each,
                button_height,
                Align::Center,
            )?;
            place(&text.cast()?, left, top, each, button_height)?;
            self.buttons.push(Button {
                area: (left, top, each, button_height),
                fill,
                rest,
                hover,
            });
        }
        self.hovered = None;

        let left = screen.left + ((screen.right - screen.left) as f32 - width) as i32 / 2;
        // A little above the middle, where the eye expects an alert.
        let window_top = screen.top + ((screen.bottom - screen.top) as f32 - height) as i32 * 2 / 5;
        self.window.set_theme(theme)?;
        self.window.set_window(RECT {
            left,
            top: window_top,
            right: left + width as i32,
            bottom: window_top + height as i32,
        })?;
        let radius = px(22.0);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            radius,
        )?;
        self.background.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        // Text needs more contrast than the glass alone gives.
        self.background.SetBrush(&gfx.round_rect(
            width,
            height,
            radius,
            with_alpha(theme.tint, 190),
        )?)?;

        self.action = Some(action);
        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("the dialog did not get the focus");
            }
        }
        Ok(())
    }

    /// Hides the dialog and gives the focus back, unless it already went elsewhere.
    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        self.action = None;
        let ours = unsafe { GetForegroundWindow() } == self.window.hwnd();
        self.window.set_visible(false);
        if ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons.iter().position(|b| {
            let (left, top, width, height) = b.area;
            x >= left && x < left + width && y >= top && y < top + height
        })
    }

    fn hover(&mut self, index: Option<usize>) -> Result<()> {
        if index == self.hovered {
            return Ok(());
        }
        self.hovered = index;
        for (i, button) in self.buttons.iter().enumerate() {
            let brush = if Some(i) == index {
                &button.hover
            } else {
                &button.rest
            };
            button.fill.SetBrush(brush)?;
        }
        Ok(())
    }

    pub fn handle(&mut self, event: DialogEvent) -> Result<Option<Outcome>> {
        let Some(action) = self.action.filter(|_| self.open) else {
            return Ok(None);
        };
        let outcome = match event {
            DialogEvent::Move(x, y) => {
                self.hover(self.at(x, y))?;
                None
            }
            DialogEvent::Leave => {
                self.hover(None)?;
                None
            }
            DialogEvent::Click(x, y) => {
                self.at(x, y).map(|button| answer_to_button(button, action))
            }
            DialogEvent::Key(key) => answer_to_key(VIRTUAL_KEY(key), action),
        };
        if outcome.is_some() {
            self.close();
        }
        Ok(outcome)
    }
}

/// The first button cancels; the second, the default, confirms.
fn answer_to_button(button: usize, action: session::Action) -> Outcome {
    match button {
        0 => Outcome::Cancelled,
        _ => Outcome::Confirmed(action),
    }
}

/// Escape cancels and Return takes the default button, as on macOS.
fn answer_to_key(key: VIRTUAL_KEY, action: session::Action) -> Option<Outcome> {
    match key {
        VK_ESCAPE => Some(Outcome::Cancelled),
        VK_RETURN => Some(Outcome::Confirmed(action)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_and_the_first_button_cancel_while_return_and_the_second_confirm() {
        let action = session::Action::Restart;
        assert_eq!(answer_to_key(VK_ESCAPE, action), Some(Outcome::Cancelled));
        assert_eq!(
            answer_to_key(VK_RETURN, action),
            Some(Outcome::Confirmed(action))
        );
        assert_eq!(answer_to_key(VK_SPACE, action), None);
        assert_eq!(answer_to_button(0, action), Outcome::Cancelled);
        assert_eq!(answer_to_button(1, action), Outcome::Confirmed(action));
    }

    #[test]
    fn only_the_actions_that_lose_work_are_asked_about() {
        use session::Action as Session;
        for action in [Session::Restart, Session::ShutDown, Session::SignOut] {
            assert!(needs_question(action), "{action:?}");
        }
        for action in [Session::Lock, Session::Sleep] {
            assert!(!needs_question(action), "{action:?}");
        }
    }

    #[test]
    fn the_default_button_names_what_it_does() {
        use session::Action as Session;
        assert_eq!(words(Session::Restart).unwrap().confirm, "Restart");
        assert_eq!(words(Session::ShutDown).unwrap().confirm, "Shut Down");
        assert_eq!(words(Session::SignOut).unwrap().confirm, "Sign Out");
    }
}
