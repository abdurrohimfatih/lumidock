//! The menu bar along the top of the primary screen.
//!
//! Left: the system menu, the active program and its menus. Right: tray icons, status
//! and the clock. It never takes the focus, so shortcuts reach the active program.

mod layout;
pub mod menus;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use common::config;
use shell::appbar::{Edge, Strip};
use shell::apps::{self, APPS_FOLDER};
use shell::desktop;
use shell::keys;
use shell::monitors::{self, Monitor};
use shell::recycle;
use shell::session;
use shell::spaces::{self, Spaces};
use shell::tasks::{self, WindowInfo};
use shell::tray::{self, Button, IconKey, TrayHost, TrayIcon};
use system::audio::Speaker;
use system::media::{self, Media};
use system::network::{self, Network};
use system::power::{self, Battery};
use system::{Notify, bluetooth, time};
use ui::gfx::{Align, Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::panel::pages::Page;
use crate::popup::{Anchor, Menu};
use crate::scroll::Fine;
use menus::Profiles;

pub const TIMER_CLOCK: usize = 20;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// One notch of the wheel changes the volume by this fraction.
const WHEEL_STEP: f32 = 0.02;

mod glyph {
    pub const SEARCH: &str = "\u{E721}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CONTROLS: &str = "\u{E9E9}";
    pub const BLUETOOTH: &str = "\u{E702}";
    pub const WIFI: [&str; 4] = ["\u{E871}", "\u{E872}", "\u{E873}", "\u{E701}"];
    pub const WIRED: &str = "\u{E839}";
    pub const OFFLINE: &str = "\u{E774}";
    pub const MUTE: &str = "\u{E74F}";
    pub const NOTE: &str = "\u{E8D6}";
    pub const PAUSED: &str = "\u{E769}";
    pub const VOLUME: [&str; 4] = ["\u{E992}", "\u{E993}", "\u{E994}", "\u{E995}"];

    /// Segoe Fluent Icons has eleven battery levels, with and without a plug.
    pub fn battery(percent: u8, charging: bool) -> char {
        let tenth = u32::from(percent.min(100) + 5) / 10;
        let code = match (charging, tenth) {
            (false, 10) => 0xE83F,
            (false, t) => 0xE850 + t,
            (true, 10) => 0xEA93,
            (true, 9) => 0xE83E,
            (true, t) => 0xE85A + t,
        };
        char::from_u32(code).unwrap_or('?')
    }

    pub fn volume(level: f32, muted: bool) -> &'static str {
        if muted {
            MUTE
        } else if level <= 0.0 {
            VOLUME[0]
        } else if level < 0.34 {
            VOLUME[1]
        } else if level < 0.67 {
            VOLUME[2]
        } else {
            VOLUME[3]
        }
    }

    pub fn wifi(bars: u8) -> &'static str {
        match bars {
            0 | 1 => WIFI[0],
            2 => WIFI[1],
            3 => WIFI[2],
            _ => WIFI[3],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BarEvent {
    Move(f32, f32),
    Leave,
    Press(f32, f32, Button),
    Wheel(f32, f32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Id {
    Logo,
    App,
    Title(usize),
    Clock,
    Controls,
    Search,
    Network,
    Volume,
    Battery,
    Bluetooth,
    Media,
    Language,
    /// The virtual desktop that is showing.
    Space,
    Tray(IconKey),
    /// The arrow that opens the tray icons kept out of the bar.
    TrayMore,
}

/// Where a tray icon goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Nowhere,
    Bar,
    Overflow,
}

impl Id {
    fn has_menu(&self) -> bool {
        matches!(self, Id::Logo | Id::App | Id::Title(_) | Id::Space)
    }
}

/// What a segment shows; equal content looks the same, so its picture is reused.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Content {
    Logo,
    Text(String, bool),
    /// An icon-font glyph with optional text before it.
    Glyph(String, String),
    Tray(IconKey, u32),
}

/// Segments of one end of the bar, in placing order.
type Side = Vec<(Id, Content)>;

struct Segment {
    id: Id,
    content: Content,
    width: f32,
    /// Left edge; `None` when it does not fit.
    x: Option<f32>,
    visual: SpriteVisual,
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Session(session::Action),
    Open(&'static str),
    EditConfig,
    Launchpad,
    Quit,
    NewInstance,
    /// Go to the virtual desktop at this index.
    Space(usize),
    NewSpace,
    CloseSpace,
    NewDesktopItem(desktop::Item),
    ToggleDesktopIcons,
    EmptyTrash,
    Minimize,
    Maximize,
    Close,
    CloseAll,
    /// Index into the shortcuts of the open menu.
    Keys(usize),
}

/// A menu the bar wants shown.
pub struct MenuRequest {
    pub menu: Menu<Action>,
    pub anchor: Anchor,
}

/// What a click on the bar asks the application to show.
pub enum Request {
    Menu(MenuRequest),
    /// A page of the control center, with the screen position of its top right corner.
    Panel(Page, (i32, i32)),
    /// The icons behind the arrow, with the screen position of the arrow's bottom right.
    Overflow(Vec<TrayIcon>, (i32, i32)),
}

/// The menus of the desktop, next to its name.
const DESKTOP_TITLES: [&str; 3] = ["File", "View", "Go"];

struct ActiveApp {
    window: isize,
    exe: String,
    aumid: Option<String>,
    name: String,
}

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Bar(hwnd.0 as isize, event));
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
            send(BarEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(BarEvent::Leave),
        WM_LBUTTONUP => send(BarEvent::Press(x, y, Button::Left)),
        WM_RBUTTONUP => send(BarEvent::Press(x, y, Button::Right)),
        WM_MBUTTONUP => send(BarEvent::Press(x, y, Button::Middle)),
        WM_MOUSEWHEEL => {
            // Unlike the other messages, the position is in screen coordinates.
            let mut at = POINT {
                x: x as i32,
                y: y as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut at);
            }
            let delta = i32::from((wp.0 >> 16) as u16 as i16);
            send(BarEvent::Wheel(at.x as f32, at.y as f32, delta));
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn app_name(window: &WindowInfo) -> String {
    window
        .aumid
        .as_ref()
        .and_then(|id| apps::item_name(&format!("{APPS_FOLDER}{id}")))
        .or_else(|| apps::file_description(&window.exe))
        .unwrap_or_else(|| {
            if window.exe.is_empty() {
                window.title.clone()
            } else {
                apps::file_stem(&window.exe)
            }
        })
}

/// The three-letter code of the active keyboard layout, if there is more than one.
fn language_of(window: isize) -> Option<String> {
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        let thread = GetWindowThreadProcessId(tasks::handle(window), None);
        let layout = GetKeyboardLayout(thread);
        let language = (layout.0 as usize & 0xFFFF) as u32;
        let mut buffer = [0u16; 16];
        let length = windows::Win32::Globalization::GetLocaleInfoW(
            language,
            windows::Win32::Globalization::LOCALE_SABBREVLANGNAME,
            Some(&mut buffer),
        );
        (length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }
}

pub struct MenuBar {
    // Declared before the window: the reservation must be released first.
    strip: Option<Strip>,
    window: GlassWindow,
    highlight: SpriteVisual,
    row: ContainerVisual,
    tooltip: SpriteVisual,
    settings: config::MenuBar,
    theme: Theme,
    screen: RECT,
    scale: f32,
    height: f32,
    segments: Vec<Segment>,
    pictures: HashMap<Content, (CompositionSurfaceBrush, f32)>,
    profiles: Profiles,
    active: ActiveApp,
    /// The desktop is active: no program to name, so no menus either.
    desktop: bool,
    battery: Option<Battery>,
    network: Network,
    _network_watch: Option<network::Watch>,
    bluetooth_on: bool,
    /// What is playing, looked at in the background; `None` when the bar is not to show it.
    media_watch: Option<media::Watch>,
    media_notify: Notify,
    media: Option<Media>,
    speaker: Option<Speaker>,
    language: Option<String>,
    /// The virtual desktops, read again at each change of the active window and each minute.
    spaces: Option<Spaces>,
    tray_icons: Vec<TrayIcon>,
    /// Stops hosting when dropped.
    tray: Option<TrayHost>,
    hover: Option<Id>,
    /// The segment whose menu is open.
    open: Option<Id>,
    shortcuts: Vec<String>,
    last_tray_click: Option<(IconKey, Instant)>,
    wheel: Fine,
    logged_tray: String,
    fullscreen: bool,
    /// The monitor of a secondary bar; `None` for the main one, which is always on the primary
    /// monitor and alone has the tray, the status icons and the Control Center.
    secondary: Option<isize>,
    controller: HWND,
}

/// Messages the bar's sources post to the controller.
pub struct Messages {
    pub tray: u32,
    pub audio: u32,
    pub network: u32,
    pub bluetooth: u32,
    pub media: u32,
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

pub fn load_profiles() -> Profiles {
    let path = common::menus_file();
    let user = std::fs::read_to_string(&path).ok().and_then(|text| {
        Profiles::parse(&text)
            .inspect_err(|e| log::warn!("ignoring menus.toml: {e}"))
            .ok()
    });
    Profiles::with_user(user)
}

impl MenuBar {
    pub fn new(
        gfx: &Gfx,
        controller: HWND,
        messages: Messages,
        settings: config::MenuBar,
        theme: Theme,
        secondary: Option<Monitor>,
    ) -> Result<Self> {
        let window = GlassWindow::new(gfx, w!("Lumidock.MenuBar"), Some(bar_proc))?;
        window.set_edge_visible(false)?;
        let c = &gfx.compositor;
        let highlight = c.CreateSpriteVisual()?;
        let row = c.CreateContainerVisual()?;
        let tooltip = c.CreateSpriteVisual()?;
        highlight.SetIsVisible(false)?;
        tooltip.SetIsVisible(false)?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&row)?;
        layers.InsertAtTop(&tooltip)?;

        let notify = |message| Notify::new(controller, message);
        // Each source is optional: one that fails leaves its indicator out. A secondary bar has
        // none of them: they belong to the main bar, and there can be only one tray host.
        let main = secondary.is_none();
        let speaker = main
            .then(|| {
                Speaker::new(notify(messages.audio))
                    .inspect_err(|e| log::warn!("no volume indicator: {e}"))
                    .ok()
            })
            .flatten();
        let network_watch = main
            .then(|| {
                network::Watch::new(notify(messages.network))
                    .inspect_err(|e| log::warn!("network changes will show late: {e}"))
                    .ok()
            })
            .flatten();
        if main {
            bluetooth::query(notify(messages.bluetooth));
        }
        let media_notify = notify(messages.media);
        let first_spaces = (main && settings.spaces).then(spaces::read).flatten();
        let media_watch = (main && settings.now_playing)
            .then(|| start_watch(media_notify))
            .flatten();
        let tray = main
            .then(|| {
                TrayHost::start(controller, messages.tray)
                    .inspect_err(|e| log::error!("no tray icons: {e}"))
                    .ok()
            })
            .flatten();

        let mut bar = Self {
            strip: None,
            window,
            highlight,
            row,
            tooltip,
            settings,
            theme,
            screen: RECT::default(),
            scale: 1.0,
            height: 0.0,
            segments: Vec::new(),
            pictures: HashMap::new(),
            profiles: load_profiles(),
            active: ActiveApp {
                window: 0,
                exe: String::new(),
                aumid: None,
                name: "Desktop".into(),
            },
            desktop: false,
            battery: main.then(power::battery).flatten(),
            network: network::status(),
            _network_watch: network_watch,
            bluetooth_on: false,
            media_watch,
            media_notify,
            media: None,
            speaker,
            language: None,
            spaces: first_spaces,
            tray_icons: Vec::new(),
            tray,
            hover: None,
            open: None,
            shortcuts: Vec::new(),
            last_tray_click: None,
            wheel: Fine::default(),
            logged_tray: String::new(),
            fullscreen: false,
            secondary: secondary.map(|monitor| monitor.handle),
            controller,
        };
        bar.follow(tasks::foreground());
        bar.arrange_window(gfx)?;
        bar.window.set_visible(true);
        if main {
            bar.schedule_clock();
        }
        Ok(bar)
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn width(&self) -> f32 {
        (self.screen.right - self.screen.left) as f32
    }

    /// Room below the bar for tray tooltips; clicks pass through it.
    fn tooltip_room(&self) -> f32 {
        self.px(36.0)
    }

    /// The monitor this bar is on. The main bar follows the primary monitor, whichever it is.
    fn monitor(&self) -> Monitor {
        match self.secondary {
            // Unplugged: the primary one until whoever owns this bar removes it.
            Some(handle) => monitors::info(handle).unwrap_or_else(monitors::primary),
            None => monitors::primary(),
        }
    }

    /// The monitor the bar was made for, even if it has been unplugged since.
    pub fn monitor_handle(&self) -> isize {
        self.secondary.unwrap_or_else(|| monitors::primary().handle)
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd()
    }

    fn arrange_window(&mut self, gfx: &Gfx) -> Result<()> {
        let monitor = self.monitor();
        self.screen = monitor.rect;
        // The DPI of the monitor, not of the window: it may not have moved there yet.
        self.scale = monitor.scale();
        self.height = self.px(self.settings.height);
        self.window.set_window(RECT {
            bottom: self.screen.top + (self.height + self.tooltip_room()) as i32,
            ..self.screen
        })?;
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: self.width(),
                height: self.height,
            },
            0.0,
        )?;
        self.window.set_theme(&self.theme)?;
        self.strip = None;
        self.strip = Some(Strip::reserve(
            self.window.hwnd(),
            self.screen,
            Edge::Top,
            self.height as i32,
        ));
        self.set_region(None);

        self.pictures.clear();
        self.row.Children()?.RemoveAll()?;
        self.segments.clear();
        self.render(gfx)
    }

    fn set_region(&self, extra: Option<RECT>) {
        let bar = RECT {
            left: 0,
            top: 0,
            right: self.width() as i32,
            bottom: self.height as i32,
        };
        match extra {
            Some(extra) => self.window.set_regions(&[bar, extra]),
            None => self.window.set_regions(&[bar]),
        }
    }

    /// A new tint for the glass, as when the bar follows the window under it: the colour
    /// glides, and the text is drawn again only when it has to turn dark or light.
    pub fn retint(&mut self, gfx: &Gfx, theme: Theme) -> Result<()> {
        let recolor = theme.text != self.theme.text;
        self.theme = theme;
        self.window.fade_to(&theme)?;
        if recolor {
            self.pictures.clear();
            self.row.Children()?.RemoveAll()?;
            self.segments.clear();
            self.render(gfx)?;
        }
        Ok(())
    }

    pub fn configure(&mut self, gfx: &Gfx, settings: config::MenuBar, theme: Theme) -> Result<()> {
        self.settings = settings;
        self.theme = theme;
        self.profiles = load_profiles();
        // The song is looked for only while it is wanted, and only by the main bar.
        if self.settings.now_playing && self.secondary.is_none() {
            if self.media_watch.is_none() {
                self.media_watch = start_watch(self.media_notify);
            }
        } else {
            self.media_watch = None;
            self.media = None;
        }
        self.read_spaces();
        self.hide_tooltip()?;
        self.arrange_window(gfx)
    }

    pub fn display_changed(&mut self, gfx: &Gfx) -> Result<()> {
        self.arrange_window(gfx)
    }

    // ----- state -----

    /// Notes which program is active, or that the desktop is. Our own windows are ignored, so
    /// the name stays while a menu is open.
    fn follow(&mut self, window: isize) {
        if tasks::is_desktop(window) {
            if !self.desktop {
                log::info!("menu bar: desktop");
            }
            self.desktop = true;
            return;
        }
        let Some(program) = tasks::program_of(window) else {
            return;
        };
        if self.desktop {
            log::info!("menu bar: left the desktop");
        }
        self.desktop = false;
        self.language = language_of(window);
        if program.exe != self.active.exe || program.aumid != self.active.aumid {
            self.active.name = app_name(&program);
            self.active.exe = program.exe;
            self.active.aumid = program.aumid;
        }
        self.active.window = window;
    }

    pub fn foreground_changed(&mut self, gfx: &Gfx, window: isize) -> Result<()> {
        self.follow(window);
        // Changing desktop changes the window in front, which is how it is noticed.
        self.read_spaces();
        self.render(gfx)?;
        self.update_presence();
        Ok(())
    }

    /// Fullscreen video and games cover the bar.
    pub fn update_presence(&mut self) {
        if self.open.is_some() {
            return;
        }
        let active = tasks::foreground_state();
        // A fullscreen window covers its whole monitor, and only then hides this bar: one on
        // another monitor leaves it alone.
        let screen = self.screen;
        let fullscreen = active.fullscreen
            && active.rect.is_some_and(|r| {
                r.left <= screen.left
                    && r.top <= screen.top
                    && r.right >= screen.right
                    && r.bottom >= screen.bottom
            });
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            self.window.set_visible(!fullscreen);
        }
    }

    /// Only the main bar owns the clock timer; it ticks the others too.
    fn schedule_clock(&self) {
        unsafe {
            SetTimer(
                Some(self.controller),
                TIMER_CLOCK,
                time::until_next_minute(),
                None,
            );
        }
    }

    /// Once a minute: the time, and anything that changes without telling.
    pub fn tick(&mut self, gfx: &Gfx) -> Result<()> {
        if self.secondary.is_none() {
            self.schedule_clock();
            self.battery = power::battery();
            self.network = network::status();
            self.read_spaces();
        }
        self.render(gfx)
    }

    /// Looks at the virtual desktops again, if the bar shows them.
    fn read_spaces(&mut self) {
        self.spaces = (self.secondary.is_none() && self.settings.spaces)
            .then(spaces::read)
            .flatten();
    }

    pub fn power_changed(&mut self, gfx: &Gfx) -> Result<()> {
        self.battery = power::battery();
        self.render(gfx)
    }

    pub fn network_changed(&mut self, gfx: &Gfx) -> Result<()> {
        self.network = network::status();
        self.render(gfx)
    }

    /// What is playing changed (or the bar was asked to look, or not to).
    pub fn media_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let media = self.media_watch.as_ref().and_then(media::Watch::latest);
        // Whether, not what: titles may be private.
        if media.is_some() != self.media.is_some() {
            log::info!(
                "now playing: {}",
                if media.is_some() { "shown" } else { "hidden" }
            );
        }
        self.media = media;
        self.render(gfx)
    }

    pub fn bluetooth_changed(&mut self, gfx: &Gfx, state: usize) -> Result<()> {
        self.bluetooth_on = state == bluetooth::ON;
        self.render(gfx)
    }

    pub fn audio_changed(&mut self, gfx: &Gfx, what: usize) -> Result<()> {
        if what == system::audio::DEVICE_CHANGED
            && let Some(speaker) = &mut self.speaker
        {
            speaker.follow_default();
        }
        self.render(gfx)
    }

    pub fn tray_changed(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(tray) = &self.tray {
            self.tray_icons = tray.icons();
        }
        self.render(gfx)?;
        // Logged when icons come or go, not when one merely changes its picture.
        let shown = self.tray_positions();
        if shown != self.logged_tray {
            log::info!("tray: {shown}");
            self.logged_tray = shown;
        }
        Ok(())
    }

    // ----- drawing -----

    /// Everything the bar should show now: the left side left to right, the right side
    /// from the right edge inwards.
    fn wanted(&self) -> (Side, Side) {
        let text = |t: &str, bold| Content::Text(t.to_string(), bold);
        let glyph = |g: &str| Content::Glyph(g.to_string(), String::new());

        let name = if self.desktop {
            "Desktop"
        } else {
            &self.active.name
        };
        let mut left = vec![(Id::Logo, Content::Logo), (Id::App, text(name, true))];
        let titles: Vec<&str> = if self.desktop {
            DESKTOP_TITLES.to_vec()
        } else {
            self.profiles
                .for_program(&self.active.exe)
                .iter()
                .map(|menu| menu.title.as_str())
                .collect()
        };
        left.extend(
            titles
                .into_iter()
                .enumerate()
                .map(|(i, title)| (Id::Title(i), text(title, false))),
        );

        let mut right = Vec::new();
        let clock = time::now(&self.settings.date_format, &self.settings.time_format);
        if !clock.is_empty() {
            right.push((Id::Clock, text(&clock, false)));
        }
        // A secondary bar has the clock only; the rest is on the main bar.
        if self.secondary.is_some() {
            return (left, right);
        }
        right.push((Id::Controls, glyph(glyph::CONTROLS)));
        if self.settings.show_search {
            right.push((Id::Search, glyph(glyph::SEARCH)));
        }
        right.push((
            Id::Network,
            glyph(match self.network {
                Network::Offline => glyph::OFFLINE,
                Network::Wired => glyph::WIRED,
                Network::Wifi(bars) => glyph::wifi(bars),
            }),
        ));
        if let Some(volume) = self.speaker.as_ref().and_then(Speaker::volume) {
            right.push((Id::Volume, glyph(glyph::volume(volume.level, volume.muted))));
        }
        if let Some(battery) = self.battery {
            let percent = if self.settings.battery_percent {
                format!("{}%", battery.percent)
            } else {
                String::new()
            };
            let icon = glyph::battery(battery.percent, battery.plugged_in);
            right.push((Id::Battery, Content::Glyph(icon.to_string(), percent)));
        }
        if self.bluetooth_on {
            right.push((Id::Bluetooth, glyph(glyph::BLUETOOTH)));
        }
        if let Some(media) = &self.media {
            let glyph = if media.playing {
                glyph::NOTE
            } else {
                glyph::PAUSED
            };
            right.push((
                Id::Media,
                Content::Glyph(glyph.to_string(), now_playing_label(media)),
            ));
        }
        if let Some(language) = &self.language {
            right.push((Id::Language, text(language, false)));
        }
        if let Some(spaces) = &self.spaces {
            let name = spaces.names.get(spaces.current).map_or("", String::as_str);
            right.push((Id::Space, text(&shorten_name(name), false)));
        }
        // Newest tray icons appear furthest left, as on the taskbar.
        right.extend(
            self.tray_icons
                .iter()
                .filter(|icon| self.placement(icon) == Placement::Bar)
                .map(|icon| (Id::Tray(icon.key), Content::Tray(icon.key, icon.revision))),
        );
        // The arrow sits furthest left of all, in front of what it holds.
        if !self.overflow_icons().is_empty() {
            right.push((Id::TrayMore, glyph(glyph::CHEVRON_DOWN)));
        }
        (left, right)
    }

    fn placement(&self, icon: &TrayIcon) -> Placement {
        if icon.hidden || icon.image.is_none() || tray::is_system_status(icon.key) {
            return Placement::Nowhere;
        }
        // Asking for the program is not free; most setups never name one.
        let named = !self.settings.hidden_tray.is_empty() || !self.settings.pinned_tray.is_empty();
        let name = if named {
            program_name(icon)
        } else {
            String::new()
        };
        let listed = |names: &[String]| names.iter().any(|n| n.eq_ignore_ascii_case(&name));
        if listed(&self.settings.hidden_tray) {
            Placement::Nowhere
        } else if !self.settings.tray_overflow || listed(&self.settings.pinned_tray) {
            Placement::Bar
        } else {
            Placement::Overflow
        }
    }

    /// The tray icons kept behind the arrow, newest first like on the bar.
    fn overflow_icons(&self) -> Vec<TrayIcon> {
        self.tray_icons
            .iter()
            .filter(|icon| self.placement(icon) == Placement::Overflow)
            .cloned()
            .collect()
    }

    /// Which programs' icons are shown and where (screen x of each centre). Program
    /// names only: tooltips can hold private text.
    fn tray_positions(&self) -> String {
        self.segments
            .iter()
            .filter_map(|s| {
                let (Id::Tray(key), Some(x)) = (&s.id, s.x) else {
                    return None;
                };
                let icon = self.tray_icons.iter().find(|i| i.key == *key)?;
                let centre = self.screen.left + (x + s.width / 2.0) as i32;
                Some(format!("{}@{centre}", program_name(icon)))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn font(&self, face: Face, logical: f32, bold: bool) -> Font {
        Font {
            face,
            px: logical * self.scale,
            bold,
        }
    }

    /// The picture of a segment and the width it occupies, including padding.
    fn picture(&mut self, gfx: &Gfx, content: &Content) -> Result<(CompositionSurfaceBrush, f32)> {
        if let Some(found) = self.pictures.get(content) {
            return Ok(found.clone());
        }
        let color = self.theme.text;
        let (height, pad) = (self.height, self.px(9.0));
        let made = match content {
            Content::Logo => {
                let side = self.px(13.0);
                (gfx.logo(side, color)?, side)
            }
            Content::Text(text, bold) => {
                let font = self.font(Face::Text, 13.0, *bold);
                let width = gfx.text_width(text, font)?.ceil().min(self.px(260.0)) + 1.0;
                let brush = gfx.text(text, font, color, width, height, Align::Left)?;
                (brush, width)
            }
            Content::Glyph(glyph, extra) => {
                let icon = self.font(Face::Icons, 15.0, false);
                let side = gfx.text_width(glyph, icon)?.ceil() + 1.0;
                if extra.is_empty() {
                    (
                        gfx.text(glyph, icon, color, side, height, Align::Left)?,
                        side,
                    )
                } else {
                    // Percentage before the battery, drawn as one segment.
                    let font = self.font(Face::Text, 12.0, false);
                    let text = gfx.text_width(extra, font)?.ceil() + 1.0;
                    let width = text + self.px(5.0) + side;
                    let brush =
                        gfx.labelled_icon(extra, font, glyph, icon, color, width, height)?;
                    (brush, width)
                }
            }
            Content::Tray(key, _) => {
                let side = self.px(16.0);
                let image = self
                    .tray_icons
                    .iter()
                    .find(|i| i.key == *key)
                    .and_then(|i| i.image.as_ref());
                let brush = match image {
                    Some(image) => gfx.image(
                        Pixels {
                            width: image.width,
                            height: image.height,
                            bgra: &image.pixels,
                        },
                        side,
                    )?,
                    None => gfx.round_rect(side, side, side / 4.0, with_alpha(color, 60))?,
                };
                (brush, side)
            }
        };
        let padded = (made.0, made.1 + 2.0 * pad);
        self.pictures.insert(content.clone(), padded.clone());
        Ok(padded)
    }

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        let (left, right) = self.wanted();
        let unchanged = left.len() + right.len() == self.segments.len()
            && left
                .iter()
                .chain(&right)
                .zip(&self.segments)
                .all(|((id, content), s)| s.id == *id && s.content == *content);
        if unchanged {
            return Ok(());
        }

        let children = self.row.Children()?;
        children.RemoveAll()?;
        let left_count = left.len();
        let mut segments = Vec::new();
        for (id, content) in left.into_iter().chain(right) {
            let (brush, width) = self.picture(gfx, &content)?;
            let pad = self.px(9.0);
            let visual = gfx.compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            let inner = width - 2.0 * pad;
            // Text fills the bar's height; icons are square and centred.
            let height = match &content {
                Content::Logo | Content::Tray(..) => inner,
                _ => self.height,
            };
            visual.SetSize(Vector2 {
                X: inner,
                Y: height,
            })?;
            segments.push(Segment {
                id,
                content,
                width,
                x: None,
                visual,
            });
        }

        let widths = |part: &[Segment]| part.iter().map(|s| s.width).collect::<Vec<_>>();
        let (lefts, rights) = layout::place(
            self.width(),
            self.px(6.0),
            &widths(&segments[..left_count]),
            &widths(&segments[left_count..]),
        );
        let pad = self.px(9.0);
        for (segment, x) in segments.iter_mut().zip(lefts.into_iter().chain(rights)) {
            segment.x = x;
            let Some(x) = x else { continue };
            let size = segment.visual.Size()?;
            segment.visual.SetOffset(Vector3 {
                X: (x + pad).round(),
                Y: ((self.height - size.Y) / 2.0).round(),
                Z: 0.0,
            })?;
            children.InsertAtTop(&segment.visual)?;
        }
        self.segments = segments;

        // Pictures nobody shows any more (old clock values, animated tray icons).
        let used: HashSet<&Content> = self.segments.iter().map(|s| &s.content).collect();
        self.pictures.retain(|content, _| used.contains(content));

        self.update_highlight()
    }

    fn segment(&self, id: &Id) -> Option<&Segment> {
        self.segments.iter().find(|s| s.id == *id && s.x.is_some())
    }

    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        if y < 0.0 || y >= self.height {
            return None;
        }
        self.segments
            .iter()
            .find(|s| s.x.is_some_and(|left| x >= left && x < left + s.width))
            // "Desktop" is only a label.
            .filter(|s| !(self.desktop && s.id == Id::App))
            .map(|s| s.id.clone())
    }

    fn update_highlight(&mut self) -> Result<()> {
        let shown = self.open.as_ref().or(self.hover.as_ref());
        let Some((x, width)) = shown
            .and_then(|id| self.segment(id))
            .and_then(|s| s.x.map(|x| (x, s.width)))
        else {
            return self.highlight.SetIsVisible(false);
        };
        let inset = self.px(3.0);
        let (width, height) = (width, self.height - 2.0 * inset);
        let alpha = if self.open.is_some() { 55 } else { 30 };
        let brush = self.highlight_brush(width, height, alpha)?;
        self.highlight.SetBrush(&brush)?;
        self.highlight.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.highlight.SetOffset(Vector3 {
            X: x,
            Y: inset,
            Z: 0.0,
        })?;
        self.highlight.SetIsVisible(true)
    }

    /// A flat colour clipped round: no surface to render per width.
    fn highlight_brush(
        &self,
        width: f32,
        height: f32,
        alpha: u8,
    ) -> Result<windows::UI::Composition::CompositionColorBrush> {
        let compositor = self.highlight.Compositor()?;
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        geometry.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        let radius = self.px(6.0);
        geometry.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        })?;
        self.highlight
            .SetClip(&compositor.CreateGeometricClipWithGeometry(&geometry)?)?;
        compositor.CreateColorBrushWithColor(with_alpha(self.theme.text, alpha))
    }

    fn hide_tooltip(&mut self) -> Result<()> {
        self.tooltip.SetIsVisible(false)?;
        self.set_region(None);
        Ok(())
    }

    /// The tray icon's own tooltip text, under the icon.
    fn show_tooltip(&mut self, gfx: &Gfx, id: &Id) -> Result<()> {
        let tip = match id {
            Id::Tray(key) => self
                .tray_icons
                .iter()
                .find(|i| i.key == *key)
                .map(|i| i.tip.lines().next().unwrap_or_default().trim().to_string())
                .unwrap_or_default(),
            // The whole of it, which the bar cuts short.
            Id::Media => self.media.as_ref().map(full_title).unwrap_or_default(),
            _ => return self.hide_tooltip(),
        };
        let Some((x, width)) = self.segment(id).and_then(|s| s.x.map(|x| (x, s.width))) else {
            return Ok(());
        };
        if tip.is_empty() {
            return self.hide_tooltip();
        }
        let tip: String = tip.chars().take(80).collect();
        let font = self.font(Face::Text, 12.0, false);
        let wide = (gfx.text_width(&tip, font)? + self.px(20.0)).ceil();
        let high = self.px(26.0);
        let left = (x + width / 2.0 - wide / 2.0)
            .clamp(0.0, (self.width() - wide).max(0.0))
            .round();
        let top = self.height + self.px(5.0);
        self.tooltip
            .SetBrush(&gfx.pill(&tip, font, &self.theme, wide, high)?)?;
        self.tooltip.SetSize(Vector2 { X: wide, Y: high })?;
        self.tooltip.SetOffset(Vector3 {
            X: left,
            Y: top,
            Z: 0.0,
        })?;
        self.tooltip.SetIsVisible(true)?;
        self.set_region(Some(RECT {
            left: left as i32,
            top: top as i32,
            right: (left + wide) as i32,
            bottom: (top + high) as i32,
        }));
        Ok(())
    }

    // ----- input -----

    /// Returns a menu to show, if the event asks for one.
    pub fn handle(&mut self, gfx: &Gfx, event: BarEvent) -> Result<Option<Request>> {
        match event {
            BarEvent::Move(x, y) => {
                let hit = self.hit(x, y);
                if hit == self.hover {
                    return Ok(None);
                }
                self.hover = hit.clone();
                match &hit {
                    // With a menu open, sliding along the titles switches menus.
                    Some(id) if self.open.as_ref().is_some_and(Id::has_menu) && id.has_menu() => {
                        if self.open.as_ref() != Some(id) {
                            return self.menu_for(id.clone());
                        }
                    }
                    Some(id) => self.show_tooltip(gfx, id)?,
                    None => self.hide_tooltip()?,
                }
                self.update_highlight()?;
            }
            BarEvent::Leave => {
                self.hover = None;
                self.hide_tooltip()?;
                self.update_highlight()?;
            }
            BarEvent::Wheel(x, y, delta) => {
                if self.hit(x, y) == Some(Id::Volume)
                    && let Some(notches) = self.wheel.take(delta)
                    && let Some(speaker) = &self.speaker
                {
                    speaker.adjust(notches * WHEEL_STEP);
                }
            }
            BarEvent::Press(x, y, button) => {
                // The corner is the screen's last pixels, so it is easy to hit; the bar's
                // right padding keeps it clear of every segment.
                if button == Button::Left
                    && self.settings.close_corner
                    && y >= 0.0
                    && y < self.height
                    && x >= self.width() - self.px(6.0)
                    && tasks::close_foreground_if_maximized()
                {
                    return Ok(None);
                }
                if let Some(id) = self.hit(x, y) {
                    return self.press(id, button);
                }
            }
        }
        Ok(None)
    }

    fn press(&mut self, id: Id, button: Button) -> Result<Option<Request>> {
        if id.has_menu() {
            if button == Button::Left {
                return self.menu_for(id);
            }
            return Ok(None);
        }
        if let Id::Tray(key) = id {
            self.tray_click(key, button);
            return Ok(None);
        }
        if id == Id::TrayMore {
            return if button == Button::Left {
                self.overflow_for(id)
            } else {
                Ok(None)
            };
        }
        let page = match (&id, button) {
            (Id::Controls, Button::Left) => Some(Page::Overview),
            (Id::Network, Button::Left) => Some(Page::Wifi),
            (Id::Volume, Button::Left) => Some(Page::Sound),
            (Id::Battery, Button::Left) => Some(Page::Battery),
            (Id::Bluetooth, Button::Left) => Some(Page::Bluetooth),
            (Id::Media, Button::Left) => Some(Page::Media),
            _ => None,
        };
        if let Some(page) = page {
            return self.panel_for(id, page);
        }
        match (id, button) {
            (Id::Volume, Button::Right | Button::Middle) => {
                if let Some(speaker) = &self.speaker {
                    speaker.toggle_mute();
                }
            }
            // Windows keeps its notifications to itself, so show its own panel.
            (Id::Clock, Button::Left) => keys::send("win+n"),
            (Id::Search, Button::Left) => keys::send("win+s"),
            (Id::Language, Button::Left) => keys::send("win+space"),
            _ => {}
        }
        Ok(None)
    }

    /// Passes a click on to the program that owns the icon; also for icons not on the bar.
    pub fn tray_click(&mut self, key: IconKey, button: Button) {
        let Some(icon) = self.tray_icons.iter().find(|i| i.key == key) else {
            return;
        };
        let mut button = button;
        if button == Button::Left {
            // Detected here: a second click in time is the program's double click.
            let limit = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
            let double = self
                .last_tray_click
                .is_some_and(|(last, at)| last == key && at.elapsed() <= limit);
            if double {
                button = Button::Double;
                self.last_tray_click = None;
            } else {
                self.last_tray_click = Some((key, Instant::now()));
            }
        }
        let mut at = POINT::default();
        unsafe {
            if GetCursorPos(&mut at).is_err() {
                return;
            }
        }
        tray::click(icon, button, at.x, at.y);
    }

    // ----- menus -----

    fn system_menu() -> Menu<Action> {
        use session::Action as Session;
        let mut menu = Menu::new();
        menu.item("About This PC", Action::Open("ms-settings:about"));
        menu.separator();
        menu.item("System Settings…", Action::Open("ms-settings:"));
        menu.item("Microsoft Store…", Action::Open("ms-windows-store:"));
        menu.item("Task Manager", Action::Open("taskmgr.exe"));
        menu.item("Launchpad", Action::Launchpad);
        menu.separator();
        menu.item("Sleep", Action::Session(Session::Sleep));
        menu.item("Restart…", Action::Session(Session::Restart));
        menu.item("Shut Down…", Action::Session(Session::ShutDown));
        menu.separator();
        menu.item_with(
            "Lock Screen",
            "Win+L",
            true,
            Some(Action::Session(Session::Lock)),
        );
        menu.item("Sign Out…", Action::Session(Session::SignOut));
        menu.separator();
        menu.item("lumidock Settings…", Action::EditConfig);
        menu.item_with(
            "Quit lumidock",
            "Ctrl+Alt+Shift+Q",
            true,
            Some(Action::Quit),
        );
        menu
    }

    fn app_menu(&self) -> Menu<Action> {
        let mut menu = Menu::new();
        let known = self.active.window != 0;
        menu.header(self.active.name.clone());
        menu.item_with(
            "New Window",
            "",
            !self.active.exe.is_empty(),
            Some(Action::NewInstance),
        );
        menu.separator();
        menu.item_with("Minimize", "", known, Some(Action::Minimize));
        menu.item_with("Close Window", "Alt+F4", known, Some(Action::Close));
        menu.item_with(
            format!("Quit {}", self.active.name),
            "",
            known,
            Some(Action::CloseAll),
        );
        menu
    }

    /// The menus of the desktop, which need no program: they act on the desktop folder and
    /// open the usual places.
    fn desktop_menu(index: usize) -> Option<Menu<Action>> {
        let mut menu = Menu::new();
        match *DESKTOP_TITLES.get(index)? {
            "File" => {
                menu.item("New Folder", Action::NewDesktopItem(desktop::Item::Folder));
                menu.item(
                    "New Text Document",
                    Action::NewDesktopItem(desktop::Item::TextDocument),
                );
                menu.separator();
                menu.item("Open Desktop Folder", Action::Open("shell:Desktop"));
                menu.separator();
                menu.item_with(
                    "Empty Recycle Bin…",
                    "",
                    !recycle::is_empty(),
                    Some(Action::EmptyTrash),
                );
            }
            "View" => {
                let label = if desktop::icons_hidden() {
                    "Show Desktop Icons"
                } else {
                    "Hide Desktop Icons"
                };
                menu.item(label, Action::ToggleDesktopIcons);
                menu.separator();
                menu.item(
                    "Change Wallpaper…",
                    Action::Open("ms-settings:personalization-background"),
                );
                menu.item("Display Settings…", Action::Open("ms-settings:display"));
            }
            _ => {
                menu.item("This PC", Action::Open("shell:MyComputerFolder"));
                menu.separator();
                menu.item("Documents", Action::Open("shell:Personal"));
                menu.item("Downloads", Action::Open("shell:Downloads"));
                menu.item("Pictures", Action::Open("shell:My Pictures"));
                menu.item("Music", Action::Open("shell:My Music"));
                menu.item("Videos", Action::Open("shell:My Video"));
                menu.separator();
                menu.item("Recycle Bin", Action::Open("shell:RecycleBinFolder"));
            }
        }
        Some(menu)
    }

    /// The virtual desktops, the showing one marked, and making or closing one.
    fn space_menu(&self) -> Option<Menu<Action>> {
        let spaces = self.spaces.as_ref()?;
        let mut menu = Menu::new();
        for (index, name) in spaces.names.iter().enumerate() {
            let mark = if index == spaces.current { "\u{2713}" } else { "" };
            menu.item_with(name, mark, true, Some(Action::Space(index)));
        }
        menu.separator();
        menu.item("New Desktop", Action::NewSpace);
        menu.item_with(
            "Close This Desktop",
            "",
            spaces.names.len() > 1,
            Some(Action::CloseSpace),
        );
        Some(menu)
    }

    fn title_menu(&mut self, index: usize) -> Option<Menu<Action>> {
        if self.desktop {
            return Self::desktop_menu(index);
        }
        let definition = self
            .profiles
            .for_program(&self.active.exe)
            .get(index)?
            .clone();
        let mut menu = Menu::new();
        self.shortcuts.clear();
        let known = self.active.window != 0;
        for item in &definition.items {
            if item.label == "-" {
                menu.separator();
                continue;
            }
            let action = match item.action.as_str() {
                "minimize" => Action::Minimize,
                "maximize" => Action::Maximize,
                "close" => Action::Close,
                _ => {
                    self.shortcuts.push(item.keys.clone());
                    Action::Keys(self.shortcuts.len() - 1)
                }
            };
            menu.item_with(
                item.label.clone(),
                shortcut_label(&item.keys),
                known,
                Some(action),
            );
        }
        Some(menu)
    }

    fn menu_for(&mut self, id: Id) -> Result<Option<Request>> {
        let menu = match &id {
            Id::Logo => Some(Self::system_menu()),
            Id::App => Some(self.app_menu()),
            Id::Title(index) => self.title_menu(*index),
            Id::Space => self.space_menu(),
            _ => None,
        };
        let Some((menu, x)) = menu.zip(self.segment(&id).and_then(|s| s.x)) else {
            return Ok(None);
        };
        self.mark_open(id)?;
        Ok(Some(Request::Menu(MenuRequest {
            menu,
            anchor: Anchor {
                x: self.screen.left + x as i32,
                y: self.screen.top + (self.height + self.px(4.0)) as i32,
                above: false,
            },
        })))
    }

    fn mark_open(&mut self, id: Id) -> Result<()> {
        self.hide_tooltip()?;
        self.open = Some(id);
        self.update_highlight()
    }

    fn panel_for(&mut self, id: Id, page: Page) -> Result<Option<Request>> {
        let Some((x, width)) = self.segment(&id).and_then(|s| s.x.map(|x| (x, s.width))) else {
            return Ok(None);
        };
        self.mark_open(id)?;
        let corner = (
            self.screen.left + (x + width) as i32 + self.px(4.0) as i32,
            self.screen.top + (self.height + self.px(6.0)) as i32,
        );
        Ok(Some(Request::Panel(page, corner)))
    }

    fn overflow_for(&mut self, id: Id) -> Result<Option<Request>> {
        let Some((x, width)) = self.segment(&id).and_then(|s| s.x.map(|x| (x, s.width))) else {
            return Ok(None);
        };
        let icons = self.overflow_icons();
        if icons.is_empty() {
            return Ok(None);
        }
        self.mark_open(id)?;
        let corner = (
            self.screen.left + (x + width) as i32,
            self.screen.top + (self.height + self.px(6.0)) as i32,
        );
        Ok(Some(Request::Overflow(icons, corner)))
    }

    pub fn speaker(&self) -> Option<&Speaker> {
        self.speaker.as_ref()
    }

    pub fn screen(&self) -> (RECT, f32) {
        (self.screen, self.scale)
    }

    /// Clicking the title of the open menu closes it instead of opening it again.
    pub fn is_open_title(&self, event: &BarEvent) -> bool {
        matches!(event, BarEvent::Press(x, y, _) if self.open.is_some() && self.hit(*x, *y) == self.open)
    }

    pub fn menu_closed(&mut self) -> Result<()> {
        self.open = None;
        self.update_highlight()?;
        self.update_presence();
        Ok(())
    }

    /// Runs what was chosen. The popup has already given the focus back.
    pub fn perform(&mut self, action: Action) {
        let window = self.active.window;
        match action {
            Action::Session(what) => push(Command::Session(what)),
            Action::Open(target) => apps::launch(self.controller, target, "", false),
            Action::EditConfig => push(Command::OpenSettings),
            Action::Quit => push(Command::Quit),
            Action::Launchpad => push(Command::ToggleLaunchpad),
            Action::NewInstance => {
                let target = match &self.active.aumid {
                    Some(id) if apps::is_installed_app(id) => format!("{APPS_FOLDER}{id}"),
                    _ => self.active.exe.clone(),
                };
                apps::launch(self.controller, &target, "", false);
            }
            Action::Space(to) => {
                if let Some(spaces) = &self.spaces {
                    spaces::go_to(spaces.current, to);
                }
            }
            Action::NewSpace => spaces::create(),
            Action::CloseSpace => spaces::close_current(),
            Action::NewDesktopItem(item) => {
                if let Err(e) = desktop::create(item) {
                    log::warn!("could not create {item:?} on the desktop: {e}");
                }
            }
            Action::ToggleDesktopIcons => desktop::toggle_icons(),
            Action::EmptyTrash => recycle::empty(self.controller),
            Action::Minimize => tasks::minimize(window),
            Action::Maximize => tasks::toggle_maximize(window),
            Action::Close => tasks::close(window),
            Action::CloseAll => {
                for other in tasks::Scanner::default().scan() {
                    if other.exe == self.active.exe && other.aumid == self.active.aumid {
                        tasks::close(other.hwnd);
                    }
                }
            }
            Action::Keys(index) => {
                if let Some(shortcut) = self.shortcuts.get(index) {
                    tasks::activate(window);
                    // Typing before the focus has arrived would go astray.
                    std::thread::sleep(Duration::from_millis(40));
                    if tasks::foreground() == window {
                        keys::send(shortcut);
                    } else {
                        log::warn!("the program did not take the focus; shortcut not typed");
                    }
                }
            }
        }
    }

    /// One line for the log: what is shown, without any private text.
    pub fn describe(&self) -> String {
        let count = |tray| {
            self.segments
                .iter()
                .filter(|s| s.x.is_some() && matches!(s.id, Id::Tray(_)) == tray)
                .count()
        };
        // Where the status icons sit, for the end-to-end test.
        let status: Vec<String> = self
            .segments
            .iter()
            .filter(|s| {
                matches!(
                    s.id,
                    Id::Controls | Id::Network | Id::Volume | Id::Battery | Id::Bluetooth
                )
            })
            .filter_map(|s| {
                let centre = self.screen.left + (s.x? + s.width / 2.0) as i32;
                Some(format!("{:?}@{centre}", s.id))
            })
            .collect();
        format!(
            "app={} segments={} tray_icons={} status: {}",
            self.active.name,
            count(false),
            count(true),
            status.join(" ")
        )
    }
}

