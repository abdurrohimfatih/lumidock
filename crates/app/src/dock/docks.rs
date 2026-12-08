//! All the docks: one [`Dock`] per monitor, with the same pins and the same icons. What
//! happens to one (a pin added, a setting changed, a window opened) is passed on to the
//! others; an event is handled by the dock whose window it came from.

use std::collections::HashMap;
use std::sync::Arc;

use common::config::{self, Displays};
use common::custom_icons::CustomIcons;
use common::dock_file::{AppPin, Pin};
use shell::icon_theme::IconTheme;
use shell::monitors::{self, Monitor};
use ui::gfx::Gfx;
use ui::theme::Theme;
use windows::Win32::Foundation::HWND;
use windows::core::Result;

use super::{Dock, DockEvent, PreviewEvent, Request, Seat, dock_timer};
use crate::genie;

pub struct Docks {
    /// The dock of the primary monitor first, then the others from left to right.
    panes: Vec<Dock>,
    /// The slot of the dock whose context menu is open.
    menu: Option<usize>,
    owner: HWND,
    /// What a dock created later starts with.
    settings: config::Dock,
    theme: Theme,
    show_launchpad: bool,
    custom_icons: Arc<CustomIcons>,
}

/// The monitors that get a dock, the primary one first.
fn wanted(displays: Displays) -> Vec<Monitor> {
    match displays {
        Displays::Primary => vec![monitors::primary()],
        Displays::All => monitors::list(),
    }
}

impl Docks {
    pub fn new(
        gfx: &Gfx,
        owner: HWND,
        displays: Displays,
        settings: config::Dock,
        theme: Theme,
        pins: Vec<Pin>,
        show_launchpad: bool,
    ) -> Result<Self> {
        let primary = Dock::new(
            gfx,
            owner,
            Seat {
                monitor: monitors::primary(),
                slot: 0,
            },
            settings.clone(),
            theme,
            pins,
            show_launchpad,
        )?;
        let mut docks = Self {
            panes: vec![primary],
            menu: None,
            owner,
            settings,
            theme,
            show_launchpad,
            custom_icons: Arc::default(),
        };
        docks.sync_monitors(gfx, displays)?;
        Ok(docks)
    }

    fn primary(&mut self) -> &mut Dock {
        &mut self.panes[0]
    }

    fn pane_of(&self, hwnd: isize) -> Option<usize> {
        self.panes.iter().position(|pane| pane.owns(hwnd))
    }

    fn slot_of(&self, slot: usize) -> Option<usize> {
        self.panes.iter().position(|pane| pane.slot() == slot)
    }

    /// Gives the other docks the pins of dock number `from`, which the user may just have
    /// changed.
    fn share_pins(&mut self, gfx: &Gfx, from: usize) -> Result<()> {
        if self.panes.len() < 2 {
            return Ok(());
        }
        let pins = self.panes[from].pins().to_vec();
        for (index, pane) in self.panes.iter_mut().enumerate() {
            if index != from && pane.pins() != pins {
                pane.adopt_pins(gfx, pins.clone())?;
            }
        }
        Ok(())
    }

