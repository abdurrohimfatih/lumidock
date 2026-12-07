//! What a panel is made of, where each piece goes, and what is under the pointer.
//! Pure: no drawing happens here.

use ui::symbol::Symbol;

#[derive(Debug, Clone, PartialEq)]
pub struct Tile<A> {
    pub glyph: Symbol,
    pub title: String,
    pub subtitle: String,
    pub on: bool,
    /// Clicking the round icon.
    pub toggle: A,
    /// Clicking the rest of the tile.
    pub open: A,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Round<A> {
    pub glyph: Symbol,
    pub caption: &'static str,
    pub on: bool,
    pub action: A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliderId {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Widget<A> {
    /// The page's heading, optionally with an on/off switch.
    Title {
        text: String,
        switch: Option<(bool, A)>,
    },
    Section(String),
    /// Two to a line.
    Tiles(Vec<Tile<A>>),
    /// Small round buttons, up to four to a line.
    Rounds(Vec<Round<A>>),
    Slider {
        id: SliderId,
        title: &'static str,
        glyph: Symbol,
        /// 0.0 to 1.0.
        value: f32,
        /// Clicking the heading, e.g. to see output devices.
        open: Option<A>,
    },
    Row {
        label: String,
        detail: String,
        checked: bool,
        /// Small pictures at the right end, after the detail.
        marks: Vec<Symbol>,
        /// A round picture before the label: lit when `checked`, instead of the tick.
        badge: Option<Symbol>,
        action: Option<A>,
    },
    Media {
        title: String,
        artist: String,
        playing: bool,
        previous: A,
        toggle: A,
        next: A,
    },
}

/// A rectangle in panel pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// What a point on the panel does.
#[derive(Debug, Clone, PartialEq)]
pub enum Zone<A> {
    Act(A),
    /// Dragging sets a value; the track runs from `from` to `to`.
    Slide {
        id: SliderId,
        from: f32,
        to: f32,
    },
}

/// One thing to draw. Indices refer to the widget list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub widget: usize,
    /// Position within a `Tiles` or `Rounds` widget.
    pub part: usize,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout<A> {
    pub width: f32,
    pub height: f32,
    /// Rounded backgrounds grouping the controls.
    pub cards: Vec<Rect>,
    pub items: Vec<Placed>,
    /// Later zones lie on top of earlier ones.
    pub zones: Vec<(Rect, Zone<A>)>,
}

impl<A: Clone> Layout<A> {
    pub fn hit(&self, x: f32, y: f32) -> Option<&(Rect, Zone<A>)> {
        self.zones
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
    }
}

/// The value a pointer at `x` selects on a track.
pub fn slider_value(x: f32, from: f32, to: f32) -> f32 {
    if to <= from {
        return 0.0;
    }
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// Logical sizes; the renderer uses the same ones for the details inside a widget.
pub mod size {
    pub const WIDTH: f32 = 320.0;
    pub const MARGIN: f32 = 12.0;
    pub const GAP: f32 = 10.0;
    pub const PADDING: f32 = 10.0;
    pub const TITLE: f32 = 30.0;
    pub const SECTION: f32 = 18.0;
    pub const TILE: f32 = 56.0;
    pub const ROUND: f32 = 64.0;
    pub const SLIDER: f32 = 60.0;
    pub const TRACK: f32 = 22.0;
    pub const ROW: f32 = 32.0;
    pub const MEDIA: f32 = 62.0;
    pub const BUTTON: f32 = 30.0;
    pub const CIRCLE: f32 = 32.0;
    pub const SWITCH_WIDTH: f32 = 40.0;
    pub const SWITCH_HEIGHT: f32 = 22.0;
}

pub fn layout<A: Clone>(widgets: &[Widget<A>], scale: f32) -> Layout<A> {
    let px = |v: f32| (v * scale).round();
    let width = px(size::WIDTH);
    let (margin, gap, pad) = (px(size::MARGIN), px(size::GAP), px(size::PADDING));
    let inner = width - 2.0 * margin;
    let mut cards = Vec::new();
    let mut items = Vec::new();
    let mut zones = Vec::new();
    let mut y = margin;
    // The card collecting consecutive rows.
    let mut rows: Option<Rect> = None;

    for (index, widget) in widgets.iter().enumerate() {
        let is_row = matches!(widget, Widget::Row { .. });
        if !is_row && let Some(card) = rows.take() {
            cards.push(card);
            y = card.y + card.height + gap;
        }
        let rect = |x: f32, y: f32, width: f32, height: f32| Rect {
            x,
            y,
            width,
            height,
        };
        let mut place = |part: usize, rect: Rect| {
            items.push(Placed {
                widget: index,
                part,
                rect,
            })
        };
        match widget {
            Widget::Title { switch, .. } => {
                let area = rect(margin, y, inner, px(size::TITLE));
                place(0, area);
                if let Some((_, action)) = switch {
                    let w = px(size::SWITCH_WIDTH);
                    let target = rect(area.x + area.width - w, area.y, w, area.height);
                    zones.push((target, Zone::Act(action.clone())));
                }
                y += area.height + gap;
            }
            Widget::Section(_) => {
                let area = rect(margin + pad, y, inner - 2.0 * pad, px(size::SECTION));
                place(0, area);
                y += area.height + px(4.0);
            }
            Widget::Tiles(tiles) => {
                let half = ((inner - gap) / 2.0).floor();
                let high = px(size::TILE);
                for (part, tile) in tiles.iter().enumerate() {
                    let x = margin + (part % 2) as f32 * (half + gap);
                    let area = rect(x, y + (part / 2) as f32 * (high + gap), half, high);
                    cards.push(area);
                    place(part, area);
                    zones.push((area, Zone::Act(tile.open.clone())));
                    // Same margin on both sides of the icon, as it is drawn.
                    let circle = px(size::CIRCLE) + 2.0 * pad;
                    let icon = rect(area.x, area.y, circle, area.height);
                    zones.push((icon, Zone::Act(tile.toggle.clone())));
                }
                y += tiles.len().div_ceil(2) as f32 * (high + gap);
            }
            Widget::Rounds(rounds) => {
                let area = rect(margin, y, inner, px(size::ROUND));
                cards.push(area);
                let cell = (inner / rounds.len().max(1) as f32).floor();
                for (part, round) in rounds.iter().enumerate() {
                    let target = rect(area.x + part as f32 * cell, area.y, cell, area.height);
                    place(part, target);
                    zones.push((target, Zone::Act(round.action.clone())));
                }
                y += area.height + gap;
            }
            Widget::Slider { id, open, .. } => {
                let area = rect(margin, y, inner, px(size::SLIDER));
                cards.push(area);
                place(0, area);
                if let Some(action) = open {
                    let heading = rect(area.x, area.y, area.width, area.height / 2.0);
                    zones.push((heading, Zone::Act(action.clone())));
                }
                let track = px(size::TRACK);
                let (from, to) = (area.x + pad, area.x + area.width - pad);
                let target = rect(from, area.y + area.height - pad - track, to - from, track);
                // The knob's centre travels between half a knob from either end.
                zones.push((
                    target,
                    Zone::Slide {
                        id: *id,
                        from: from + track / 2.0,
                        to: to - track / 2.0,
                    },
                ));
                y += area.height + gap;
            }
            Widget::Row { action, .. } => {
                let card = rows.get_or_insert(rect(margin, y, inner, pad));
                let area = rect(
                    margin,
                    card.y + card.height - pad / 2.0,
                    inner,
                    px(size::ROW),
                );
                card.height += area.height;
                place(0, area);
                if let Some(action) = action {
                    zones.push((area, Zone::Act(action.clone())));
                }
            }
            Widget::Media {
                previous,
                toggle,
                next,
                ..
            } => {
                let area = rect(margin, y, inner, px(size::MEDIA));
                cards.push(area);
                place(0, area);
                let button = px(size::BUTTON);
                let top = area.y + (area.height - button) / 2.0;
                for (from_right, action) in [(0.0, next), (1.0, toggle), (2.0, previous)] {
                    let x = area.x + area.width - pad - button * (from_right + 1.0);
                    zones.push((rect(x, top, button, button), Zone::Act(action.clone())));
                }
                y += area.height + gap;
            }
        }
    }
    if let Some(card) = rows {
        cards.push(card);
        y = card.y + card.height + gap;
    }
    Layout {
        width,
        // The last gap becomes the bottom margin.
        height: (y - gap + margin).max(2.0 * margin),
        cards,
        items,
        zones,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(name: &str) -> Tile<String> {
        Tile {
            glyph: Symbol::Gear,
            title: name.into(),
            subtitle: String::new(),
            on: false,
            toggle: format!("toggle {name}"),
            open: format!("open {name}"),
        }
    }

    fn row(action: &str) -> Widget<String> {
        Widget::Row {
            label: action.into(),
            detail: String::new(),
            checked: false,
            marks: Vec::new(),
            badge: None,
            action: Some(action.into()),
        }
    }

    fn action_at(l: &Layout<String>, x: f32, y: f32) -> Option<&str> {
        match &l.hit(x, y)?.1 {
            Zone::Act(a) => Some(a),
            Zone::Slide { .. } => Some("slide"),
        }
    }

    #[test]
    fn tiles_pair_up_and_their_icon_toggles() {
        let l = layout(&[Widget::Tiles(vec![tile("a"), tile("b"), tile("c")])], 1.0);
        let rects: Vec<Rect> = l.items.iter().map(|p| p.rect).collect();
        assert_eq!(rects[0].y, rects[1].y);
        assert!(rects[1].x > rects[0].x + rects[0].width);
        assert!(rects[2].y > rects[0].y);
        let first = rects[0];
        assert_eq!(
            action_at(&l, first.x + 20.0, first.y + 28.0),
            Some("toggle a")
        );
        assert_eq!(
            action_at(&l, first.x + 100.0, first.y + 28.0),
            Some("open a")
        );
        assert_eq!(l.height, rects[2].y + rects[2].height + size::MARGIN);
    }

    #[test]
    fn consecutive_rows_share_one_card_without_overlapping() {
        let l = layout(
            &[row("a"), row("b"), Widget::Section("s".into()), row("c")],
            1.0,
        );
        assert_eq!(l.cards.len(), 2);
        let (a, b) = (l.items[0].rect, l.items[1].rect);
        assert_eq!(b.y, a.y + a.height);
        assert!(a.y >= l.cards[0].y && b.y + b.height <= l.cards[0].y + l.cards[0].height);
        assert!(l.items[2].rect.y >= l.cards[0].y + l.cards[0].height);
        assert_eq!(action_at(&l, a.x + 5.0, b.y + 1.0), Some("b"));
    }

    #[test]
    fn slider_track_maps_to_the_whole_range() {
        let slider: Widget<String> = Widget::Slider {
            id: SliderId::Volume,
            title: "v",
            glyph: Symbol::Gear,
            value: 0.5,
            open: Some("outputs".into()),
        };
        let l = layout(&[slider], 1.25);
        let (rect, zone) = l.zones.last().unwrap().clone();
        let Zone::Slide { from, to, .. } = zone else {
            panic!("no slider zone");
        };
        assert!(from > rect.x && to < rect.x + rect.width);
        assert_eq!(slider_value(rect.x, from, to), 0.0);
        assert_eq!(slider_value(rect.x + rect.width, from, to), 1.0);
        assert!((slider_value((from + to) / 2.0, from, to) - 0.5).abs() < 1e-6);
        assert_eq!(slider_value(5.0, 3.0, 3.0), 0.0);
        let card = l.cards[0];
        assert_eq!(action_at(&l, card.x + 40.0, card.y + 6.0), Some("outputs"));
    }

    #[test]
    fn switch_media_buttons_and_empty_panel() {
        let widgets: Vec<Widget<String>> = vec![
            Widget::Title {
                text: "t".into(),
                switch: Some((true, "off".into())),
            },
            Widget::Media {
                title: "s".into(),
                artist: String::new(),
                playing: false,
                previous: "previous".into(),
                toggle: "toggle".into(),
                next: "next".into(),
            },
        ];
        let l = layout(&widgets, 1.0);
        let title = l.items[0].rect;
        let right = title.x + title.width - 5.0;
        assert_eq!(action_at(&l, right, title.y + 5.0), Some("off"));
        assert_eq!(action_at(&l, title.x + 5.0, title.y + 5.0), None);
        let media = l.items[1].rect;
        let middle = media.y + media.height / 2.0;
        let end = media.x + media.width - size::PADDING;
        assert_eq!(action_at(&l, end - 5.0, middle), Some("next"));
        assert_eq!(action_at(&l, end - 35.0, middle), Some("toggle"));
        assert_eq!(action_at(&l, end - 65.0, middle), Some("previous"));
        assert_eq!(layout::<String>(&[], 1.0).height, 2.0 * size::MARGIN);
    }
}
