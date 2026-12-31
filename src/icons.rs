//! Finds an app's icon on Fenn's taskbar. Fenn does not say where icons are, so the picture
//! it would draw for the app is looked for in a screenshot of the bar.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::{env, fs, thread};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PWSTR};

use crate::matching::{Icon, Plane};
use crate::pixels::{self, Pixels};
use crate::window;

/// The sizes Fenn draws icons at (their longest side), in points.
pub const SIZES: [f32; 5] = [20.0, 21.0, 22.0, 23.0, 24.0];
/// Fenn shrinks an icon a little while it is pressed, and for a moment after.
const PRESSED: [f32; 2] = [18.0, 19.0];
/// Pixels asked of Windows for an icon that is to be recognised, and for one to be shown
/// larger than the bar has it.
const PLAIN: i32 = 64;
const LARGE: i32 = 256;

/// The ID and the program of every app in the start menu. Many programs give their windows an ID
/// that nobody else can ask for, and Fenn's settings know them by it.
static INSTALLED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Finds icons, remembering the pictures already loaded.
pub struct Finder {
    loaded: HashMap<String, Vec<Icon>>,
    /// Programs that were there when `INSTALLED` was last read.
    known: HashSet<PathBuf>,
}

impl Finder {
    pub fn new() -> Finder {
        read_installed();
        Finder { loaded: HashMap::new(), known: HashSet::new() }
    }

    /// The centres of the window's icon on the bar, in screen pixels, left to right: more than one
    /// if the app has several windows.
    pub fn find(&mut self, h: HWND, program: &Path, bar: RECT, scale: f32) -> Vec<POINT> {
        pixels::screenshot(bar).map_or_else(Vec::new, |shot| self.find_in(&shot, h, program, bar, scale))
    }

    /// The same in a screenshot of the bar taken before.
    pub fn find_in(&mut self, shot: &Pixels, h: HWND, program: &Path, bar: RECT, scale: f32) -> Vec<POINT> {
        let pictures = self.load(h, program);
        let mut places: Vec<POINT> = copies(&Plane::new(shot), pictures, scale)
            .into_iter()
            .map(|(_, x, y)| POINT { x: bar.left + x as i32, y: bar.top + y as i32 })
            .collect();
        places.sort_by_key(|p| p.x);
        places
    }

    /// The pictures Fenn may be drawing for a window, likeliest first: the icon chosen in Fenn's
    /// settings, or else the app's own. Both only if it is not certain that the choice is for this
    /// program, as its own could be taken for another icon on the bar.
    /// Worth calling ahead, as the first time takes tens of milliseconds.
    pub fn load(&mut self, h: HWND, program: &Path) -> &[Icon] {
        if self.known.insert(program.to_owned()) {
            // It may have been installed just now. Its ID is then known the next time.
            read_installed();
        }
        let id = app_id(h);
        let path = program.to_string_lossy().into_owned();
        let keys = keys(id.as_deref(), &path);
        // Read every time, as the user can change an icon while we run.
        let config = config();
        let chosen = chosen_icon(&config, &keys);
        self.loaded.entry(format!("{keys:?}{chosen:?}")).or_insert_with(|| {
            let certain = chosen.as_ref().is_some_and(|c| c.certain);
            let chosen = chosen.and_then(|c| fenn_icon(&c.name));
            if certain && chosen.is_some() {
                return Vec::from_iter(chosen);
            }
            let pins = pinned(&config).into_iter().filter(|(key, _)| keys.iter().any(|k| same_program(k, key)));
            let sources = id.iter().map(|id| in_apps_folder(id)).chain([path]).chain(pins.map(|(_, target)| target));
            chosen.into_iter().chain(sources.filter_map(|source| shell_icon(&source, PLAIN))).collect()
        })
    }
}

