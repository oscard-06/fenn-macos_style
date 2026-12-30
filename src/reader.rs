//! Reads the icons off Fenn's bar for the magnifier: where they are, which apps they belong to,
//! and what they look like taken apart. On a thread of its own, since a look at the screen
//! takes longer than a frame, and recognising an icon can too.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;

use crate::bar;
use crate::dock::{self, Face, PITCH, Piece};
use crate::icons::{App, Library};
use crate::matching::{Icon, Plane, RING};
use crate::pixels::{self, Pixels};

/// How often to check where the bar is.
const SEARCH: Duration = Duration::from_millis(400);
/// How long to wait before trying again to recognise an icon.
const RETRY: Duration = Duration::from_millis(500);
/// How alike an icon on the bar and an app's own must be to be taken for the same, and when
/// there is no need to look for a better match.
const ALIKE: f32 = 0.72;
const SAME: f32 = 0.97;
/// For how many readings in a row something may look wrong before it is believed: Fenn's icons
/// fade and move about for a moment when they are pressed.
const DOUBT: u32 = 10;
/// How much lighter the bar gets where Fenn highlights it, at least. An icon without artwork is
/// not cut out then, as the glow would come along.
const GLOW: f32 = 4.0;
/// How far an icon can slide between two readings when others come and go, in points.
const SLIDE: f32 = 9.0;

enum Ask {
    Look {
        monitor: RECT,
        scale: f32,
        buttons: bool,
    },
    /// Nobody is looking at the bar.
    Rest,
    /// The library has new icons.
    Loaded,
}

/// The icons on a bar.
#[derive(Clone)]
pub struct View {
    pub bar: RECT,
    pub scale: f32,
    /// How many of the first icons may be Start and search.
    pub leading: usize,
    pub icons: Vec<Seen>,
}

/// An icon on the bar. Places are in pixels from the bar's left upper corner.
#[derive(Clone)]
pub struct Seen {
    /// Stays the same as long as the icon does.
    pub id: u64,
    /// Its centre.
    pub x: f32,
    /// The app it belongs to, and which of that app's drawn sizes this is.
    pub face: Option<(Arc<App>, usize)>,
    /// None for a button that takes no part. A new one whenever it looks different.
    pub layers: Option<Arc<Layers>>,
}

/// An icon's surroundings on the bar, taken apart.
pub struct Layers {
    pub bare: Piece,
    pub top: Option<Arc<Top>>,
}

/// The badge or, if the icon was not recognised, all of it; four times as large.
pub struct Top {
    pub piece: Piece,
    /// Where the icon's centre was at the time.
    pub centre: f32,
    /// How light the bar behind it has been at its darkest, 0 to 255.
    light: f32,
}

/// The way to the reader's thread. It ends with this.
pub struct Reader {
    ask: Sender<Ask>,
    pub answers: Receiver<Option<View>>,
}

impl Reader {
    /// `wake` is called with every answer.
    pub fn start(wake: impl Fn() + Send + 'static) -> Reader {
        let (ask, asked) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        let loaded = ask.clone();
        thread::spawn(move || {
            let library = Library::start(move || {
                let _ = loaded.send(Ask::Loaded);
            });
            let mut reading = Reading::new(library);
            while let Ok(ask) = asked.recv() {
                let view = match ask {
                    Ask::Look { monitor, scale, buttons } => {
                        reading.wanted = Some((monitor, scale, buttons));
                        reading.look()
                    }
                    Ask::Loaded => {
                        reading.library.collect();
                        reading.cells.iter_mut().for_each(|cell| cell.failed = None);
                        continue;
                    }
                    Ask::Rest => {
                        reading.rest();
                        continue;
                    }
                };
                if answer.send(view).is_err() {
                    return;
                }
                wake();
            }
        });
        Reader { ask, answers }
    }

    /// Asks for a look at a monitor's bar. The answer is None if nothing has changed.
    pub fn look(&self, monitor: RECT, scale: f32, buttons: bool) {
        let _ = self.ask.send(Ask::Look { monitor, scale, buttons });
    }

    /// Says that the pointer has left the bar: now is the time to load the icons of apps opened
    /// since.
    pub fn rest(&self) {
        let _ = self.ask.send(Ask::Rest);
    }
}

