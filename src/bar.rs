//! Where Fenn's taskbar is.

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{icons, window};

/// Height of the bar in points. Its window is taller, to leave room for previews.
const HEIGHT: f32 = 50.0;
/// How far the bar of Fenn's floating style stays off the monitor's lower edge, in points.
const GAP: f32 = 6.0;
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

pub fn is_bar(h: HWND) -> bool {
    title(h) == BAR
}

/// Fenn's window for the bar the pointer is on, at `p`, if that is really there: not behind a
/// fullscreen window, nor hidden.
pub fn under_pointer(p: POINT) -> Option<HWND> {
    unsafe {
        let top = GetAncestor(WindowFromPoint(p), GA_ROOT);
        is_bar(top).then_some(top)
    }
}

/// Where Fenn's bar goes on a monitor.
fn strip(monitor: RECT, floating: bool, scale: f32) -> RECT {
    let bottom = monitor.bottom - if floating { (GAP * scale) as i32 } else { 0 };
    RECT { top: bottom - (HEIGHT * scale) as i32, bottom, ..monitor }
}

/// Whether `p` is as low on a monitor as Fenn's bar reaches in any of its styles.
pub fn low_enough(p: POINT, monitor: RECT, scale: f32) -> bool {
    p.y >= strip(monitor, true, scale).top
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
    let (_, whole) = *windows.iter().find(|(h, r)| is_bar(*h) && inside(r))?;
    let (lowest, _) = *windows.iter().rev().find(|(_, r)| *r == whole)?;
    Some(Bar { rect: strip(whole, icons::bar_floats(), scale), lowest })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_floating_bar_is_a_little_higher() {
        let monitor = RECT { left: 0, top: 0, right: 3440, bottom: 1440 };
        assert_eq!(strip(monitor, false, 1.0), RECT { top: 1390, ..monitor });
        assert_eq!(strip(monitor, true, 1.0), RECT { top: 1384, bottom: 1434, ..monitor });
        assert!(
            low_enough(POINT { x: 9, y: 1384 }, monitor, 1.0) && !low_enough(POINT { x: 9, y: 1383 }, monitor, 1.0)
        );
    }
}
