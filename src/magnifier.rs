//! Magnifies the icons on Fenn's bar around the pointer, like the Dock.
//!
//! Fenn's bar cannot be told to do this, so nothing about it is changed. A click-through
//! surface goes over it, on which the icons are first painted out and then drawn again,
//! larger. The surface is left out of screen captures, so the bar underneath can still be
//! read, badges and all, and clicks go straight to Fenn.
//!
//! It has a thread and a graphics device of its own: whatever it does, a window that is
//! minimised meanwhile is not kept waiting. Reading the bar is left to yet another thread, so
//! that nothing holds up a frame here.

use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::bar;
use crate::dock::{self, DIVIDER, ICON, PITCH, Piece};
use crate::events::{self, tell_fenn};
use crate::icons::App;
use crate::reader::{Reader, Seen, Top, View};
use crate::settings::Look;
use crate::surface::{Picture, Sprite, Surface, Vertex};
use crate::window;

/// Room above the bar for icons to grow into, in points.
const HEADROOM: f32 = 60.0;
/// How long the icons take to swell when the pointer comes, as a time constant in seconds.
const SWELL: f32 = 0.055;
/// The same for shrinking out of the way of a drag.
const CLEAR: f32 = 0.015;
/// How far the pointer moves with the button down before that is a drag, in points.
const DRAG: f32 = 4.0;
/// How long Fenn's icons take to settle after one.
const SETTLE: Duration = Duration::from_millis(300);
/// How quickly an icon follows its original on the bar, likewise.
const FOLLOW: f32 = 0.05;
/// How often the bar underneath is read, for badges and Fenn's own highlights.
const READ: Duration = Duration::from_millis(16);
/// How long to wait for the first look at the bar when the pointer comes.
const FIRST: Duration = Duration::from_millis(100);

/// What to do to the icons.
#[derive(Clone, Copy)]
pub struct Magnify {
    pub look: Look,
    /// Whether Start and search take part.
    pub buttons: bool,
}

/// Where the icons are drawn at the moment, for a window on its way to one of them.
#[derive(Clone, Default)]
pub struct Places(Arc<Mutex<Vec<Place>>>);

/// The centre of an icon on the bar itself, and of the large one, in screen pixels.
#[derive(Clone, Copy)]
struct Place {
    home: f32,
    shown: f32,
}

impl Places {
    fn nearest(&self, x: f32, scale: f32) -> Option<Place> {
        let places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let nearest = places.iter().min_by(|a, b| (a.home - x).abs().total_cmp(&(b.home - x).abs()));
        nearest.copied().filter(|p| (p.home - x).abs() <= PITCH / 2.0 * scale)
    }

    /// How far aside the icon that belongs at `x` is drawn just now.
    pub fn aside(&self, x: f32, scale: f32) -> f32 {
        self.nearest(x, scale).map_or(0.0, |p| p.shown - p.home)
    }

    /// The centre of the icon that a click at `x` goes to.
    pub fn clicked(&self, x: f32, scale: f32) -> Option<f32> {
        self.nearest(x, scale).map(|p| p.home)
    }

    fn set(&self, places: Vec<Place>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = places;
    }
}

/// The way to the magnifier's thread. It ends with this.
pub struct Magnifier {
    pub places: Places,
    looks: Sender<Option<Magnify>>,
    thread: u32,
}

impl Magnifier {
    pub fn start() -> Magnifier {
        let (looks, receive) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        let places = Places::default();
        let shared = places.clone();
        thread::spawn(move || {
            unsafe {
                // Makes the thread's message queue before anything posts to it.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
                let _ = tell.send(GetCurrentThreadId());
            }
            // The genie effect does very well without, so this must not take it down.
            if let Err(e) = Thread::new(receive, shared).and_then(|mut thread| thread.run()) {
                tell_fenn(json!({"type": "log", "level": "error", "message": format!("magnification stopped: {e}")}));
            }
        });
        Magnifier { places, looks, thread: told.recv().unwrap_or_default() }
    }

