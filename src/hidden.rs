//! Keeps minimised windows fully transparent.
//!
//! Windows shows a restored window before it tells anyone, so the only way for the window
//! not to flash up ahead of its animation is for it to be invisible already. That makes it
//! vital that every window comes back whatever happens to this program: each one is written
//! to disk before it is hidden, and the next `Hidden::open` shows all that are listed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::{fs, io, thread};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::window::{answers, hwnd, pid_of};

/// The transparency settings of a layered window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layer {
    key: u32,
    alpha: u8,
    flags: u32,
}

impl Layer {
    /// None for a window without them. Also for one that supplies its own transparent
    /// picture (`UpdateLayeredWindow`), where they do not apply.
    fn of(w: HWND) -> Option<Layer> {
        let (mut key, mut alpha, mut flags) = (COLORREF(0), 0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        unsafe { GetLayeredWindowAttributes(w, Some(&mut key), Some(&mut alpha), Some(&mut flags)).ok()? };
        Some(Layer { key: key.0, alpha, flags: flags.0 })
    }

    fn apply(self, w: HWND) -> bool {
        let flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(self.flags);
        unsafe { SetLayeredWindowAttributes(w, COLORREF(self.key), self.alpha, flags).is_ok() }
    }

    /// The same settings, but nothing to be seen.
    fn invisible(self) -> Layer {
        Layer { alpha: 0, flags: self.flags | LWA_ALPHA.0, ..self }
    }
}

/// How to put a hidden window back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    /// Its process, as window numbers are reused.
    pid: u32,
    /// Its own transparency, for apps that use it (many Electron ones, such as Claude).
    layer: Option<Layer>,
}

/// How long to wait for the program of a window that is to be hidden or shown, in milliseconds.
const ANSWER: u32 = 100;
/// The same for one that is starting.
const START: u32 = 5000;

/// The windows hidden at the moment.
pub struct Hidden {
    file: PathBuf,
    windows: HashMap<isize, Entry>,
    /// For those that `hide_soon` was asked to hide: whether that is still wanted.
    soon: HashMap<isize, Arc<Mutex<bool>>>,
}

impl Hidden {
    /// Shows whatever an earlier run left hidden.
    pub fn open(folder: PathBuf) -> Hidden {
        // Without the folder nothing can be listed, and `hide` then refuses.
        let _ = fs::create_dir_all(&folder);
        let file = folder.join("hidden-windows.txt");
        let windows = parse(&fs::read_to_string(&file).unwrap_or_default());
        let mut hidden = Hidden { file, windows, soon: HashMap::new() };
        hidden.show_all();
        hidden
    }

    pub fn contains(&self, h: isize) -> bool {
        self.windows.contains_key(&h)
    }

    /// False if the window cannot be hidden safely; it is then left alone.
    pub fn hide(&mut self, h: isize) -> bool {
        if self.contains(h) {
            return true;
        }
        let w = hwnd(h);
        let extra = extended_style(w);
        let layered = extra & WS_EX_LAYERED.0 != 0;
        let layer = Layer::of(w);
        if layered && layer.is_none() || !layered && !answers(w, ANSWER) {
            return false;
        }
        self.windows.insert(h, Entry { pid: pid_of(w), layer: layer.filter(|_| layered) });
        if self.save().is_err() {
            self.windows.remove(&h);
            return false;
        }
        if !layered {
            set_extended_style(w, extra | WS_EX_LAYERED.0);
        }
        let opaque = Layer { key: 0, alpha: 255, flags: 0 };
        let done = layer.filter(|_| layered).unwrap_or(opaque).invisible().apply(w);
        if !done {
            self.show(h);
        }
        done
    }

    /// Hides a window whose program is still starting, as soon as that answers. False if it cannot
    /// be done safely.
    pub fn hide_soon(&mut self, h: isize) -> bool {
        let w = hwnd(h);
        if self.contains(h) || extended_style(w) & WS_EX_LAYERED.0 != 0 {
            return self.hide(h);
        }
        self.windows.insert(h, Entry { pid: pid_of(w), layer: None });
        if self.save().is_err() {
            self.windows.remove(&h);
            return false;
        }
        let wanted = Arc::new(Mutex::new(true));
        self.soon.insert(h, wanted.clone());
        thread::spawn(move || {
            let w = hwnd(h);
            if !answers(w, START) {
                return;
            }
            let wanted = wanted.lock().unwrap_or_else(PoisonError::into_inner);
            let extra = extended_style(w);
            // The app may have begun to use transparency itself; then it is left alone.
            if *wanted && extra & WS_EX_LAYERED.0 == 0 {
                set_extended_style(w, extra | WS_EX_LAYERED.0);
                Layer { key: 0, alpha: 0, flags: LWA_ALPHA.0 }.apply(w);
            }
        });
        true
    }