/// Every copy on the bar of the likeliest picture that is there, as `Plane::find` gives them.
fn copies(bar: &Plane, pictures: &[Icon], scale: f32) -> Vec<(f32, usize, usize)> {
    let at_best_size = |picture: &Icon| {
        PRESSED
            .iter()
            .chain(&SIZES)
            .map(|points| bar.find(&picture.resized((points * scale).round() as usize)))
            .filter(|copies| !copies.is_empty())
            .max_by(|a, b| a[0].0.total_cmp(&b[0].0))
    };
    pictures.iter().find_map(at_best_size).unwrap_or_default()
}

/// An app that may be on the bar.
pub struct App {
    /// Its icon as large as there is, for the graphics card, with a see-through margin.
    pub large: Pixels,
    /// The width of that margin at the sides, and above and below, as a share of the icon.
    pub margin: [f32; 2],
    /// Its icon as Fenn may draw it, at each of `SIZES`.
    pub drawn: Vec<Icon>,
}

impl App {
    pub fn new(icon: &Icon, scale: f32) -> App {
        const MARGIN: u32 = 8;
        let drawn = SIZES.map(|points| icon.resized((points * scale).round() as usize)).into();
        let mut large = icon.to_pixels();
        // Some programs have no more than the small icon that Windows' own taskbar shows.
        if large.width.max(large.height) < (96.0 * scale) as u32 {
            large = large.enlarged();
        }
        let margin = [large.width, large.height].map(|size| MARGIN as f32 / size as f32);
        App { large: large.padded(MARGIN), margin, drawn }
    }
}

/// The icons of all apps that may be on the bar. They are loaded by a thread of their own, as
/// Windows can take its time over one.
pub struct Library {
    ask: Sender<f32>,
    answers: Receiver<Vec<Arc<App>>>,
    pub apps: Vec<Arc<App>>,
}

impl Library {
    /// `wake` is called whenever there are other icons to `collect`.
    pub fn start(wake: impl Fn() + Send + 'static) -> Library {
        let (ask, asked) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut loaded = HashMap::new();
            let mut last = 0.0;
            while let Ok(scale) = asked.recv() {
                // Several questions at once need only one answer.
                let scale = asked.try_iter().last().unwrap_or(scale);
                if scale != last {
                    loaded.clear();
                    last = scale;
                }
                if load_new(&mut loaded, scale) {
                    if answer.send(loaded.values().cloned().collect()).is_err() {
                        return;
                    }
                    wake();
                }
            }
        });
        Library { ask, answers, apps: Vec::new() }
    }

    /// Has the icons of apps loaded that were pinned or opened since the last time.
    pub fn refresh(&self, scale: f32) {
        let _ = self.ask.send(scale);
    }

    /// Takes in what has been loaded.
    pub fn collect(&mut self) {
        if let Some(apps) = self.answers.try_iter().last() {
            self.apps = apps;
        }
    }
}

/// Loads the icons that are missing among the pinned and the open apps. `loaded` has them by
/// where they came from. False if there was none.
fn load_new(loaded: &mut HashMap<String, Arc<App>>, scale: f32) -> bool {
    let config = config();
    let mut wanted: Vec<(Vec<String>, String)> =
        pinned(&config).into_iter().map(|(key, target)| (vec![key], target)).collect();
    for h in window::windows().into_iter().filter(|&h| window::is_app(h)) {
        let path = window::program(h).map(|p| p.to_string_lossy().into_owned());
        let id = app_id(h);
        let keys = keys(id.as_deref(), path.as_deref().unwrap_or_default());
        let sources = id.iter().map(|id| in_apps_folder(id)).chain(path);
        wanted.extend(sources.map(|source| (keys.clone(), source)));
    }
    let before = loaded.len();
    for (keys, source) in wanted {
        let chosen = chosen_icon(&config, &keys);
        let own = chosen.as_ref().is_some_and(|c| !c.certain).then_some(None);
        for name in [chosen.map(|c| c.name)].into_iter().chain(own) {
            if let Entry::Vacant(place) = loaded.entry(format!("{source}|{name:?}"))
                && let Some(icon) = name.and_then(|name| fenn_icon(&name)).or_else(|| shell_icon(&source, LARGE))
            {
                place.insert(Arc::new(App::new(&icon, scale)));
            }
        }
    }
    loaded.len() > before
}

