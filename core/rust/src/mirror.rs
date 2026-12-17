// Show Spotify Desktop's own lyrics page inside Waves as a live picture.
// A background thread finds the lyrics area inside Spotify's window through UI Automation.
// The main thread asks DWM for a live thumbnail of that area and draws it over the
// Waves lyrics pane. DWM copies Spotify's own window surface, so it stays live while
// Spotify is covered or moved off-screen. It stops when Spotify is minimized, and then
// Waves shows its LRCLIB lyrics instead.
use crate::search::{Focus, Proxy, Spotify};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
use tao::window::Window;
use windows::{
    core::{BSTR, VARIANT},
    Win32::{
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        },
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Dwm::*,
    UI::WindowsAndMessaging::{GetWindowRect, IsIconic},
};

// Spotify's lyrics area, relative to the top-left corner of Spotify's window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Source { pub hwnd: isize, pub rect: Rect }

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }

impl Rect {
    fn width(&self) -> i32 { self.right - self.left }
    fn height(&self) -> i32 { self.bottom - self.top }
    fn empty(&self) -> bool { self.width() <= 0 || self.height() <= 0 }
    fn win(&self) -> RECT { RECT { left: self.left, top: self.top, right: self.right, bottom: self.bottom } }
    fn intersect(&self, o: &Rect) -> Rect {
        Rect { left: self.left.max(o.left), top: self.top.max(o.top), right: self.right.min(o.right), bottom: self.bottom.min(o.bottom) }
    }
}

// Waves pane messages look like "mirror:x,y,w,h" in physical pixels of the Waves window.
pub fn parse_pane(s: &str) -> Option<Rect> {
    let v: Vec<i32> = s.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let [x, y, w, h] = v[..] else { return None };
    (w > 0 && h > 0 && x >= 0 && y >= 0 && w <= 8192 && h <= 8192)
        .then_some(Rect { left: x, top: y, right: x + w, bottom: y + h })
}

// Scale Spotify's lyrics area evenly into the pane. A tall pane shows the middle of the
// lyrics area at full pane width; a wide pane shows all of it, centered.
pub fn fit(src: Rect, pane: Rect) -> (Rect, Rect) {
    let (sw, sh, pw, ph) = (src.width() as f64, src.height() as f64, pane.width() as f64, pane.height() as f64);
    if sw * ph >= pw * sh {
        // Source is wider than the pane: fit width, letterbox top and bottom.
        let h = (sh * pw / sw).round() as i32;
        let top = pane.top + (pane.height() - h) / 2;
        (src, Rect { left: pane.left, top, right: pane.right, bottom: top + h })
    } else {
        // Source is taller: use its full width and crop around its middle.
        let h = (sw * ph / pw).round() as i32;
        let top = src.top + (src.height() - h) / 2;
        (Rect { left: src.left, top, right: src.right, bottom: top + h }, pane)
    }
}

