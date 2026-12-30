//! The windows on their way to and from the bar. They are drawn over the whole desktop, just
//! under Fenn's taskbar, so that they slide beneath the bar as they do under the Dock.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::genie::{self, Area};
use crate::magnifier::Places;
use crate::pixels::Pixels;
use crate::settings::Look;
use crate::surface::{Picture, Sprite, Surface, Vertex};

/// How long a restored window's picture stays over the real one, which may still be
/// painting itself.
const COVER: Duration = Duration::from_millis(60);

/// Where one window goes, in screen pixels.
#[derive(Clone, Copy)]
pub struct Route {
    pub window: Area,
    pub slot: Area,
    /// Pixels per point.
    pub scale: f32,
    /// Radius of the window's corners.
    pub radius: f32,
}

/// How one window moves.
#[derive(Clone, Copy)]
pub struct Motion {
    pub restoring: bool,
    /// Seconds from one end to the other.
    pub seconds: f32,
    pub look: Look,
}

/// One window on its way.
struct Anim {
    key: isize,
    picture: Picture,
    route: Route,
    motion: Motion,
    started: Instant,
    /// Progress when it started, for one turned round half way.
    from: f32,
    /// When it got there, once the caller has been told.
    arrived: Option<Instant>,
}

impl Anim {
    fn progress(&self) -> f32 {
        let moved = self.motion.look.easing.at(self.started.elapsed().as_secs_f32() / self.motion.seconds);
        (if self.motion.restoring { self.from - moved } else { self.from + moved }).clamp(0.0, 1.0)
    }

    fn done(&self) -> bool {
        self.progress() == if self.motion.restoring { 0.0 } else { 1.0 }
    }

    fn sprite(&self, places: &Places) -> Sprite<'_> {
        let (progress, Route { window, slot, scale, radius }) = (self.progress(), self.route);
        // The icon may be drawn elsewhere while the bar is magnified, and move with the pointer.
        let aside = places.aside((slot.left + slot.right) / 2.0, scale);
        let slot = Area { left: slot.left + aside, right: slot.right + aside, ..slot };
        let mesh = genie::rows(progress, window, slot, scale, &self.motion.look)
            .iter()
            .flat_map(|r| [Vertex { at: [r.left, r.y], uv: [0.0, r.v] }, Vertex { at: [r.right, r.y], uv: [1.0, r.v] }])
            .collect();
        let strength = genie::strength(progress, &self.motion.look);
        Sprite { picture: &self.picture, mesh, radius, strength, opaque: true, fine: false }
    }
}

pub struct Overlay {
    surface: Surface,
    places: Places,
    anims: Vec<Anim>,
}

/// The whole desktop, all monitors together: left, top, width, height.
fn desktop() -> [i32; 4] {
    unsafe {
        [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m))
    }
}

impl Overlay {
    pub fn new(places: Places) -> Result<Overlay> {
        Ok(Overlay { surface: Surface::new(desktop())?, places, anims: Vec::new() })
    }

    /// Puts a picture on the graphics card.
    pub fn picture(&self, pixels: &Pixels) -> Result<Picture> {
        self.surface.picture(pixels)
    }

    /// Whether anything is moving.
    pub fn busy(&self) -> bool {
        !self.anims.is_empty()
    }

    /// Whether a window is moving, and if so whether it is on its way back.
    pub fn restoring(&self, key: isize) -> Option<bool> {
        self.anims.iter().find(|a| a.key == key).map(|a| a.motion.restoring)
    }

    /// Starts one window moving; one already moving turns round where it is.
    /// `under` is the window to stay beneath.
    pub fn start(&mut self, key: isize, picture: Picture, mut route: Route, motion: Motion, under: HWND) -> Result<()> {
        let from = match self.anims.iter().position(|a| a.key == key) {
            Some(i) => {
                let old = self.anims.remove(i);
                route = old.route;
                old.progress()
            }
            None if motion.restoring => 1.0,
            None => 0.0,
        };
        self.surface.resize(desktop())?;
        self.surface.show(under)?;
        self.anims.push(Anim { key, picture, route, motion, started: Instant::now(), from, arrived: None });
        self.draw()
    }

    /// Drops a window's animation where it is.
    pub fn cancel(&mut self, key: isize) {
        self.anims.retain(|a| a.key != key);
        self.hide_if_idle();
    }

    pub fn cancel_all(&mut self) {
        self.anims.clear();
        self.hide_if_idle();
    }

    /// Draws the next frame. Returns the restored windows that have just arrived: their
    /// pictures stay a moment longer, so the real windows can be shown beneath them.
    pub fn frame(&mut self) -> Result<Vec<isize>> {
        self.draw()?;
        let mut restored = Vec::new();
        for a in self.anims.iter_mut().filter(|a| a.arrived.is_none() && a.done()) {
            a.arrived = Some(Instant::now());
            if a.motion.restoring {
                restored.push(a.key);
            }
        }
        self.anims.retain(|a| a.arrived.is_none_or(|t| a.motion.restoring && t.elapsed() < COVER));
        self.hide_if_idle();
        Ok(restored)
    }

    fn hide_if_idle(&mut self) {
        if self.anims.is_empty() {
            self.surface.hide();
        }
    }

    fn draw(&self) -> Result<()> {
        self.surface.draw(&self.anims.iter().map(|a| a.sprite(&self.places)).collect::<Vec<_>>())
    }
}