fn fenn_folder() -> PathBuf {
    env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Fenn")).unwrap_or_default()
}

/// Fenn's settings, or nothing if they cannot be read.
fn config() -> String {
    fs::read_to_string(fenn_folder().join("config.toml")).unwrap_or_default()
}

/// Whether Fenn's bar has the style that stays off the screen's edge.
pub fn bar_floats() -> bool {
    bar_setting(&config(), "style").as_deref() == Some("floating")
}

/// What Fenn's settings say about its bar (`[taskbar]`).
fn bar_setting(config: &str, name: &str) -> Option<String> {
    let lines = config.lines().map(str::trim).skip_while(|l| *l != "[taskbar]").skip(1);
    let mut settings = lines.take_while(|l| !l.starts_with('[')).filter_map(|l| l.split_once('='));
    settings.find(|(key, _)| key.trim() == name).map(|(_, value)| bare(value))
}

/// The name Windows' shell has for an app by its ID.
fn in_apps_folder(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

/// A TOML string without its quotes.
fn bare(s: &str) -> String {
    s.trim().trim_matches(['"', '\'']).to_string()
}

/// The key and the target of every app pinned to Fenn's bar (`[[taskbar.pinned]]`).
fn pinned(config: &str) -> Vec<(String, String)> {
    let value = |table: &str, name: &str| {
        let (_, value) = table.lines().filter_map(|l| l.split_once('=')).find(|(key, _)| key.trim() == name)?;
        Some(bare(value))
    };
    let tables = config.split("[[taskbar.pinned]]").skip(1);
    // Each ends where the next table of any kind begins.
    tables
        .map(|table| table.split("\n[").next().unwrap_or_default())
        .filter_map(|table| Some((value(table, "key")?, value(table, "target")?)))
        .collect()
}

/// An icon chosen in Fenn's settings.
#[derive(Clone, Debug, PartialEq)]
struct Chosen {
    name: String,
    /// Whether it was chosen for this very program, not one like it in another folder.
    certain: bool,
}

/// The icon Fenn's settings give an app (`[taskbar.icons]`, by app ID or program path).
fn chosen_icon(config: &str, keys: &[String]) -> Option<Chosen> {
    let icons = || {
        let lines = config.lines().map(str::trim).skip_while(|l| *l != "[taskbar.icons]").skip(1);
        let lines = lines.take_while(|l| !l.starts_with('[')).filter_map(|l| l.rsplit_once('='));
        lines.map(|(key, value)| (bare(key), bare(value)))
    };
    let exact = icons().find(|(key, _)| keys.iter().any(|k| k.eq_ignore_ascii_case(key)));
    let certain = exact.is_some();
    // Programs that update themselves move to another folder; Fenn's settings may name an old one,
    // or a launcher that has an icon of its own.
    let found = exact.or_else(|| icons().find(|(key, _)| keys.iter().any(|k| same_program(k, key))));
    found.map(|(_, name)| Chosen { name, certain })
}

/// All that Fenn's settings may call an app: its window's ID, its program, and the IDs that the
/// start menu has for that program.
fn keys(id: Option<&str>, path: &str) -> Vec<String> {
    let installed = INSTALLED.lock().unwrap_or_else(PoisonError::into_inner);
    let ids = installed.iter().filter(|(_, target)| same_program(target, path)).map(|(id, _)| id.clone());
    id.map(str::to_string).into_iter().chain([path.to_string()]).chain(ids).collect()
}

/// Whether two paths (or IDs) mean the same program, whatever its version: `App\\app-1.2\\App.exe`
/// is the same as `App\\app-1.3\\App.exe` and `App\\App.exe`.
fn same_program(a: &str, b: &str) -> bool {
    let plain = |path: &str| -> Vec<String> {
        let mut parts: Vec<String> = path.split('\\').map(str::to_lowercase).collect();
        let versioned = |folder: &String| {
            let version = folder.rsplit('-').next().unwrap_or_default().trim_start_matches('v');
            folder == "app" || folder == "current" || version.starts_with(|c: char| c.is_ascii_digit())
        };
        let name = parts.pop();
        // Not the drive and the first folder.
        while parts.len() > 2 && parts.last().is_some_and(versioned) {
            parts.pop();
        }
        parts.extend(name);
        parts
    };
    !a.is_empty() && plain(a) == plain(b)
}

/// Reads the start menu's apps into `INSTALLED`, on a thread, as there are hundreds.
fn read_installed() {
    static READING: AtomicBool = AtomicBool::new(false);
    // At the start every open window asks at once.
    if READING.swap(true, Ordering::AcqRel) {
        return;
    }
    thread::spawn(|| {
        let apps = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let apps = installed();
            CoUninitialize();
            apps
        };
        if let Ok(apps) = apps {
            *INSTALLED.lock().unwrap_or_else(PoisonError::into_inner) = apps;
        }
        READING.store(false, Ordering::Release);
    });
}