pub enum State { On(Source), Off(&'static str) }

// ---------- Main thread: the DWM thumbnail over the Waves window ----------

#[derive(Default)]
pub struct Thumb { id: isize, source: isize, pub pane: Option<Rect>, pub spotify: Option<Source> }

impl Thumb {
    pub fn showing(&self) -> bool { self.id != 0 }

    pub fn clear(&mut self) {
        if self.id != 0 { unsafe { DwmUnregisterThumbnail(self.id); } }
        self.id = 0;
        self.source = 0;
    }

    // Returns false when DWM refused the thumbnail.
    pub fn apply(&mut self, window: &Window) -> bool {
        let (Some(pane), Some(spotify)) = (self.pane, self.spotify) else { self.clear(); return true };
        if self.source != spotify.hwnd { self.clear(); }
        if self.id == 0 {
            let RawWindowHandle::Win32(h) = window.window_handle().unwrap().as_raw() else { return false };
            let mut id = 0;
            let ok = unsafe { DwmRegisterThumbnail(h.hwnd.get() as _, spotify.hwnd as _, &mut id) } >= 0;
            if !ok || id == 0 { return false; }
            self.id = id;
            self.source = spotify.hwnd;
        }
        let (src, dst) = fit(spotify.rect, pane);
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: dst.win(),
            rcSource: src.win(),
            opacity: 255,
            fVisible: 1,
            fSourceClientAreaOnly: 0,
        };
        if unsafe { DwmUpdateThumbnailProperties(self.id, &props) } < 0 { self.clear(); return false; }
        true
    }
}

impl Drop for Thumb {
    fn drop(&mut self) { self.clear(); }
}

// ---------- Worker thread: find Spotify's lyrics area ----------

struct Area { view: IUIAutomationElement, left: i32, right: i32 }

fn cached_rect(el: &IUIAutomationElement) -> Rect {
    let r = unsafe { el.CachedBoundingRectangle().unwrap_or_default() };
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn current_rect(el: &IUIAutomationElement) -> Option<Rect> {
    let r = unsafe { el.CurrentBoundingRectangle().ok()? };
    let r = Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    (!r.empty()).then_some(r)
}

fn children(el: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
    let mut out = Vec::new();
    unsafe {
        if let Ok(list) = el.GetCachedChildren() {
            for i in 0..list.Length().unwrap_or(0) {
                if let Ok(c) = list.GetElement(i) { out.push(c); }
            }
        }
    }
    out
}

fn control(el: &IUIAutomationElement) -> UIA_CONTROLTYPE_ID {
    unsafe { el.CachedControlType().unwrap_or_default() }
}

fn invokable(el: &IUIAutomationElement) -> bool {
    unsafe { el.GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId).ok() }
        .and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}

// On Spotify's lyrics page each line is a clickable Group holding one Text, and all lines
// share one parent inside the scrolling viewport. Pick the parent with the most lines.
fn line_rect(el: &IUIAutomationElement) -> Option<Rect> {
    if control(el) != UIA_GroupControlTypeId || !invokable(el) { return None; }
    let text = children(el).into_iter().any(|c| control(&c) == UIA_TextControlTypeId &&
        unsafe { c.CachedName() }.map(|n| !n.is_empty()).unwrap_or(false));
    text.then(|| cached_rect(el))
}

fn search_lines(el: &IUIAutomationElement, parent: Option<&IUIAutomationElement>, best: &mut Option<(usize, Area)>) {
    let kids = children(el);
    let lines: Vec<Rect> = kids.iter().filter_map(line_rect).collect();
    if lines.len() >= 3 && best.as_ref().map_or(true, |(n, _)| lines.len() > *n) {
        let view = parent.unwrap_or(el).clone();
        let left = lines.iter().map(|r| r.left).min().unwrap_or(0);
        let right = lines.iter().map(|r| r.right).max().unwrap_or(0);
        *best = Some((lines.len(), Area { view, left, right }));
    }
    for k in &kids { search_lines(k, Some(el), best); }
}

fn find_area(spotify: &Spotify) -> Option<Area> {
    let root = spotify.root()?;
    let snap = unsafe {
        let request = spotify.client.CreateCacheRequest().ok()?;
        for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsInvokePatternAvailablePropertyId] {
            request.AddProperty(p).ok()?;
        }
        request.SetTreeScope(TreeScope_Subtree).ok()?;
        request.SetTreeFilter(&spotify.client.ControlViewCondition().ok()?).ok()?;
        root.BuildUpdatedCache(&request).ok()?
    };
    let mut best = None;
    search_lines(&snap, None, &mut best);
    best.map(|(_, a)| a)
}

fn lyrics_button(spotify: &Spotify) -> Option<IUIAutomationTogglePattern> {
    let root = spotify.root()?;
    let name = spotify.condition(UIA_NamePropertyId, VARIANT::from(BSTR::from("Lyrics")))?;
    let button = spotify.condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_ButtonControlTypeId.0))?;
    unsafe {
        let both = spotify.client.CreateAndCondition(&name, &button).ok()?;
        let el = root.FindFirst(TreeScope_Descendants, &both).ok()?;
        el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).ok()
    }
}

// Open Spotify's lyrics page if it is closed. Spotify takes focus for a moment, so the
// focus guard hands it back.
fn open_lyrics(spotify: &Spotify, proxy: &Proxy) -> bool {
    let Some(toggle) = lyrics_button(spotify) else { return false };
    let on = unsafe { toggle.CurrentToggleState() }.map(|s| s == ToggleState_On).unwrap_or(false);
    if on { return true; }
    let guard = Focus::new(spotify.pid, proxy);
    let ok = unsafe { toggle.Toggle() }.is_ok();
    guard.settle(Duration::from_millis(300));
    ok
}

