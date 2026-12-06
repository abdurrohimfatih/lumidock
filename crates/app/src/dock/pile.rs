//! The picture of a folder in the Dock when it shows what is in it: the pictures of its newest
//! files laid in a pile, the newest on top, each a little turned, with a soft shadow.
//!
//! [`compose`] is pure: pictures in, one picture out. [`Piles`] makes them on threads of their
//! own, because reading a folder and asking the shell for the pictures of its files takes
//! longer than the Dock may stand still for.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use common::dock_file::StackSort;
use shell::apps::{self, Image};
use system::Notify;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use crate::stack::listing;

/// The side of the finished picture, in pixels.
const SIDE: u32 = 256;
/// The side the pictures of the files are asked for.
const ASKED: u32 = 128;
/// The most files in a pile.
pub const MAX_CARDS: usize = 3;
/// How long a folder is trusted before it is looked at again.
const RECHECK: Duration = Duration::from_secs(20);

/// Where and how large a card lies, as fractions of [`SIDE`]; the first is the newest, on top.
/// `size` is the longer side of the picture.
struct Place {
    x: f32,
    y: f32,
    size: f32,
    /// Degrees, clockwise.
    turn: f32,
}

/// With three files; with fewer, the newest ones take the first places.
const PLACES: [Place; MAX_CARDS] = [
    Place {
        x: 0.50,
        y: 0.56,
        size: 0.68,
        turn: -2.0,
    },
    Place {
        x: 0.62,
        y: 0.42,
        size: 0.62,
        turn: 8.0,
    },
    Place {
        x: 0.38,
        y: 0.40,
        size: 0.58,
        turn: -11.0,
    },
];

/// A square of premultiplied BGRA, top row first.
struct Canvas {
    pixels: Vec<f32>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            pixels: vec![0.0; (SIDE * SIDE * 4) as usize],
        }
    }

    /// `layer` laid over what is there.
    fn over(&mut self, layer: &[f32]) {
        let (below_pixels, _) = self.pixels.as_chunks_mut::<4>();
        let (above_pixels, _) = layer.as_chunks::<4>();
        for (below, above) in below_pixels.iter_mut().zip(above_pixels) {
            let keep = 1.0 - above[3];
            for channel in 0..4 {
                below[channel] = above[channel] + below[channel] * keep;
            }
        }
    }

    fn finish(&self) -> Image {
        Image {
            width: SIDE,
            height: SIDE,
            pixels: self
                .pixels
                .iter()
                .map(|v| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8)
                .collect(),
        }
    }
}

/// One of the four values of the pixel at (x, y), 0 to 1, with the edge held.
fn texel(image: &Image, x: i32, y: i32, channel: usize) -> f32 {
    let x = x.clamp(0, image.width as i32 - 1) as usize;
    let y = y.clamp(0, image.height as i32 - 1) as usize;
    f32::from(image.pixels[(y * image.width as usize + x) * 4 + channel]) / 255.0
}

/// `image` drawn `size` pixels across (its longer side), turned `degrees` about `centre`, as a
/// layer of its own. The edge is smoothed by how much of the pixel the card covers.
fn card(image: &Image, centre: (f32, f32), size: f32, degrees: f32) -> Vec<f32> {
    let mut layer = vec![0.0; (SIDE * SIDE * 4) as usize];
    if image.width == 0 || image.height == 0 {
        return layer;
    }
    let longest = image.width.max(image.height) as f32;
    let k = size / longest;
    let (half_w, half_h) = (image.width as f32 * k / 2.0, image.height as f32 * k / 2.0);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let reach = (half_w * half_w + half_h * half_h).sqrt().ceil() + 1.0;
    let from = |centre: f32| ((centre - reach).floor().max(0.0)) as u32;
    let to = |centre: f32| ((centre + reach).ceil().min(SIDE as f32)) as u32;
    for y in from(centre.1)..to(centre.1) {
        for x in from(centre.0)..to(centre.0) {
            let (dx, dy) = (x as f32 + 0.5 - centre.0, y as f32 + 0.5 - centre.1);
            // Back into the card's own, unturned, frame.
            let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            let cover = (half_w - u.abs() + 0.5)
                .min(half_h - v.abs() + 0.5)
                .clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let (sx, sy) = ((u + half_w) / k - 0.5, (v + half_h) / k - 0.5);
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let at = ((y * SIDE + x) * 4) as usize;
            for channel in 0..4 {
                let sample =
                    |dx: i32, dy: i32| texel(image, x0 as i32 + dx, y0 as i32 + dy, channel);
                let top = sample(0, 0) * (1.0 - fx) + sample(1, 0) * fx;
                let bottom = sample(0, 1) * (1.0 - fx) + sample(1, 1) * fx;
                layer[at + channel] = (top * (1.0 - fy) + bottom * fy) * cover;
            }
        }
    }
    layer
}

