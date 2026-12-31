//! Questions about, and small changes to, other programs' windows.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

/// Windows are kept by number, which can be hashed and sent about; this gives the handle back.
pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut c_void)
}

/// All top-level windows, front to back.
pub fn windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(h: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// The visible rectangle, without the invisible resize borders.
pub fn frame(h: HWND) -> Option<RECT> {
    let (mut visible, mut whole) = (RECT::default(), RECT::default());
    unsafe {
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut visible as *mut _ as *mut c_void, size).ok()?;
        GetWindowRect(h, &mut whole).ok()?;
    }
    let r = without_bottom_border(visible, whole);
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

/// Just after a restore, Windows counts the invisible border below a window as visible,
/// though not those beside it. All three are equally wide, so a side tells how much to cut.
fn without_bottom_border(visible: RECT, whole: RECT) -> RECT {
    let border = (visible.left - whole.left).max(0);
    if visible.bottom == whole.bottom { RECT { bottom: visible.bottom - border, ..visible } } else { visible }
}

pub fn minimised(h: HWND) -> bool {
    unsafe { IsIconic(h).as_bool() }
}

/// (monitor, its work area, pixels per point) for the monitor holding `r`.
pub fn monitor(r: RECT) -> (RECT, RECT, f32) {
    unsafe {
        let m = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut info);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (info.rcMonitor, info.rcWork, x as f32 / 96.0)
    }
}

/// An ordinary app window: on screen (or minimised), nobody else's, able to be minimised.
pub fn is_app(h: HWND) -> bool {
    on_screen(h) && has_style(h, WS_MINIMIZEBOX) && is_free(h)
}

/// Whether a window is an app's, or may be once it is shown: many get their buttons later.
pub fn may_become_app(h: HWND) -> bool {
    (has_style(h, WS_MINIMIZEBOX) || !has_style(h, WS_VISIBLE) && has_style(h, WS_THICKFRAME)) && is_free(h)
}

/// Whether it is shown (or minimised), and not kept off the screen until it is ready.
pub fn on_screen(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4);
        cloaked == 0 && IsWindowVisible(h).as_bool()
    }
}

/// Neither part of another window, nor a tool that belongs to one.
fn is_free(h: HWND) -> bool {
    unsafe {
        let extra = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        GetAncestor(h, GA_ROOT) == h
            && GetWindow(h, GW_OWNER).is_err()
            && extra & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
    }
}

pub fn has_style(h: HWND, style: WINDOW_STYLE) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & style.0 == style.0 }
}

/// Whether it has a title bar, which a fullscreen game or video has not.
pub fn has_caption(h: HWND) -> bool {
    has_style(h, WS_CAPTION)
}

pub fn covers(r: RECT, monitor: RECT) -> bool {
    r.left <= monitor.left && r.top <= monitor.top && r.right >= monitor.right && r.bottom >= monitor.bottom
}

/// Windows 11 rounds a window's corners by 8 points unless it is maximised or snapped.
pub fn corner_radius(r: RECT, work: RECT, scale: f32) -> f32 {
    let docked = r.top <= work.top && (r.left <= work.left || r.right >= work.right);
    if docked { 0.0 } else { 8.0 * scale }
}

/// The user's Windows setting for animations in general.
pub fn animations_wanted() -> bool {
    let mut on = BOOL::from(true);
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || on.as_bool()
}

/// Switches Windows' own animations for one window off or back on. Fails for windows we
/// have no rights over (programs run as administrator).
pub fn set_quiet(h: HWND, quiet: bool) -> bool {
    let value = BOOL::from(quiet);
    unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &value as *const _ as *const c_void, 4).is_ok() }
}

/// Whether a window's program answers within so many milliseconds. Changing the style of one that
/// does not would hold us up until it does, and many are busy while they start.
pub fn answers(h: HWND, within: u32) -> bool {
    unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, within, None).0 != 0 }
}

/// The process a window belongs to, or 0 if there is no such window.
pub fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// The .exe a window belongs to.
pub fn program(h: HWND) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid_of(h)).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let named =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(process);
        named.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_below_a_window_never_counts() {
        let whole = RECT { left: 900, top: 250, right: 1716, bottom: 789 };
        let visible = RECT { left: 907, top: 250, right: 1709, bottom: 782 };
        assert_eq!(without_bottom_border(visible, whole), visible);
        assert_eq!(without_bottom_border(RECT { bottom: 789, ..visible }, whole), visible);
        assert_eq!(without_bottom_border(whole, whole), whole, "a window that draws its own frame has none");
    }

    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1030 };

    #[test]
    fn only_free_windows_have_round_corners() {
        assert_eq!(corner_radius(RECT { left: 100, top: 100, right: 900, bottom: 700 }, WORK, 1.5), 12.0);
        assert_eq!(corner_radius(WORK, WORK, 1.5), 0.0);
        assert_eq!(corner_radius(RECT { right: 960, ..WORK }, WORK, 1.0), 0.0);
        assert_eq!(corner_radius(RECT { left: 960, ..WORK }, WORK, 1.0), 0.0);
    }
}
