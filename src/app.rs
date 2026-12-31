//! The plugin's state, and what it does about each event.
//!
//! The life of a window that is animated:
//!
//! 1. `adopt` switches off Windows' own animation for it, and `prepare` connects a mirror.
//! 2. When it is minimised, its mirror stands in for it until the overlay has its picture.
//!    The overlay plays the effect and the real window is hidden, ready for step 3.
//! 3. When it is restored, the picture pours back out over the still invisible window, which
//!    is shown again just before the picture goes.
//!
//! One that opens after a click on its icon goes through step 3 as well: it is hidden as soon as
//! it is made, before Windows shows it, and pours out once there is something to see in it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::bar::{self, Bar};
use crate::events::{self, tell_fenn};
use crate::genie::Area;
use crate::hidden::Hidden;
use crate::icons::Finder;
use crate::magnifier::{Magnifier, Magnify};
use crate::mirror::{Mirrors, StandIn};
use crate::overlay::{Motion, Overlay, Route};
use crate::page::{Change, Page};
use crate::pixels::{self, Pixels};
use crate::settings::Settings;
use crate::surface::Picture;
use crate::window::{self, hwnd};

/// The slot a window pours into, in points: about the size of an icon's place on the bar.
const SLOT: f32 = 36.0;
/// How long after a click on its icon a window still counts as opened by it.
const LAUNCH: Duration = Duration::from_secs(10);
/// How long a window that opens may take to show something, before it pours out as it is.
const PATIENCE: Duration = Duration::from_millis(400);
/// Milliseconds between frames of the preview in the notch.
const PREVIEW: u32 = 33;

/// A click on the bar. The bar moves its icons when one is added, so it is kept as it was.
struct Click {
    at: Instant,
    /// The middle of the icon under the pointer, or the pointer itself.
    x: f32,
    bar: RECT,
    scale: f32,
    shot: Pixels,
    /// New windows that turned out to be of other apps.
    others: Vec<isize>,
}

/// A window opened from the bar that is still hidden.
#[derive(Clone, Copy)]
struct Opening {
    /// Whether it would be on the screen by now, had we not hidden it.
    shown: bool,
    /// When it was made, or shown.
    since: Instant,
}

pub struct App {
    /// Fenn's data folder for this plugin.
    folder: PathBuf,
    settings: Settings,
    page: Page,
    /// Windows' number for the timer that wakes us while the preview plays, or 0.
    timer: usize,
    magnifier: Magnifier,
    overlay: Overlay,
    mirrors: Mirrors,
    hidden: Hidden,
    finder: Finder,
    /// Windows whose own animation is switched off: the ones we animate, the newest last.
    ours: Vec<isize>,
    /// Where each window last was while on screen.
    frames: HashMap<isize, RECT>,
    /// How each minimised window looked. A window just restored may not have painted itself
    /// yet, and copying it then would send a blank one out of the bar.
    pictures: HashMap<isize, Picture>,
    /// Where each program's icon was last found.
    places: HashMap<PathBuf, POINT>,
    /// The last click on the bar, if no window has come of it yet.
    click: Option<Click>,
    opening: HashMap<isize, Opening>,
    /// Windows that existed out of sight when the bar was clicked, which it may bring out.
    waiting: Vec<isize>,
}

impl App {
    pub fn new(folder: PathBuf, hidden: Hidden) -> Result<App> {
        let magnifier = Magnifier::start();
        Ok(App {
            settings: Settings::load(&folder),
            page: Page::new(),
            timer: 0,
            overlay: Overlay::new(magnifier.places.clone())?,
            magnifier,
            folder,
            mirrors: Mirrors::default(),
            hidden,
            finder: Finder::new(),
            ours: Vec::new(),
            frames: HashMap::new(),
            pictures: HashMap::new(),
            places: HashMap::new(),
            click: None,
            opening: HashMap::new(),
            waiting: Vec::new(),
        })
    }

