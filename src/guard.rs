//! A second copy of this program that only waits for the first to end, then undoes whatever
//! it left behind. No window may stay invisible, even if the first copy is killed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, io, process};

use windows::Win32::Foundation::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::Threading::*;

use crate::hidden::Hidden;
use crate::window;

/// The command-line switch that makes this program the guard.
pub const FLAG: &str = "--guard";

/// Starts the guard for this process. `folder` holds the list of hidden windows.
pub fn start(folder: &Path) -> io::Result<()> {
    unsafe {
        // The guard must not keep Fenn's pipes open.
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if let Ok(pipe) = GetStdHandle(id) {
                let _ = SetHandleInformation(pipe, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
    Command::new(env::current_exe()?)
        .arg(FLAG)
        .arg(process::id().to_string())
        .arg(folder)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Runs as the guard of process `pid`.
pub fn run(pid: u32, folder: PathBuf) {
    unsafe {
        // Failing to open it means that it has already ended.
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
    }
    drop(Hidden::open(folder)); // opening the list shows the windows on it
    for h in window::windows().into_iter().filter(|&h| window::is_app(h)) {
        window::set_quiet(h, false);
    }
}