unsafe fn installed() -> windows::core::Result<Vec<(String, String)>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut apps = Vec::new();
        loop {
            let mut item = [None];
            // Fails at the end.
            if items.Next(&mut item, None).is_err() {
                return Ok(apps);
            }
            let [Some(item)] = item else { return Ok(apps) };
            let text = |key| {
                let text = item.cast::<IShellItem2>()?.GetString(key)?;
                let copy = text.to_string();
                CoTaskMemFree(Some(text.0 as *const c_void));
                windows::core::Result::Ok(copy?)
            };
            if let (Ok(id), Ok(target)) = (text(&PKEY_AppUserModel_ID), text(&PKEY_Link_TargetParsingPath)) {
                apps.push((id, target));
            }
        }
    }
}

/// The window's app ID: its own, else its package's.
fn app_id(h: HWND) -> Option<String> {
    unsafe {
        let own = SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&PKEY_AppUserModel_ID));
        if let Some(id) = own.ok().map(|v| v.to_string()).filter(|s| !s.is_empty()) {
            return Some(id);
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, window::pid_of(h)).ok()?;
        let mut buffer = [0u16; 512];
        let mut length = buffer.len() as u32;
        let found = GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())));
        let _ = CloseHandle(process);
        (found == ERROR_SUCCESS && length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }
}

/// One of the icons Fenn keeps for the user to choose from.
fn fenn_icon(name: &str) -> Option<Icon> {
    png(&fenn_folder().join("icons").join(format!("{name}.png")))
}

fn png(path: &Path) -> Option<Icon> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &decoder.GetFrame(0).ok()?).ok()?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return None;
        }
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        source.CopyPixels(std::ptr::null(), width * 4, &mut bgra).ok()?;
        Icon::new(&Pixels { bgra, width, height }, false)
    }
}

