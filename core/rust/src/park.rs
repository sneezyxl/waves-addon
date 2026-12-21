// Keeps a minimized Spotify awake without showing it ("parking").
//
// A minimized Spotify freezes its page, so search, playlists and its lyrics stop working.
// While Waves runs, a minimized Spotify is instead restored without focus, fully
// see-through and moved off-screen. To the person it still looks minimized. Spotify comes
// back where it was when they bring it to the front (taskbar, Alt+Tab), and goes back to
// minimized when Waves closes. If Waves dies, a small guard copy of Waves puts it back.
// Spotify's brief focus grab while Waves drives its search never counts as opening it.
use std::{
    path::PathBuf,
    sync::{atomic::{AtomicU64, Ordering}, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, POINT, RECT},
    System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE},
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetLayeredWindowAttributes, GetSystemMetrics, GetWindowLongW,
        GetWindowPlacement, GetWindowThreadProcessId, IsIconic, IsWindow, SetLayeredWindowAttributes,
        SetWindowLongW, SetWindowPlacement, SetWindowPos, GWL_EXSTYLE, LWA_ALPHA, SM_XVIRTUALSCREEN,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT,
        WS_EX_LAYERED,
    },
};

#[derive(Clone, Copy)]
struct Parked {
    hwnd: usize,
    pid: u32,
    place: WINDOWPLACEMENT,
    ex: i32,
}
unsafe impl Send for Parked {}

static PARKED: Mutex<Option<Parked>> = Mutex::new(None);
// When Waves last drove Spotify (ms since start). Focus grabs near it are Waves' own.
static TOUCHED: AtomicU64 = AtomicU64::new(0);
static START: Mutex<Option<Instant>> = Mutex::new(None);

fn now_ms() -> u64 {
    let mut start = START.lock().unwrap();
    start.get_or_insert_with(Instant::now).elapsed().as_millis() as u64
}

/// Waves is about to drive Spotify, or just did.
pub fn touch() { TOUCHED.store(now_ms(), Ordering::Relaxed); }

/// Make sure Spotify's page runs. A minimized Spotify is parked first.
/// Returns false only if it is still minimized afterwards.
pub fn awake(hwnd: HWND, pid: u32) -> bool {
    if unsafe { IsIconic(hwnd) } == 0 { return true; }
    touch();
    if !park(hwnd, pid) { return false; }
    // The page catches up within about 0.2 s of waking (tested on Jose's PC).
    std::thread::sleep(Duration::from_millis(350));
    touch();
    unsafe { IsIconic(hwnd) == 0 }
}

fn park(hwnd: HWND, pid: u32) -> bool {
    let mut parked = PARKED.lock().unwrap();
    unsafe {
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut place) == 0 { return false; }
        // Keep the first saved state if Spotify is already parked and got minimized again.
        let saved = match *parked {
            Some(p) if p.hwnd == hwnd as usize => p,
            _ => Parked { hwnd: hwnd as usize, pid, place, ex: GetWindowLongW(hwnd, GWL_EXSTYLE) },
        };
        save(&saved);
        guard();
        SetWindowLongW(hwnd, GWL_EXSTYLE, saved.ex | WS_EX_LAYERED as i32);
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        let mut wake = saved.place;
        wake.flags = 0;
        wake.showCmd = SW_SHOWNOACTIVATE as u32;
        SetWindowPlacement(hwnd, &wake);
        let r = saved.place.rcNormalPosition;
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) - (r.right - r.left) - 200;
        SetWindowPos(hwnd, std::ptr::null_mut(), x, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        *parked = Some(saved);
    }
    true
}

// Put Spotify back as it was. `minimized`: back to the taskbar (Waves closing) rather than
// on screen (the person opened it).
fn unpark(p: &Parked, minimized: bool) {
    let hwnd = p.hwnd as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 { return; }
        let mut place = p.place;
        if minimized {
            place.showCmd = SW_SHOWMINNOACTIVE as u32;
            SetWindowPlacement(hwnd, &place);
        } else {
            // Restored or maximized as it was before it got minimized; it is already active.
            place.showCmd = if p.place.flags & 2 != 0 { 3 } else { 1 }; // WPF_RESTORETOMAXIMIZED
            SetWindowPlacement(hwnd, &place);
        }
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        SetWindowLongW(hwnd, GWL_EXSTYLE, p.ex);
    }
}

