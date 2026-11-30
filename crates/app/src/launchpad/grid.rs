//! Where Launchpad puts things on a screen. Pure math in physical pixels.

#[derive(Debug, Clone, Copy, PartialEq)]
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    pub search: Rect,
    /// The area holding the cells.
    pub area: Rect,
    pub icon: f32,
    /// Height of the strip with the page dots, below the area.
    dots: f32,
    dot_pitch: f32,
}

pub fn grid(width: f32, height: f32, scale: f32) -> Grid {
    let px = |v: f32| (v * scale).round();
    let search = Rect {
        x: ((width - px(280.0)) / 2.0).round(),
        y: px(44.0),
        width: px(280.0),
        height: px(36.0),
    };
    let side = (width * 0.07).round();
    let top = search.y + search.height + px(28.0);
    let dots = px(56.0);
    let area = Rect {
        x: side,
        y: top,
        width: width - 2.0 * side,
        height: (height - top - dots).max(1.0),
    };
    let columns = ((area.width / px(160.0)) as usize).clamp(3, 8);
    let rows = ((area.height / px(124.0)) as usize).clamp(2, 6);
    let cell_height = area.height / rows as f32;
    Grid {
        columns,
        rows,
        search,
        area,
        icon: px(76.0).min(cell_height - px(40.0)).max(px(32.0)),
        dots,
        dot_pitch: px(18.0),
    }
}

impl Grid {
    pub fn per_page(&self) -> usize {
        self.columns * self.rows
    }

    pub fn pages(&self, count: usize) -> usize {
        count.div_ceil(self.per_page()).max(1)
    }

    /// The cell of the `index`th item of a page.
    pub fn cell(&self, index: usize) -> Rect {
        let width = self.area.width / self.columns as f32;
        let height = self.area.height / self.rows as f32;
        Rect {
            x: self.area.x + (index % self.columns) as f32 * width,
            y: self.area.y + (index / self.columns) as f32 * height,
            width,
            height,
        }
    }

    /// The part of a cell that reacts: the icon and its name, not the space around.
    pub fn target(&self, index: usize) -> Rect {
        let cell = self.cell(index);
        let width = (self.icon * 1.5).min(cell.width);
        let height = (self.icon + 36.0 * self.icon / 76.0).min(cell.height);
        Rect {
            x: cell.x + (cell.width - width) / 2.0,
            y: cell.y + (cell.height - height) / 2.0,
            width,
            height,
        }
    }

    /// The item on a page under a point, if it holds one of `count` items.
    pub fn hit(&self, x: f32, y: f32, count: usize) -> Option<usize> {
        (0..count.min(self.per_page())).find(|&i| self.target(i).contains(x, y))
    }

    /// The clickable square around a page's dot.
    pub fn dot(&self, page: usize, pages: usize) -> Rect {
        let total = pages as f32 * self.dot_pitch;
        let middle = self.area.x + self.area.width / 2.0;
        Rect {
            x: middle - total / 2.0 + page as f32 * self.dot_pitch,
            y: self.area.y + self.area.height + (self.dots - self.dot_pitch) / 2.0,
            width: self.dot_pitch,
            height: self.dot_pitch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Where the keyboard selection goes among `count` items laid out page after page.
pub fn step(selected: usize, direction: Direction, columns: usize, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let last = count - 1;
    match direction {
        Direction::Left => selected.saturating_sub(1),
        Direction::Right => (selected + 1).min(last),
        Direction::Up => selected.checked_sub(columns).unwrap_or(selected),
        Direction::Down => {
            let below = selected + columns;
            if below <= last { below } else { selected }
        }
    }
    .min(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_users_screen() {
        // 1920x1080 at 125 %.
        let g = grid(1920.0, 1080.0, 1.25);
        assert_eq!((g.columns, g.rows), (8, 5));
        assert_eq!(g.pages(0), 1);
        assert_eq!(g.pages(40), 1);
        assert_eq!(g.pages(41), 2);
        let last = g.cell(g.per_page() - 1);
        assert!(last.x + last.width <= 1920.0 - g.area.x + 0.5);
        assert!(g.dot(0, 3).y >= last.y + last.height);
        assert!(g.dot(0, 3).y + g.dot(0, 3).height <= 1080.0);
    }

    #[test]
    fn small_screens_still_get_a_grid() {
        let g = grid(800.0, 600.0, 1.5);
        assert!(g.columns >= 3 && g.rows >= 2);
        assert!(g.icon >= 48.0);
    }

    #[test]
    fn only_the_icon_area_reacts() {
        let g = grid(1920.0, 1080.0, 1.0);
        let t = g.target(1);
        assert_eq!(g.hit(t.x + t.width / 2.0, t.y + 5.0, 10), Some(1));
        let cell = g.cell(1);
        assert_eq!(g.hit(cell.x + 1.0, cell.y + 1.0, 10), None);
        assert_eq!(g.hit(t.x + t.width / 2.0, t.y + 5.0, 1), None);
    }

    #[test]
    fn arrows_stay_inside() {
        use Direction::{Down, Left, Right, Up};
        assert_eq!(step(0, Left, 8, 50), 0);
        assert_eq!(step(0, Up, 8, 50), 0);
        assert_eq!(step(3, Down, 8, 50), 11);
        assert_eq!(step(11, Up, 8, 50), 3);
        assert_eq!(step(49, Right, 8, 50), 49);
        assert_eq!(step(45, Down, 8, 50), 45);
        assert_eq!(step(7, Right, 8, 50), 8);
        assert_eq!(step(5, Down, 8, 0), 0);
    }
}
