use crate::{dock::Rect, media::Control, Action};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use tao::{event_loop::EventLoopProxy, window::Window};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Foundation::{POINT, RECT},
    Graphics::Gdi::*,
    UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
    System::{LibraryLoader::{GetModuleHandleW, GetProcAddress}, Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::*, Shell::{DefSubclassProc, SetWindowSubclass}, WindowsAndMessaging::*},
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub fn alert(text: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("Waves").as_ptr(),
            MB_ICONWARNING,
        );
    }
}

pub fn first_instance() -> bool {
    // Keep the mutex handle open for the lifetime of the process.
    unsafe {
        let handle = CreateMutexW(null(), 0, wide(r"Local\WavesRustPlayer").as_ptr());
        !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Cut the window to the player's outline. `radii` are CSS px, clockwise from top-left;
/// host.css draws the page with the same corners. A 0 radius keeps a square corner.
pub fn shape(window: &Window, radii: [f64; 4]) {
    let Some(h) = hwnd(window) else { return };
    let size = window.inner_size();
    let (w, ht) = (size.width as i32, size.height as i32);
    let scale = window.scale_factor();
    unsafe {
        let region = CreateRectRgn(0, 0, w, ht);
        if region.is_null() {
            return;
        }
        // Each rounded corner: cut its square away, then add back the quarter of a circle.
        for (i, r) in radii.into_iter().enumerate() {
            let r = (r * scale).round() as i32;
            if r <= 0 {
                continue;
            }
            let (x0, y0) = (if i == 1 || i == 2 { w - r } else { 0 }, if i >= 2 { ht - r } else { 0 });
            let (ex, ey) = (if i == 1 || i == 2 { w - 2 * r } else { 0 }, if i >= 2 { ht - 2 * r } else { 0 });
            let square = CreateRectRgn(x0, y0, x0 + r, y0 + r);
            let circle = CreateEllipticRgn(ex, ey, ex + 2 * r + 1, ey + 2 * r + 1);
            if !square.is_null() && !circle.is_null() {
                CombineRgn(region, region, square, RGN_DIFF);
                CombineRgn(square, square, circle, RGN_AND);
                CombineRgn(region, region, square, RGN_OR);
            }
            DeleteObject(square);
            DeleteObject(circle);
        }
        // Windows owns the region only on success.
        if SetWindowRgn(h, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

fn rect(r: RECT) -> Rect {
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

// Work area (the monitor minus the taskbar) and the monitor's top-left.
fn monitor_info(monitor: HMONITOR) -> Option<(Rect, (i32, i32))> {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut info) != 0)
            .then(|| (rect(info.rcWork), (info.rcMonitor.left, info.rcMonitor.top)))
    }
}

/// The work area and monitor Waves sits on now.
pub fn work_area(window: &Window) -> Option<(Rect, (i32, i32))> {
    monitor_info(unsafe { MonitorFromWindow(hwnd(window)?, MONITOR_DEFAULTTONEAREST) })
}

/// The work area of the monitor whose top-left is `origin`, or of the main monitor when that
/// monitor is gone.
pub fn work_area_at(origin: (i32, i32)) -> Option<Rect> {
    let point = POINT { x: origin.0, y: origin.1 };
    monitor_info(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY) }).map(|m| m.0)
}

/// The scale (1.0 at 96 DPI) of the monitor whose top-left is `origin`, or of the main monitor
/// when that monitor is gone. Matches work_area_at.
pub fn scale_at(origin: (i32, i32)) -> Option<f64> {
    let point = POINT { x: origin.0, y: origin.1 };
    let (mut x, mut y) = (0u32, 0u32);
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        (GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0 && x > 0).then(|| x as f64 / 96.)
    }
}

pub fn window_rect(window: &Window) -> Option<Rect> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        (GetWindowRect(hwnd(window)?, &mut r) != 0).then(|| rect(r))
    }
}

pub fn place_sized(window: &Window, x: i32, y: i32, width: i32, height: i32) {
    if let Some(h) = hwnd(window) {
        unsafe { SetWindowPos(h, null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE); }
    }
}

/// Show or hide a window without taking focus from the app in front, above other topmost windows.
pub fn show_quietly(window: &Window, show: bool) {
    let Some(h) = hwnd(window) else { return };
    unsafe {
        if show {
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        } else {
            ShowWindow(h, SW_HIDE);
        }
    }
}

/// What Waves' own window tells the dock about.
pub enum Placement {
    /// The person started dragging or resizing Waves.
    Moving,
    /// While dragging: the sides (dock::Sides bits) Waves would dock to if let go now.
    Preview(u8),
    /// A drag or resize by the person ended.
    Settled,
    /// The screen, DPI or taskbar changed.
    Screen,
}