/// The most characters of a song that the bar shows.
const NOW_PLAYING_MAX: usize = 30;

fn start_watch(notify: Notify) -> Option<media::Watch> {
    media::Watch::start(notify)
        .inspect_err(|e| log::warn!("no now-playing indicator: {e}"))
        .ok()
}

/// `Title — Artist`, or the title alone.
fn full_title(media: &Media) -> String {
    let (title, artist) = (media.title.trim(), media.artist.trim());
    if artist.is_empty() {
        title.to_string()
    } else {
        format!("{title} — {artist}")
    }
}

/// What the bar says of a song: [`full_title`], cut to the room it may take.
/// The longest name of a desktop the bar shows in full.
const SPACE_NAME_MAX: usize = 16;

fn shorten_name(name: &str) -> String {
    if name.chars().count() <= SPACE_NAME_MAX {
        return name.to_string();
    }
    name.chars().take(SPACE_NAME_MAX - 1).chain(['…']).collect()
}

fn now_playing_label(media: &Media) -> String {
    let text = full_title(media);
    if text.chars().count() <= NOW_PLAYING_MAX {
        return text;
    }
    let kept: String = text.chars().take(NOW_PLAYING_MAX - 1).collect();
    format!("{}…", kept.trim_end())
}

fn program_name(icon: &TrayIcon) -> String {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(HWND(icon.owner as i32 as isize as *mut _), Some(&mut pid)) };
    let exe = tasks::executable_of(pid);
    exe.rsplit('\\').next().unwrap_or_default().to_string()
}