struct Cell {
    seen: Seen,
    known: Option<Known>,
    /// When it was last looked up in vain.
    failed: Option<Instant>,
    /// How often in a row there was nothing in its place, and whether the row has moved since.
    missing: u32,
    moved: bool,
    /// How often in a row its badge was not to be seen.
    bald: u32,
    /// The pixels that its layers were made from.
    read: Vec<u8>,
}

/// Where a recognised icon is on the bar.
struct Known {
    app: Arc<App>,
    size: usize,
    /// Its left upper corner.
    x: usize,
    y: usize,
    /// How often in a row it did not look like itself.
    doubts: u32,
}

impl Known {
    fn icon(&self) -> &Icon {
        &self.app.drawn[self.size]
    }

    fn centre(&self) -> f32 {
        self.x as f32 + self.icon().w as f32 / 2.0
    }
}

impl Cell {
    /// Whether it was certainly there at the last reading.
    fn sure(&self) -> bool {
        self.known.as_ref().is_some_and(|k| k.doubts == 0)
    }
}

/// What the reader knows about the bar.
struct Reading {
    library: Library,
    wanted: Option<(RECT, f32, bool)>,
    bar: Option<(RECT, f32)>,
    searched: Option<Instant>,
    /// Whether nobody has looked at the bar for a while, so that anything may have changed.
    stale: bool,
    cells: Vec<Cell>,
    /// How many cells there have ever been.
    count: u64,
}

impl Reading {
    fn new(library: Library) -> Reading {
        Reading { library, wanted: None, bar: None, searched: None, stale: true, cells: Vec::new(), count: 0 }
    }

    fn rest(&mut self) {
        (self.searched, self.stale) = (None, true);
        if let Some((_, scale)) = self.bar {
            self.library.refresh(scale);
        }
    }

    /// Reads the bar. None if it is as it was.
    fn look(&mut self) -> Option<View> {
        let (monitor, scale, buttons) = self.wanted?;
        if self.searched.is_none_or(|t| t.elapsed() > SEARCH) {
            self.searched = Some(Instant::now());
            let bar = bar::bar(monitor, scale).map(|bar| (bar.rect, scale));
            if bar != self.bar {
                self.cells.clear();
                self.library.refresh(scale);
            }
            self.bar = bar;
        }
        let (bar, _) = self.bar?;
        let picture = pixels::screenshot(bar)?;
        let changed = self.read(&picture, scale, buttons);
        let icons: Vec<Seen> = self.cells.iter().map(|c| c.seen.clone()).collect();
        let leading = self.leading(scale);
        changed.then_some(View { bar, scale, leading, icons })
    }

    fn leading(&self, scale: f32) -> usize {
        let xs: Vec<f32> = self.cells.iter().map(|c| c.seen.x).collect();
        dock::leading(&xs, scale)
    }

    /// Takes in a picture of the bar. False if there is nothing new on it.
    fn read(&mut self, picture: &Pixels, scale: f32, buttons: bool) -> bool {
        let plane = Plane::new(picture);
        let mut changed = self.follow(&plane, scale);
        if std::mem::take(&mut self.stale) {
            if self.cells.iter().any(|c| c.known.is_some() && !c.sure()) {
                self.cells.clear();
            }
            self.cells.retain(|c| c.missing == 0);
            // Those without artwork may have changed without it showing.
            self.cells.iter_mut().filter(|c| c.known.is_none()).for_each(|c| c.seen.layers = None);
        }
        changed |= self.compare(&dock::icons(&plane, scale), scale);

        let leading = self.leading(scale);
        let mut unknown = false;
        for (i, cell) in self.cells.iter_mut().enumerate() {
            // Start and search belong to no app, however often one looks.
            let wait = |t: Instant| i < leading || t.elapsed() < RETRY;
            if cell.known.is_some() || cell.failed.is_some_and(wait) {
                continue;
            }
            cell.known = recognise(&plane, cell.seen.x, &self.library.apps);
            cell.seen.face = cell.known.as_ref().map(|k| (k.app.clone(), k.size));
            if let Some(known) = &cell.known {
                cell.seen.x = known.centre();
                // Until now all of it was one layer.
                (cell.seen.layers, cell.bald) = (None, 0);
                changed = true;
            } else {
                // Perhaps it has only just been opened.
                unknown = true;
                cell.failed = Some(Instant::now());
            }
        }
        if unknown {
            self.library.refresh(scale);
        }
        for (i, cell) in self.cells.iter_mut().enumerate() {
            let takes_part = buttons || i >= leading || cell.known.is_some();
            changed |= cell.take_apart(takes_part, picture, &plane, scale);
        }
        changed
    }

