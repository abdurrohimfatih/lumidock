//! All the docks: one [`Dock`] per monitor, with the same pins and the same icons. What
//! happens to one (a pin added, a setting changed, a window opened) is passed on to the
//! others; an event is handled by the dock whose window it came from.

use std::sync::Arc;

use common::config;
use common::custom_icons::CustomIcons;
use common::dock_file::{AppPin, Pin};
use shell::icon_theme::IconTheme;
use shell::monitors;
use ui::gfx::Gfx;
use ui::theme::Theme;
use windows::Win32::Foundation::HWND;
use windows::core::Result;

use super::{Dock, DockEvent, PreviewEvent, Request, Seat, dock_timer};
use crate::genie;

pub struct Docks {
    /// The dock of the primary monitor first; the slot of a dock is its index.
    panes: Vec<Dock>,
    /// The dock whose context menu is open.
    menu: Option<usize>,
}

impl Docks {
    pub fn new(
        gfx: &Gfx,
        owner: HWND,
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
            settings,
            theme,
            pins,
            show_launchpad,
        )?;
        Ok(Self {
            panes: vec![primary],
            menu: None,
        })
    }

    fn primary(&mut self) -> &mut Dock {
        &mut self.panes[0]
    }

    fn pane_of(&self, hwnd: isize) -> Option<usize> {
        self.panes.iter().position(|pane| pane.owns(hwnd))
    }

    /// Gives the other docks the pins of dock `from`, which the user may just have changed.
    fn share_pins(&mut self, gfx: &Gfx, from: usize) -> Result<()> {
        if self.panes.len() < 2 {
            return Ok(());
        }
        let pins = self.panes[from].pins().to_vec();
        for (slot, pane) in self.panes.iter_mut().enumerate() {
            if slot != from && pane.pins() != pins {
                pane.adopt_pins(gfx, pins.clone())?;
            }
        }
        Ok(())
    }

    // ----- one dock: whichever the event came from -----

    pub fn handle(&mut self, gfx: &Gfx, hwnd: isize, event: DockEvent) -> Result<Option<Request>> {
        let Some(slot) = self.pane_of(hwnd) else {
            return Ok(None);
        };
        let request = self.panes[slot].handle(gfx, event)?;
        if request.is_some() {
            self.menu = Some(slot);
        }
        self.share_pins(gfx, slot)?;
        Ok(request)
    }

    pub fn preview_event(&mut self, gfx: &Gfx, hwnd: isize, event: PreviewEvent) -> Result<()> {
        let Some(slot) = self.pane_of(hwnd) else {
            return Ok(());
        };
        self.panes[slot].preview_event(gfx, event)?;
        self.share_pins(gfx, slot)
    }

    /// A controller timer went off; false if it is not one of the docks'.
    pub fn timer(&mut self, gfx: &Gfx, id: usize) -> Option<Result<()>> {
        let (slot, base) = dock_timer(id)?;
        // A dock that is gone has nothing left to do.
        let pane = self.panes.get_mut(slot)?;
        let result = pane.timer(gfx, base);
        Some(result.and_then(|()| self.share_pins(gfx, slot)))
    }

    pub fn is_menu_open(&self) -> bool {
        self.panes.iter().any(Dock::is_menu_open)
    }

    pub fn menu_closed(&mut self, gfx: &Gfx, choice: Option<usize>) -> Result<()> {
        let Some(slot) = self.menu.take().filter(|&slot| slot < self.panes.len()) else {
            return Ok(());
        };
        self.panes[slot].menu_closed(gfx, choice)?;
        self.share_pins(gfx, slot)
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

    /// Resolution or scaling changed.
    pub fn display_changed(&mut self, gfx: &Gfx) -> Result<()> {
        for pane in &mut self.panes {
            pane.display_changed(gfx)?;
        }
        Ok(())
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

    /// Where each window's icon is, for the minimize and restore animation.
    pub fn targets(&self) -> Vec<genie::Target> {
        self.panes[0].targets()
    }

    pub fn icon_theme(&self) -> Option<Arc<IconTheme>> {
        self.panes[0].icon_theme()
    }

    // ----- for screenshots and tests, on the primary dock -----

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