fn window_rect(hwnd: isize) -> Option<Rect> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (unsafe { GetWindowRect(hwnd as _, &mut r) } != 0)
        .then_some(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

// Spotify's lyrics area relative to its window, kept to the column the lines use.
fn source(spotify: &Spotify, area: &Area) -> Option<Rect> {
    let view = current_rect(&area.view)?;
    let win = window_rect(spotify.hwnd.0 as isize)?;
    let pad = 24;
    let column = Rect { left: area.left - pad, top: view.top, right: area.right + pad, bottom: view.bottom };
    let r = view.intersect(&column).intersect(&win);
    let rel = Rect { left: r.left - win.left, top: r.top - win.top, right: r.right - win.left, bottom: r.bottom - win.top };
    (rel.width() >= 80 && rel.height() >= 60).then_some(rel)
}

const POLL: Duration = Duration::from_millis(500);
// Lines change when the song changes, and Spotify may navigate away. Look again this often.
const RESCAN: Duration = Duration::from_secs(2);

fn step(spotify: &mut Option<Spotify>, client: &IUIAutomation, area: &mut Option<Area>,
    scanned: &mut Instant, proxy: &Proxy) -> State {
    if spotify.as_ref().is_some_and(|s| !s.alive()) { *spotify = None; *area = None; }
    if spotify.is_none() { *spotify = Spotify::find(client); }
    let Some(s) = spotify.as_ref() else { return State::Off("Open Spotify Desktop to mirror its lyrics.") };
    if unsafe { IsIconic(s.hwnd.0) } != 0 { *area = None; return State::Off("Spotify is minimized. Showing LRCLIB lyrics.") }
    let rect = area.as_ref().and_then(|a| source(s, a));
    if rect.is_none() || scanned.elapsed() >= RESCAN {
        *scanned = Instant::now();
        if !open_lyrics(s, proxy) { *area = None; return State::Off("Spotify's Lyrics button is not available right now.") }
        *area = find_area(s);
    }
    match area.as_ref().and_then(|a| source(s, a)) {
        Some(rect) => State::On(Source { hwnd: s.hwnd.0 as isize, rect }),
        None => State::Off("Spotify has no lyrics for this song."),
    }
}

pub fn start(proxy: Proxy) -> Sender<bool> {
    let (tx, rx) = channel::<bool>();
    std::thread::spawn(move || run(proxy, rx));
    tx
}

fn run(proxy: Proxy, rx: Receiver<bool>) {
    let ready = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    let Some(client): Option<IUIAutomation> = ready.then(|| unsafe {
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
    }).flatten() else { return };
    let (mut spotify, mut area, mut scanned) = (None, None, Instant::now());
    let mut want = false;
    let mut last: Option<Result<Source, &'static str>> = None;
    loop {
        let wait = if want { rx.recv_timeout(POLL) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match wait {
            Ok(w) => {
                // Use only the newest request.
                want = w;
                while let Ok(w) = rx.try_recv() { want = w; }
                if !want { area = None; last = None; continue; }
                scanned = Instant::now() - RESCAN;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = match step(&mut spotify, &client, &mut area, &mut scanned, &proxy) {
            State::On(src) => Ok(src),
            State::Off(why) => Err(why),
        };
        // Keep sending the area while it shows so moves and resizes follow, and so the
        // main thread can retry a thumbnail Windows refused.
        if last != Some(now) || now.is_ok() {
            last = Some(now);
            let out = match now { Ok(src) => State::On(src), Err(why) => State::Off(why) };
            if proxy.send_event(crate::Action::Mirror(out)).is_err() { return; }
        }
    }
}

#[test]
fn pane_messages() {
    assert_eq!(parse_pane("10,20,300,200"), Some(Rect { left: 10, top: 20, right: 310, bottom: 220 }));
    assert_eq!(parse_pane("10,20,0,200"), None);
    assert_eq!(parse_pane("-1,20,5,5"), None);
    assert_eq!(parse_pane("1,2,3"), None);
    assert_eq!(parse_pane("a,b,c,d"), None);
}

#[test]
fn fitting_keeps_proportions() {
    let pane = Rect { left: 0, top: 100, right: 300, bottom: 300 };
    // Tall lyrics area: full width, crop the middle.
    let (src, dst) = fit(Rect { left: 0, top: 0, right: 600, bottom: 800 }, pane);
    assert_eq!(dst, pane);
    assert_eq!(src, Rect { left: 0, top: 200, right: 600, bottom: 600 });
    // Wide lyrics area: all of it, centered vertically.
    let (src, dst) = fit(Rect { left: 0, top: 0, right: 900, bottom: 300 }, pane);
    assert_eq!(src, Rect { left: 0, top: 0, right: 900, bottom: 300 });
    assert_eq!(dst, Rect { left: 0, top: 150, right: 300, bottom: 250 });
}