    /// Finds the icons that are known again, wherever they have moved. The others move along.
    fn follow(&mut self, plane: &Plane, scale: f32) -> bool {
        let slide = (SLIDE * scale) as i32;
        let mut shifts = Vec::new();
        let mut changed = false;
        for cell in &mut self.cells {
            let Some(known) = &mut cell.known else { continue };
            let best = |across: i32| best_spot(plane, known.icon(), known.x as i32, known.y as i32, across, 1);
            let near = best(1);
            let (score, x, y) = if near.0 >= ALIKE { near } else { best(slide) };
            if score >= ALIKE {
                (known.x, known.y, known.doubts) = (x, y, 0);
                shifts.push(known.centre() - cell.seen.x);
                changed |= cell.seen.x != known.centre();
                cell.seen.x = known.centre();
                continue;
            }
            known.doubts += 1;
            if known.doubts >= DOUBT {
                (cell.known, cell.seen.face, cell.seen.layers, cell.failed) = (None, None, None, None);
            }
        }
        shifts.sort_by(f32::total_cmp);
        let shift = shifts.get(shifts.len() / 2).copied().unwrap_or(0.0);
        if shift != 0.0 {
            for cell in self.cells.iter_mut().filter(|c| !c.sure()) {
                cell.seen.x += shift;
                cell.moved = true;
            }
        }
        changed
    }

    /// Compares the icons with those found on the bar by their outlines alone, for ones that
    /// have come or gone.
    fn compare(&mut self, found: &[f32], scale: f32) -> bool {
        let at = |x: f32, y: f32| (x - y).abs() < 0.6 * PITCH * scale;
        // A highlight can hide an outline for a moment. What is known to be there counts more.
        let overlooked = |c: &Cell| c.sure() && !found.iter().any(|&x| (x - c.seen.x).abs() < 5.0 * scale);
        if self.cells.iter().any(overlooked) {
            return false;
        }
        let before = self.cells.len();
        // All of them at once are not mistaken: the row has jumped.
        let lost = self.cells.iter().any(|c| c.known.is_some()) && !self.cells.iter().any(Cell::sure);
        if lost && !found.is_empty() && self.cells.iter().filter_map(|c| c.known.as_ref()).all(|k| k.doubts > 1) {
            self.cells.clear();
        }
        for cell in &mut self.cells {
            match found.iter().find(|&&x| at(x, cell.seen.x)) {
                Some(&x) => {
                    (cell.missing, cell.moved) = (0, false);
                    if cell.known.is_none() && (x - cell.seen.x).abs() > scale {
                        cell.seen.x = x;
                    }
                }
                None => cell.missing += 1,
            }
        }
        // An icon that goes makes the others close up. As long as they stay where they are, it is
        // only that Fenn's highlight hides its outline, as it does with Start's.
        let still = self.cells.iter().any(Cell::sure);
        self.cells.retain(|c| c.missing < DOUBT || (still && !c.moved));
        let mut changed = self.cells.len() != before;
        for &x in found {
            if !self.cells.iter().any(|c| at(x, c.seen.x)) {
                self.count += 1;
                let seen = Seen { id: self.count, x, face: None, layers: None };
                self.cells.push(Cell {
                    seen,
                    known: None,
                    failed: None,
                    missing: 0,
                    moved: false,
                    bald: 0,
                    read: Vec::new(),
                });
                changed = true;
            }
        }
        self.cells.sort_by(|a, b| a.seen.x.total_cmp(&b.seen.x));
        changed
    }
}

