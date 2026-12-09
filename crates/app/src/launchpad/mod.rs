//! Launchpad: every installed application on a full-screen glass sheet, found by paging
//! or by typing.

mod grid;
pub(crate) mod loader;
pub(crate) mod search;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::custom_icons::{self, CustomIcons};
use shell::appmenu;
use shell::apps;
use shell::catalog::App;
use shell::icon_theme::IconTheme;
use system::Notify;
use ui::anim;
use ui::gfx::{Align, Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::symbol::Symbol;
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBrush, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::dock::jump;
use crate::popup::{Anchor, Menu};
use crate::scroll::{Axis, Swipe};
use grid::{Direction, Grid, Rect};
use loader::{Done, Job, Loader};

/// Controller timer that frees the icons a while after closing.
pub const TIMER_RELEASE: usize = 30;
const RELEASE_AFTER_MS: u32 = 60_000;
const TRANSITION: Duration = Duration::from_millis(180);
const MAX_QUERY: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub enum LaunchpadEvent {
    Move(f32, f32),
    Click(f32, f32),
    Menu(f32, f32),
    Char(u32),
    Key(u16),
    /// Raw wheel or touchpad movement.
    Wheel(Axis, i32),
    Deactivated,
}

#[derive(Debug, Clone, Copy)]
pub enum MenuAction {
    Open,
    Elevated,
    Pin,
    ChangeIcon,
    ResetIcon,
    /// The entry of the shell's own menu for the app at this place in `menu_verbs`.
    Verb(usize),
    /// A browser's private window.
    Private,
}

/// What Launchpad needs the application to do.
pub enum Request {
    Pin(App),
    /// Choose another picture, or go back to the app's own, for the app known by these names.
    ChangeIcon(Vec<String>),
    ResetIcon(Vec<String>),
    Menu(Menu<MenuAction>, Anchor),
}

extern "system" fn launchpad_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Launchpad(event));
    match msg {
        WM_MOUSEMOVE => send(LaunchpadEvent::Move(x, y)),
        WM_LBUTTONUP => send(LaunchpadEvent::Click(x, y)),
        WM_RBUTTONUP => send(LaunchpadEvent::Menu(x, y)),
        WM_CHAR => send(LaunchpadEvent::Char(wp.0 as u32)),
        WM_KEYDOWN => send(LaunchpadEvent::Key(wp.0 as u16)),
        // Two fingers sideways on a touchpad arrive as the horizontal wheel.
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let axis = if msg == WM_MOUSEWHEEL {
                Axis::Vertical
            } else {
                Axis::Horizontal
            };
            let delta = i32::from((wp.0 >> 16) as u16 as i16);
            send(LaunchpadEvent::Wheel(axis, delta));
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(LaunchpadEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

pub struct Launchpad {
    window: GlassWindow,
    /// Darkens the blur so names stay readable.
    shade: SpriteVisual,
    highlight: SpriteVisual,
    page_visual: ContainerVisual,
    search_visual: ContainerVisual,
    dots_visual: ContainerVisual,

    apps: Vec<App>,
    /// Indices into `apps` matching the query, in display order.
    shown: Vec<usize>,
    query: String,
    page: usize,
    /// Index into `shown`.
    selected: Option<usize>,
    hidden: Vec<String>,
    scanned: bool,

    icons: HashMap<String, CompositionSurfaceBrush>,
    names: HashMap<String, CompositionSurfaceBrush>,
    requested: HashSet<String>,
    /// The icon theme the pictures are from, if one is in use.
    icon_theme: Option<Arc<IconTheme>>,
    /// The pictures the user chose for single apps, which come before the theme's.
    custom_icons: Arc<CustomIcons>,
    /// Counts the times the pictures were thrown away, so that late answers can be told.
    epoch: u32,
    /// The icon sprite of each app on the current page.
    sprites: HashMap<String, SpriteVisual>,
    blank: Option<CompositionSurfaceBrush>,
    loader: Option<Loader>,

    theme: Theme,
    scale: f32,
    size: (f32, f32),
    grid: Grid,
    open: bool,
    previous: isize,
    /// The app whose context menu is open.
    menu_target: Option<App>,
    /// A file window opened from here is up: losing the focus to it must not close Launchpad.
    picking: bool,
    /// The verbs of the shell's entries in the open menu: "Open file location", "Uninstall", ...
    menu_verbs: Vec<String>,
    /// The program and arguments of the private window of the browser in the open menu.
    menu_private: Option<(String, jump::Task)>,
    swipe: Swipe,
    /// Origin of the swipe's clock.
    started: Instant,
    notify: Notify,
    owner: HWND,
}

impl Launchpad {
    pub fn new(gfx: &Gfx, owner: HWND, theme: Theme, notify: Notify) -> Result<Self> {
        let window =
            GlassWindow::new_focusable(gfx, w!("Lumidock.Launchpad"), Some(launchpad_proc))?;
        window.set_edge_visible(false)?;
        let c = &gfx.compositor;
        let shade = c.CreateSpriteVisual()?;
        let highlight = c.CreateSpriteVisual()?;
        let page_visual = c.CreateContainerVisual()?;
        let search_visual = c.CreateContainerVisual()?;
        let dots_visual = c.CreateContainerVisual()?;
        highlight.SetIsVisible(false)?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&shade)?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&page_visual)?;
        layers.InsertAtTop(&search_visual)?;
        layers.InsertAtTop(&dots_visual)?;
        Ok(Self {
            window,
            shade,
            highlight,
            page_visual,
            search_visual,
            dots_visual,
            apps: Vec::new(),
            shown: Vec::new(),
            query: String::new(),
            page: 0,
            selected: None,
            hidden: Vec::new(),
            scanned: false,
            icons: HashMap::new(),
            names: HashMap::new(),
            requested: HashSet::new(),
            icon_theme: None,
            custom_icons: Arc::default(),
            epoch: 0,
            sprites: HashMap::new(),
            blank: None,
            loader: None,
            theme,
            scale: 1.0,
            size: (0.0, 0.0),
            grid: grid::grid(1920.0, 1080.0, 1.0),
            open: false,
            previous: 0,
            menu_target: None,
            picking: false,
            menu_verbs: Vec::new(),
            menu_private: None,
            swipe: Swipe::default(),
            started: Instant::now(),
            notify,
            owner,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The window, which a file window opened from here belongs to.
    pub fn hwnd(&self) -> HWND {
        self.window.hwnd()
    }

    /// `icons.toml` changed: the apps involved get their new pictures at once if the sheet is up.
    pub fn set_custom_icons(&mut self, gfx: &Gfx, icons: Arc<CustomIcons>) -> Result<()> {
        if *icons == *self.custom_icons {
            return Ok(());
        }
        self.custom_icons = icons;
        self.release_pictures();
        if self.open {
            self.render_page(gfx)?;
        }
        Ok(())
    }

    /// The names an app is known by in `icons.toml`.
    fn icon_keys(app: &App) -> Vec<String> {
        let exe = apps::program_behind(&app.target());
        custom_icons::keys(&[app.id.as_str()], exe.as_deref())
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn send(&mut self, job: Job) {
        if self.loader.is_none() {
            self.loader = Loader::start(self.notify)
                .inspect_err(|e| log::error!("no app loader: {e}"))
                .ok();
        }
        if let Some(loader) = &self.loader {
            loader.send(job);
        }
    }

    fn release_pictures(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.icons.clear();
        self.names.clear();
        self.requested.clear();
        self.sprites.clear();
        self.blank = None;
    }

    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: Theme,
        icon_theme: Option<Arc<IconTheme>>,
        scale: f32,
        screen: RECT,
        hidden: Vec<String>,
    ) -> Result<()> {
        unsafe {
            let _ = KillTimer(Some(self.owner), TIMER_RELEASE);
        }
        // The dock hands out the same `Arc` until its icon theme changes.
        let same_icons = match (&self.icon_theme, &icon_theme) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        if theme != self.theme || scale != self.scale || !same_icons {
            self.release_pictures();
        }
        self.icon_theme = icon_theme;
        self.theme = theme;
        self.scale = scale;
        self.hidden = hidden;
        let (width, height) = (
            (screen.right - screen.left) as f32,
            (screen.bottom - screen.top) as f32,
        );
        self.size = (width, height);
        self.grid = grid::grid(width, height, scale);
        self.query.clear();
        self.page = 0;
        self.selected = None;
        self.menu_target = None;

        self.window.set_theme(&theme)?;
        self.window.set_window(screen)?;
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            0.0,
        )?;
        let full = Vector2 {
            X: width,
            Y: height,
        };
        self.shade.SetSize(full)?;
        self.shade.SetBrush(
            &gfx.compositor
                .CreateColorBrushWithColor(with_alpha(theme.tint, 190))?,
        )?;

        // The list is refreshed every time, but the old one shows meanwhile.
        self.send(Job::Scan);
        self.filter();
        self.render_search(gfx)?;
        self.render_page(gfx)?;

        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        anim::fade_in(&gfx.compositor, &self.window.content().cast()?, TRANSITION)?;
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("launchpad did not get the focus");
            }
        }
        Ok(())
    }

    /// `restore` gives the focus back to whatever had it; not wanted when launching.
    pub fn close(&mut self, restore: bool) {
        if self.picking {
            // The file window it owns would vanish with it, and could not be brought back.
            return;
        }
        if !std::mem::take(&mut self.open) {
            return;
        }
        let ours = self.has_focus();
        self.menu_target = None;
        self.window.set_visible(false);
        if restore && ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
        unsafe {
            SetTimer(Some(self.owner), TIMER_RELEASE, RELEASE_AFTER_MS, None);
        }
    }

    /// Some time after closing, give the icon memory back.
    pub fn release(&mut self) -> Result<()> {
        if !self.open {
            self.release_pictures();
            self.page_visual.Children()?.RemoveAll()?;
            self.loader = None;
        }
        Ok(())
    }

    fn has_focus(&self) -> bool {
        let active = unsafe { GetForegroundWindow() };
        active == self.window.hwnd()
    }

    // ----- content -----

    fn filter(&mut self) {
        let hidden = &self.hidden;
        let visible: Vec<usize> = (0..self.apps.len())
            .filter(|&i| {
                !hidden
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&self.apps[i].name))
            })
            .collect();
        let found = search::filter(
            visible.iter().map(|&i| self.apps[i].name.as_str()),
            &self.query,
        );
        self.shown = found.into_iter().map(|i| visible[i]).collect();
        self.selected = (!self.query.trim().is_empty() && !self.shown.is_empty()).then_some(0);
        self.page = self.page.min(self.grid.pages(self.shown.len()) - 1);
    }

    pub fn loaded(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(loader) = &self.loader else {
            return Ok(());
        };
        let mut relist = false;
        for done in loader.collect() {
            match done {
                Done::Apps(apps) => {
                    if apps != self.apps || !self.scanned {
                        self.apps = apps;
                        self.scanned = true;
                        relist = true;
                        log::info!("launchpad: {} applications", self.apps.len());
                    }
                }
                Done::Icon {
                    id,
                    image,
                    themed,
                    epoch,
                } => {
                    let Some(image) = image.filter(|_| epoch == self.epoch) else {
                        continue;
                    };
                    // A theme's picture is a finished icon: no tile, no extra rounding.
                    let brush = gfx.icon(
                        Pixels {
                            width: image.width,
                            height: image.height,
                            bgra: &image.pixels,
                        },
                        self.grid.icon,
                        !themed,
                    )?;
                    if let Some(sprite) = self.sprites.get(&id) {
                        sprite.SetBrush(&brush)?;
                    }
                    self.icons.insert(id, brush);
                }
            }
        }
        if relist && self.open {
            self.filter();
            self.render_page(gfx)?;
        }
        Ok(())
    }

    // ----- drawing -----

    fn sprite(
        gfx: &Gfx,
        parent: &ContainerVisual,
        brush: &CompositionBrush,
        rect: Rect,
    ) -> Result<SpriteVisual> {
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
        parent.Children()?.InsertAtTop(&sprite)?;
        Ok(sprite)
    }

    fn font(&self, face: Face, logical: f32) -> Font {
        Font {
            face,
            px: logical * self.scale,
            bold: false,
        }
    }

    fn render_search(&mut self, gfx: &Gfx) -> Result<()> {
        self.search_visual.Children()?.RemoveAll()?;
        let area = self.grid.search;
        let ink = self.theme.text;
        let background =
            gfx.round_rect(area.width, area.height, self.px(10.0), with_alpha(ink, 30))?;
        Self::sprite(gfx, &self.search_visual, &background.cast()?, area)?;
        let side = self.px(13.0).round();
        let glass = Rect {
            x: area.x + self.px(10.0),
            width: Symbol::Search.width(side),
            ..area
        };
        let brush = gfx.symbol(
            Symbol::Search,
            side,
            with_alpha(ink, 150),
            glass.width,
            glass.height,
        )?;
        Self::sprite(gfx, &self.search_visual, &brush.cast()?, glass)?;

        let words = Rect {
            x: glass.x + glass.width + self.px(4.0),
            width: area.width - self.px(44.0),
            ..area
        };
        let (text, color) = if self.query.is_empty() {
            ("Search".to_string(), with_alpha(ink, 130))
        } else {
            (format!("{}|", self.query), ink)
        };
        let brush = gfx.text(
            &text,
            self.font(Face::Text, 14.0),
            color,
            words.width,
            words.height,
            Align::Left,
        )?;
        Self::sprite(gfx, &self.search_visual, &brush.cast()?, words)?;
        Ok(())
    }

    fn render_page(&mut self, gfx: &Gfx) -> Result<()> {
        self.page_visual.Children()?.RemoveAll()?;
        self.sprites.clear();
        let full = Vector2 {
            X: self.size.0,
            Y: self.size.1,
        };
        self.page_visual.SetSize(full)?;
        let start = self.page * self.grid.per_page();
        let on_page: Vec<App> = self
            .shown
            .iter()
            .skip(start)
            .take(self.grid.per_page())
            .map(|&i| self.apps[i].clone())
            .collect();

        if on_page.is_empty() {
            let note = if self.scanned {
                "No Results"
            } else {
                "Loading…"
            };
            let area = self.grid.area;
            let rect = Rect {
                height: self.px(40.0),
                ..area
            };
            let brush = gfx.text(
                note,
                self.font(Face::Text, 16.0),
                with_alpha(self.theme.text, 150),
                rect.width,
                rect.height,
                Align::Center,
            )?;
            Self::sprite(gfx, &self.page_visual, &brush.cast()?, rect)?;
        }

        let side = self.grid.icon;
        let blank = match &self.blank {
            Some(blank) => blank.clone(),
            None => {
                let blank =
                    gfx.round_rect(side, side, side * 0.23, with_alpha(self.theme.text, 28))?;
                self.blank = Some(blank.clone());
                blank
            }
        };
        // Names are replaced for screenshots.
        let redact = std::env::var_os("LUMIDOCK_REDACT").is_some();
        for (index, app) in on_page.into_iter().enumerate() {
            let shown_name = if redact {
                format!("App {}", start + index + 1)
            } else {
                app.name.clone()
            };
            let target = self.grid.target(index);
            let cell = self.grid.cell(index);
            let icon = Rect {
                x: target.x + (target.width - side) / 2.0,
                y: target.y,
                width: side,
                height: side,
            };
            let brush = self.icons.get(&app.id).unwrap_or(&blank).clone();
            let sprite = Self::sprite(gfx, &self.page_visual, &brush.cast()?, icon)?;
            self.sprites.insert(app.id.clone(), sprite);
            if !self.icons.contains_key(&app.id) && self.requested.insert(app.id.clone()) {
                self.send(Job::Icon {
                    id: app.id.clone(),
                    source: app.target(),
                    theme: self.icon_theme.clone(),
                    custom: self.custom_icons.clone(),
                    dark: self.theme.dark,
                    epoch: self.epoch,
                });
            }

            let label = Rect {
                x: cell.x + self.px(4.0),
                y: icon.y + side + self.px(6.0),
                width: cell.width - self.px(8.0),
                height: self.px(20.0),
            };
            let brush = match self.names.get(&app.id) {
                Some(brush) => brush.clone(),
                None => {
                    let brush = gfx.text(
                        &shown_name,
                        self.font(Face::Text, 12.5),
                        self.theme.text,
                        label.width,
                        label.height,
                        Align::Center,
                    )?;
                    self.names.insert(app.id.clone(), brush.clone());
                    brush
                }
            };
            Self::sprite(gfx, &self.page_visual, &brush.cast()?, label)?;
        }
        self.render_dots(gfx)?;
        self.update_highlight(gfx, None)
    }

    fn render_dots(&mut self, gfx: &Gfx) -> Result<()> {
        self.dots_visual.Children()?.RemoveAll()?;
        let pages = self.grid.pages(self.shown.len());
        if pages < 2 {
            return Ok(());
        }
        let size = self.px(7.0);
        let (on, off) = (
            gfx.dot(size, with_alpha(self.theme.text, 230))?,
            gfx.dot(size, with_alpha(self.theme.text, 80))?,
        );
        for page in 0..pages {
            let area = self.grid.dot(page, pages);
            let dot = Rect {
                x: area.x + (area.width - size) / 2.0,
                y: area.y + (area.height - size) / 2.0,
                width: size,
                height: size,
            };
            let brush = if page == self.page { &on } else { &off };
            Self::sprite(gfx, &self.dots_visual, &brush.cast()?, dot)?;
        }
        Ok(())
    }

    /// Marks the hovered app, or else the keyboard selection.
    fn update_highlight(&mut self, gfx: &Gfx, hovered: Option<usize>) -> Result<()> {
        let start = self.page * self.grid.per_page();
        let selected = self
            .selected
            .and_then(|s| s.checked_sub(start))
            .filter(|&i| i < self.grid.per_page());
        let Some(index) = hovered.or(selected) else {
            return self.highlight.SetIsVisible(false);
        };
        let pad = self.px(8.0);
        let target = self.grid.target(index);
        let (width, height) = (target.width + 2.0 * pad, target.height + 2.0 * pad);
        if self.highlight.Size()?.X != width {
            self.highlight.SetBrush(&gfx.round_rect(
                width,
                height,
                self.px(16.0),
                with_alpha(self.theme.text, 30),
            )?)?;
            self.highlight.SetSize(Vector2 {
                X: width,
                Y: height,
            })?;
        }
        self.highlight.SetOffset(Vector3 {
            X: target.x - pad,
            Y: target.y - pad,
            Z: 0.0,
        })?;
        self.highlight.SetIsVisible(true)
    }

    fn turn_to(&mut self, gfx: &Gfx, page: usize) -> Result<()> {
        let page = page.min(self.grid.pages(self.shown.len()) - 1);
        if page == self.page {
            return Ok(());
        }
        let direction = if page > self.page { 1.0 } else { -1.0 };
        self.page = page;
        log::info!("launchpad page {}", page + 1);
        self.render_page(gfx)?;
        anim::slide_in(
            &gfx.compositor,
            &self.page_visual.cast()?,
            direction * self.size.0 * 0.12,
            TRANSITION,
        )
    }

    // ----- input -----

    fn app_at(&self, x: f32, y: f32) -> Option<(usize, &App)> {
        let start = self.page * self.grid.per_page();
        let count = self.shown.len().saturating_sub(start);
        let index = self.grid.hit(x, y, count)?;
        Some((index, &self.apps[self.shown[start + index]]))
    }

    /// The private window of the browser this app is, with the program that starts it; none
    /// for other programs and for a browser's web apps.
    fn private_window(app: &App) -> Option<(String, jump::Task)> {
        let exe = apps::program_behind(&app.target())?;
        let args = apps::program_arguments(&app.target()).unwrap_or_default();
        if jump::is_web_app_launch(&args) {
            return None;
        }
        let program = apps::file_stem(&exe).to_lowercase();
        jump::private_window(&program).map(|task| (exe, task))
    }

    fn launch(&mut self, app: &App, elevated: bool) {
        self.close(false);
        apps::launch(self.owner, &app.target(), "", elevated);
    }

    fn set_query(&mut self, gfx: &Gfx) -> Result<()> {
        self.page = 0;
        self.filter();
        self.render_search(gfx)?;
        self.render_page(gfx)
    }

    fn key(&mut self, gfx: &Gfx, key: VIRTUAL_KEY) -> Result<()> {
        let direction = match key {
            VK_LEFT => Some(Direction::Left),
            VK_RIGHT => Some(Direction::Right),
            VK_UP => Some(Direction::Up),
            VK_DOWN => Some(Direction::Down),
            _ => None,
        };
        if let Some(direction) = direction {
            if self.shown.is_empty() {
                return Ok(());
            }
            let next = match self.selected {
                Some(selected) => {
                    grid::step(selected, direction, self.grid.columns, self.shown.len())
                }
                None => self.page * self.grid.per_page(),
            };
            self.selected = Some(next);
            self.turn_to(gfx, next / self.grid.per_page())?;
            return self.update_highlight(gfx, None);
        }
        match key {
            VK_ESCAPE if !self.query.is_empty() => {
                self.query.clear();
                self.set_query(gfx)?;
            }
            VK_ESCAPE => self.close(true),
            VK_BACK => {
                if self.query.pop().is_some() {
                    self.set_query(gfx)?;
                }
            }
            VK_RETURN => {
                let chosen = self.selected.and_then(|s| self.shown.get(s));
                if let Some(app) = chosen.map(|&i| self.apps[i].clone()) {
                    self.launch(&app, false);
                }
            }
            VK_NEXT => self.turn_to(gfx, self.page + 1)?,
            VK_PRIOR => self.turn_to(gfx, self.page.saturating_sub(1))?,
            _ => {}
        }
        Ok(())
    }

    pub fn handle(&mut self, gfx: &Gfx, event: LaunchpadEvent) -> Result<Option<Request>> {
        if !self.open {
            return Ok(None);
        }
        match event {
            LaunchpadEvent::Move(x, y) => {
                let hovered = self.app_at(x, y).map(|(index, _)| index);
                self.update_highlight(gfx, hovered)?;
            }
            LaunchpadEvent::Click(x, y) => {
                let pages = self.grid.pages(self.shown.len());
                if let Some(app) = self.app_at(x, y).map(|(_, app)| app.clone()) {
                    self.launch(&app, false);
                } else if let Some(page) =
                    (0..pages).find(|&p| pages > 1 && self.grid.dot(p, pages).contains(x, y))
                {
                    self.turn_to(gfx, page)?;
                } else if !self.grid.search.contains(x, y) {
                    // A click on empty space dismisses, as on macOS.
                    self.close(true);
                }
            }
            LaunchpadEvent::Menu(x, y) => {
                let Some(app) = self.app_at(x, y).map(|(_, app)| app.clone()) else {
                    return Ok(None);
                };
                let mut menu = Menu::new();
                menu.header(app.name.clone());
                menu.item("Open", MenuAction::Open);
                menu.item("Run as Administrator", MenuAction::Elevated);
                // What the Start menu offers for the app: where it is, a new window, uninstall.
                let native = appmenu::entries(&app.id);
                self.menu_private = Self::private_window(&app);
                if !native.is_empty() || self.menu_private.is_some() {
                    menu.separator();
                }
                if let Some((_, task)) = &self.menu_private {
                    menu.item(task.label, MenuAction::Private);
                }
                for (index, entry) in native.iter().enumerate() {
                    menu.item(entry.label.clone(), MenuAction::Verb(index));
                }
                self.menu_verbs = native.into_iter().map(|entry| entry.verb).collect();
                menu.separator();
                menu.item("Keep in Dock", MenuAction::Pin);
                menu.separator();
                menu.item("Change Icon…", MenuAction::ChangeIcon);
                if self.custom_icons.has(&Self::icon_keys(&app)) {
                    menu.item("Reset Icon", MenuAction::ResetIcon);
                }
                self.menu_target = Some(app);
                let anchor = Anchor {
                    x: x as i32,
                    y: y as i32,
                    above: y > self.size.1 / 2.0,
                };
                return Ok(Some(Request::Menu(menu, anchor)));
            }
            LaunchpadEvent::Char(code) => {
                // Control characters arrive as key presses instead.
                if let Some(c) = char::from_u32(code).filter(|c| !c.is_control())
                    && self.query.chars().count() < MAX_QUERY
                    && !(c == ' ' && self.query.is_empty())
                {
                    self.query.push(c);
                    self.set_query(gfx)?;
                }
            }
            LaunchpadEvent::Key(key) => self.key(gfx, VIRTUAL_KEY(key))?,
            LaunchpadEvent::Wheel(axis, delta) => {
                let now = self.started.elapsed().as_millis() as u64;
                match self.swipe.feed(axis, delta, now) {
                    Some(1) => self.turn_to(gfx, self.page + 1)?,
                    Some(_) => self.turn_to(gfx, self.page.saturating_sub(1))?,
                    None => {}
                }
            }
            LaunchpadEvent::Deactivated => {
                // Our own context menu taking the focus does not count, nor does a
                // notice from before we were reopened.
                if self.menu_target.is_none() && !self.picking && !self.has_focus() {
                    self.close(false);
                }
            }
        }
        Ok(None)
    }

    /// A file window of ours is (`true`) or no longer is (`false`) up over Launchpad.
    pub fn set_picking(&mut self, picking: bool) {
        self.picking = picking;
        // The focus may have gone elsewhere meanwhile, and nothing told us while it was held.
        if !picking && self.open && !self.has_focus() {
            self.close(false);
        }
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu_target.is_some()
    }

    pub fn menu_closed(&mut self, choice: Option<MenuAction>) -> Option<Request> {
        let app = self.menu_target.take()?;
        let request = match choice {
            Some(MenuAction::Open) => {
                self.launch(&app, false);
                None
            }
            Some(MenuAction::Elevated) => {
                self.launch(&app, true);
                None
            }
            Some(MenuAction::Verb(index)) => {
                // Closed first: what Windows asks (to confirm an uninstall) must not lie under it.
                self.close(false);
                if let Some(verb) = self.menu_verbs.get(index) {
                    appmenu::invoke(self.owner, &app.id, verb);
                }
                None
            }
            Some(MenuAction::Private) => {
                self.close(false);
                if let Some((exe, task)) = self.menu_private.take() {
                    apps::launch(self.owner, &exe, task.args, false);
                }
                None
            }
            Some(MenuAction::Pin) => Some(Request::Pin(app)),
            Some(MenuAction::ChangeIcon) => Some(Request::ChangeIcon(Self::icon_keys(&app))),
            Some(MenuAction::ResetIcon) => Some(Request::ResetIcon(Self::icon_keys(&app))),
            None => None,
        };
        // Closed by a click somewhere else: that dismisses Launchpad too.
        if self.open && !self.has_focus() {
            self.close(false);
        }
        request
    }
}
