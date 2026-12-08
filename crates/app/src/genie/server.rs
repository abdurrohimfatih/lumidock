//! The animation thread. Two things reach it:
//!
//! - the hook DLL, from inside an application, before a window is minimized or restored
//!   by `ShowWindow` (a caption button, the dock). The application waits for the answer:
//!   for a minimize until the window is covered by its picture, for a restore until the
//!   animation is over, so that the window does not appear early;
//! - the keyboard watch, before Windows acts on Win+D or Win+M (see `keys`).
//!
//! The thread is on its own so that an animation never stalls the dock, and a busy
//! dock never delays someone's window. It reads only [`Shared`].

use std::cell::{Cell, RefCell, RefMut};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use ui::sprite::Sprite;
use ui::warp::{Effect, Frame, Picture};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use super::store::Store;
use super::timing::Timing;
use super::{keys, protocol};

/// Each running animation holds two bitmaps the size of its window.
const MOST_AT_ONCE: usize = 6;
/// After a restore: how long the picture stays while the window paints itself, and how
/// long it then takes to fade away.
const SETTLE: Duration = Duration::from_millis(150);
const FADE: Duration = Duration::from_millis(100);
/// How long after Win+D the window must have been moved away, or it is not going to be.
const PARK_PATIENCE: Duration = Duration::from_millis(700);
/// Long enough after Win+D for Windows to have moved or brought back everything.
const AFTER_DESKTOP_MS: u32 = 1500;
const TIMER_AFTER_DESKTOP: usize = 1;
/// Sent to the animation window: forget the pictures of minimized windows.
const FORGET_PICTURES: u32 = WM_APP + 0x23;

/// What the dock publishes for the thread to use.
pub struct Shared {
    /// Where each listed window's dock icon is, in screen pixels.
    pub icons: HashMap<isize, Frame>,
    /// The windows of the docks: the animation passes behind them.
    pub docks: Vec<isize>,
    /// The listed windows that carry the hook, and so can be animated both ways.
    pub hooked: HashSet<isize>,
    pub effect: Effect,
    pub duration: Duration,
}

/// The window and message that tell the dock to show itself while something animates.
pub type Notify = (isize, u32);

/// One window on its way. Progress 0 is the window, 1 is gone into the icon.
struct Animation {
    window: HWND,
    sprite: Sprite,
    picture: Picture,
    place: Frame,
    icon: Frame,
    effect: Effect,
    duration: Duration,
    from: f32,
    to: f32,
    /// Starts at the first frame, so that windows minimized together move together.
    since: Option<Instant>,
    /// Holds still until Windows has moved the window away (Win+D), since when.
    park: Option<Instant>,
    timing: Timing,
}

impl Animation {
    fn progress(&self) -> f32 {
        let Some(since) = self.since else {
            return self.from;
        };
        let span = self.duration.as_secs_f32() * (self.to - self.from).abs();
        let done = (since.elapsed().as_secs_f32() / span.max(0.001)).min(1.0);
        self.from + (self.to - self.from) * done
    }

    fn arrived(&self) -> bool {
        self.progress() == self.to
    }

    fn draw(&mut self) -> windows::core::Result<()> {
        let t = self.progress();
        let begun = Instant::now();
        let computing = self
            .sprite
            .frame(&self.picture, self.effect, self.place, self.icon, t)?;
        // Only the movement is timed, not the still frame that covers the window first.
        if self.since.is_some() {
            let showing = begun.elapsed().saturating_sub(computing);
            self.timing.frame(Instant::now(), computing, showing);
        }
        Ok(())
    }

    /// Heads for `to` from wherever it is now.
    fn turn(&mut self, to: f32) {
        self.from = self.progress();
        self.to = to;
        self.since = None;
        self.park = None;
        self.timing = Timing::default();
    }
}

struct Server {
    window: Cell<isize>,
    shared: Arc<Mutex<Shared>>,
    notify: Notify,
    /// What the dock was last told.
    told: Cell<bool>,
    store: RefCell<Store>,
    active: RefCell<Vec<Animation>>,
    /// The frontmost window when the first of the running animations began.
    front: Cell<isize>,
    /// Whether each listed window was always on top before the desktop was last shown.
    on_top: RefCell<HashMap<isize, bool>>,
}

thread_local! {
    static SERVER: RefCell<Option<Rc<Server>>> = const { RefCell::new(None) };
}