impl Cell {
    /// Splits the icon's surroundings into layers, if they look different from last time.
    fn take_apart(&mut self, takes_part: bool, bar: &Pixels, plane: &Plane, scale: f32) -> bool {
        let x = self.seen.x;
        let at @ [left, top, right, bottom] = dock::surroundings(x, plane.w, plane.h, scale);
        if !takes_part || right <= left + 1 || bottom <= top {
            return self.seen.layers.take().is_some();
        }
        let read = bar.part(left, top, right - left, bottom - top).bgra;
        if self.read == read && self.seen.layers.as_ref().is_some_and(|l| l.bare.at == at) {
            return false;
        }
        let bare = dock::bare(plane, x, scale);
        let light = bare.pixels.bgra.iter().map(|&v| v as f32).sum::<f32>() / bare.pixels.bgra.len() as f32;
        let before = self.seen.layers.as_ref().and_then(|l| l.top.clone());
        // Highlights fade in, so what counts is how light it was at its darkest.
        let darkest = before.as_ref().map_or(light, |top| light.min(top.light));
        let enlarged = |piece: Piece| {
            Arc::new(Top { piece: Piece { pixels: piece.pixels.enlarged(), ..piece }, centre: x, light: darkest })
        };
        let mut top = match &self.known {
            // It is changing its looks. The badge from before will do until it has.
            Some(known) if known.doubts > 0 => return false,
            Some(known) => {
                let face = Face { icon: known.icon(), x: known.x, y: known.y };
                dock::badge(plane, x, &face, scale).map(enlarged)
            }
            None => match &before {
                Some(top) if light > top.light + GLOW => before.clone(),
                _ => Some(enlarged(dock::cut_out(plane, x, scale))),
            },
        };
        self.read = read;
        self.bald = if top.is_some() { 0 } else { self.bald + 1 };
        if top.is_none() && self.bald < DOUBT && before.is_some() {
            // One reading without its badge, as while the icon slides, does not mean that it
            // has gone. Has it looked at again.
            top = before;
            self.read.clear();
        }
        self.seen.layers = Some(Arc::new(Layers { bare, top }));
        true
    }
}

/// The app whose icon is at `x`.
fn recognise(plane: &Plane, x: f32, apps: &[Arc<App>]) -> Option<Known> {
    // Those of about the same colour first, as one of them will nearly always be it.
    let mut likely: Vec<(f32, &Arc<App>)> = apps
        .iter()
        .map(|app| {
            let icon = &app.drawn[app.drawn.len() / 2];
            let left = (x - icon.w as f32 / 2.0).max(0.0) as usize;
            (plane.colour_distance(icon, left, plane.h.saturating_sub(icon.h) / 2), app)
        })
        .collect();
    likely.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (ALIKE, None);
    for (_, app) in likely {
        for (size, icon) in app.drawn.iter().enumerate() {
            let (left, top) = (x - icon.w as f32 / 2.0, (plane.h as f32 - icon.h as f32) / 2.0);
            let (score, x, y) = best_spot(plane, icon, left.round() as i32, top.round() as i32, 2, 2);
            if score >= best.0 {
                best = (score, Some(Known { app: app.clone(), size, x, y, doubts: 0 }));
            }
        }
        if best.0 >= SAME {
            break;
        }
    }
    best.1
}

