//! The settings window. It only edits `config.toml` (and the autostart task); the running
//! program already applies whatever changes in that file.

mod model;

use common::config::{self, Config};
use shell::apps;
use ui::gfx::{Align, Face, Font, Gfx};
use ui::glass::{Area, GlassWindow};
use ui::symbol::Symbol;
use ui::theme::{self, Theme};
use windows::UI::Color;
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use model::{Control, PAGES, Page, Row, Setting, Value};

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone, PartialEq)]
pub enum SettingsEvent {
    Down(f32, f32),
    Move(f32, f32),
    Up,
    /// The pointer moved over the window, no button down.
    Hover(f32, f32),
    Leave,
    Key(u16),
    Close,
}

/// Logical sizes.
mod size {
    pub const WIDTH: f32 = 700.0;
    pub const MARGIN: f32 = 16.0;
    pub const TITLE: f32 = 44.0;
    /// The column of pages at the left, and the space between it and the rows.
    pub const SIDEBAR: f32 = 136.0;
    pub const GAP: f32 = 14.0;
    pub const TAB: f32 = 32.0;
    pub const ROW: f32 = 46.0;
    pub const FOOTER: f32 = 54.0;
    /// Width of the controls at the right of a row, at least.
    pub const CONTROL: f32 = 210.0;
    /// Room for one letter of a choice, and for what is around the word.
    pub const LETTER: f32 = 6.0;
    pub const CHOICE_PAD: f32 = 14.0;
    /// What a row's label keeps, however wide the control.
    #[cfg(test)]
    pub const LABEL_MIN: f32 = 120.0;
    pub const SWITCH_WIDTH: f32 = 40.0;
    pub const SWITCH_HEIGHT: f32 = 22.0;
    pub const SEGMENT_HEIGHT: f32 = 26.0;
    pub const KNOB: f32 = 16.0;
    pub const TRACK: f32 = 4.0;
    pub const VALUE: f32 = 58.0;
    /// The round close button at the top right.
    pub const LIGHT: f32 = 14.0;
    /// As many rows as the fullest page has.
    pub const ROWS: usize = 12;
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Zone {
    Close,
    Tab(Page),
    Toggle(usize),
    Segment(usize, usize),
    /// The row, and where the knob's centre travels.
    Slide(usize, f32, f32),
    OpenFile,
}

/// Where everything goes, in window pixels.
struct Layout {
    width: f32,
    height: f32,
    title: Rect,
    /// The red close button.
    close: Rect,
    /// Where the strip that drags the window ends: at the close button.
    drag_end: f32,
    /// The pages, one under the other at the left.
    tabs: Vec<(Rect, Page)>,
    /// The card behind the rows, and each row.
    card: Rect,
    rows: Vec<Rect>,
    /// How wide the control of each row is; the label has what is left.
    controls: Vec<f32>,
    open_file: Rect,
    zones: Vec<(Rect, Zone)>,
}

/// The width of a segment: the same for all, and wide enough for the longest word.
fn segment_width(options: model::Options, scale: f32) -> f32 {
    let px = |v: f32| (v * scale).round();
    let longest = options
        .iter()
        .map(|o| o.0.chars().count())
        .max()
        .unwrap_or(0) as f32;
    (px(size::CONTROL) / options.len().max(1) as f32)
        .floor()
        .max(px(longest * size::LETTER + size::CHOICE_PAD))
}

fn control_width(control: Control, scale: f32) -> f32 {
    match control {
        Control::Segments { options, .. } => segment_width(options, scale) * options.len() as f32,
        Control::Toggle(_) => (size::SWITCH_WIDTH * scale).round(),
        Control::Slider { .. } => (size::CONTROL * scale).round(),
    }
}

fn layout(rows: &[Row], scale: f32) -> Layout {
    let px = |v: f32| (v * scale).round();
    let rect = |x: f32, y: f32, width: f32, height: f32| Rect {
        x,
        y,
        width,
        height,
    };
    let width = px(size::WIDTH);
    let margin = px(size::MARGIN);
    let inner = width - 2.0 * margin;
    let mut zones = Vec::new();
    let title = rect(margin, 0.0, inner, px(size::TITLE));
    let side = px(size::LIGHT);
    let close = rect(
        width - margin - side,
        (title.height - side) / 2.0,
        side,
        side,
    );
    zones.push((close, Zone::Close));

    // The pages in a column at the left, the rows to the right of it.
    let top = title.height + px(8.0);
    let content_x = margin + px(size::SIDEBAR) + px(size::GAP);
    let content_w = width - margin - content_x;
    let step = px(size::TAB + 2.0);
    let tabs: Vec<(Rect, Page)> = PAGES
        .iter()
        .enumerate()
        .map(|(i, &(page, _))| {
            let y = top + i as f32 * step;
            (rect(margin, y, px(size::SIDEBAR), px(size::TAB)), page)
        })
        .collect();
    zones.extend(tabs.iter().map(|&(area, page)| (area, Zone::Tab(page))));

    let high = px(size::ROW);
    let card = rect(content_x, top, content_w, rows.len() as f32 * high);
    let mut places = Vec::new();
    let mut controls = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let area = rect(content_x, top + index as f32 * high, content_w, high);
        places.push(area);
        controls.push(control_width(row.control, scale));
        let right = area.x + area.width - px(12.0);
        let middle = area.y + area.height / 2.0;
        match row.control {
            Control::Toggle(_) => {
                let (w, h) = (px(size::SWITCH_WIDTH), px(size::SWITCH_HEIGHT));
                zones.push((rect(right - w, middle - h / 2.0, w, h), Zone::Toggle(index)));
            }
            Control::Segments { options, .. } => {
                let each = segment_width(options, scale);
                let h = px(size::SEGMENT_HEIGHT);
                let left = right - each * options.len() as f32;
                for option in 0..options.len() {
                    let x = left + option as f32 * each;
                    zones.push((
                        rect(x, middle - h / 2.0, each, h),
                        Zone::Segment(index, option),
                    ));
                }
            }
            Control::Slider { .. } => {
                let knob = px(size::KNOB);
                let left = right - px(size::CONTROL);
                let end = right - px(size::VALUE);
                zones.push((
                    rect(left, middle - knob, end - left, 2.0 * knob),
                    Zone::Slide(index, left + knob / 2.0, end - knob / 2.0),
                ));
            }
        }
    }