/// How close, in physical pixels, Waves has to come to an edge to dock there.
pub fn reach(window: &Window) -> i32 {
    hwnd(window).map_or(48, |h| 48 * unsafe { GetDpiForWindow(h) }.max(96) as i32 / 96)
}

// Recent window positions during this drag (x, y, time), for the release speed of a throw.
static TRAIL: std::sync::Mutex<Vec<(i32, i32, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn trail_push(x: i32, y: i32) {
    if let Ok(mut t) = TRAIL.lock() {
        let now = std::time::Instant::now();
        t.retain(|s| now.duration_since(s.2).as_secs_f64() <= 0.2);
        t.push((x, y, now));
    }
}

/// How fast Waves was moving when the person let go, in physical px/s.
pub fn release_velocity() -> (f64, f64) {
    let Ok(t) = TRAIL.lock() else { return (0., 0.) };
    let Some(first) = t.first().map(|s| s.2) else { return (0., 0.) };
    let at = |i: std::time::Instant| i.duration_since(first).as_secs_f64();
    let samples: Vec<_> = t.iter().map(|&(x, y, i)| (x, y, at(i))).collect();
    crate::motion::velocity(&samples, at(std::time::Instant::now()))
}

// Height rule for edge drags, in physical px, kept by size.rs: the range Windows' sizing loop
// may use, and for side drags with lyrics closed the exact content height. Applying it in
// WM_SIZING means the window follows the content as it is dragged wider or narrower, instead of
// the controls spilling past the edge until the drag ends.
static HEIGHT_MIN: AtomicI32 = AtomicI32::new(0);
static HEIGHT_MAX: AtomicI32 = AtomicI32::new(0);
static HEIGHT_PIN: AtomicI32 = AtomicI32::new(0);
// Docked to the bottom: height changes during a side drag move the top edge, not the bottom.
static GROW_UP: AtomicBool = AtomicBool::new(false);

pub fn set_height_rule(min: i32, max: i32, pin: i32, grow_up: bool) {
    HEIGHT_MIN.store(min, Relaxed);
    HEIGHT_MAX.store(max.max(min), Relaxed);
    HEIGHT_PIN.store(pin, Relaxed);
    GROW_UP.store(grow_up, Relaxed);
}

/// The height a window being sized by `edge` (WMSZ_*) should have instead of `height`.
pub fn ruled_height(height: i32, side: bool) -> i32 {
    let (lo, hi, pin) = (HEIGHT_MIN.load(Relaxed), HEIGHT_MAX.load(Relaxed), HEIGHT_PIN.load(Relaxed));
    if side && pin > 0 { pin } else if lo > 0 { height.clamp(lo, hi.max(lo)) } else { height }
}

// Change a rect's height for a drag on `edge`, keeping the edge the person isn't holding.
fn rule_rect(r: &mut RECT, edge: u32) {
    let side = edge == WMSZ_LEFT || edge == WMSZ_RIGHT;
    let h = ruled_height(r.bottom - r.top, side);
    if h == r.bottom - r.top { return; }
    let from_top = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) || side && GROW_UP.load(Relaxed);
    if from_top { r.top = r.bottom - h } else { r.bottom = r.top + h }
}

/// Mid-drag, when the content height changed between mouse moves: apply the rule now.
pub fn enforce_height(window: &Window, side: bool) {
    let Some(h) = hwnd(window) else { return };
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 { return; }
        let before = r;
        rule_rect(&mut r, if side { WMSZ_LEFT } else { WMSZ_BOTTOM });
        if (r.top, r.bottom) != (before.top, before.bottom) {
            SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

// Last preview sent during this drag, so each mouse move doesn't send one.
static PREVIEW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);

// Reports what Waves would dock to while it is dragged, when a drag ends and when the screen
// changes. Only messages to Waves' own window: no hooks and nothing read from other apps.
unsafe extern "system" fn dock_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
    const SPI_SETWORKAREA: usize = 0x2F;
    let proxy = &*(data as *const EventLoopProxy<Action>);
    match msg {
        // The window follows the mouse freely. Hold Alt to keep it from docking.
        WM_MOVING => {
            let r = &*(l as *const RECT);
            trail_push(r.left, r.top);
            let bits = match monitor_info(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST)) {
                Some((work, _)) if GetKeyState(VK_MENU as i32) >= 0 => {
                    let reach = 48 * GetDpiForWindow(h).max(96) as i32 / 96;
                    crate::dock::Sides::landing(rect(*r), work, reach).bits()
                }
                _ => 0,
            };
            if PREVIEW.swap(bits, std::sync::atomic::Ordering::Relaxed) != bits {
                let _ = proxy.send_event(Action::Dock(Placement::Preview(bits)));
            }
            DefSubclassProc(h, msg, w, l)
        }
        WM_SIZING => {
            let out = DefSubclassProc(h, msg, w, l);
            rule_rect(&mut *(l as *mut RECT), w as u32);
            let _ = out;
            1
        }
        WM_ENTERSIZEMOVE => {
            if let Ok(mut t) = TRAIL.lock() { t.clear(); }
            PREVIEW.store(u8::MAX, std::sync::atomic::Ordering::Relaxed);
            let _ = proxy.send_event(Action::Dock(Placement::Moving));
            DefSubclassProc(h, msg, w, l)
        }
        WM_EXITSIZEMOVE => {
            let _ = proxy.send_event(Action::Dock(Placement::Settled));
            DefSubclassProc(h, msg, w, l)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            let out = DefSubclassProc(h, msg, w, l);
            let _ = proxy.send_event(Action::Dock(Placement::Screen));
            out
        }
        WM_SETTINGCHANGE if w == SPI_SETWORKAREA => {
            let _ = proxy.send_event(Action::Dock(Placement::Screen));
            DefSubclassProc(h, msg, w, l)
        }
        _ => DefSubclassProc(h, msg, w, l),
    }
}