/// The icon Windows shows for an app or a program, about `size` pixels large.
fn shell_icon(name: &str, size: i32) -> Option<Icon> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(name), None).ok()?;
        let image = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut info = BITMAP::default();
        GetObjectW(image.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut c_void));
        let (width, height) = (info.bmWidth.max(0), info.bmHeight.abs());
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None);
        let read = GetDIBits(
            screen,
            image,
            0,
            height as u32,
            Some(bgra.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(image.into());
        // Usually premultiplied; a colour above its alpha means this one is not.
        let premultiplied = !bgra.as_chunks::<4>().0.iter().any(|p| p[0].max(p[1]).max(p[2]) > p[3]);
        (read == height && height > 0)
            .then(|| Icon::new(&Pixels { bgra, width: width as u32, height: height as u32 }, premultiplied))?
            .map(Icon::unframed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_icon_is_found_by_app_id_or_path() {
        let config = "[taskbar]\nenabled = true\n\n[taskbar.icons]\n'c:\\apps\\code.exe' = \"code\"\n\"claude!Claude\" = \"claude-ai\"\n\n[other]\nenabled = \"no\"\n";
        let find = |k: &str| chosen_icon(config, &[k.to_string()]).map(|c| (c.name, c.certain));
        assert_eq!(find("Claude!claude"), Some(("claude-ai".to_string(), true)));
        assert_eq!(find("C:\\Apps\\Code.exe"), Some(("code".to_string(), true)));
        assert_eq!(find("enabled"), None);
    }

    #[test]
    fn a_program_is_the_same_in_every_version() {
        let figma = "[taskbar.icons]\n'c:\\local\\figma\\app-126.12.8\\figma.exe' = \"figma\"\n";
        let find = |k: &str| chosen_icon(figma, &[k.to_string()]).map(|c| (c.name, c.certain));
        assert_eq!(find("C:\\Local\\Figma\\app-126.13.7\\Figma.exe"), Some(("figma".to_string(), false)));
        assert_eq!(find("C:\\Local\\Figma\\Figma.exe"), Some(("figma".to_string(), false)));
        assert_eq!(find("C:\\Local\\Other\\Figma.exe"), None);
        assert_eq!(find("C:\\Local\\Figma\\app-126.13.7\\Update.exe"), None);
        assert!(same_program("C:\\Local\\Discord\\phoenix-2.0.102170\\Discord.exe", "c:\\local\\discord\\discord.exe"));
        assert!(!same_program("", ""));
    }

    #[test]
    fn the_style_of_the_bar_is_read_from_fenns_settings() {
        let config =
            "[notch]\nstyle = \"no\"\n\n[taskbar]\nenabled = true\nstyle = \"floating\"\n\n[launcher]\nwidth = 5\n";
        assert_eq!(bar_setting(config, "style").as_deref(), Some("floating"));
        assert_eq!(bar_setting(config, "width"), None, "that is another table's");
        assert_eq!(bar_setting("", "style"), None);
    }

    #[test]
    fn pinned_apps_are_read_from_fenns_settings() {
        let config = "[taskbar]\nkey = \"no\"\n\n[[taskbar.pinned]]\ntarget = 'C:\\a b.lnk'\nkey = \"one\"\n\n\
                      [[taskbar.pinned]]\nkey = \"broken\"\n\n[[taskbar.pinned]]\ntarget = 'shell:x!y'\nkey = \"two\"\n\n\
                      [taskbar.icons]\nkey = 'no'\n";
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(pinned(config), [pair("one", "C:\\a b.lnk"), pair("two", "shell:x!y")]);
        assert!(pinned("").is_empty());
    }

    #[test]
    fn an_icon_is_found_while_it_is_pressed() {
        // Fine rings, which do not line up with themselves at another size.
        let ring = |i: usize| ((i % 64) as f32 - 31.5).hypot((i / 64) as f32 - 31.5) as usize / 5 % 2;
        let picture =
            Icon { px: (0..64 * 64).map(|i| [250.0 * ring(i) as f32, 60.0, 90.0, 1.0]).collect(), w: 64, h: 64 };
        for size in [18, 20] {
            let icon = picture.resized(size);
            let mut bar = Plane { px: vec![[40.0; 3]; 400 * 50], w: 400, h: 50 };
            for (i, p) in icon.px.iter().enumerate() {
                bar.px[(25 - size / 2 + i / size) * 400 + 200 - size / 2 + i % size] = [p[0], p[1], p[2]];
            }
            let found: Vec<_> = copies(&bar, std::slice::from_ref(&picture), 1.0).iter().map(|c| (c.1, c.2)).collect();
            assert_eq!(found, [(200, 25)], "{size} pixels large");
        }
    }
}
