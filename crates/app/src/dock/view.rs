//! The visuals of one dock item.

use std::time::Duration;

use ui::anim::{self, Property};
use ui::gfx::Gfx;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::{Interface, Result};
use windows_numerics::{Vector2, Vector3};

/// Used when the pointer enters or leaves and when items move, never while tracking.
pub const GLIDE: Duration = Duration::from_millis(110);

pub struct Glides {
    offset: ImplicitAnimationCollection,
    both: ImplicitAnimationCollection,
}

impl Glides {
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let c = &gfx.compositor;
        Ok(Self {
            offset: anim::collection(c, &[Property::Offset], GLIDE)?,
            both: anim::collection(c, &[Property::Offset, Property::Size], GLIDE)?,
        })
    }
}

/// ```text
/// slot            moved by layout
/// ├─ hopper       moved by the launch bounce
/// │  ├─ picture   icon or separator line, resized by magnification
/// │  └─ badge     red dot on the icon's corner: the app asks for attention
/// └─ dot          running indicator
/// ```
pub struct View {
    pub slot: ContainerVisual,
    hopper: ContainerVisual,
    picture: SpriteVisual,
    badge: SpriteVisual,
    dot: SpriteVisual,
    bouncing: bool,
}

fn offset(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

impl View {
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let c = &gfx.compositor;
        let slot = c.CreateContainerVisual()?;
        let hopper = c.CreateContainerVisual()?;
        let picture = c.CreateSpriteVisual()?;
        let badge = c.CreateSpriteVisual()?;
        let dot = c.CreateSpriteVisual()?;
        badge.SetIsVisible(false)?;
        hopper.Children()?.InsertAtTop(&picture)?;
        hopper.Children()?.InsertAtTop(&badge)?;
        slot.Children()?.InsertAtTop(&hopper)?;
        slot.Children()?.InsertAtTop(&dot)?;
        Ok(Self {
            slot,
            hopper,
            picture,
            badge,
            dot,
            bouncing: false,
        })
    }

    /// Whether moves and size changes glide (true) or happen at once (false). Switch on
    /// only after the first placement, so new items do not fly in from the corner.
    pub fn set_gliding(&self, glides: Option<&Glides>) -> Result<()> {
        anim::apply(&self.slot, glides.map(|g| &g.offset))?;
        anim::apply(&self.picture, glides.map(|g| &g.both))?;
        anim::apply(&self.badge, glides.map(|g| &g.both))?;
        anim::apply(&self.dot, glides.map(|g| &g.offset))
    }

    pub fn set_picture(&self, brush: &CompositionSurfaceBrush) -> Result<()> {
        self.picture.SetBrush(brush)
    }

    /// An icon of side `size` whose top-left is at (`x`, `y`); the dot goes `drop`
    /// pixels below the icon.
    pub fn place_icon(&self, x: f32, y: f32, size: f32, dot_size: f32, drop: f32) -> Result<()> {
        self.slot.SetOffset(offset(x, y))?;
        self.picture.SetOffset(offset(0.0, 0.0))?;
        self.picture.SetSize(Vector2 { X: size, Y: size })?;
        // Sticks out of the icon's top right corner, growing with it.
        let badge = (size * 0.34).round().max(8.0);
        self.badge.SetSize(Vector2 { X: badge, Y: badge })?;
        self.badge
            .SetOffset(offset(size - badge * 0.7, -badge * 0.3))?;
        self.dot.SetSize(Vector2 {
            X: dot_size,
            Y: dot_size,
        })?;
        self.dot
            .SetOffset(offset((size - dot_size) / 2.0, size + drop))
    }

    pub fn place_separator(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        line: f32,
    ) -> Result<()> {
        self.slot.SetOffset(offset(x, y))?;
        self.picture.SetOffset(offset((width - line) / 2.0, 0.0))?;
        self.picture.SetSize(Vector2 { X: line, Y: height })
    }

    pub fn fill_separator(&self, gfx: &Gfx, color: Color) -> Result<()> {
        let faint = Color { A: 70, ..color };
        self.picture
            .SetBrush(&gfx.compositor.CreateColorBrushWithColor(faint)?)
    }

    pub fn set_running(&self, dot: Option<&CompositionSurfaceBrush>) -> Result<()> {
        match dot {
            Some(brush) => {
                self.dot.SetBrush(brush)?;
                self.dot.SetIsVisible(true)
            }
            None => self.dot.SetIsVisible(false),
        }
    }

    /// The red dot of an app that asks for attention, or none.
    pub fn set_badge(&self, brush: Option<&CompositionSurfaceBrush>) -> Result<()> {
        match brush {
            Some(brush) => {
                self.badge.SetBrush(brush)?;
                self.badge.SetIsVisible(true)
            }
            None => self.badge.SetIsVisible(false),
        }
    }

    pub fn set_pressed(&self, pressed: bool) -> Result<()> {
        self.picture.SetOpacity(if pressed { 0.65 } else { 1.0 })
    }

    pub fn set_bouncing(&mut self, gfx: &Gfx, height: Option<f32>) -> Result<()> {
        match height {
            Some(height) if !self.bouncing => {
                anim::start_bounce(&gfx.compositor, &self.hopper.cast()?, height)?;
                self.bouncing = true;
            }
            None if self.bouncing => {
                anim::stop_bounce(&self.hopper.cast()?)?;
                self.bouncing = false;
            }
            _ => {}
        }
        Ok(())
    }
}
