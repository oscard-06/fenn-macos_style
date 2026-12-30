//! Fenn plugin: the macOS genie effect for windows going to and from Fenn's taskbar, and
//! the Dock's magnification for the icons on it.
//!
//! One thread animates the windows and talks to Fenn; it sleeps until Windows reports a window
//! event or Fenn sends a line. One draws the magnified icons, and one reads the bar for it.
//! README.md has a map of the files.

// Without a console, Windows starts no console host beside the plugin.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod bar;
mod dock;
mod events;
mod genie;
mod guard;
mod hidden;
mod icons;
mod magnifier;
mod matching;
mod mirror;
mod overlay;
mod page;
mod pixels;
mod preview;
mod reader;
mod settings;
mod surface;
mod window;

use std::path::PathBuf;
use std::{env, process};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_NOREMOVE, PeekMessageW};
use windows::core::Result;

use app::App;
use hidden::Hidden;

fn main() {
    let arguments: Vec<String> = env::args().collect();
    if let [_, flag, pid, folder] = arguments.as_slice()
        && flag == guard::FLAG
        && let Ok(pid) = pid.parse()
    {
        return guard::run(pid, folder.into());
    }
    if let Err(e) = run() {
        // Fenn starts the plugin again, which also gets it a new graphics device.
        eprintln!("macos-style stopped: {e}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // Makes this thread's message queue before anything posts to it.
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
    }
    let folder = env::var_os("FENN_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| env::temp_dir().join("macos-style"));
    // First, so windows left hidden come back even if the graphics then fail.
    let hidden = Hidden::open(folder.clone());
    guard::start(&folder)?;
    let mut app = App::new(folder, hidden)?;
    unsafe {
        // A minimised window is gone before we hear of it: every millisecond shows.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    // Before looking at the windows already open, or one opened in between would be missed.
    events::watch_windows();
    let ended = app.run(&events::read_fenn());
    // Also after a graphics failure: a window must never stay hidden.
    app.let_go();
    ended
}