/// Starts the thread; returns its id, for [`stop`], and its window, for `keys`.
pub fn start(shared: Arc<Mutex<Shared>>, notify: Notify) -> Option<(u32, isize)> {
    let (ready, started) = mpsc::channel();
    std::thread::Builder::new()
        .name("genie".into())
        .spawn(move || run(shared, notify, ready))
        .ok()?;
    started.recv().ok().flatten()
}

pub fn stop(thread: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

pub fn forget_pictures(window: isize) {
    unsafe {
        let _ = PostMessageW(Some(handle(window)), FORGET_PICTURES, WPARAM(0), LPARAM(0));
    }
}

fn run(shared: Arc<Mutex<Shared>>, notify: Notify, ready: mpsc::Sender<Option<(u32, isize)>>) {
    let server = Rc::new(Server {
        window: Cell::new(0),
        shared,
        notify,
        told: Cell::new(false),
        store: RefCell::new(Store::default()),
        active: RefCell::new(Vec::new()),
        front: Cell::new(0),
        on_top: RefCell::new(HashMap::new()),
    });
    SERVER.set(Some(server.clone()));
    let window = match unsafe { create_window() } {
        Ok(window) => window,
        Err(e) => {
            log::error!("no minimize animation: {e}");
            let _ = ready.send(None);
            return;
        }
    };
    server.window.set(window.0 as isize);
    let thread = unsafe { GetCurrentThreadId() };
    let _ = ready.send(Some((thread, window.0 as isize)));
    let mut message = MSG::default();
    // Requests are sent messages: they are handled inside these calls.
    'messages: loop {
        if server.active.borrow().is_empty() {
            if unsafe { GetMessageW(&mut message, None, 0, 0) }.0 <= 0 {
                break;
            }
            unsafe { DispatchMessageW(&message) };
        } else {
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    break 'messages;
                }
                unsafe { DispatchMessageW(&message) };
            }
            server.tick();
        }
    }
    ui::capture::release();
    for animation in server.active.take() {
        shell::transitions::enable(animation.window.0 as isize);
    }
    server.tell(false);
    unsafe {
        let _ = DestroyWindow(window);
    }
    SERVER.set(None);
}

unsafe fn create_window() -> windows::core::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(server_proc),
            hInstance: instance,
            lpszClassName: protocol::SERVER_CLASS,
            ..Default::default()
        };
        // Fails harmlessly if an earlier thread registered it.
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            protocol::SERVER_CLASS,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        )
    }
}

extern "system" fn server_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(server) = SERVER.with_borrow(Clone::clone) else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    let result = match msg {
        protocol::MESSAGE => {
            // Handles are 32-bit values, whichever kind of process sent this.
            let target = HWND(wp.0 as u32 as i32 as isize as *mut _);
            match lp.0 {
                protocol::MINIMIZE => server.minimize(target),
                protocol::RESTORE => server.restore(target),
                _ => Ok(()),
            }
        }
        keys::SHOW_DESKTOP => server.show_desktop(),
        FORGET_PICTURES => {
            *server.store.borrow_mut() = Store::default();
            Ok(())
        }
        WM_TIMER if wp.0 == TIMER_AFTER_DESKTOP => {
            server.after_desktop();
            Ok(())
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    };
    if let Err(e) = result {
        log::warn!("minimize animation: {e}");
    }
    LRESULT(0)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// Says why a window gets no animation, so that a missing one can be traced.
fn skipped(window: HWND, why: &str) {
    let exe = shell::tasks::executable_of(process_of(window));
    let name = exe.rsplit('\\').next().unwrap_or_default();
    log::info!("no animation for {name}: {why}");
}

/// Windows keeps minimized windows far off screen.
fn parked(window: HWND) -> bool {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.is_err() || rect.left <= -30000
}

fn is_on_top(window: HWND) -> bool {
    let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST.0 != 0
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

/// Full screen programs and windows that refuse to be captured are left alone.
fn can_picture(window: HWND) -> bool {
    unsafe {
        let mut affinity = 0;
        if GetWindowDisplayAffinity(window, &mut affinity).is_ok() && affinity != 0 {
            return false;
        }
        let mut rect = RECT::default();
        // The monitor the window is on, not the primary one: a game on the second monitor
        // covers that one.
        let Some(monitor) = shell::monitors::of_window(window) else {
            return false;
        };
        GetWindowRect(window, &mut rect).is_ok()
            && !shell::tasks::covers_as_fullscreen(
                rect,
                monitor.rect,
                GetWindowLongW(window, GWL_STYLE) as u32,
            )
    }
}

/// Handles what is sent to this thread while a restore is playing.
fn breathe() {
    let mut message = MSG::default();
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                // Put it back for the main loop.
                PostQuitMessage(0);
                return;
            }
            DispatchMessageW(&message);
        }
    }
}

