use crate::{media::Control, Action};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::{null, null_mut};
use tao::{event_loop::EventLoopProxy, window::Window};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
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

pub fn round(window: &Window) {
    let RawWindowHandle::Win32(h) = window.window_handle().unwrap().as_raw() else {
        return;
    };
    let size = window.inner_size();
    // 8px corner radius. host.css rounds the page to the same radius. Windows 10 draws the
    // glass blur as a full rectangle that ignores this region, so a small radius keeps the
    // square blur corner nearly invisible.
    let d = (16. * window.scale_factor()).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, size.width as i32 + 1, size.height as i32 + 1, d, d);
        // Windows owns the region only on success.
        if !region.is_null() && SetWindowRgn(h.hwnd.get() as _, region, 1) == 0 {
            DeleteObject(region);
        }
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
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(),wide("open").as_ptr(),
            wide(&uri).as_ptr(),null(),null(),SW_SHOWNORMAL) as isize > 32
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
pub fn left_button_down() -> bool {
    let button = unsafe {
        if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON }
    };
    unsafe { GetAsyncKeyState(button as i32) as u16 & 0x8000 != 0 }
}