    /// Makes sure that no thread hides the window from now on.
    fn not_soon(&mut self, h: isize) {
        if let Some(wanted) = self.soon.remove(&h) {
            *wanted.lock().unwrap_or_else(PoisonError::into_inner) = false;
        }
    }

    pub fn show(&mut self, h: isize) {
        self.not_soon(h);
        if let Some(entry) = self.windows.remove(&h) {
            put_back(h, entry);
            // Failing leaves a stale line, which the next start finds nothing to do for.
            let _ = self.save();
        }
    }

    pub fn show_all(&mut self) {
        for (h, entry) in std::mem::take(&mut self.windows) {
            self.not_soon(h);
            put_back(h, entry);
        }
        let _ = self.save();
    }

    fn save(&self) -> io::Result<()> {
        fs::write(&self.file, self.windows.iter().map(|(&h, &entry)| line(h, entry)).collect::<String>())
    }
}

fn extended_style(w: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 }
}

fn set_extended_style(w: HWND, style: u32) {
    unsafe { SetWindowLongPtrW(w, GWL_EXSTYLE, style as isize) };
}

fn put_back(h: isize, entry: Entry) {
    let w = hwnd(h);
    // Its number may belong to another window now, or the app may have set a transparency of
    // its own since; neither is ours to change.
    if pid_of(w) != entry.pid || Layer::of(w).is_none_or(|now| now.alpha != 0) {
        return;
    }
    if let Some(layer) = entry.layer {
        layer.apply(w);
        return;
    }
    Layer { key: 0, alpha: 255, flags: LWA_ALPHA.0 }.apply(w);
    if !answers(w, ANSWER) {
        return; // it can be seen, and an opaque layer does no harm
    }
    set_extended_style(w, extended_style(w) & !WS_EX_LAYERED.0);
    // Without the layer some windows need telling to paint themselves again.
    unsafe {
        let _ = RedrawWindow(Some(w), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}

/// `window pid`, followed by `key alpha flags` for a window with its own transparency.
fn line(h: isize, Entry { pid, layer }: Entry) -> String {
    match layer {
        Some(Layer { key, alpha, flags }) => format!("{h} {pid} {key} {alpha} {flags}\n"),
        None => format!("{h} {pid}\n"),
    }
}

/// Reads what `line` wrote, passing over lines it cannot make sense of.
fn parse(text: &str) -> HashMap<isize, Entry> {
    let entry = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        let (h, pid, layer) = match words[..] {
            [h, pid] => (h, pid, None),
            [h, pid, key, alpha, flags] => {
                let (key, alpha, flags) = (key.parse().ok()?, alpha.parse().ok()?, flags.parse().ok()?);
                (h, pid, Some(Layer { key, alpha, flags }))
            }
            _ => return None,
        };
        Some((h.parse().ok()?, Entry { pid: pid.parse().ok()?, layer }))
    };
    text.lines().filter_map(entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_survives_being_written_and_read() {
        let layer = Layer { key: 0xff00ff, alpha: 200, flags: 3 };
        let windows = HashMap::from([(12, Entry { pid: 34, layer: None }), (-5, Entry { pid: 6, layer: Some(layer) })]);
        let text: String = windows.iter().map(|(&h, &entry)| line(h, entry)).collect();
        assert_eq!(parse(&text), windows);
    }

    #[test]
    fn a_damaged_list_is_read_as_far_as_possible() {
        let read = parse("12 34\nrubbish\n56\n1 2 3\n78 90\n-5 x\n1 2 3 256 2");
        let plain = |pid| Entry { pid, layer: None };
        assert_eq!(read, HashMap::from([(12, plain(34)), (78, plain(90))]));
    }

    #[test]
    fn a_window_shown_before_its_program_answers_stays_visible() {
        use windows::core::w;
        let folder = std::env::temp_dir().join(format!("macos-style-test-{}", std::process::id()));
        let mut hidden = Hidden::open(folder.clone());
        let make = || unsafe {
            CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 9, 9, None, None, None, None)
                .unwrap()
        };
        // Its thread, this one, answers only here.
        let answer = || {
            for _ in 0..30 {
                let mut message = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                }
                thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let (kept, let_go) = (make(), make());
        assert!(hidden.hide_soon(kept.0 as isize) && hidden.hide_soon(let_go.0 as isize));
        hidden.show(let_go.0 as isize);
        answer();
        assert_eq!(Layer::of(kept).map(|layer| layer.alpha), Some(0));
        assert_eq!(extended_style(let_go) & WS_EX_LAYERED.0, 0);
        let _ = fs::remove_dir_all(folder);
    }
}