fn pause() {
    // Waits for the next frame the compositor shows.
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn report(animation: &mut Animation) {
    let Some(times) = animation.timing.report() else {
        return;
    };
    let way = if animation.to == 1.0 {
        "minimize"
    } else {
        "restore"
    };
    let power = match system::power::battery() {
        Some(battery) if !battery.plugged_in => ", on battery",
        _ => "",
    };
    let (width, height) = animation.picture.size();
    log::info!("animation timing: {way} {width}x{height}, {times}{power}");
}

impl Server {
    /// Keeps the dock on screen while something is on its way into or out of it.
    fn tell(&self, animating: bool) {
        if self.told.replace(animating) != animating {
            let (window, message) = self.notify;
            unsafe {
                let _ = PostMessageW(
                    Some(handle(window)),
                    message,
                    WPARAM(usize::from(animating)),
                    LPARAM(0),
                );
            }
        }
    }

    fn tell_current(&self) {
        let animating = !self.active.borrow().is_empty();
        self.tell(animating);
    }

    /// Draws one frame of everything; finished minimizes are put away.
    fn tick(&self) {
        let mut finished = Vec::new();
        let mut abandoned = Vec::new();
        {
            let mut active = self.active.borrow_mut();
            for animation in active.iter_mut() {
                if animation.park.is_some() {
                    if !parked(animation.window) {
                        continue;
                    }
                    animation.park = None;
                }
                animation.since.get_or_insert_with(Instant::now);
                if let Err(e) = animation.draw() {
                    log::warn!("minimize animation: {e}");
                }
            }
            let mut at = 0;
            while at < active.len() {
                let arrived = active[at].arrived();
                if arrived {
                    report(&mut active[at]);
                }
                // A finished restore stays until its window is back on screen.
                if active[at].to == 1.0 && arrived {
                    finished.push(active.remove(at));
                } else if active[at]
                    .park
                    .is_some_and(|since| since.elapsed() > PARK_PATIENCE)
                {
                    abandoned.push(active.remove(at));
                } else {
                    at += 1;
                }
            }
        }
        pause();
        // Windows did not move it after all: just take the picture down.
        for animation in abandoned {
            shell::transitions::enable(animation.window.0 as isize);
        }
        for animation in finished {
            self.retire(animation);
        }
        self.tell_current();
    }

    /// A minimize is over: keep the picture for the way back.
    fn retire(&self, animation: Animation) {
        shell::transitions::enable(animation.window.0 as isize);
        let mut store = self.store.borrow_mut();
        store.retain(|w| unsafe { IsWindow(Some(handle(w))) }.as_bool());
        store.put(
            animation.window.0 as isize,
            &animation.picture,
            animation.place,
        );
    }

    fn find(&self, window: HWND) -> Option<RefMut<'_, Animation>> {
        RefMut::filter_map(self.active.borrow_mut(), |active| {
            active.iter_mut().find(|a| a.window == window)
        })
        .ok()
    }

    fn remove(&self, window: HWND) -> Option<Animation> {
        let mut active = self.active.borrow_mut();
        let at = active.iter().position(|a| a.window == window)?;
        Some(active.remove(at))
    }

    /// A new animation, if the dock has an icon for the window to go to.
    fn animation(
        &self,
        window: HWND,
        picture: Picture,
        place: Frame,
        from: f32,
    ) -> windows::core::Result<Option<Animation>> {
        let (icon, effect, duration) = {
            let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (
                shared.icons.get(&(window.0 as isize)).copied(),
                shared.effect,
                shared.duration,
            )
        };
        let Some(icon) = icon else {
            return Ok(None);
        };
        Ok(Some(Animation {
            window,
            sprite: Sprite::new(place.union(&icon))?,
            picture,
            place,
            icon,
            effect,
            duration,
            from,
            to: 1.0 - from,
            since: None,
            park: None,
            timing: Timing::default(),
        }))
    }

    /// Whether the dock lists the window, which is what makes it animate.
    fn listed(&self, window: HWND) -> bool {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.icons.contains_key(&(window.0 as isize))
    }

    fn hooked(&self) -> Vec<isize> {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.hooked.iter().copied().collect()
    }

    fn all_listed(&self) -> Vec<isize> {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.icons.keys().copied().collect()
    }

    /// The first listed window from the top that is still in its place.
    fn frontmost(&self) -> isize {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = unsafe { GetTopWindow(None) };
        while let Ok(window) = next {
            let id = window.0 as isize;
            if shared.icons.contains_key(&id)
                && unsafe { IsWindowVisible(window) }.as_bool()
                && !parked(window)
            {
                return id;
            }
            next = unsafe { GetWindow(window, GW_HWNDNEXT) };
        }
        0
    }

    /// The lowest of the docks' windows: below it, a picture is behind all of them.
    fn lowest_dock(&self) -> Option<HWND> {
        let docks = {
            let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.docks.clone()
        };
        let mut lowest = None;
        let mut next = unsafe { GetTopWindow(None) };
        // Bounded: the order can change under our feet.
        for _ in 0..4000 {
            let Ok(window) = next else {
                break;
            };
            if docks.contains(&(window.0 as isize)) {
                lowest = Some(window);
            }
            next = unsafe { GetWindow(window, GW_HWNDNEXT) };
        }
        lowest
    }

    /// Puts the picture right behind the docks, and still in front of every other window.
    fn behind_dock(&self, animation: &Animation) {
        if let Some(dock) = self.lowest_dock() {
            unsafe {
                let _ = SetWindowPos(
                    animation.sprite.hwnd(),
                    Some(dock),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Pictures start above everything, which suits the front window: whatever Windows
    /// activates next must not cover its animation. But the icon it heads for is in the
    /// dock, and the picture goes behind that. Any other window's picture takes the
    /// window's own place in the stack, so that it does not pop up over the ones in front
    /// of it.
    fn stack(&self, animation: &Animation) {
        if animation.window.0 as isize == self.front.get() {
            self.behind_dock(animation);
            return;
        }
        if let Ok(above) = unsafe { GetWindow(animation.window, GW_HWNDPREV) } {
            unsafe {
                let _ = SetWindowPos(
                    animation.sprite.hwnd(),
                    Some(above),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Pictures `window` and covers it with the picture, ready to move. `None` if it
    /// cannot be done; Windows then animates as usual.
    fn cover(&self, window: HWND) -> windows::core::Result<Option<Animation>> {
        let begun = Instant::now();
        // The dock slides up while the picture is being taken.
        self.tell(true);
        // First of all: taking the picture takes long enough for Windows' own animation
        // to start, and it would show before ours does.
        shell::transitions::disable(window.0 as isize);
        let captured = ui::capture::window(window);
        let picture_took = begun.elapsed();
        let covered = captured
            .and_then(|(picture, place)| self.animation(window, picture, place, 0.0))
            .and_then(|animation| match animation {
                Some(mut animation) => {
                    self.stack(&animation);
                    animation.draw()?;
                    pause();
                    animation.timing.started(begun.elapsed(), picture_took);
                    Ok(Some(animation))
                }
                None => Ok(None),
            });
        if !matches!(covered, Ok(Some(_))) {
            shell::transitions::enable(window.0 as isize);
            self.tell_current();
        }
        covered
    }

    /// Why `window` cannot be animated, if it cannot.
    fn refusal(&self, window: HWND) -> Option<&'static str> {
        if !self.listed(window) {
            Some("it has no dock icon")
        } else if !can_picture(window) {
            Some("full screen or protected")
        } else if self.active.borrow().len() >= MOST_AT_ONCE {
            Some("too many at once")
        } else {
            None
        }
    }

    /// Starts a prepared animation, waking the loop that may be waiting for a message.
    fn play(&self, animation: Animation) -> windows::core::Result<()> {
        self.active.borrow_mut().push(animation);
        unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0)) }
    }

    fn minimize(&self, window: HWND) -> windows::core::Result<()> {
        // Minimized already: the application stopped waiting for us a while ago.
        if unsafe { IsIconic(window) }.as_bool() || self.find(window).is_some() {
            return Ok(());
        }
        // Whatever picture there was is now out of date.
        self.store.borrow_mut().forget(window.0 as isize);
        if let Some(reason) = self.refusal(window) {
            skipped(window, reason);
            return Ok(());
        }
        if self.active.borrow().is_empty() {
            self.front.set(self.frontmost());
        }
        let Some(animation) = self.cover(window)? else {
            return Ok(());
        };
        // The window is covered: let the application carry on and minimize.
        unsafe {
            let _ = ReplyMessage(LRESULT(1));
        }
        log::info!("minimize animation");
        self.play(animation)
    }

    /// Win+D or Win+M is about to reach Windows. Only the front window is animated; the
    /// others just go, or come back.
    fn show_desktop(&self) -> windows::core::Result<()> {
        let hooked = self.hooked();
        let front = unsafe { GetForegroundWindow() };
        let hiding = hooked.contains(&(front.0 as isize)) && !parked(front);
        if hiding {
            *self.on_top.borrow_mut() = hooked.iter().map(|&w| (w, is_on_top(handle(w)))).collect();
        }
        // Whatever Windows moves next must not play its own animation around ours.
        for &window in &hooked {
            shell::transitions::disable(window);
        }
        unsafe {
            SetTimer(
                Some(handle(self.window.get())),
                TIMER_AFTER_DESKTOP,
                AFTER_DESKTOP_MS,
                None,
            );
        }
        // Not hiding anything: the windows are on their way back, which the DLL reports.
        if !hiding || !hooked.contains(&(front.0 as isize)) || self.find(front).is_some() {
            return Ok(());
        }
        self.store.borrow_mut().forget(front.0 as isize);
        if let Some(reason) = self.refusal(front) {
            skipped(front, reason);
            return Ok(());
        }
        self.front.set(front.0 as isize);
        let Some(mut animation) = self.cover(front)? else {
            return Ok(());
        };
        animation.park = Some(Instant::now());
        log::info!("minimize animation");
        self.play(animation)
    }

    fn after_desktop(&self) {
        unsafe {
            let _ = KillTimer(Some(handle(self.window.get())), TIMER_AFTER_DESKTOP);
        }
        for window in self.hooked() {
            if self.find(handle(window)).is_none() {
                shell::transitions::enable(window);
            }
        }
        // Bringing windows back has been seen to leave one "always on top"; undo that for
        // windows that were not like that before. (No hook needed for this.)
        for window in self.all_listed() {
            if self.on_top.borrow().get(&window) == Some(&false) && is_on_top(handle(window)) {
                skipped(handle(window), "left always on top after Win+D; undone");
                unsafe {
                    let _ = SetWindowPos(
                        handle(window),
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
    }

    fn restore(&self, window: HWND) -> windows::core::Result<()> {
        if !unsafe { IsIconic(window) }.as_bool() || !self.listed(window) {
            return Ok(());
        }
        // Still on its way down: turn it around.
        let turned = match self.find(window) {
            Some(mut animation) => {
                animation.turn(0.0);
                true
            }
            None => false,
        };
        if !turned {
            let begun = Instant::now();
            let Some((picture, place)) = self.store.borrow_mut().take(window.0 as isize) else {
                skipped(window, "no picture from when it was minimized");
                return Ok(());
            };
            let picture_took = begun.elapsed();
            let Some(mut animation) = self.animation(window, picture, place, 1.0)? else {
                return Ok(());
            };
            self.tell(true);
            // The window that comes back is the one in front: its picture goes behind the dock.
            self.behind_dock(&animation);
            animation.draw()?;
            animation.timing.started(begun.elapsed(), picture_took);
            self.active.borrow_mut().push(animation);
        }
        log::info!("restore animation");
        // The application waits meanwhile, so its window does not appear early.
        while self.find(window).is_some_and(|a| !a.arrived()) {
            breathe();
            self.tick();
        }
        shell::transitions::disable(window.0 as isize);
        unsafe {
            let _ = ReplyMessage(LRESULT(1));
        }
        // Keep the picture up until the real window is on screen beneath it.
        let begin = Instant::now();
        while unsafe { IsIconic(window) }.as_bool() && begin.elapsed() < Duration::from_millis(500)
        {
            breathe();
            self.tick();
        }
        // The window may still be painting: keep the picture a moment, then fade it out
        // rather than snatching it away.
        let shown = Instant::now();
        while shown.elapsed() < SETTLE {
            breathe();
            self.tick();
        }
        if let Some(mut animation) = self.remove(window) {
            let fading = Instant::now();
            while fading.elapsed() < FADE {
                let left = 1.0 - fading.elapsed().as_secs_f32() / FADE.as_secs_f32();
                animation
                    .sprite
                    .fade((left.clamp(0.0, 1.0) * 255.0) as u8)?;
                breathe();
                self.tick();
            }
        }
        shell::transitions::enable(window.0 as isize);
        self.tell_current();
        Ok(())
    }
}