/// "ctrl+shift+t" as people write it: "Ctrl+Shift+T".
fn shortcut_label(keys: &str) -> String {
    keys.split('+')
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "plus" => "+".to_string(),
            "minus" => "-".to_string(),
            _ => {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().chain(chars).collect(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_desktop_name_is_cut_with_an_ellipsis() {
        assert_eq!(shorten_name("Desktop 2"), "Desktop 2");
        let exact = "x".repeat(SPACE_NAME_MAX);
        assert_eq!(shorten_name(&exact), exact);
        let cut = shorten_name(&"y".repeat(40));
        assert_eq!(cut.chars().count(), SPACE_NAME_MAX);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn shortcuts_read_naturally() {
        assert_eq!(shortcut_label("ctrl+shift+t"), "Ctrl+Shift+T");
        assert_eq!(shortcut_label("ctrl+plus"), "Ctrl++");
        assert_eq!(shortcut_label("f11"), "F11");
        assert_eq!(shortcut_label(""), "");
    }

    fn song(title: &str, artist: &str) -> Media {
        Media {
            title: title.into(),
            artist: artist.into(),
            playing: true,
        }
    }

    #[test]
    fn a_song_reads_title_then_artist() {
        assert_eq!(full_title(&song("Blue", "Joni")), "Blue \u{2014} Joni");
        assert_eq!(full_title(&song(" Blue ", "")), "Blue");
        assert_eq!(
            now_playing_label(&song("Blue", "Joni")),
            "Blue \u{2014} Joni"
        );
    }

    #[test]
    fn a_long_song_is_cut_with_an_ellipsis_in_the_bar_but_not_in_the_tooltip() {
        let long = song(&"A very long title ".repeat(5), "Someone");
        let label = now_playing_label(&long);
        assert_eq!(label.chars().count(), NOW_PLAYING_MAX);
        assert!(label.ends_with('\u{2026}'));
        assert!(full_title(&long).chars().count() > NOW_PLAYING_MAX);
        // Exactly as long as allowed is left alone.
        let exact = song(&"x".repeat(NOW_PLAYING_MAX), "");
        assert_eq!(now_playing_label(&exact), "x".repeat(NOW_PLAYING_MAX));
    }

    #[test]
    fn battery_glyphs_cover_the_whole_range() {
        assert_eq!(glyph::battery(0, false), '\u{E850}');
        assert_eq!(glyph::battery(44, false), '\u{E854}');
        assert_eq!(glyph::battery(100, false), '\u{E83F}');
        assert_eq!(glyph::battery(100, true), '\u{EA93}');
        assert_eq!(glyph::battery(30, true), '\u{E85D}');
    }
}