    /// Makes the docks match the monitors: one for each that should have one, and none for a
    /// monitor that has been unplugged or is no longer wanted. Docks that stay are not laid
    /// out again; that is [`Docks::display_changed`].
    ///
    /// The new docks are made before the old ones go, and a dock that cannot be made is
    /// logged and skipped: whatever happens there is always at least one dock, and one
    /// monitor's trouble does not leave the others without theirs.
    pub fn sync_monitors(&mut self, gfx: &Gfx, displays: Displays) -> Result<()> {
        let wanted = wanted(displays);
        let have: Vec<isize> = self.panes.iter().map(Dock::monitor).collect();
        let want: Vec<isize> = wanted.iter().map(|m| m.handle).collect();
        let changes = monitors::changes(&have, &want);
        let pins = self.panes[0].pins().to_vec();
        for monitor in wanted.iter().filter(|m| changes.add.contains(&m.handle)) {
            let slot = (0..)
                .find(|&slot| self.slot_of(slot).is_none())
                .unwrap_or_default();
            log::info!(
                "dock for the monitor at ({}, {}), {}x{}",
                monitor.rect.left,
                monitor.rect.top,
                monitor.width(),
                monitor.height()
            );
            let made = Dock::new(
                gfx,
                self.owner,
                Seat {
                    monitor: *monitor,
                    slot,
                },
                self.settings.clone(),
                self.theme,
                pins.clone(),
                self.show_launchpad,
            )
            .and_then(|mut pane| {
                pane.set_custom_icons(gfx, self.custom_icons.clone())?;
                pane.refresh(gfx)?;
                Ok(pane)
            });
            match made {
                Ok(pane) => self.panes.push(pane),
                Err(e) => log::error!("no dock for that monitor: {e}"),
            }
        }
        // Only now: if none of the wanted docks exists, the old ones stay (they fall back to
        // the primary monitor) rather than leaving nothing.
        if self.panes.iter().any(|pane| want.contains(&pane.monitor())) {
            self.panes
                .retain(|pane| !changes.remove.contains(&pane.monitor()));
            if let Some(menu) = self.menu
                && self.slot_of(menu).is_none()
            {
                self.menu = None;
            }
        }
        let place: HashMap<isize, usize> = want
            .iter()
            .enumerate()
            .map(|(index, &handle)| (handle, index))
            .collect();
        self.panes
            .sort_by_key(|pane| place.get(&pane.monitor()).copied().unwrap_or(usize::MAX));
        Ok(())
    }

    // ----- one dock: whichever the event came from -----

    pub fn handle(&mut self, gfx: &Gfx, hwnd: isize, event: DockEvent) -> Result<Option<Request>> {
        let Some(index) = self.pane_of(hwnd) else {
            return Ok(None);
        };
        let request = self.panes[index].handle(gfx, event)?;
        if request.is_some() {
            self.menu = Some(self.panes[index].slot());
        }
        self.share_pins(gfx, index)?;
        Ok(request)
    }

    pub fn preview_event(&mut self, gfx: &Gfx, hwnd: isize, event: PreviewEvent) -> Result<()> {
        let Some(index) = self.pane_of(hwnd) else {
            return Ok(());
        };
        self.panes[index].preview_event(gfx, event)?;
        self.share_pins(gfx, index)
    }

    /// A controller timer went off; `None` if it is not one of the docks'.
    pub fn timer(&mut self, gfx: &Gfx, id: usize) -> Option<Result<()>> {
        let (slot, base) = dock_timer(id)?;
        // A dock that is gone has nothing left to do.
        let index = self.slot_of(slot)?;
        let result = self.panes[index].timer(gfx, base);
        Some(result.and_then(|()| self.share_pins(gfx, index)))
    }

    pub fn is_menu_open(&self) -> bool {
        self.panes.iter().any(Dock::is_menu_open)
    }

    pub fn menu_closed(&mut self, gfx: &Gfx, choice: Option<usize>) -> Result<()> {
        let Some(index) = self.menu.take().and_then(|slot| self.slot_of(slot)) else {
            return Ok(());
        };
        self.panes[index].menu_closed(gfx, choice)?;
        self.share_pins(gfx, index)
    }

    /// A program from Launchpad is pinned.
    pub fn add_pin(&mut self, gfx: &Gfx, pin: AppPin) -> Result<()> {
        self.primary().add_pin(gfx, pin)?;
        self.share_pins(gfx, 0)
    }

    // ----- every dock -----

    pub fn configure(
        &mut self,
        gfx: &Gfx,
        settings: config::Dock,
        theme: Theme,
        show_launchpad: bool,
    ) -> Result<()> {
        self.settings = settings.clone();
        self.theme = theme;
        self.show_launchpad = show_launchpad;
        for pane in &mut self.panes {
            pane.configure(gfx, settings.clone(), theme, show_launchpad)?;
        }
        Ok(())
    }

