//! Live copies of other programs' windows.
//!
//! A mirror is a window of ours that shows another one through a DWM thumbnail. Windows
//! keeps that picture for minimised and transparent windows too, which cannot be copied
//! directly, and the mirror can take a window's place on screen the moment it vanishes.
//!
//! Connecting a mirror can take 25 ms, far too long once a window has gone, so every window
//! has its own, connected ahead of time and waiting off screen.

use std::collections::HashMap;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::pixels::{self, Pixels};
use crate::window::hwnd;

/// Off every screen. Mirrors wait here rather than hidden, as moving a window shows it a
/// frame sooner than unhiding it.
const AWAY: POINT = POINT { x: -32000, y: -32000 };
/// PW_RENDERFULLCONTENT, which the `windows` crate leaves out.
const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

struct Mirror {
    window: HWND,
    /// Windows' number for the connection, or 0.
    thumbnail: isize,
    /// Size of the picture it is set up for.
    size: SIZE,
}

impl Mirror {
    fn new(of: HWND) -> Result<Mirror> {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                w!("Static"),
                w!("macOS Style mirror"),
                WS_POPUP,
                AWAY.x,
                AWAY.y,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            // From here on `drop` cleans up, whichever step fails.
            let mut mirror = Mirror { window, thumbnail: 0, size: SIZE::default() };
            SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA)?;
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            mirror.thumbnail = DwmRegisterThumbnail(window, of)?;
            mirror.fit()?;
            Ok(mirror)
        }
    }

    /// Sets the picture up for the size the window has now.
    fn fit(&mut self) -> Result<()> {
        unsafe {
            let size = DwmQueryThumbnailSourceSize(self.thumbnail)?;
            if size != self.size {
                let shown = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                    rcDestination: RECT { left: 0, top: 0, right: size.cx, bottom: size.cy },
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                DwmUpdateThumbnailProperties(self.thumbnail, &shown)?;
                self.size = size;
                self.park();
            }
            Ok(())
        }
    }

    fn place(&self, at: POINT, below: HWND) {
        unsafe {
            let _ = SetWindowPos(self.window, Some(below), at.x, at.y, self.size.cx, self.size.cy, SWP_NOACTIVATE);
        }
    }

    /// Out of sight, at full size: having to grow as well would make it a frame late.
    fn park(&self) {
        self.place(AWAY, HWND_TOPMOST);
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        unsafe {
            if self.thumbnail != 0 {
                let _ = DwmUnregisterThumbnail(self.thumbnail);
            }
            let _ = DestroyWindow(self.window);
        }
    }
}

/// Where a mirror stands in for its window, and the window it goes just below.
#[derive(Clone, Copy)]
pub struct StandIn {
    pub at: POINT,
    pub below: HWND,
}

/// One mirror per window.
#[derive(Default)]
pub struct Mirrors(HashMap<isize, Mirror>);

impl Mirrors {
    /// Whether `h` has a mirror set up for a window as large as `r`.
    pub fn ready(&self, h: isize, r: RECT) -> bool {
        self.0.get(&h).is_some_and(|m| m.size == SIZE { cx: r.right - r.left, cy: r.bottom - r.top })
    }

    /// Connects a mirror to `h`, or fits the one it has to the window's present size.
    pub fn prepare(&mut self, h: isize) {
        let fitted = self.0.get_mut(&h).is_some_and(|m| m.fit().is_ok());
        if !fitted {
            self.0.remove(&h);
            // On failure `copy` finds no mirror, and the window goes without the effect.
            if let Ok(mirror) = Mirror::new(hwnd(h)) {
                self.0.insert(h, mirror);
            }
        }
    }

    /// Copies the picture of `h`. With `stand_in` the mirror also takes the window's place
    /// on screen, until `park`.
    pub fn copy(&self, h: isize, stand_in: Option<StandIn>) -> Option<Pixels> {
        let mirror = self.0.get(&h)?;
        if let Some(StandIn { at, below }) = stand_in {
            mirror.place(at, below);
        }
        unsafe {
            if stand_in.is_some() {
                let _ = DwmFlush(); // on screen before the copy starts, which would hold it up
            }
            pixels::bitmap(mirror.size.cx, mirror.size.cy, |dc| PrintWindow(mirror.window, dc, FULL_CONTENT).as_bool())
        }
    }

    /// Sends the mirror of `h` back out of sight, still connected.
    pub fn park(&self, h: isize) {
        if let Some(mirror) = self.0.get(&h) {
            mirror.park();
        }
    }

    pub fn remove(&mut self, h: isize) {
        self.0.remove(&h);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}