    /// Changes the look, or switches magnification off with None.
    pub fn set(&self, look: Option<Magnify>) {
        let _ = self.looks.send(look);
        events::wake(self.thread);
    }
}

/// An icon as it is drawn.
struct Shown {
    seen: Seen,
    /// Its centre, moving smoothly to where it is on the bar.
    seat: f32,
    bare: Option<Picture>,
    top: Option<Picture>,
    face: Option<Rc<Picture>>,
}

/// Tells when something is dragged along the bar. Fenn then moves its icons itself, which must not
/// be painted over.
#[derive(Default)]
struct Drag {
    /// Where the button went down.
    from: Option<POINT>,
    dragging: bool,
    dropped: Option<Instant>,
}

impl Drag {
    /// Whether to keep out of the way, with the button `held` or not and the pointer now at `p`.
    fn follow(&mut self, held: bool, p: POINT, scale: f32, now: Instant) -> bool {
        if held {
            let from = *self.from.get_or_insert(p);
            self.dragging |= (p.x - from.x).abs().max((p.y - from.y).abs()) as f32 > DRAG * scale;
        } else {
            if self.dragging {
                self.dropped = Some(now);
            }
            (self.from, self.dragging) = (None, false);
        }
        self.dragging || self.dropped.is_some_and(|dropped| now - dropped < SETTLE)
    }
}

struct Thread {
    looks: Receiver<Option<Magnify>>,
    look: Option<Magnify>,
    surface: Surface,
    places: Places,
    reader: Reader,
    /// When the reader was last asked, and whether it still owes an answer.
    asked: Instant,
    waiting: bool,
    /// Place, scale and number of leading buttons of the bar that was read last.
    bar: Option<(RECT, f32, usize)>,
    icons: Vec<Shown>,
    /// The app icons on the graphics card.
    faces: Vec<(Arc<App>, Rc<Picture>)>,
    /// How far the icons have swollen, 0 to 1, and the point on screen they swell around.
    amount: f32,
    pointer: f32,
    drag: Drag,
    /// When the last frame was drawn.
    drawn: Instant,
}

impl Thread {
    fn new(looks: Receiver<Option<Magnify>>, places: Places) -> Result<Thread> {
        // A place to start from; it moves to the bar when it is first needed.
        let surface = Surface::new([0, 0, 64, 64])?;
        // Without this the reader would see the large icons too, and they would be magnified.
        surface.exclude_from_capture()?;
        let thread = unsafe {
            let event = EVENT_OBJECT_LOCATIONCHANGE;
            SetWinEventHook(event, event, None, Some(pointer_moved), 0, 0, WINEVENT_OUTOFCONTEXT);
            GetCurrentThreadId()
        };
        let now = Instant::now();
        Ok(Thread {
            looks,
            look: None,
            surface,
            places,
            reader: Reader::start(move || events::wake(thread)),
            asked: now,
            waiting: false,
            bar: None,
            icons: Vec::new(),
            faces: Vec::new(),
            amount: 0.0,
            pointer: 0.0,
            drag: Drag::default(),
            drawn: now,
        })
    }