    /// `dock.toml` was changed on disk.
    pub fn set_pins(&mut self, gfx: &Gfx, pins: Vec<Pin>) -> Result<()> {
        // Only the first says so in the log.
        self.primary().set_pins(gfx, pins.clone())?;
        for pane in self.panes.iter_mut().skip(1) {
            pane.adopt_pins(gfx, pins.clone())?;
        }
        Ok(())
    }

    pub fn set_custom_icons(&mut self, gfx: &Gfx, icons: Arc<CustomIcons>) -> Result<()> {
        self.custom_icons = icons.clone();
        for pane in &mut self.panes {
            pane.set_custom_icons(gfx, icons.clone())?;
        }
        Ok(())
    }

    pub fn refresh(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            pane.refresh(gfx)?;
        }
        Ok(())
    }

    /// The downloads in the Downloads folder changed.
    pub fn downloads_changed(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            pane.downloads_changed(gfx)?;
        }
        Ok(())
    }

    /// A window flashed to ask for attention.
    pub fn flashed(&mut self, gfx: &Gfx, window: isize) -> Result<()> {
        for pane in &mut self.panes {
            pane.flashed(gfx, window)?;
        }
        Ok(())
    }

    /// The window came to the front.
    pub fn attended(&mut self, gfx: &Gfx, window: isize) -> Result<()> {
        for pane in &mut self.panes {
            pane.attended(gfx, window)?;
        }
        Ok(())
    }

    /// New pictures of folders are ready in the background.
    pub fn piles_ready(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            pane.piles_ready(gfx)?;
        }
        Ok(())
    }

    pub fn trash_changed(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            pane.trash_changed(gfx)?;
        }
        Ok(())
    }

    pub fn update_presence(&mut self) -> Result<()> {
        for pane in &mut self.panes {
            pane.update_presence()?;
        }
        Ok(())
    }

    pub fn hold_visible(&mut self, held: bool) -> Result<()> {
        for pane in &mut self.panes {
            pane.hold_visible(held)?;
        }
        Ok(())
    }

    /// Monitors, resolution or scaling changed.
    pub fn display_changed(&mut self, gfx: &Gfx, displays: Displays) -> Result<()> {
        self.sync_monitors(gfx, displays)?;
        // Every dock is laid out even if one fails; the first failure is reported.
        let mut failed = None;
        for pane in &mut self.panes {
            if let Err(e) = pane.display_changed(gfx) {
                log::error!("dock not laid out after the display change: {e}");
                failed.get_or_insert(e);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    pub fn animating(&self) -> bool {
        self.panes.iter().any(Dock::animating)
    }

    pub fn frame(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            if pane.animating() {
                pane.frame(gfx)?;
            }
        }
        Ok(())
    }

    /// The windows of the docks, so that the minimize animation can pass behind them.
    pub fn windows(&self) -> Vec<isize> {
        self.panes
            .iter()
            .map(|pane| pane.handle_of_window())
            .collect()
    }

    /// Where each window's icon is, for the minimize and restore animation: in the dock on
    /// the monitor the window is on, or in the first dock if that monitor has none.
    pub fn targets(&self) -> Vec<genie::Target> {
        let mut by_window: HashMap<isize, genie::Target> = self.panes[0]
            .targets()
            .into_iter()
            .map(|target| (target.window, target))
            .collect();
        for pane in &self.panes[1..] {
            for target in pane.targets() {
                let on_it = monitors::of_window(HWND(target.window as *mut _))
                    .is_some_and(|monitor| monitor.handle == pane.monitor());
                if on_it {
                    by_window.insert(target.window, target);
                }
            }
        }
        by_window.into_values().collect()
    }

    pub fn icon_theme(&self) -> Option<Arc<IconTheme>> {
        self.panes[0].icon_theme()
    }

    // ----- for screenshots and tests, on the first dock -----

    pub fn preview_pointer(&mut self, gfx: &Gfx, offset: f32) -> Result<()> {
        self.primary().preview_pointer(gfx, offset)
    }

    pub fn peek_on_preview(&mut self) {
        self.primary().peek_on_preview();
    }

    pub fn preview_named(&mut self, gfx: &Gfx, name: &str) -> Result<()> {
        self.primary().preview_named(gfx, name)
    }
}