pub fn watch_placement(window: &Window, proxy: EventLoopProxy<Action>) {
    if let Some(h) = hwnd(window) {
        // The window lives as long as the process, so the proxy is never freed.
        let data = Box::into_raw(Box::new(proxy)) as usize;
        unsafe { SetWindowSubclass(h, Some(dock_proc), 2, data); }
    }
}

fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
        _ => None,
    }
}

// Undecorated tao windows keep WS_CAPTION. Once the rounded region is set, DWM stops drawing
// the frame and DefWindowProc paints a classic "Waves" title bar over the page whenever the
// window is activated. Keep the non-client area unpainted.
unsafe extern "system" fn no_caption(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    const WM_NCUAHDRAWCAPTION: u32 = 0xAE;
    const WM_NCUAHDRAWFRAME: u32 = 0xAF;
    match msg {
        WM_NCPAINT | WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME => 0,
        // -1 keeps the activation change but skips the caption repaint.
        WM_NCACTIVATE => DefSubclassProc(h, msg, w, -1),
        _ => DefSubclassProc(h, msg, w, l),
    }
}

pub fn hide_caption(window: &Window) {
    if let Some(h) = hwnd(window) {
        unsafe { SetWindowSubclass(h, Some(no_caption), 1, 0); }
    }
}

#[repr(C)]
struct AccentPolicy { state: u32, flags: u32, color: u32, animation: u32 }
#[repr(C)]
struct CompositionData { attribute: u32, data: *mut AccentPolicy, size: usize }

/// Blur whatever is behind the window (Windows 10 and 11). The page draws its own tint on top.
pub fn backdrop(window: &Window, blur: bool) -> bool {
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    let Some(h) = hwnd(window) else { return false };
    unsafe {
        let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
        let Some(set) = GetProcAddress(user32, b"SetWindowCompositionAttribute\0".as_ptr()) else {
            return false;
        };
        let set: unsafe extern "system" fn(HWND, *mut CompositionData) -> i32 = std::mem::transmute(set);
        let mut policy = AccentPolicy {
            state: if blur { ACCENT_ENABLE_BLURBEHIND } else { ACCENT_DISABLED },
            flags: 0,
            color: 0,
            animation: 0,
        };
        let mut data = CompositionData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy,
            size: std::mem::size_of::<AccentPolicy>(),
        };
        set(h, &mut data) != 0
    }
}

pub fn hotkeys(proxy: EventLoopProxy<Action>) {
    std::thread::spawn(move || unsafe {
        let keys = [
            (b'W' as u32, "W"),
            (b'H' as u32, "H"),
            (VK_SPACE as u32, "Space"),
            (VK_LEFT as u32, "Left"),
            (VK_RIGHT as u32, "Right"),
            (VK_DOWN as u32, "Down"),
            (VK_UP as u32, "Up"),
            (VK_F9 as u32, "F9"),
        ];
        let mut failed = Vec::new();
        for (i, (key, name)) in keys.iter().enumerate() {
            if RegisterHotKey(
                null_mut(),
                1 + i as i32,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                *key,
            ) == 0
            {
                failed.push(*name);
            }
        }
        if !failed.contains(&"H") {
            let _ = proxy.send_event(Action::CanRestore);
        }
        if !failed.is_empty() {
            alert(&format!(
                "Unavailable Ctrl+Alt shortcuts: {}. Other controls remain usable.",
                failed.join(", ")
            ));
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message != WM_HOTKEY {
                continue;
            }
            let action = match msg.wParam {
                1 => Action::ClickThrough,
                2 => Action::Hide,
                3 => Action::Key(Control::Toggle),
                4 => Action::Key(Control::Prev),
                5 => Action::Key(Control::Next),
                6 => Action::Key(Control::Jump(-10000)),
                7 => Action::Key(Control::Jump(10000)),
                8 => Action::LyricStatus,
                _ => continue,
            };
            if proxy.send_event(action).is_err() {
                break;
            }
        }
    });
}

