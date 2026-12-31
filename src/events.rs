//! What the main thread waits for: window events from Windows and lines from Fenn.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use serde_json::Value;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;

/// First and last event of each range to be told of.
const WATCHED: [(u32, u32); 9] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    // A window takes hold of the mouse when it is clicked, as Fenn's bar does.
    (EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTURESTART),
    (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    // A window is made a little before it is shown, which is the time to hide it.
    (EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE),
    (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
    // A new window often gets the focus before it can be seen; these say when it can.
    (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
    (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED),
    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
];

thread_local! {
    static QUEUE: RefCell<VecDeque<(u32, isize)>> = const { RefCell::new(VecDeque::new()) };
}

/// Starts collecting window events for this thread, which must run a message loop.
pub fn watch_windows() {
    for (first, last) in WATCHED {
        unsafe {
            SetWinEventHook(first, last, None, Some(collect), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
        };
    }
}

/// The oldest window event not dealt with yet: what happened, and to which window.
pub fn next() -> Option<(u32, isize)> {
    QUEUE.with_borrow_mut(VecDeque::pop_front)
}

unsafe extern "system" fn collect(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    // Only whole windows, not the many parts moving inside them.
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() || is_child(h) {
        return;
    }
    QUEUE.with_borrow_mut(|queue| queue.push_back((event, h.0 as isize)));
    wake(unsafe { GetCurrentThreadId() });
}

fn is_child(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD.0 != 0 }
}

/// Makes a thread's GetMessage return.
pub fn wake(thread: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0));
    }
}

/// Reads Fenn's messages on a thread of their own, waking this one for each. None means
/// that Fenn has gone.
pub fn read_fenn() -> Receiver<Option<Value>> {
    let main = unsafe { GetCurrentThreadId() };
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(io::Result::ok) {
            if let Ok(message) = serde_json::from_str(&line) {
                let _ = send.send(Some(message));
                wake(main);
            }
        }
        let _ = send.send(None);
        wake(main);
    });
    receive
}

/// Sends Fenn a message. If Fenn has gone, `read_fenn` is what notices.
pub fn tell_fenn(message: Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|_| out.flush());
}