/// A box blur of `plane` (SIDE x SIDE), `radius` pixels each way.
fn blur(plane: &[f32], radius: usize) -> Vec<f32> {
    let side = SIDE as usize;
    let window = (2 * radius + 1) as f32;
    let pass = |from: &[f32], along_rows: bool| {
        let mut out = vec![0.0; from.len()];
        for line in 0..side {
            let at = |i: usize| {
                if along_rows {
                    line * side + i
                } else {
                    i * side + line
                }
            };
            let mut sum: f32 = (0..=radius.min(side - 1)).map(|i| from[at(i)]).sum();
            for i in 0..side {
                out[at(i)] = sum / window;
                if i + radius + 1 < side {
                    sum += from[at(i + radius + 1)];
                }
                if i >= radius {
                    sum -= from[at(i - radius)];
                }
            }
        }
        out
    };
    pass(&pass(plane, true), false)
}

/// A shadow for `layer`: its outline blurred, moved a little down, as a layer of black.
fn shadow(layer: &[f32], strength: f32) -> Vec<f32> {
    let side = SIDE as usize;
    let alpha: Vec<f32> = layer.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    let soft = blur(&alpha, 4);
    let drop = (SIDE as f32 * 0.02).round() as usize;
    let mut out = vec![0.0; layer.len()];
    for y in drop..side {
        for x in 0..side {
            out[(y * side + x) * 4 + 3] = soft[(y - drop) * side + x] * strength;
        }
    }
    out
}

/// The pile for `pictures`, the newest first: at most [`MAX_CARDS`] are used. `None` when
/// there is none.
pub fn compose(pictures: &[Image]) -> Option<Image> {
    let used = &pictures[..pictures.len().min(MAX_CARDS)];
    if used.is_empty() {
        return None;
    }
    let mut canvas = Canvas::new();
    let side = SIDE as f32;
    // The oldest first, so that the newest is on top.
    for (picture, place) in used.iter().zip(&PLACES).rev() {
        let layer = card(
            picture,
            (place.x * side, place.y * side),
            place.size * side,
            place.turn,
        );
        canvas.over(&shadow(&layer, 0.34));
        canvas.over(&layer);
    }
    Some(canvas.finish())
}

// ----- making them in the background -----

/// What a folder held when it was looked at: the newest files' names and times.
type Signature = Vec<(String, u64)>;

/// The newest files of a folder and the pile made of them.
pub struct Pile {
    signature: Signature,
    /// `None` for a folder with nothing to show, or that cannot be read.
    pub image: Option<Image>,
}

struct Done {
    folder: String,
    /// `None`: it is as it was.
    pile: Option<Pile>,
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Looks at `folder`; makes a new pile unless it holds what `known` says it held.
fn look(folder: &str, known: Option<&Signature>) -> Option<Pile> {
    let listing = listing::list(std::path::Path::new(folder), MAX_CARDS, StackSort::Date).ok();
    let entries = listing.as_ref().map_or(&[][..], |l| &l.entries[..]);
    let signature: Signature = entries
        .iter()
        .map(|e| (e.name.clone(), seconds(e.modified)))
        .collect();
    if known == Some(&signature) {
        return None;
    }
    let pictures: Vec<Image> = entries
        .iter()
        .filter_map(|e| apps::icon(&e.path, ASKED))
        .collect();
    Some(Pile {
        signature,
        image: compose(&pictures),
    })
}

/// The piles of the pinned folders, kept up to date in the background.
pub struct Piles {
    notify: Notify,
    sender: Sender<Done>,
    inbox: Receiver<Done>,
    known: HashMap<String, Pile>,
    busy: HashSet<String>,
    checked: HashMap<String, Instant>,
}

impl Piles {
    pub fn new(notify: Notify) -> Self {
        let (sender, inbox) = channel();
        Self {
            notify,
            sender,
            inbox,
            known: HashMap::new(),
            busy: HashSet::new(),
            checked: HashMap::new(),
        }
    }

    /// Has `folder` looked at, unless that was done a moment ago or is under way.
    pub fn want(&mut self, folder: &str) {
        if self.busy.contains(folder)
            || self
                .checked
                .get(folder)
                .is_some_and(|at| at.elapsed() < RECHECK)
        {
            return;
        }
        self.busy.insert(folder.to_string());
        self.checked.insert(folder.to_string(), Instant::now());
        let known = self.known.get(folder).map(|p| p.signature.clone());
        let (sender, notify, folder) = (self.sender.clone(), self.notify, folder.to_string());
        let spawned = std::thread::Builder::new()
            .name("folder-pile".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread, balanced below.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                let pile = look(&folder, known.as_ref());
                if com {
                    unsafe { CoUninitialize() };
                }
                if sender.send(Done { folder, pile }).is_ok() {
                    notify.post(0);
                }
            });
        if let Err(e) = spawned {
            log::warn!("no thread for a folder picture: {e}");
            self.busy.clear();
        }
    }