/// Where an icon matches best, no more than so many pixels `across` and `along` from (x, y),
/// with its score there.
fn best_spot(plane: &Plane, icon: &Icon, x: i32, y: i32, across: i32, along: i32) -> (f32, usize, usize) {
    let spots = (-along..=along).flat_map(|dy| (-across..=across).map(move |dx| (x + dx, y + dy)));
    spots
        .filter_map(|(x, y)| {
            let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
            let room = x >= RING && y >= RING && x + icon.w + RING <= plane.w && y + icon.h + RING <= plane.h;
            room.then(|| (plane.score(icon, x, y), x, y))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon of coloured blocks, different for every `n`.
    fn icon(n: usize) -> Icon {
        let block = |i: usize| (i % 22 / 6 + i / 22 / 6 * 4 + 1) * (n * 7 + 3);
        let px = (0..22 * 22).map(|i| [block(i) * 37 % 200 + 50, block(i) * 91 % 200 + 50, block(i) * 53 % 200 + 50]);
        Icon { px: px.map(|[r, g, b]| [r as f32, g as f32, b as f32, 1.0]).collect(), w: 22, h: 22 }
    }

    /// A bar with those icons, `first` pixels from the left, and a badge on the second.
    fn bar(first: usize, badge: bool) -> Pixels {
        let (width, height) = (400, 50);
        let mut bgra = [40, 35, 32, 255].repeat(width * height);
        let mut put = |x: usize, y: usize, [r, g, b]: [f32; 3]| {
            bgra[(y * width + x) * 4..][..3].copy_from_slice(&[b as u8, g as u8, r as u8]);
        };
        for n in 0..4 {
            for (i, p) in icon(n).px.iter().enumerate() {
                put(first + n * 44 + i % 22, 14 + i / 22, [p[0], p[1], p[2]]);
            }
        }
        for (x, y) in (0..14).flat_map(|x| (0..14).map(move |y| (x, y))) {
            if badge && (x as f32 - 6.5).hypot(y as f32 - 6.5) < 7.0 {
                put(first + 44 + 13 + x, 26 + y, [255.0, 0.0, 0.0]);
            }
        }
        Pixels { bgra, width: width as u32, height: height as u32 }
    }

    fn reading() -> Reading {
        let mut library = Library::start(|| ());
        library.apps = (0..4).map(|n| Arc::new(App::new(&icon(n), 1.0))).collect();
        Reading::new(library)
    }

    fn centres(reading: &Reading) -> Vec<f32> {
        reading.cells.iter().map(|c| c.seen.x).collect()
    }

    fn badge_at(reading: &Reading) -> Option<[usize; 4]> {
        let layers = reading.cells[1].seen.layers.as_ref()?;
        layers.top.as_ref().map(|top| top.piece.at)
    }

    #[test]
    fn icons_are_followed_while_they_slide() {
        let mut reading = reading();
        assert!(reading.read(&bar(60, true), 1.0, false));
        assert!(!reading.read(&bar(60, true), 1.0, false), "nothing new the second time");
        let ids: Vec<u64> = reading.cells.iter().map(|c| c.seen.id).collect();
        for first in [63, 69, 76, 82, 75] {
            reading.read(&bar(first, true), 1.0, false);
            assert_eq!(centres(&reading), [11, 55, 99, 143].map(|x| (first + x) as f32));
            assert!(reading.cells.iter().all(Cell::sure));
            assert_eq!(badge_at(&reading).map(|at| at[0]), Some(first + 57), "the badge comes along");
        }
        assert_eq!(reading.cells.iter().map(|c| c.seen.id).collect::<Vec<_>>(), ids, "they are still the same");
        // After a while the row may be anywhere.
        reading.rest();
        reading.read(&bar(97, false), 1.0, false);
        assert_eq!(centres(&reading), [108.0, 152.0, 196.0, 240.0]);
    }

    #[test]
    fn an_icon_goes_only_when_the_others_close_up() {
        let mut reading = reading();
        reading.library.apps.remove(0);
        let without = |first: usize| {
            let mut bar = bar(first, false);
            let (icon, ground) = (first..first + 22, bar.bgra[..4].to_vec());
            for (i, pixel) in bar.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if icon.contains(&(i % 400)) {
                    pixel.copy_from_slice(&ground);
                }
            }
            bar
        };
        reading.read(&bar(60, false), 1.0, true);
        assert!(reading.cells.len() == 4 && reading.cells[0].known.is_none());
        for _ in 0..3 * DOUBT {
            reading.read(&without(60), 1.0, true);
        }
        assert_eq!(centres(&reading), [71.0, 115.0, 159.0, 203.0]);
        for _ in 0..DOUBT {
            reading.read(&without(65), 1.0, true);
        }
        assert_eq!(centres(&reading), [120.0, 164.0, 208.0]);
    }

    #[test]
    fn a_badge_goes_only_when_it_is_really_gone() {
        let mut reading = reading();
        reading.read(&bar(60, true), 1.0, false);
        for _ in 1..DOUBT {
            reading.read(&bar(60, false), 1.0, false);
            assert!(badge_at(&reading).is_some());
        }
        reading.read(&bar(60, false), 1.0, false);
        assert!(badge_at(&reading).is_none());
    }
}
