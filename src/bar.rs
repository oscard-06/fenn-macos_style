//! Where Fenn's taskbar is.

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::window;

/// Height of the bar in points. Its window is taller, to leave room for previews.
const HEIGHT: f32 = 50.0;
/// Titles of Fenn's window for the bar and of the one that blurs what is behind it.
const BAR: &str = "Fenn Taskbar";
const BACKDROP: &str = "Fenn backdrop";

pub struct Bar {
    pub rect: RECT,
    /// Fenn's lowest window there: whatever goes under the bar goes under this.
    pub lowest: HWND,
}

fn title(h: HWND) -> String {
    let mut buffer = [0u16; 32];
    let n = unsafe { GetWindowTextW(h, &mut buffer) };
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

/// Fenn's window for the bar the pointer is on, at `p`, if that is really there: not behind a
/// fullscreen window, nor hidden.
pub fn under_pointer(p: POINT) -> Option<HWND> {
    unsafe {
        let top = GetAncestor(WindowFromPoint(p), GA_ROOT);
        (title(top) == BAR).then_some(top)
    }
}

/// The strip of a monitor's lower edge where Fenn's bar goes.
pub fn strip(monitor: RECT, scale: f32) -> RECT {
    RECT { top: monitor.bottom - (HEIGHT * scale) as i32, ..monitor }
}

/// Fenn's bar on the monitor `monitor`.
pub fn bar(monitor: RECT, scale: f32) -> Option<Bar> {
    let windows: Vec<(HWND, RECT)> = window::windows()
        .into_iter()
        .filter(|&h| unsafe { IsWindowVisible(h).as_bool() })
        .filter(|&h| matches!(title(h).as_str(), BAR | BACKDROP))
        .filter_map(|h| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(h, &mut r).ok()? };
            Some((h, r))
        })
        .collect();
    let inside = |r: &RECT| {
        r.left >= monitor.left && r.right <= monitor.right && r.bottom <= monitor.bottom && r.top >= monitor.top
    };
    let (_, whole) = *windows.iter().find(|(h, r)| title(*h) == BAR && inside(r))?;
    let (lowest, _) = *windows.iter().rev().find(|(_, r)| *r == whole)?;
    Some(Bar { rect: strip(whole, scale), lowest })
}