    /// Takes in what the threads have finished; the folders whose picture is now another.
    pub fn collect(&mut self) -> Vec<String> {
        let mut changed = Vec::new();
        while let Ok(done) = self.inbox.try_recv() {
            self.busy.remove(&done.folder);
            if let Some(pile) = done.pile {
                self.known.insert(done.folder.clone(), pile);
                changed.push(done.folder);
            }
        }
        changed
    }

    /// The pile of `folder`, if there is one to show.
    pub fn image(&self, folder: &str) -> Option<&Image> {
        self.known.get(folder)?.image.as_ref()
    }

    /// A number that is another each time the pile of `folder` is.
    pub fn revision(&self, folder: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        if let Some(pile) = self.known.get(folder) {
            pile.signature.hash(&mut hasher);
        }
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w` x `h` picture of one opaque colour (blue, green, red).
    fn solid(w: u32, h: u32, color: [u8; 3]) -> Image {
        let mut pixels = Vec::new();
        for _ in 0..w * h {
            pixels.extend_from_slice(&[color[0], color[1], color[2], 255]);
        }
        Image {
            width: w,
            height: h,
            pixels,
        }
    }

    fn at(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width + x) * 4) as usize;
        [
            image.pixels[i],
            image.pixels[i + 1],
            image.pixels[i + 2],
            image.pixels[i + 3],
        ]
    }

    #[test]
    fn no_pictures_make_no_pile() {
        assert!(compose(&[]).is_none());
    }

    #[test]
    fn a_pile_is_a_square_with_room_around_its_cards() {
        let pile = compose(&[solid(128, 128, [10, 20, 30])]).unwrap();
        assert_eq!((pile.width, pile.height), (SIDE, SIDE));
        assert_eq!(pile.pixels.len(), (SIDE * SIDE * 4) as usize);
        // The middle of the one card is that card; the corners are nothing.
        let middle = at(&pile, SIDE / 2, (SIDE as f32 * 0.56) as u32);
        assert_eq!(middle, [10, 20, 30, 255]);
        assert_eq!(at(&pile, 0, 0)[3], 0);
        assert_eq!(at(&pile, SIDE - 1, 0)[3], 0);
    }

    #[test]
    fn the_newest_is_on_top() {
        let newest = solid(128, 128, [0, 0, 200]);
        let older = solid(128, 128, [200, 0, 0]);
        let pile = compose(&[newest, older]).unwrap();
        // Where the two overlap (the middle of the top card), it is the newest that is seen.
        let middle = at(&pile, SIDE / 2, (SIDE as f32 * 0.56) as u32);
        assert_eq!(middle, [0, 0, 200, 255]);
        // And the older one shows above and to the side of it.
        let older_only = at(
            &pile,
            (SIDE as f32 * 0.9) as u32,
            (SIDE as f32 * 0.3) as u32,
        );
        assert_eq!(older_only, [200, 0, 0, 255]);
    }

    #[test]
    fn at_most_three_cards_are_used() {
        let many: Vec<Image> = (0..6).map(|i| solid(64, 64, [i * 40, 0, 0])).collect();
        let three = compose(&many[..3]).unwrap();
        let six = compose(&many).unwrap();
        assert_eq!(three.pixels, six.pixels);
    }

    #[test]
    fn a_card_throws_a_soft_shadow_below_it() {
        let pile = compose(&[solid(128, 128, [255, 255, 255])]).unwrap();
        // The card's lower edge is at 0.56 + 0.34 of the side, turned a little; just under
        // it the shadow is there, darker than nothing and lighter than the card.
        let below = at(
            &pile,
            SIDE / 2,
            (SIDE as f32 * 0.56 + SIDE as f32 * 0.34) as u32 + 4,
        );
        assert!(below[3] > 0 && below[3] < 255, "{below:?}");
        // Far from the card there is none.
        assert_eq!(at(&pile, SIDE / 2, SIDE - 1)[3], 0);
    }

    #[test]
    fn a_picture_that_is_not_square_keeps_its_proportions() {
        let wide = solid(128, 32, [0, 200, 0]);
        let pile = compose(&[wide]).unwrap();
        let (centre_x, centre_y) = (SIDE / 2, (SIDE as f32 * 0.56) as u32);
        assert_eq!(at(&pile, centre_x, centre_y)[3], 255);
        // A quarter of its length above the middle is far outside a card four times as wide
        // as it is tall.
        assert_eq!(at(&pile, centre_x, centre_y - 40)[3], 0);
    }

    #[test]
    fn a_picture_with_nothing_in_it_draws_nothing() {
        let empty = Image {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        let pile = compose(&[empty]).unwrap();
        assert!(pile.pixels.iter().all(|&b| b == 0));
    }

    #[test]
    fn the_blur_keeps_a_flat_plane_flat_away_from_the_edge() {
        let plane = vec![1.0; (SIDE * SIDE) as usize];
        let soft = blur(&plane, 4);
        let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
        assert!((soft[middle] - 1.0).abs() < 1e-4);
        assert!(soft[0] < 1.0);
    }
}