fn destination(action:&str) -> Option<String> {
    match action {
        "library" => Some("spotify:collection:playlists".into()),
        "liked" => Some("spotify:collection:tracks".into()),
        "home" => Some("spotify:".into()),
        _ if action.split_once(':').is_some_and(|(kind,id)|
            matches!(kind,"track"|"artist"|"album"|"playlist") &&
            !id.is_empty() && id.len()<=64 && id.bytes().all(|b|b.is_ascii_alphanumeric())) =>
            Some(format!("spotify:{action}")),
        _ => {
            let term=action.strip_prefix("search:")?.trim();
            if term.is_empty() || term.len()>512 || term.chars().any(char::is_control) {return None;}
            let escaped=url::form_urlencoded::byte_serialize(term.as_bytes()).collect::<String>().replace('+',"%20");
            Some(format!("spotify:search:{escaped}"))
        }
    }
}

pub fn open_spotify(action:&str) -> bool {
    let Some(uri)=destination(action) else {return false};
    open_destination(&uri)
}

// Only send the current artist and title on an explicit search. The renderer
// supplies a track ID, never a URL, query string or command line.
fn genius_search(path: &str) -> Option<String> {
    let query = path.strip_prefix("/api/get?")?;
    let field = |key: &str| url::form_urlencoded::parse(query.as_bytes())
        .find(|(name, _)| name.as_ref() == key).map(|(_, value)| value.into_owned());
    let artist = field("artist_name")?;
    let title = field("track_name")?;
    let mut url = url::Url::parse("https://genius.com/search").ok()?;
    url.query_pairs_mut().append_pair("q", &format!("{artist} {title}"));
    Some(url.to_string())
}

pub fn open_genius(path: &str) -> bool {
    genius_search(path).is_some_and(|uri| open_destination(&uri))
}

#[test]
fn genius_only_searches_for_the_recording() {
    let path = crate::lyrics::query(&serde_json::json!({
        "title":"A&B #1", "artist":"A+B", "album":"Private", "durationMs":12000
    })).unwrap();
    assert_eq!(genius_search(&path).unwrap(), "https://genius.com/search?q=A%2BB+A%26B+%231");
    assert!(genius_search("https://example.org").is_none());
    assert!(genius_search("/api/get?track_name=alone").is_none());
}

fn open_destination(uri: &str) -> bool {
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(),wide("open").as_ptr(),
            wide(uri).as_ptr(),null(),null(),SW_SHOWNORMAL) as isize > 32
    }
}

#[test]
fn spotify_links_only() {
    assert!(destination("https://example.org").is_none());
    assert_eq!(destination("search:A & B").unwrap(),"spotify:search:A%20%26%20B");
    assert_eq!(destination("track:4uLU6hMCjMI75M1A2tKUQC").unwrap(),"spotify:track:4uLU6hMCjMI75M1A2tKUQC");
    assert!(destination("track:../x").is_none());
    assert!(destination("user:abc").is_none());
}

/// Every 1.5 s, reads which app is in front and reports it when it changes. Only the exe
/// name is read, with the most limited process access; Waves' own window is skipped.
pub fn watch_front(proxy: EventLoopProxy<Action>) {
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            if let Some(now) = front_app() {
                if last.as_ref() != Some(&now) {
                    last = Some(now.clone());
                    if proxy.send_event(Action::Front(now)).is_err() {
                        break;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
    });
}

// None: Waves itself is in front, so keep the last app. Some(None): unreadable.
fn front_app() -> Option<Option<String>> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return Some(None);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Some(None);
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        Some(ok.then(|| String::from_utf16_lossy(&buf[..len as usize])).and_then(|p| crate::spots::app_name(&p)))
    }
}

// Smoke-test both sides of the Wry 0.53.5 container lifecycle.
pub fn has_webview(window: &Window) -> bool {
    let RawWindowHandle::Win32(h) = window.window_handle().unwrap().as_raw() else {
        return false;
    };
    unsafe {
        !FindWindowExW(h.hwnd.get() as _, null_mut(), wide("WRY_WEBVIEW").as_ptr(), null()).is_null()
    }
}

// True while the primary mouse button is held, as during the native edge-sizing loop.
/// The mouse pointer is over Waves' window.
pub fn cursor_over(window: &Window) -> bool {
    let Some(r) = window_rect(window) else { return false };
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) != 0 && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }
}

/// Alt is held: the person asked not to dock.
pub fn alt_down() -> bool {
    unsafe { GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000 != 0 }
}

pub fn left_button_down() -> bool {
    let button = unsafe {
        if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON }
    };
    unsafe { GetAsyncKeyState(button as i32) as u16 & 0x8000 != 0 }
}