    let footer = top + size::ROWS as f32 * high;
    let open_file = rect(
        width - margin - px(150.0),
        footer + px(12.0),
        px(150.0),
        px(30.0),
    );
    zones.push((open_file, Zone::OpenFile));
    Layout {
        width,
        height: footer + px(size::FOOTER),
        title,
        close,
        drag_end: close.x,
        tabs,
        card,
        rows: places,
        controls,
        open_file,
        zones,
    }
}

thread_local! {
    /// For the window procedure: the height of the title strip, and where it ends.
    static DRAG: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
}

extern "system" fn settings_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Settings(event));
    match msg {
        // The title strip drags the window.
        WM_NCHITTEST => {
            let mut at = POINT {
                x: x as i32,
                y: y as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut at);
            }
            let (height, end) = DRAG.get();
            let caption = at.y >= 0 && at.y < height && at.x >= 0 && at.x < end;
            return LRESULT(if caption { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            send(SettingsEvent::Down(x, y));
        }
        WM_MOUSEMOVE if wp.0 & 0x0001 != 0 => send(SettingsEvent::Move(x, y)),
        WM_MOUSEMOVE => {
            // Ask to be told when the pointer leaves, so that nothing stays lit.
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            send(SettingsEvent::Hover(x, y));
        }
        WM_MOUSELEAVE => send(SettingsEvent::Leave),
        WM_LBUTTONUP => {
            send(SettingsEvent::Up);
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => send(SettingsEvent::Up),
        WM_KEYDOWN => send(SettingsEvent::Key(wp.0 as u16)),
        WM_CLOSE => send(SettingsEvent::Close),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

pub struct Settings {
    window: GlassWindow,
    canvas: ContainerVisual,
    theme: Theme,
    accent: Color,
    scale: f32,
    page: Page,
    config: Config,
    autostart: bool,
    /// What went wrong with the last change, shown at the bottom.
    problem: Option<String>,
    /// The slider being dragged: row, track.
    dragging: Option<(usize, f32, f32)>,
    /// What the pointer is over.
    hover: Option<Zone>,
    open: bool,
    owner: HWND,
}

/// Also the name the dock shows for it.
pub const WINDOW_TITLE: &str = "lumidock Settings";

impl Settings {
    pub fn new(gfx: &Gfx, owner: HWND, theme: Theme) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Settings"), Some(settings_proc))?;
        window.set_listed(WINDOW_TITLE);
        let canvas = gfx.compositor.CreateContainerVisual()?;
        window.content().Children()?.InsertAtTop(&canvas)?;
        Ok(Self {
            window,
            canvas,
            theme,
            accent: theme::system_accent(),
            scale: 1.0,
            page: Page::General,
            config: Config::default(),
            autostart: false,
            problem: None,
            dragging: None,
            hover: None,
            open: false,
            owner,
        })
    }

    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: Theme,
        config: Config,
        scale: f32,
        screen: RECT,
    ) -> Result<()> {
        self.theme = theme;
        self.accent = theme::system_accent();
        self.scale = scale;
        self.config = config;
        self.problem = None;
        self.dragging = None;
        self.autostart = shell::autostart::enabled();
        if !self.open {
            let plan = layout(&self.rows(), scale);
            let (width, height) = (plan.width as i32, plan.height as i32);
            let left = screen.left + (screen.right - screen.left - width) / 2;
            let top = screen.top + (screen.bottom - screen.top - height) / 2;
            self.window.set_window(RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            })?;
            self.window.set_glass(
                Area {
                    x: 0.0,
                    y: 0.0,
                    width: plan.width,
                    height: plan.height,
                },
                (14.0 * scale).round(),
            )?;
            // An ordinary window: other windows may cover it.
            unsafe {
                SetWindowPos(
                    self.window.hwnd(),
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )?;
            }
        }
        self.open = true;
        self.render(gfx)?;
        self.window.set_visible(true);
        unsafe {
            let _ = BringWindowToTop(self.window.hwnd());
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::debug!("the settings window did not get the focus");
            }
        }
        log::info!("settings open");
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        self.dragging = None;
        self.hover = None;
        self.window.set_visible(false);
        // Free the pictures until next time.
        if let Ok(children) = self.canvas.Children() {
            let _ = children.RemoveAll();
        }
        log::info!("settings closed");
    }

    /// The file changed (also by our own writing).
    pub fn config_changed(&mut self, gfx: &Gfx, theme: Theme, config: Config) -> Result<()> {
        self.theme = theme;
        if !self.open || self.dragging.is_some() {
            return Ok(());
        }
        self.config = config;
        self.render(gfx)
    }

    fn rows(&self) -> Vec<Row> {
        // Only the Dock page lists themes; the others need not look at the disk.
        let themes = if self.page == Page::Dock {
            shell::icon_theme::available()
        } else {
            Vec::new()
        };
        model::rows(self.page, &self.config, self.autostart, &themes)
    }

    pub fn handle(&mut self, gfx: &Gfx, event: SettingsEvent) -> Result<()> {
        if !self.open {
            return Ok(());
        }
        match event {
            SettingsEvent::Close => self.close(),
            SettingsEvent::Key(key) if key == VK_ESCAPE.0 => self.close(),
            SettingsEvent::Key(_) => {}
            SettingsEvent::Hover(x, y) => {
                if self.dragging.is_some() {
                    return Ok(());
                }
                let plan = layout(&self.rows(), self.scale);
                let over = plan
                    .zones
                    .iter()
                    .rev()
                    .find(|(area, _)| area.contains(x, y))
                    .map(|&(_, zone)| zone);
                if over != self.hover {
                    self.hover = over;
                    self.render(gfx)?;
                }
            }
            SettingsEvent::Leave => {
                if self.hover.take().is_some() {
                    self.render(gfx)?;
                }
            }
            SettingsEvent::Down(x, y) => {
                let plan = layout(&self.rows(), self.scale);
                let hit = plan
                    .zones
                    .iter()
                    .rev()
                    .find(|(area, _)| area.contains(x, y));
                match hit.map(|&(_, zone)| zone) {
                    Some(Zone::Close) => self.close(),
                    Some(Zone::Tab(page)) => {
                        self.page = page;
                        self.problem = None;
                        self.render(gfx)?;
                    }
                    Some(Zone::Toggle(index)) => {
                        if let Some(&Row {
                            setting,
                            control: Control::Toggle(on),
                            ..
                        }) = self.rows().get(index)
                        {
                            self.change(gfx, setting, Value::Bool(!on))?;
                        }
                    }
                    Some(Zone::Segment(index, option)) => {
                        if let Some(&Row {
                            setting,
                            control: Control::Segments { options, chosen },
                            ..
                        }) = self.rows().get(index)
                            && option != chosen
                        {
                            self.change(gfx, setting, Value::Text(options[option].1))?;
                        }
                    }
                    Some(Zone::Slide(index, from, to)) => {
                        self.dragging = Some((index, from, to));
                        self.slide(gfx, x)?;
                    }
                    Some(Zone::OpenFile) => apps::launch(
                        self.owner,
                        "notepad.exe",
                        &format!("\"{}\"", common::config_file().display()),
                        false,
                    ),
                    None => {}
                }
            }
            SettingsEvent::Move(x, _) => self.slide(gfx, x)?,
            SettingsEvent::Up => {
                // The file is written once, when the drag ends.
                if let Some((index, ..)) = self.dragging.take()
                    && let Some(&Row {
                        setting,
                        control: Control::Slider { value, .. },
                        ..
                    }) = self.rows().get(index)
                {
                    self.change(gfx, setting, Value::Number(value))?;
                }
            }
        }
        Ok(())
    }

    /// Moves the dragged slider to the pointer; only the window shows it yet.
    fn slide(&mut self, gfx: &Gfx, x: f32) -> Result<()> {
        let Some((index, from, to)) = self.dragging else {
            return Ok(());
        };
        let Some(&Row {
            setting,
            control: Control::Slider { range, value, .. },
            ..
        }) = self.rows().get(index)
        else {
            return Ok(());
        };
        let new = range.value((x - from) / (to - from).max(1.0));
        if new == value {
            return Ok(());
        }
        let c = &mut self.config;
        match setting {
            Setting::Transparency => c.appearance.transparency = new,
            Setting::Blur => c.appearance.blur = new,
            Setting::BorderWidth => c.dock.border_width = new,
            Setting::IconSize => c.dock.icon_size = new,
            Setting::MagnifiedSize => c.dock.magnified_size = new,
            Setting::MinimizeMs => c.windows.minimize_ms = new as u32,
            Setting::CornerDelay => c.hotcorners.delay_ms = new as u32,
            _ => {}
        }
        self.render(gfx)
    }

    fn change(&mut self, gfx: &Gfx, setting: Setting, value: Value) -> Result<()> {
        self.problem = None;
        if setting == Setting::Autostart {
            if let Err(e) = shell::autostart::set(value == Value::Bool(true)) {
                log::error!("autostart: {e}");
                self.problem = Some("Could not change autostart (see the log)".into());
            }
            self.autostart = shell::autostart::enabled();
        } else if let Err(e) = self.save(setting, value) {
            log::warn!("settings not saved: {e}");
            self.problem = Some("config.toml cannot be saved: fix its contents first".into());
        }
        self.render(gfx)
    }

    fn save(&mut self, setting: Setting, value: Value) -> std::result::Result<(), String> {
        let path = common::config_file();
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let new = model::write(&text, setting, value)?;
        std::fs::write(&path, &new).map_err(|e| e.to_string())?;
        self.config = config::parse(&new)?;
        Ok(())
    }

    // ----- drawing -----

    fn put(&self, gfx: &Gfx, brush: &CompositionSurfaceBrush, area: Rect) -> Result<()> {
        let sprite = gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(brush)?;
        sprite.SetOffset(Vector3 {
            X: area.x.round(),
            Y: area.y.round(),
            Z: 0.0,
        })?;
        sprite.SetSize(Vector2 {
            X: area.width,
            Y: area.height,
        })?;
        self.canvas.Children()?.InsertAtTop(&sprite)
    }

    fn fill(&self, gfx: &Gfx, area: Rect, radius: f32, color: Color) -> Result<()> {
        let brush = gfx.round_rect(area.width, area.height, radius, color)?;
        self.put(gfx, &brush, area)
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        gfx: &Gfx,
        text: &str,
        area: Rect,
        px: f32,
        bold: bool,
        color: Color,
        align: Align,
    ) -> Result<()> {
        let font = Font {
            face: Face::Text,
            px: (px * self.scale).round(),
            bold,
        };
        let brush = gfx.text(text, font, color, area.width, area.height, align)?;
        self.put(gfx, &brush, area)
    }

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        let rows = self.rows();
        let plan = layout(&rows, self.scale);
        let px = |v: f32| (v * self.scale).round();
        DRAG.set((plan.title.height as i32, plan.drag_end.floor() as i32));
        self.canvas.Children()?.RemoveAll()?;

        let text = self.theme.text;
        let faint = with_alpha(text, 150);
        let white = Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        };
        // Text needs a steadier background than a menu does.
        let paper = with_alpha(self.theme.tint, 215);
        self.fill(
            gfx,
            Rect {
                x: 0.0,
                y: 0.0,
                width: plan.width,
                height: plan.height,
            },
            px(14.0),
            paper,
        )?;
        self.text(
            gfx,
            "lumidock Settings",
            plan.title,
            13.0,
            true,
            text,
            Align::Center,
        )?;
        // A red disc with a cross, the way macOS shows it under the pointer.
        let side = plan.close.width;
        let red = Color {
            A: 255,
            R: 255,
            G: 95,
            B: 87,
        };
        let lit = self.hover == Some(Zone::Close);
        let disc = if lit {
            Color {
                R: 255,
                G: 120,
                B: 110,
                ..red
            }
        } else {
            red
        };
        self.put(gfx, &gfx.dot(side, disc)?, plan.close)?;
        let mark = (side * 0.5).round();
        let cross = gfx.symbol(
            Symbol::Close,
            mark,
            Color {
                A: if lit { 255 } else { 150 },
                R: 80,
                G: 10,
                B: 5,
            },
            side,
            side,
        )?;
        self.put(gfx, &cross, plan.close)?;

        let well = with_alpha(text, 22);
        for (&(area, page), &(_, name)) in plan.tabs.iter().zip(PAGES.iter()) {
            let chosen = page == self.page;
            if chosen {
                self.fill(gfx, area, px(7.0), self.accent)?;
            } else if self.hover == Some(Zone::Tab(page)) {
                self.fill(gfx, area, px(7.0), with_alpha(text, 20))?;
            }
            let color = if chosen { white } else { text };
            let label = Rect {
                x: area.x + px(12.0),
                width: area.width - px(12.0),
                ..area
            };
            self.text(gfx, name, label, 12.0, chosen, color, Align::Left)?;
        }

        self.fill(gfx, plan.card, px(10.0), with_alpha(text, 14))?;
        for (index, (row, &area)) in rows.iter().zip(&plan.rows).enumerate() {
            let pad = px(12.0);
            let label = Rect {
                x: area.x + pad,
                width: area.width - plan.controls[index] - 3.0 * pad,
                ..area
            };
            if row.note.is_empty() {
                self.text(gfx, row.label, label, 13.0, false, text, Align::Left)?;
            } else {
                let half = (area.height / 2.0).round();
                let upper = Rect {
                    y: area.y + px(3.0),
                    height: half,
                    ..label
                };
                let lower = Rect {
                    y: area.y + half,
                    height: half - px(3.0),
                    ..label
                };
                self.text(gfx, row.label, upper, 13.0, false, text, Align::Left)?;
                self.text(gfx, row.note, lower, 11.0, false, faint, Align::Left)?;
            }
            if index > 0 {
                let line = Rect {
                    x: area.x + pad,
                    y: area.y,
                    width: area.width - 2.0 * pad,
                    height: px(1.0).max(1.0),
                };
                self.fill(gfx, line, 0.0, with_alpha(text, 24))?;
            }
            self.control(gfx, &plan, index, row.control)?;
        }

        let well = if self.hover == Some(Zone::OpenFile) {
            with_alpha(text, 44)
        } else {
            well
        };
        self.fill(gfx, plan.open_file, px(8.0), well)?;
        self.text(
            gfx,
            "Open config.toml",
            plan.open_file,
            12.0,
            false,
            text,
            Align::Center,
        )?;
        let note = Rect {
            x: plan.title.x,
            y: plan.open_file.y,
            width: plan.open_file.x - plan.title.x - px(8.0),
            height: plan.open_file.height,
        };
        let (message, color) = match &self.problem {
            Some(problem) => (
                problem.as_str(),
                Color {
                    A: 255,
                    R: 232,
                    G: 80,
                    B: 80,
                },
            ),
            None => ("Changes apply immediately", faint),
        };
        self.text(gfx, message, note, 11.0, false, color, Align::Left)
    }

    fn control(&self, gfx: &Gfx, plan: &Layout, index: usize, control: Control) -> Result<()> {
        let px = |v: f32| (v * self.scale).round();
        let text = self.theme.text;
        let white = Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        };
        let mut zones = plan.zones.iter().filter(|(_, zone)| {
            matches!(zone,
                Zone::Toggle(i) | Zone::Segment(i, _) | Zone::Slide(i, ..) if *i == index)
        });
        match control {
            Control::Toggle(on) => {
                let Some(&(area, _)) = zones.next() else {
                    return Ok(());
                };
                let color = if on {
                    self.accent
                } else {
                    with_alpha(text, 60)
                };
                self.fill(gfx, area, area.height / 2.0, color)?;
                if self.hover == Some(Zone::Toggle(index)) {
                    let veil = if on {
                        with_alpha(white, 38)
                    } else {
                        with_alpha(text, 30)
                    };
                    self.fill(gfx, area, area.height / 2.0, veil)?;
                }
                let gap = px(2.0);
                let side = area.height - 2.0 * gap;
                let x = if on {
                    area.x + area.width - side - gap
                } else {
                    area.x + gap
                };
                let knob = Rect {
                    x,
                    y: area.y + gap,
                    width: side,
                    height: side,
                };
                self.fill(gfx, knob, side / 2.0, white)
            }
            Control::Segments { options, chosen } => {
                let areas: Vec<Rect> = zones.map(|&(area, _)| area).collect();
                if let (Some(first), Some(last)) = (areas.first(), areas.last()) {
                    let strip = Rect {
                        width: last.x + last.width - first.x,
                        ..*first
                    };
                    self.fill(gfx, strip, px(7.0), with_alpha(text, 22))?;
                }
                for (option, &area) in areas.iter().enumerate() {
                    let pad = px(2.0);
                    let inside = Rect {
                        x: area.x + pad,
                        y: area.y + pad,
                        width: area.width - 2.0 * pad,
                        height: area.height - 2.0 * pad,
                    };
                    let over = self.hover == Some(Zone::Segment(index, option));
                    if option == chosen {
                        self.fill(gfx, inside, px(5.0), self.accent)?;
                        if over {
                            self.fill(gfx, inside, px(5.0), with_alpha(white, 38))?;
                        }
                    } else if over {
                        self.fill(gfx, inside, px(5.0), with_alpha(text, 34))?;
                    }
                    let color = if option == chosen { white } else { text };
                    self.text(
                        gfx,
                        options[option].0,
                        area,
                        11.0,
                        false,
                        color,
                        Align::Center,
                    )?;
                }
                Ok(())
            }
            Control::Slider { value, range, unit } => {
                let Some(&(area, Zone::Slide(_, from, to))) = zones.next() else {
                    return Ok(());
                };
                let (knob, thickness) = (px(size::KNOB), px(size::TRACK));
                let middle = area.y + area.height / 2.0;
                let at = from + range.fraction(value) * (to - from);
                let track = Rect {
                    x: from,
                    y: middle - thickness / 2.0,
                    width: to - from,
                    height: thickness,
                };
                self.fill(gfx, track, thickness / 2.0, with_alpha(text, 50))?;
                let done = Rect {
                    width: (at - from).max(thickness),
                    ..track
                };
                self.fill(gfx, done, thickness / 2.0, self.accent)?;
                let circle = Rect {
                    x: at - knob / 2.0,
                    y: middle - knob / 2.0,
                    width: knob,
                    height: knob,
                };
                let lit = matches!(self.hover, Some(Zone::Slide(i, ..)) if i == index)
                    || matches!(self.dragging, Some((i, ..)) if i == index);
                if lit {
                    let halo = px(5.0);
                    let ring = Rect {
                        x: circle.x - halo,
                        y: circle.y - halo,
                        width: knob + 2.0 * halo,
                        height: knob + 2.0 * halo,
                    };
                    self.fill(gfx, ring, ring.width / 2.0, with_alpha(self.accent, 70))?;
                }
                self.fill(gfx, circle, knob / 2.0, white)?;
                let shown = if range.max <= 1.0 {
                    format!("{}%", (value * 100.0).round())
                } else if range.step < 1.0 {
                    format!("{value:.2}{unit}")
                } else {
                    format!("{}{unit}", value.round())
                };
                let place = Rect {
                    x: area.x + area.width,
                    y: middle - px(10.0),
                    width: px(size::VALUE),
                    height: px(20.0),
                };
                self.text(gfx, &shown, place, 11.0, false, text, Align::Right)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_keeps_room_next_to_the_widest_control() {
        let config = Config::default();
        for scale in [1.0, 1.25, 2.0] {
            for (page, _) in PAGES {
                let rows = model::rows(page, &config, false, &["Sample".to_string()]);
                let plan = layout(&rows, scale);
                for (index, row) in rows.iter().enumerate() {
                    let area = plan.rows[index];
                    let label = area.width - plan.controls[index] - 3.0 * (12.0 * scale).round();
                    assert!(
                        label >= (size::LABEL_MIN * scale).round(),
                        "{:?} at {scale}: the label has only {label}",
                        row.setting
                    );
                }
            }
        }
    }

    #[test]
    fn the_longest_choice_fits_its_segment() {
        let config = Config::default();
        let rows = model::rows(Page::Corners, &config, false, &[]);
        assert_eq!(rows.len(), 5);
        let Control::Segments { options, .. } = rows[0].control else {
            panic!("a corner is chosen among segments");
        };
        assert_eq!(options.len(), 5);
        // "Launchpad" and "Task View" are nine letters.
        assert!(segment_width(options, 1.0) >= 9.0 * size::LETTER);
        // Every page's segments are at least as wide as before.
        assert!(segment_width(options, 1.0) * 5.0 >= size::CONTROL);
    }

    #[test]
    fn the_pages_are_a_column_at_the_left_of_the_rows() {
        let config = Config::default();
        let rows = model::rows(Page::General, &config, false, &[]);
        let plan = layout(&rows, 1.0);
        assert_eq!(plan.tabs.len(), PAGES.len());
        let side = plan.tabs[0].0;
        for pair in plan.tabs.windows(2) {
            // One under the other, not touching, in the same column.
            assert_eq!(pair[0].0.x, pair[1].0.x);
            assert!(pair[1].0.y >= pair[0].0.y + pair[0].0.height);
        }
        assert!(
            side.x + side.width <= plan.card.x,
            "the card starts after the column"
        );
        assert!(plan.tabs.last().unwrap().0.y + side.height <= plan.height);
        // And the window is not taller than the fullest page needs.
        assert!(plan.card.y + size::ROWS as f32 * size::ROW < plan.height);
    }

    #[test]
    fn every_control_can_be_hit_inside_the_window() {
        let config = Config::default();
        for scale in [1.0, 1.25, 2.0] {
            for (page, _) in PAGES {
                let rows = model::rows(page, &config, false, &["Sample".to_string()]);
                assert!(rows.len() <= size::ROWS, "{page:?}");
                let plan = layout(&rows, scale);
                for (index, row) in rows.iter().enumerate() {
                    let found = plan.zones.iter().any(|(area, zone)| {
                        matches!(zone,
                            Zone::Toggle(i) | Zone::Segment(i, _) | Zone::Slide(i, ..) if *i == index)
                            && plan.rows[index].contains(area.x, area.y + area.height / 2.0)
                    });
                    assert!(found, "{:?} at {scale}", row.setting);
                }
                for (area, zone) in &plan.zones {
                    assert!(
                        area.x >= 0.0
                            && area.x + area.width <= plan.width
                            && area.y + area.height <= plan.height,
                        "{zone:?} at {scale}"
                    );
                }
            }
        }
    }
}