    fn run(&mut self) -> Result<()> {
        loop {
            let mut message = MSG::default();
            unsafe {
                if self.amount == 0.0 {
                    if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                        return Ok(());
                    }
                    DispatchMessageW(&message);
                }
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            loop {
                match self.looks.try_recv() {
                    Ok(look) => {
                        let new = self.look.is_none() && look.is_some();
                        self.look = look;
                        if new {
                            // Gets to know the icons before the pointer first comes by.
                            let (monitor, _, scale) = window::monitor(at(POINT::default()));
                            self.ask(monitor, scale);
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            self.step()?;
        }
    }

    fn ask(&mut self, monitor: RECT, scale: f32) {
        if !self.waiting {
            self.reader.look(monitor, scale, self.look.is_some_and(|l| l.buttons));
            (self.asked, self.waiting) = (Instant::now(), true);
        }
    }

    /// Moves everything on by one frame, if there is anything to move.
    fn step(&mut self) -> Result<()> {
        let mut pointer = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pointer);
        }
        let (monitor, _, scale) = window::monitor(at(pointer));
        let held = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
        let dragging = self.drag.follow(held, pointer, scale, Instant::now());
        let mut changed = false;
        while let Ok(answer) = self.reader.answers.try_recv() {
            self.waiting = false;
            // Icons on the move are not worth knowing.
            changed |= !dragging && self.take(answer)?;
        }
        let over = bar::low_enough(pointer, monitor, scale).then(|| bar::under_pointer(pointer)).flatten();
        let wanted = self.look.filter(|_| window::animations_wanted());
        if self.amount == 0.0 {
            if wanted.is_none() || over.is_none() || dragging {
                return Ok(());
            }
            self.pointer = pointer.x as f32;
            // The bar may have changed since the pointer was last here.
            self.ask(monitor, scale);
            while self.waiting
                && let Ok(answer) = self.reader.answers.recv_timeout(FIRST)
            {
                self.waiting = false;
                self.take(answer)?;
            }
            self.icons.iter_mut().for_each(|icon| icon.seat = icon.seen.x);
            self.drawn = Instant::now();
        } else if self.asked.elapsed() >= READ && !dragging {
            self.ask(monitor, scale);
        }

        let time = self.drawn.elapsed().as_secs_f32().min(0.05);
        self.drawn = Instant::now();
        let near = !dragging && over.is_some() && wanted.is_some_and(|w| self.near(pointer, w.buttons));
        let before = (self.amount, self.pointer);
        self.amount =
            towards(self.amount, if near { 1.0 } else { 0.0 }, time, if dragging { CLEAR } else { SWELL }, 0.002);
        let Some(look) = self.look.filter(|_| self.amount > 0.0) else { return self.rest() };
        if near {
            self.pointer = towards(self.pointer, pointer.x as f32, time, look.look.glide / 1000.0, 0.1);
        }
        let mut moving = before != (self.amount, self.pointer);
        for icon in &mut self.icons {
            let seat = towards(icon.seat, icon.seen.x, time, FOLLOW, 0.05);
            moving |= icon.seat != seat;
            icon.seat = seat;
        }
        if let Some(window) = over {
            self.surface.keep_above(window);
        }
        if changed || moving {
            self.draw(&look)
        } else {
            // Nothing moves: waits for the pointer, or for the bar to be due another look.
            unsafe { MsgWaitForMultipleObjects(None, false, READ.as_millis() as u32, QS_ALLINPUT) };
            Ok(())
        }
    }

    /// Hides everything until the pointer is back.
    fn rest(&mut self) -> Result<()> {
        self.amount = 0.0;
        if self.surface.shown() {
            self.places.set(Vec::new());
            self.surface.hide();
            self.reader.rest();
        }
        Ok(())
    }

    /// Takes in what the reader saw. False if that is nothing new.
    fn take(&mut self, view: Option<View>) -> Result<bool> {
        let Some(View { bar, scale, leading, icons }) = view else { return Ok(false) };
        self.bar = Some((bar, scale, leading));
        let mut old = std::mem::take(&mut self.icons);
        for seen in icons {
            let before = old.iter().position(|o| o.seen.id == seen.id).map(|i| old.swap_remove(i));
            let seat = before.as_ref().map_or(seen.x, |b| b.seat);
            let face = seen.face.as_ref().map(|(app, _)| self.face(app)).transpose()?;
            let same = |b: &Shown| match (&b.seen.layers, &seen.layers) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            let (bare, top) = match (before.filter(same), &seen.layers) {
                (Some(before), _) => (before.bare, before.top),
                (None, Some(layers)) => {
                    let top = layers.top.as_ref().map(|top| self.surface.picture(&top.piece.pixels));
                    (Some(self.surface.picture(&layers.bare.pixels)?), top.transpose()?)
                }
                (None, None) => (None, None),
            };
            self.icons.push(Shown { seen, seat, bare, top, face });
        }
        Ok(true)
    }

    fn face(&mut self, app: &Arc<App>) -> Result<Rc<Picture>> {
        if let Some((_, picture)) = self.faces.iter().find(|(a, _)| Arc::ptr_eq(a, app)) {
            return Ok(picture.clone());
        }
        let picture = Rc::new(self.surface.picture(&app.large)?);
        // More than fit on a bar: most of them have not been there for a while.
        if self.faces.len() >= 100 {
            self.faces.clear();
        }
        self.faces.push((app.clone(), picture.clone()));
        Ok(picture)
    }

    /// Whether the pointer is among the icons that take part, rather than on the clock.
    fn near(&self, pointer: POINT, buttons: bool) -> bool {
        let Some((bar, scale, leading)) = self.bar else { return false };
        let x = (pointer.x - bar.left) as f32;
        let mut taking_part = self.icons.iter().enumerate().filter(|(i, icon)| icon.takes_part(*i, leading, buttons));
        // Half the way across a divider, so there is no hole in the row at one.
        taking_part.any(|(_, icon)| (icon.seen.x - x).abs() <= (PITCH + DIVIDER) / 2.0 * scale)
    }

    fn draw(&mut self, wanted: &Magnify) -> Result<()> {
        let Some((bar, scale, leading)) = self.bar else { return Ok(()) };
        let headroom = (HEADROOM * scale) as i32;
        let (left, top) = (bar.left as f32, bar.top as f32);
        let height = bar.bottom - bar.top;
        self.surface.resize([bar.left, bar.top - headroom, bar.right - bar.left, height + headroom])?;
        let middle = height as f32 / 2.0;
        // Icons stand on this line, as on a shelf, and grow upwards.
        let shelf = middle + ICON / 2.0 * scale;

        // An icon may grow over its neighbours, but not over the divider before the first.
        let divider = leading.checked_sub(1).and_then(|last| Some((self.icons.get(last)?, self.icons.get(leading)?)));
        let edge = divider.map_or(f32::MIN, |(a, b)| (a.seat + b.seat) / 2.0 + 3.0 * scale);
        let mut placed: Vec<(&Shown, f32, f32)> = self
            .icons
            .iter()
            .enumerate()
            .filter(|(i, icon)| icon.takes_part(*i, leading, wanted.buttons))
            .map(|(_, icon)| {
                let pointer = self.pointer - left;
                let (to, size) = dock::place(icon.seat, pointer, PITCH * scale, self.amount, &wanted.look);
                let to = if icon.seat > edge { to.max(edge + ICON / 2.0 * scale * size) } else { to };
                (icon, to, size)
            })
            .collect();
        // Where Fenn's own icon is left to be seen, home and shown are the same.
        let place = |&(icon, to, _): &(&Shown, f32, f32)| Place { home: left + icon.seen.x, shown: left + to };
        self.places.set(placed.iter().map(place).collect());
        placed.retain(|&(icon, to, size)| size > 1.0 || to != icon.seat);
        // The largest goes on top.
        placed.sort_by(|a, b| a.2.total_cmp(&b.2));

        let on_screen = |[l, t, r, b]: [f32; 4]| [left + l, top + t, left + r, top + b];
        let mut sprites = Vec::new();
        for (icon, ..) in &placed {
            if let (Some(layers), Some(picture)) = (&icon.seen.layers, &icon.bare) {
                sprites.push(sprite(picture, on_screen(layers.bare.at.map(|v| v as f32))));
            }
        }
        for (icon, to, size) in placed {
            // A box given from the icon's centre, where and as large as it is now.
            let grown = |[l, t, r, b]: [f32; 4]| {
                on_screen([to + l * size, shelf + (t - shelf) * size, to + r * size, shelf + (b - shelf) * size])
            };
            if let (Some((app, drawn)), Some(picture)) = (&icon.seen.face, &icon.face) {
                let icon = &app.drawn[*drawn];
                let beside = icon.w as f32 * (0.5 + app.margin[0]);
                let above = icon.h as f32 * (0.5 + app.margin[1]);
                let at = grown([-beside, middle - above, beside, middle + above]);
                sprites.push(Sprite { fine: true, ..sprite(picture, at) });
            }
            let top = icon.seen.layers.as_ref().and_then(|l| l.top.as_ref());
            if let (Some(Top { piece: Piece { at, .. }, centre, .. }), Some(picture)) = (top.map(|t| &**t), &icon.top) {
                let [l, t, r, b] = at.map(|v| v as f32);
                // Only a badge comes on top of a face, and it is cut round.
                let times = picture.width() / (r - l);
                let radius = if icon.face.is_some() { (r - l).min(b - t) / 2.0 * times } else { 0.0 };
                let at = grown([l - centre, t, r - centre, b]);
                sprites.push(Sprite { fine: true, radius, ..sprite(picture, at) });
            }
        }
        self.surface.draw(&sprites)?;
        // Only now, or the last visit's icons would show for a moment.
        self.surface.show(HWND_TOPMOST)
    }
}

impl Shown {
    /// Whether it is magnified, being the `i`th on the bar: not if it is Start or search,
    /// unless those are wanted too.
    fn takes_part(&self, i: usize, leading: usize, buttons: bool) -> bool {
        buttons || i >= leading || self.face.is_some()
    }
}

/// The smallest box at a point.
fn at(p: POINT) -> RECT {
    RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }
}

/// A picture in a box on the screen: left, top, right, bottom.
fn sprite(picture: &Picture, at: [f32; 4]) -> Sprite<'_> {
    let corner = |x: usize, y: usize| Vertex { at: [at[x], at[y]], uv: [(x / 2) as f32, (y / 2) as f32] };
    let mesh = vec![corner(0, 1), corner(2, 1), corner(0, 3), corner(2, 3)];
    Sprite { picture, mesh, radius: 0.0, strength: 1.0, opaque: false, fine: false }
}