/// Waves is closing: Spotify goes back to minimized, visible.
pub fn release() {
    if let Some(p) = PARKED.lock().unwrap().take() { unpark(&p, true); }
    forget();
}

/// Watches the parked Spotify: brings it back when the person opens it, and parks it again
/// when it gets minimized while Waves runs.
pub fn watch() {
    recover();
    std::thread::spawn(|| {
        let mut front_since: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let p = *PARKED.lock().unwrap();
            let Some(p) = p else { front_since = None; continue };
            let hwnd = p.hwnd as HWND;
            unsafe {
                if IsWindow(hwnd) == 0 { PARKED.lock().unwrap().take(); forget(); continue; }
                if IsIconic(hwnd) != 0 {
                    // Minimized again (its own button, Win+D, the taskbar): keep it awake.
                    let _ = park(hwnd, p.pid);
                    front_since = None;
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
                let ours = now_ms().saturating_sub(TOUCHED.load(Ordering::Relaxed)) < 1200;
                if pid != p.pid || ours { front_since = None; continue; }
                // In front for a moment with Waves not driving it: the person opened it.
                let since = *front_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(250) {
                    if let Some(p) = PARKED.lock().unwrap().take() { unpark(&p, false); }
                    forget();
                    front_since = None;
                }
            }
        }
    });
}

// The saved state on disk lets the guard (or the next start) undo a park if Waves dies.
fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("park.json"))
}

fn save(p: &Parked) {
    let r = p.place.rcNormalPosition;
    let json = serde_json::json!({
        "hwnd": p.hwnd, "pid": p.pid, "ex": p.ex, "flags": p.place.flags, "show": p.place.showCmd,
        "rect": [r.left, r.top, r.right, r.bottom],
        "min": [p.place.ptMinPosition.x, p.place.ptMinPosition.y],
        "max": [p.place.ptMaxPosition.x, p.place.ptMaxPosition.y],
    });
    if let Some(path) = file() {
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(path, json.to_string());
    }
}

fn forget() { if let Some(path) = file() { let _ = std::fs::remove_file(path); } }

fn load() -> Option<Parked> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()?;
    let n = |v: &serde_json::Value| v.as_i64().unwrap_or(0) as i32;
    let r = v.get("rect")?.as_array()?;
    let mut place: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    place.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    place.flags = n(&v["flags"]) as u32;
    place.showCmd = n(&v["show"]) as u32;
    place.rcNormalPosition = RECT { left: n(&r[0]), top: n(&r[1]), right: n(&r[2]), bottom: n(&r[3]) };
    place.ptMinPosition = POINT { x: n(&v["min"][0]), y: n(&v["min"][1]) };
    place.ptMaxPosition = POINT { x: n(&v["max"][0]), y: n(&v["max"][1]) };
    Some(Parked { hwnd: v["hwnd"].as_u64()? as usize, pid: v["pid"].as_u64()? as u32, place, ex: n(&v["ex"]) })
}

// Undo a park left behind by a Waves that died, if that Spotify window is still hidden.
fn recover() {
    let Some(p) = load() else { return };
    let hwnd = p.hwnd as HWND;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let (mut key, mut alpha, mut flags) = (0u32, 255u8, 0u32);
        let hidden = GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_LAYERED as i32 != 0
            && GetLayeredWindowAttributes(hwnd, &mut key, &mut alpha, &mut flags) != 0
            && flags & LWA_ALPHA != 0 && alpha == 0;
        if IsWindow(hwnd) != 0 && pid == p.pid && hidden { unpark(&p, true); }
    }
    forget();
}

// One guard per Waves run: a second copy of Waves that waits for this one to exit.
fn guard() {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap();
    if *started { return; }
    let Ok(exe) = std::env::current_exe() else { return };
    let spawned = std::process::Command::new(exe)
        .args(["--park-guard", &std::process::id().to_string()])
        .spawn();
    *started = spawned.is_ok();
}

/// `Waves.exe --park-guard <pid>`: wait for that Waves to exit, then undo any park it left.
pub fn run_guard(pid: u32) {
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() { recover(); return; }
        WaitForSingleObject(process, INFINITE);
        CloseHandle(process);
    }
    // A clean exit already put Spotify back and removed the file.
    std::thread::sleep(Duration::from_millis(200));
    recover();
}