    /// Runs until Fenn says to stop or has gone.
    pub fn run(&mut self, fenn: &Receiver<Option<Value>>) -> Result<()> {
        self.draw_tile();
        self.draw_page();
        self.apply_magnifier();
        self.adopt_all();
        let mut message = MSG::default();
        loop {
            let mut tick = false;
            unsafe {
                // While something moves, drawing sets the pace instead.
                if !self.overlay.busy() && !self.opening.is_empty() {
                    MsgWaitForMultipleObjects(None, false, 16, QS_ALLINPUT); // to look again soon
                } else if !self.overlay.busy() {
                    if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                        return Ok(());
                    }
                    tick |= message.message == WM_TIMER;
                    DispatchMessageW(&message);
                }
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    tick |= message.message == WM_TIMER;
                    DispatchMessageW(&message);
                }
            }
            for line in fenn.try_iter() {
                if !line.is_some_and(|line| self.message(&line)) {
                    self.close_page();
                    return Ok(());
                }
            }
            while let Some((event, h)) = events::next() {
                self.event(event, h)?;
            }
            self.open_ready()?;
            self.play_preview(tick);
            if self.overlay.busy() {
                for h in self.overlay.frame()? {
                    self.reveal(h);
                }
            }
        }
    }

    /// Puts every window back the way it was.
    pub fn let_go(&mut self) {
        self.hidden.show_all();
        self.overlay.cancel_all();
        self.mirrors.clear();
        self.pictures.clear();
        self.frames.clear();
        self.opening.clear();
        self.end_click();
        for h in self.ours.drain(..) {
            window::set_quiet(hwnd(h), false);
        }
    }

    // ---- Fenn ----

    fn draw_tile(&self) {
        tell_fenn(Page::tile(&self.settings));
        tell_fenn(json!({"type": "active", "active": self.settings.on || self.settings.magnify}));
    }

    fn draw_page(&mut self) {
        tell_fenn(self.page.view(&self.settings));
    }

    /// Draws the page once for every tick of a timer that runs only while the preview plays.
    fn play_preview(&mut self, tick: bool) {
        if tick && self.timer != 0 {
            self.draw_page();
        }
        unsafe {
            if self.page.playing() && self.timer == 0 {
                self.timer = SetTimer(None, 0, PREVIEW, None);
            } else if !self.page.playing() && self.timer != 0 {
                let _ = KillTimer(None, self.timer);
                self.timer = 0;
            }
        }
    }

    /// Handles a line from Fenn. False when it is time to go.
    fn message(&mut self, message: &Value) -> bool {
        match message["type"].as_str() {
            Some("shutdown") => return false,
            Some("hello" | "theme") => self.draw_tile(),
            Some("layout") if message["target"] == "page" => {
                self.page.resized(message["width"].as_f64().unwrap_or_default() as f32);
                self.draw_page();
            }
            Some("page_open") => {
                self.page.opened();
                self.draw_page();
            }
            Some("page_close") => self.close_page(),
            Some("event") => {
                let (id, kind) = (message["id"].as_str(), message["kind"].as_str());
                let (id, kind) = (id.unwrap_or_default(), kind.unwrap_or_default());
                let on = self.settings.on;
                let change = self.page.event(id, kind, &message["value"], &mut self.settings);
                self.apply(change, on);
                self.draw_page();
            }
            _ => {}
        }
        true
    }

    fn close_page(&mut self) {
        let change = self.page.closed();
        self.apply(change, self.settings.on);
    }

    /// Puts changed settings to use. `on` is whether windows were animated before.
    fn apply(&mut self, change: Change, on: bool) {
        if change == Change::None {
            return;
        }
        self.apply_magnifier();
        if change == Change::Trying {
            return;
        }
        match (on, self.settings.on) {
            (false, true) => self.adopt_all(),
            (true, false) => self.let_go(),
            _ => {}
        }
        if let Err(e) = self.settings.save(&self.folder) {
            tell_fenn(json!({"type": "log", "level": "error", "message": format!("could not save the settings: {e}")}));
        }
        self.draw_tile();
    }

    fn apply_magnifier(&self) {
        self.magnifier
            .set(self.settings.magnify.then_some(Magnify { look: self.settings.look, buttons: self.settings.buttons }));
    }

    // ---- Windows ----

    fn event(&mut self, event: u32, h: isize) -> Result<()> {
        if self.click.as_ref().is_some_and(|click| click.at.elapsed() >= LAUNCH) {
            self.end_click();
        }
        match event {
            EVENT_SYSTEM_MINIMIZESTART => self.minimised(h)?,
            EVENT_SYSTEM_CAPTURESTART => {
                if bar::is_bar(hwnd(h)) {
                    self.end_click();
                    self.click = self.clicked();
                    self.ready_waiting();
                }
            }
            EVENT_OBJECT_DESTROY => self.forget(h),
            // Everything on screen reports these, down to the pointer.
            EVENT_OBJECT_LOCATIONCHANGE if !self.ours.contains(&h) => {}
            _ => {
                self.maybe_restored(h)?;
                // Before anything that takes time, or it would be seen.
                let new = self.may_be_launched(h) && self.hidden.hide_soon(h);
                if new {
                    // Windows' own animation shows even a window that is transparent.
                    window::set_quiet(hwnd(h), true);
                }
                self.adopt(h)?;
                self.prepare(h, event);
                if new {
                    self.opened(h);
                }
            }
        }
        Ok(())
    }

    fn adopt_all(&mut self) {
        for h in window::windows() {
            let h = h.0 as isize;
            // One that fails here simply keeps Windows' animation.
            let _ = self.adopt(h);
            self.prepare(h, EVENT_OBJECT_SHOW);
        }
    }

    /// Takes over a window's animations and notes where it is.
    fn adopt(&mut self, h: isize) -> Result<()> {
        let w = hwnd(h);
        if !self.settings.on {
            return Ok(());
        }
        let new = !self.ours.contains(&h);
        if new {
            if !window::is_app(w) || !window::set_quiet(w, true) {
                return Ok(());
            }
            self.ours.push(h);
        }
        if !window::minimised(w) {
            if let Some(r) = window::frame(w) {
                self.frames.insert(h, r);
            }
        } else if new {
            // Minimised before we knew of it: made ready to be restored all the same.
            self.mirrors.prepare(h);
            if let Some(pixels) = self.mirrors.copy(h, None) {
                self.pictures.insert(h, self.overlay.picture(&pixels)?);
            }
            self.mirrors.park(h);
            self.hidden.hide(h);
        }
        Ok(())
    }

    /// Does ahead of time what minimising could not wait for.
    fn prepare(&mut self, h: isize, event: u32) {
        let w = hwnd(h);
        let (Some(&frame), true) = (self.frames.get(&h), self.ours.contains(&h)) else { return };
        if event != EVENT_OBJECT_LOCATIONCHANGE
            && let Some(program) = window::program(w)
        {
            self.finder.load(w, &program);
        }
        // Not at every step while the user drags an edge; the end of that is an event too.
        let resizing = event == EVENT_OBJECT_LOCATIONCHANGE && held_down(VK_LBUTTON);
        if !resizing && !window::minimised(w) && !self.mirrors.ready(h, frame) {
            self.mirrors.prepare(h);
        }
    }

    /// Notes a click on the bar, which happens now.
    fn clicked(&self) -> Option<Click> {
        let p = pointer()?;
        let (monitor, _, scale) = window::monitor(RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 });
        let bar = bar::bar(monitor, scale)?.rect;
        let x = self.magnifier.places.clicked(p.x as f32, scale).unwrap_or(p.x as f32);
        Some(Click { at: Instant::now(), x, bar, scale, shot: pixels::screenshot(bar)?, others: Vec::new() })
    }

    /// Readies the windows that a click may bring out: some apps make theirs well ahead, or only
    /// put it out of sight when it is closed.
    fn ready_waiting(&mut self) {
        if self.click.is_none() || !self.settings.on || !self.settings.launch {
            return;
        }
        for w in window::windows() {
            let h = w.0 as isize;
            if !window::has_style(w, WS_VISIBLE) && !self.opening.contains_key(&h) && window::may_become_app(w) {
                self.forget(h); // it counts as new when it comes back
                window::set_quiet(w, true);
                self.waiting.push(h);
            }
        }
    }

    /// Stops expecting windows from the last click on the bar.
    fn end_click(&mut self) {
        self.click = None;
        for h in std::mem::take(&mut self.waiting) {
            if !self.ours.contains(&h) && !self.opening.contains_key(&h) {
                window::set_quiet(hwnd(h), false);
            }
        }
    }

    /// Whether this is a new window that a click on the bar may have opened.
    fn may_be_launched(&self, h: isize) -> bool {
        self.click.as_ref().is_some_and(|click| click.at.elapsed() < LAUNCH && !click.others.contains(&h))
            && self.settings.on
            && self.settings.launch
            && !self.ours.contains(&h)
            && !self.opening.contains_key(&h)
            && window::may_become_app(hwnd(h))
            && !window::minimised(hwnd(h))
    }

    /// Keeps a new window, already hidden, for `open_ready` if it was its icon that was clicked.
    fn opened(&mut self, h: isize) {
        let Some(&mut Click { x, bar, scale, ref shot, ref mut others, .. }) = self.click.as_mut() else { return };
        let from_icon = {
            let program = window::program(hwnd(h)).unwrap_or_default();
            let icons = self.finder.find_in(shot, hwnd(h), &program, bar, scale);
            icons.iter().any(|icon| (icon.x as f32 - x).abs() <= SLOT / 2.0 * scale)
        };
        if from_icon {
            self.opening.insert(h, Opening { shown: false, since: Instant::now() });
        } else {
            others.push(h);
            self.leave(h);
        }
    }

    /// Lets a new window open as it would without us.
    fn leave(&mut self, h: isize) {
        self.reveal(h);
        if !self.ours.contains(&h) {
            window::set_quiet(hwnd(h), false);
        }
    }

    /// Lets windows that have opened pour out, once there is something to see in them.
    fn open_ready(&mut self) -> Result<()> {
        for (h, mut state) in self.opening.clone() {
            // Many apps keep their new window off the screen until it is ready.
            if !state.shown && window::on_screen(hwnd(h)) {
                if !window::is_app(hwnd(h)) {
                    self.opening.remove(&h);
                    self.leave(h);
                    continue;
                }
                state = Opening { shown: true, since: Instant::now() };
                self.opening.insert(h, state);
            }
            let frame = window::frame(hwnd(h)).filter(|_| state.shown && self.ours.contains(&h));
            let pixels = frame.and_then(|frame| {
                if !self.mirrors.ready(h, frame) {
                    self.mirrors.prepare(h);
                }
                self.mirrors.copy(h, None)
            });
            let patience = if state.shown { PATIENCE } else { LAUNCH };
            if state.since.elapsed() < patience && pixels.as_ref().is_none_or(Pixels::blank) {
                continue;
            }
            self.opening.remove(&h);
            if let Some(pixels) = pixels {
                self.pictures.insert(h, self.overlay.picture(&pixels)?);
                self.maybe_restored(h)?;
            } else {
                self.leave(h);
            }
        }
        Ok(())
    }

    fn minimised(&mut self, h: isize) -> Result<()> {
        self.opening.remove(&h);
        if !self.settings.on || !self.ours.contains(&h) || self.overlay.restoring(h) == Some(false) {
            return Ok(());
        }
        let Some(&frame) = self.frames.get(&h) else { return Ok(()) };
        // Without somewhere to keep it hidden, the window gets Windows' plain restore.
        if self.animate(h, frame, false)? && !self.hidden.hide(h) {
            self.pictures.remove(&h);
        }
        Ok(())
    }

    /// Called for any sign of life from a window, as Windows reports a restored window's
    /// focus before the restore itself.
    fn maybe_restored(&mut self, h: isize) -> Result<()> {
        let coming = self.opening.contains_key(&h) || self.overlay.restoring(h) == Some(true);
        if !self.hidden.contains(h) || window::minimised(hwnd(h)) || coming {
            return Ok(());
        }
        let moving = match window::frame(hwnd(h)) {
            Some(frame) => self.animate(h, frame, true)?,
            None => false,
        };
        if !moving {
            self.reveal(h);
            self.overlay.cancel(h);
        }
        Ok(())
    }

    /// Shows a restored window for real.
    fn reveal(&mut self, h: isize) {
        self.hidden.show(h);
        self.pictures.remove(&h);
    }

    /// Drops everything about a window that has closed.
    fn forget(&mut self, h: isize) {
        if self.opening.remove(&h).is_some() {
            self.reveal(h);
        }
        if let Some(i) = self.ours.iter().position(|&o| o == h) {
            self.ours.remove(i);
            self.reveal(h);
            self.overlay.cancel(h);
            self.mirrors.remove(h);
            self.frames.remove(&h);
        }
    }

    // ---- The effect ----

    /// Sends a window at `frame` into the bar or back out. False if it is to go without.
    fn animate(&mut self, h: isize, frame: RECT, restoring: bool) -> Result<bool> {
        let Some((mut route, below)) = route(h, frame) else { return Ok(false) };
        let kept = self.pictures.get(&h).filter(|picture| picture.fits(route.window)).cloned();
        // Windows has already taken a minimised window away, so something stands in for it.
        let vanished = !restoring && self.overlay.restoring(h).is_none();
        let stand_in = vanished.then_some(StandIn { at: POINT { x: frame.left, y: frame.top }, below });
        let picture = match kept {
            Some(picture) => picture,
            None => {
                if !self.mirrors.ready(h, frame) {
                    self.mirrors.prepare(h);
                }
                let Some(pixels) = self.mirrors.copy(h, stand_in) else {
                    self.mirrors.park(h);
                    return Ok(false);
                };
                self.overlay.picture(&pixels)?
            }
        };
        self.pictures.insert(h, picture.clone());
        self.aim(h, &mut route);
        self.end_click(); // it was for this window
        let look = self.settings.look;
        // As on a Mac, holding Shift plays the effect in slow motion.
        let slow = if held_down(VK_SHIFT) { look.slow } else { 1.0 };
        let seconds = slow * if restoring { look.opening } else { look.closing };
        self.overlay.start(h, picture, route, Motion { restoring, seconds, look }, below)?;
        if vanished {
            unsafe {
                let _ = DwmFlush(); // the first frame is on screen before the stand-in goes
            }
        }
        self.mirrors.park(h);
        Ok(true)
    }

    /// Narrows a route's slot from the whole bar to the app's icon.
    fn aim(&mut self, h: isize, route: &mut Route) {
        let bar = route.slot.to_rect();
        let middle = (bar.top + bar.bottom) / 2;
        let program = window::program(hwnd(h)).unwrap_or_default();
        let found = self.finder.find(hwnd(h), &program, bar, route.scale);
        let clicked = pointer_in(bar).map(|p| {
            // The middle of the icon that was clicked, if the magnifier knows it.
            let x = self.magnifier.places.clicked(p.x as f32, route.scale).map_or(p.x, |x| x as i32);
            POINT { x, y: middle }
        });
        let found = self.own_icon(h, &program, &found, clicked, route.scale);
        if let Some(at) = found {
            self.places.insert(program.clone(), at);
        }
        // Not found: a click on the bar tells as much, then where it was before.
        let at = found
            .or(clicked)
            .or_else(|| self.places.get(&program).copied())
            .unwrap_or(POINT { x: (bar.left + bar.right) / 2, y: middle });
        let (x, y, half) = (at.x as f32, at.y as f32, SLOT * route.scale / 2.0);
        route.slot = Area { left: x - half, top: y - half, right: x + half, bottom: y + half };
    }

    /// Which of an app's icons, left to right, belongs to its window `h`: the one just clicked,
    /// else the one in the same place in the row as the window among the app's own, as Fenn adds
    /// new ones at the end. Icons left over are pinned ones, which come first.
    fn own_icon(&self, h: isize, program: &Path, icons: &[POINT], clicked: Option<POINT>, scale: f32) -> Option<POINT> {
        // An icon added for an app that opens pushes the clicked one aside by half its place.
        let limit = if self.click.is_some() { SLOT } else { SLOT / 2.0 } * scale;
        let away = |icon: &POINT| clicked.map_or(i32::MAX, |c| (c.x - icon.x).abs());
        if let [_, _, ..] = icons
            && let Some(icon) = icons.iter().min_by_key(|icon| away(icon)).filter(|icon| away(icon) as f32 <= limit)
        {
            return Some(*icon);
        }
        let same = |o: isize| window::is_app(hwnd(o)) && window::program(hwnd(o)).is_some_and(|p| p == program);
        let windows: Vec<isize> = self.ours.iter().copied().filter(|&o| icons.len() > 1 && same(o)).collect();
        let place = windows.iter().position(|&o| o == h).unwrap_or(0);
        icons.get(place + icons.len().saturating_sub(windows.len())).or(icons.last()).copied()
    }
}

/// The way from a window at `frame` to the whole bar and the window to stay below, or None
/// to leave it without the effect.
fn route(h: isize, frame: RECT) -> Option<(Route, HWND)> {
    let (monitor, work, scale) = window::monitor(frame);
    let fullscreen = window::covers(frame, monitor) && !window::has_caption(hwnd(h));
    if fullscreen || !window::animations_wanted() {
        return None;
    }
    let Bar { rect, lowest } = bar::bar(monitor, scale)?;
    let radius = window::corner_radius(frame, work, scale);
    Some((Route { window: frame.into(), slot: rect.into(), scale, radius }, lowest))
}

fn held_down(key: VIRTUAL_KEY) -> bool {
    // The top bit, which is the sign, is set while the key is down.
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

fn pointer() -> Option<POINT> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some(p)
}

fn pointer_in(r: RECT) -> Option<POINT> {
    pointer().filter(|p| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
}