/// `from` moved on towards `to`: quickly at first, then ever slower, and there once within
/// `close`. `constant` is the time to cover two thirds of the way.
fn towards(from: f32, to: f32, time: f32, constant: f32, close: f32) -> f32 {
    let next = to + (from - to) * (-time / constant.max(0.001)).exp();
    if (next - to).abs() < close { to } else { next }
}

/// Wakes the thread when the pointer moves at the foot of a monitor.
unsafe extern "system" fn pointer_moved(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_CURSOR.0 {
        return;
    }
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    let (monitor, _, scale) = window::monitor(at(p));
    if bar::low_enough(p, monitor, scale) {
        events::wake(unsafe { GetCurrentThreadId() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_told_from_a_click_and_lasts_until_the_icons_settle() {
        let (mut drag, start) = (Drag::default(), Instant::now());
        let mut at = |held, x, ms| drag.follow(held, POINT { x, y: 9 }, 1.0, start + Duration::from_millis(ms));
        assert!(!at(true, 100, 0) && !at(true, 103, 50) && !at(false, 103, 100), "a click");
        assert!(!at(false, 150, 150) && !at(true, 150, 200));
        assert!(at(true, 160, 250) && at(true, 150, 300), "a drag, also when it comes back");
        assert!(at(false, 150, 400) && at(false, 150, 600) && !at(false, 150, 701));
    }

    #[test]
    fn movement_arrives_and_does_not_depend_on_the_frame_rate() {
        let after = |frames: usize| (0..frames).fold(0.0, |v, _| towards(v, 1.0, 0.1 / frames as f32, SWELL, 0.0));
        assert!((after(3) - after(24)).abs() < 1e-3);
        assert_eq!((0..200).fold(0.0, |v, _| towards(v, 1.0, 0.004, SWELL, 0.002)), 1.0);
        assert_eq!(towards(5.0, 9.0, 0.004, 0.0, 0.1), 9.0, "no glide at all follows at once");
    }
}
