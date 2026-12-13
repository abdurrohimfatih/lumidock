//! What a panel is made of, where each piece goes, and what is under the pointer.
//! Pure: no drawing happens here.

use ui::symbol::Symbol;

use super::calendar::MonthView;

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
        /// Faint words at the right end, where there is no switch.
        detail: String,
        switch: Option<(bool, A)>,
    },
    Section(String),
    /// Capsules two columns wide. Only in [`modules`].
    Tiles(Vec<Tile<A>>),
    /// Circles one column wide. Only in [`modules`].
    Rounds(Vec<Round<A>>),
    Slider {
        id: SliderId,
        title: &'static str,
        /// The pictures at the low and the high end of the track.
        ends: (Symbol, Symbol),
        /// 0.0 to 1.0.
        value: f32,
        /// Clicking the heading, e.g. to see output devices. Only in [`modules`].
        open: Option<A>,
        /// Clicking the picture at the low end.
        low: Option<A>,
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
    /// A month of the calendar, with buttons to move about.
    Month {
        view: MonthView,
        previous: A,
        today: A,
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

/// A rounded background grouping controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub rect: Rect,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout<A> {
    pub width: f32,
    pub height: f32,
    /// Whether each card is a module of glass of its own, with nothing behind them.
    pub floating: bool,
    pub cards: Vec<Card>,
    /// Thin lines that part a panel's sections.
    pub lines: Vec<Rect>,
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
    /// As wide as the four columns of the modules.
    pub const WIDTH: f32 = 296.0;
    /// Around a panel's rows, so their highlight stops short of the edge.
    pub const MARGIN: f32 = 6.0;
    /// From a row's edge to what is in it.
    pub const INSET: f32 = 8.0;
    pub const PADDING: f32 = 10.0;
    pub const TITLE: f32 = 32.0;
    pub const SECTION: f32 = 18.0;
    pub const SLIDER: f32 = 64.0;
    /// The height of the part of a slider's track that takes the pointer.
    pub const TRACK: f32 = 22.0;
    /// The line drawn in it, and the knob that rides the line.
    pub const LINE: f32 = 6.0;
    pub const KNOB_WIDTH: f32 = 24.0;
    pub const KNOB_HEIGHT: f32 = 16.0;
    /// The room for the picture at either end of a track.
    pub const END: f32 = 16.0;
    /// A row with a round picture, and one of words only.
    pub const ROW: f32 = 34.0;
    pub const PLAIN_ROW: f32 = 28.0;
    pub const ROW_CIRCLE: f32 = 26.0;
    /// The slider of a panel.
    pub const SLIDER_ROW: f32 = 34.0;
    pub const MEDIA: f32 = 56.0;
    /// A month: its name and buttons, the names of the weekdays, then six weeks.
    pub const MONTH_HEAD: f32 = 28.0;
    pub const WEEKDAYS: f32 = 20.0;
    pub const WEEK: f32 = 30.0;
    pub const MONTH: f32 = MONTH_HEAD + WEEKDAYS + 6.0 * WEEK;
    pub const MONTH_BUTTON: f32 = 26.0;
    pub const BUTTON: f32 = 30.0;
    pub const CIRCLE: f32 = 32.0;
    pub const SWITCH_WIDTH: f32 = 40.0;
    pub const SWITCH_HEIGHT: f32 = 22.0;
    /// One square of the module grid, and the space between two.
    pub const CELL: f32 = 68.0;
    pub const CELL_GAP: f32 = 8.0;
    /// Corners of the modules that are not capsules or circles.
    pub const MODULE_RADIUS: f32 = 22.0;
}

const COLUMNS: usize = 4;

/// Where a slider's track lies in its card.
fn track(area: Rect, scale: f32) -> Rect {
    let px = |v: f32| (v * scale).round();
    let inset = px(size::PADDING) + px(size::END) + px(6.0);
    let height = px(size::TRACK);
    Rect {
        x: area.x + inset,
        y: area.y + area.height - px(8.0) - height,
        width: area.width - 2.0 * inset,
        height,
    }
}

/// The heading that opens a page, the track that is dragged and the picture before it.
fn slider_zones<A: Clone>(
    zones: &mut Vec<(Rect, Zone<A>)>,
    area: Rect,
    scale: f32,
    id: SliderId,
    open: &Option<A>,
    low: &Option<A>,
) {
    if let Some(action) = open {
        let heading = Rect {
            height: area.height / 2.0,
            ..area
        };
        zones.push((heading, Zone::Act(action.clone())));
    }
    let target = track(area, scale);
    if let Some(action) = low {
        let px = |v: f32| (v * scale).round();
        let picture = Rect {
            x: area.x + px(size::PADDING) - px(3.0),
            y: target.y,
            width: px(size::END) + px(6.0),
            height: target.height,
        };
        zones.push((picture, Zone::Act(action.clone())));
    }
    // The knob's centre travels between half a knob from either end.
    let half = (size::KNOB_WIDTH * scale).round() / 2.0;
    zones.push((
        target,
        Zone::Slide {
            id,
            from: target.x + half,
            to: target.x + target.width - half,
        },
    ));
}

/// The first place, row by row, where `columns` x `rows` squares of the grid are free.
/// Returns its column and row, and marks it taken.
fn free_place(taken: &mut Vec<[bool; COLUMNS]>, columns: usize, rows: usize) -> (usize, usize) {
    let mut row = 0;
    loop {
        let found = (0..=COLUMNS - columns).find(|&column| {
            (row..row + rows).all(|r| {
                taken
                    .get(r)
                    .is_none_or(|line| !line[column..column + columns].contains(&true))
            })
        });
        if let Some(column) = found {
            taken.resize(taken.len().max(row + rows), [false; COLUMNS]);
            for line in &mut taken[row..row + rows] {
                line[column..column + columns].fill(true);
            }
            return (column, row);
        }
        row += 1;
    }
}

/// The overview: no panel behind, each control a module of glass of its own on a grid of
/// four columns. A tile takes two squares, the song two by two, a circle one; each goes to
/// the first free place, and the sliders follow below, the whole width.
pub fn modules<A: Clone>(widgets: &[Widget<A>], scale: f32) -> Layout<A> {
    let px = |v: f32| (v * scale).round();
    let (cell, gap) = (px(size::CELL), px(size::CELL_GAP));
    let span = |count: usize| count as f32 * (cell + gap) - gap;
    let width = span(COLUMNS);
    let radius = px(size::MODULE_RADIUS);
    let mut cards = Vec::new();
    let mut items = Vec::new();
    let mut zones = Vec::new();
    let mut taken = Vec::new();
    let mut module = |columns: usize, rows: usize| {
        let (column, row) = free_place(&mut taken, columns, rows);
        Rect {
            x: column as f32 * (cell + gap),
            y: row as f32 * (cell + gap),
            width: span(columns),
            height: span(rows),
        }
    };
    // Where the next slider goes: under everything placed so far.
    let mut y: f32 = 0.0;

    for (index, widget) in widgets.iter().enumerate() {
        let mut place = |part: usize, rect: Rect| {
            items.push(Placed {
                widget: index,
                part,
                rect,
            })
        };
        match widget {
            Widget::Tiles(tiles) => {
                for (part, tile) in tiles.iter().enumerate() {
                    let area = module(2, 1);
                    y = y.max(area.y + area.height + gap);
                    cards.push(Card {
                        rect: area,
                        radius: area.height / 2.0,
                    });
                    place(part, area);
                    zones.push((area, Zone::Act(tile.open.clone())));
                    // The round icon and a little around it.
                    let side = px(size::CIRCLE) + px(12.0);
                    let icon = Rect {
                        x: area.x + px(6.0),
                        y: area.y + (area.height - side) / 2.0,
                        width: side,
                        height: side,
                    };
                    zones.push((icon, Zone::Act(tile.toggle.clone())));
                }
            }
            Widget::Rounds(rounds) => {
                for (part, round) in rounds.iter().enumerate() {
                    let area = module(1, 1);
                    y = y.max(area.y + area.height + gap);
                    cards.push(Card {
                        rect: area,
                        radius: area.width / 2.0,
                    });
                    place(part, area);
                    zones.push((area, Zone::Act(round.action.clone())));
                }
            }
            Widget::Media {
                previous,
                toggle,
                next,
                ..
            } => {
                let area = module(2, 2);
                y = y.max(area.y + area.height + gap);
                cards.push(Card { rect: area, radius });
                place(0, area);
                let button = px(size::BUTTON);
                let left = area.x + ((area.width - 3.0 * button) / 2.0).round();
                let top = area.y + area.height - px(12.0) - button;
                for (n, action) in [previous, toggle, next].into_iter().enumerate() {
                    let target = Rect {
                        x: left + n as f32 * button,
                        y: top,
                        width: button,
                        height: button,
                    };
                    zones.push((target, Zone::Act(action.clone())));
                }
            }
            Widget::Slider { id, open, low, .. } => {
                let area = Rect {
                    x: 0.0,
                    y,
                    width,
                    height: px(size::SLIDER),
                };
                cards.push(Card { rect: area, radius });
                place(0, area);
                slider_zones(&mut zones, area, scale, *id, open, low);
                y += area.height + gap;
            }
            // A panel's own furniture.
            Widget::Title { .. }
            | Widget::Section(_)
            | Widget::Row { .. }
            | Widget::Month { .. } => {}
        }
    }
    Layout {
        width,
        height: (y - gap).max(cell),
        floating: true,
        cards,
        lines: Vec::new(),
        items,
        zones,
    }
}

/// A panel: one widget under the other, flat on its glass as a menu of macOS is.
pub fn layout<A: Clone>(widgets: &[Widget<A>], scale: f32) -> Layout<A> {
    let px = |v: f32| (v * scale).round();
    let width = px(size::WIDTH);
    let (margin, inset) = (px(size::MARGIN), px(size::INSET));
    let inner = width - 2.0 * margin;
    let mut lines = Vec::new();
    let mut items = Vec::new();
    let mut zones = Vec::new();
    let mut y = margin;

    for (index, widget) in widgets.iter().enumerate() {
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
                    let x = area.x + area.width - inset - w;
                    zones.push((rect(x, area.y, w, area.height), Zone::Act(action.clone())));
                }
                y += area.height;
            }
            // A line, and the caption under it if there is one.
            Widget::Section(caption) => {
                let wide = inner - 2.0 * inset;
                lines.push(rect(margin + inset, y + px(5.0), wide, px(1.0).max(1.0)));
                y += px(11.0);
                if !caption.is_empty() {
                    let area = rect(margin + inset, y, wide, px(size::SECTION));
                    place(0, area);
                    y += area.height;
                }
            }
            // Only among the modules.
            Widget::Tiles(_) | Widget::Rounds(_) => {}
            Widget::Slider { id, low, .. } => {
                let area = rect(margin, y, inner, px(size::SLIDER_ROW));
                place(0, area);
                slider_zones(&mut zones, area, scale, *id, &None, low);
                y += area.height;
            }
            Widget::Row { badge, action, .. } => {
                let high = if badge.is_some() {
                    size::ROW
                } else {
                    size::PLAIN_ROW
                };
                let area = rect(margin, y, inner, px(high));
                place(0, area);
                if let Some(action) = action {
                    zones.push((area, Zone::Act(action.clone())));
                }
                y += area.height;
            }
            Widget::Media {
                previous,
                toggle,
                next,
                ..
            } => {
                let area = rect(margin, y, inner, px(size::MEDIA));
                place(0, area);
                let button = px(size::BUTTON);
                let top = area.y + (area.height - button) / 2.0;
                for (from_right, action) in [(0.0, next), (1.0, toggle), (2.0, previous)] {
                    let x = area.x + area.width - inset - button * (from_right + 1.0);
                    zones.push((rect(x, top, button, button), Zone::Act(action.clone())));
                }
                y += area.height;
            }
            Widget::Month {
                previous,
                today,
                next,
                ..
            } => {
                let area = rect(margin, y, inner, px(size::MONTH));
                place(0, area);
                let button = px(size::MONTH_BUTTON);
                let left = area.x + area.width - inset - 3.0 * button;
                let top = area.y + ((px(size::MONTH_HEAD) - button) / 2.0).round();
                for (n, action) in [previous, today, next].into_iter().enumerate() {
                    let x = left + n as f32 * button;
                    zones.push((rect(x, top, button, button), Zone::Act(action.clone())));
                }
                y += area.height;
            }
        }
    }
    Layout {
        width,
        height: y + margin,
        floating: false,
        cards: Vec::new(),
        lines,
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

    fn round(name: &str) -> Round<String> {
        Round {
            glyph: Symbol::Gear,
            on: false,
            action: name.into(),
        }
    }

    fn song() -> Widget<String> {
        Widget::Media {
            title: "s".into(),
            artist: String::new(),
            playing: false,
            previous: "previous".into(),
            toggle: "toggle".into(),
            next: "next".into(),
        }
    }

    #[test]
    fn modules_fill_the_grid_around_the_song() {
        let l = modules(
            &[
                Widget::Tiles(vec![tile("a")]),
                song(),
                Widget::Tiles(vec![tile("b"), tile("c")]),
                Widget::Rounds(vec![round("d"), round("e"), round("f")]),
            ],
            1.0,
        );
        let at: Vec<(f32, f32)> = l.items.iter().map(|p| (p.rect.x, p.rect.y)).collect();
        let step = size::CELL + size::CELL_GAP;
        let grid = |column: f32, row: f32| (column * step, row * step);
        assert_eq!(
            at,
            [
                grid(0.0, 0.0),
                grid(2.0, 0.0),
                grid(0.0, 1.0),
                grid(0.0, 2.0),
                grid(2.0, 2.0),
                grid(3.0, 2.0),
                grid(0.0, 3.0),
            ]
        );
        assert!(l.floating);
        assert_eq!(l.cards.len(), l.items.len());
        // The song is as high as the two tiles beside it.
        assert_eq!(l.items[1].rect.height, l.items[2].rect.y + size::CELL);
        assert_eq!(l.height, 3.0 * step + size::CELL);
    }

    #[test]
    fn a_tile_icon_toggles_and_the_rest_of_it_opens() {
        let l = modules(&[Widget::Tiles(vec![tile("a")])], 1.0);
        let area = l.items[0].rect;
        let middle = area.y + area.height / 2.0;
        assert_eq!(action_at(&l, area.x + 20.0, middle), Some("toggle a"));
        assert_eq!(action_at(&l, area.x + 100.0, middle), Some("open a"));
    }

    #[test]
    fn the_song_module_has_its_buttons_in_a_row_at_the_foot() {
        let l = modules(&[song()], 1.0);
        let area = l.items[0].rect;
        let y = area.y + area.height - 12.0 - size::BUTTON / 2.0;
        let middle = area.x + area.width / 2.0;
        assert_eq!(action_at(&l, middle - size::BUTTON, y), Some("previous"));
        assert_eq!(action_at(&l, middle, y), Some("toggle"));
        assert_eq!(action_at(&l, middle + size::BUTTON, y), Some("next"));
    }

    #[test]
    fn rows_stack_without_overlapping_and_a_section_draws_a_line() {
        let l = layout(
            &[row("a"), row("b"), Widget::Section("s".into()), row("c")],
            1.0,
        );
        assert!(l.cards.is_empty());
        let (a, b) = (l.items[0].rect, l.items[1].rect);
        assert_eq!(b.y, a.y + a.height);
        let line = l.lines[0];
        assert!(line.y > b.y + b.height && line.y < l.items[2].rect.y);
        assert_eq!(action_at(&l, a.x + 5.0, b.y + 1.0), Some("b"));
    }

    #[test]
    fn a_month_has_its_buttons_at_the_right_of_its_name() {
        let month: Widget<String> = Widget::Month {
            view: MonthView::default(),
            previous: "back".into(),
            today: "now".into(),
            next: "on".into(),
        };
        let l = layout(&[month], 1.0);
        let area = l.items[0].rect;
        let end = area.x + area.width - size::INSET;
        let y = area.y + size::MONTH_HEAD / 2.0;
        let button = size::MONTH_BUTTON;
        assert_eq!(action_at(&l, end - 0.5 * button, y), Some("on"));
        assert_eq!(action_at(&l, end - 1.5 * button, y), Some("now"));
        assert_eq!(action_at(&l, end - 2.5 * button, y), Some("back"));
        assert_eq!(action_at(&l, area.x + 20.0, y), None);
        assert_eq!(l.height, size::MONTH + 2.0 * size::MARGIN);
    }

    #[test]
    fn slider_track_maps_to_the_whole_range() {
        let slider: Widget<String> = Widget::Slider {
            id: SliderId::Volume,
            title: "v",
            ends: (Symbol::Gear, Symbol::Gear),
            value: 0.5,
            open: Some("outputs".into()),
            low: Some("mute".into()),
        };
        let l = modules(&[slider], 1.25);
        let (rect, zone) = l.zones.last().unwrap().clone();
        let Zone::Slide { from, to, .. } = zone else {
            panic!("no slider zone");
        };
        assert!(from > rect.x && to < rect.x + rect.width);
        assert_eq!(slider_value(rect.x, from, to), 0.0);
        assert_eq!(slider_value(rect.x + rect.width, from, to), 1.0);
        assert!((slider_value((from + to) / 2.0, from, to) - 0.5).abs() < 1e-6);
        assert_eq!(slider_value(5.0, 3.0, 3.0), 0.0);
        let card = l.cards[0].rect;
        assert_eq!(action_at(&l, card.x + 40.0, card.y + 6.0), Some("outputs"));
        // The picture before the track, clear of it.
        let picture = card.x + size::PADDING * 1.25 + 8.0;
        assert_eq!(action_at(&l, picture, rect.y + 5.0), Some("mute"));
    }

    #[test]
    fn switch_media_buttons_and_empty_panel() {
        let widgets: Vec<Widget<String>> = vec![
            Widget::Title {
                text: "t".into(),
                detail: String::new(),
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
        let right = title.x + title.width - size::INSET - 5.0;
        assert_eq!(action_at(&l, right, title.y + 5.0), Some("off"));
        assert_eq!(action_at(&l, title.x + 5.0, title.y + 5.0), None);
        let media = l.items[1].rect;
        let middle = media.y + media.height / 2.0;
        let end = media.x + media.width - size::INSET;
        assert_eq!(action_at(&l, end - 5.0, middle), Some("next"));
        assert_eq!(action_at(&l, end - 35.0, middle), Some("toggle"));
        assert_eq!(action_at(&l, end - 65.0, middle), Some("previous"));
        assert_eq!(layout::<String>(&[], 1.0).height, 2.0 * size::MARGIN);
    }
}
