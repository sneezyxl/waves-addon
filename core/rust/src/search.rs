// Search inside the Spotify Desktop app the person is already signed in to, without a
// Web API login. Waves writes the term into Spotify's own search box through UI
// Automation, reads the results back and invokes Spotify's own Play buttons.
// Spotify takes keyboard focus when its search box changes, so every step returns focus
// to whichever window had it before (Waves, or the game behind it).
use std::{
    ptr::null_mut,
    sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};
use windows::{
    core::{BSTR, VARIANT},
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        },
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
    SetForegroundWindow,
};

pub enum Job {
    // An empty term asks for Spotify's recent searches.
    Find(u64, String),
    Play(u64, usize, String),
    // Like the playing song, whose title the page shows (see like.rs).
    Like(u64, String),
    // Browse, Liked Songs and Playlists (see shelf.rs).
    Shelf(u64, crate::shelf::Want),
    Pick(u64, usize, String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Track, Artist, Album, Playlist }

impl Kind {
    fn name(self) -> &'static str {
        match self { Kind::Track=>"track", Kind::Artist=>"artist", Kind::Album=>"album", Kind::Playlist=>"playlist" }
    }
}

struct Item {
    kind: Kind,
    id: String,
    name: String,
    sub: String,
    play: Option<IUIAutomationElement>,
}

// Spotify links look like https://xpui.app.spotify.com/track/<id>?si=...
fn link(url: &str) -> Option<(Kind, String)> {
    let path = url.split(['?', '#']).next()?;
    let mut parts = path.rsplit('/');
    let id = parts.next()?;
    let kind = match parts.next()? {
        "track" => Kind::Track,
        "artist" => Kind::Artist,
        "album" => Kind::Album,
        "playlist" => Kind::Playlist,
        _ => return None,
    };
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| (kind, id.to_owned()))
}

pub fn valid_term(term: &str) -> bool {
    term.chars().count() <= 120 && !term.chars().any(char::is_control)
}

const SEARCH_BOX: &[&str] = &["what do you want to play?", "what do you want to listen to?"];

pub(crate) struct Spotify {
    pub(crate) client: IUIAutomation,
    pub(crate) hwnd: HWND,
    pub(crate) pid: u32,
}

impl Spotify {
    pub(crate) fn find(client: &IUIAutomation) -> Option<Spotify> {
        let class: Vec<u16> = "Chrome_WidgetWin_1".encode_utf16().chain(Some(0)).collect();
        let mut hwnd = null_mut();
        unsafe {
            for _ in 0..256 {
                hwnd = FindWindowExW(null_mut(), hwnd, class.as_ptr(), std::ptr::null());
                if hwnd.is_null() { return None; }
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if IsWindowVisible(hwnd) != 0 && crate::audio::is_spotify(pid) {
                    return Some(Spotify { client: client.clone(), hwnd: HWND(hwnd), pid });
                }
            }
        }
        None
    }

    pub(crate) fn alive(&self) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(self.hwnd.0, &mut pid) };
        pid == self.pid && unsafe { IsWindowVisible(self.hwnd.0) } != 0
    }

    pub(crate) fn root(&self) -> Option<IUIAutomationElement> {
        unsafe { self.client.ElementFromHandle(self.hwnd).ok() }
    }

    pub(crate) fn condition(&self, property: UIA_PROPERTY_ID, value: VARIANT) -> Option<IUIAutomationCondition> {
        unsafe { self.client.CreatePropertyCondition(property, &value).ok() }
    }

    fn search_box(&self) -> Option<IUIAutomationElement> {
        let root = self.root()?;
        let boxes = self.condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_ComboBoxControlTypeId.0))?;
        unsafe {
            let all = root.FindAll(TreeScope_Descendants, &boxes).ok()?;
            let mut writable = Vec::new();
            for i in 0..all.Length().ok()? {
                let el = all.GetElement(i).ok()?;
                let Ok(value) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else { continue };
                if value.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true) { continue; }
                let name = el.CurrentName().unwrap_or_default().to_string().to_lowercase();
                if SEARCH_BOX.contains(&name.trim()) { return Some(el); }
                writable.push(el);
            }
            // Other languages: accept the only writable combo box in the window.
            (writable.len() == 1).then(|| writable.remove(0))
        }
    }

    // Wait for an element while keeping focus where the person left it.
    pub(crate) fn wait_for(&self, guard: &Focus, property: UIA_PROPERTY_ID, value: &str,
        control: Option<UIA_CONTROLTYPE_ID>, limit: Duration) -> Option<IUIAutomationElement> {
        self.wait_for_any(guard, property, &[value], control, limit)
    }

    // Same, for an element whose property has any of these values.
    pub(crate) fn wait_for_any(&self, guard: &Focus, property: UIA_PROPERTY_ID, values: &[&str],
        control: Option<UIA_CONTROLTYPE_ID>, limit: Duration) -> Option<IUIAutomationElement> {
        let root = self.root()?;
        let mut cond = self.condition(property, VARIANT::from(BSTR::from(*values.first()?)))?;
        for value in &values[1..] {
            let other = self.condition(property, VARIANT::from(BSTR::from(*value)))?;
            cond = unsafe { self.client.CreateOrCondition(&cond, &other).ok()? };
        }
        if let Some(control) = control {
            let only = self.condition(UIA_ControlTypePropertyId, VARIANT::from(control.0))?;
            cond = unsafe { self.client.CreateAndCondition(&cond, &only).ok()? };
        }
        let end = Instant::now() + limit;
        loop {
            guard.restore();
            if let Ok(found) = unsafe { root.FindFirst(TreeScope_Descendants, &cond) } { return Some(found); }
            if Instant::now() >= end { return None; }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    // Read a results subtree in one cross-process call.
    pub(crate) fn snapshot(&self, el: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        unsafe {
            let request = self.client.CreateCacheRequest().ok()?;
            for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_AutomationIdPropertyId] {
                request.AddProperty(p).ok()?;
            }
            request.SetTreeScope(TreeScope_Subtree).ok()?;
            request.SetTreeFilter(&self.client.ControlViewCondition().ok()?).ok()?;
            el.BuildUpdatedCache(&request).ok()
        }
    }
}

// Keeps keyboard focus with the window that had it when Waves started a Spotify step.
pub(crate) struct Focus {
    before: *mut core::ffi::c_void,
    spotify: u32,
    // Set when Waves itself had focus: its page needs keyboard focus back too.
    waves: Option<Proxy>,
}

pub(crate) type Proxy = tao::event_loop::EventLoopProxy<crate::Action>;

impl Focus {
    pub(crate) fn new(spotify: u32, proxy: &Proxy) -> Focus {
        let before = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(before, &mut pid) };
        if pid == spotify { crate::park::touch() } else { crate::park::touch_from(before) }
        let waves = (pid == std::process::id()).then(|| proxy.clone());
        Focus { before, spotify, waves }
    }

    pub(crate) fn restore(&self) {
        crate::park::touch();
        if self.before.is_null() { return; }
        unsafe {
            let mut before = 0;
            GetWindowThreadProcessId(self.before, &mut before);
            if before == self.spotify { return; }
            let now = GetForegroundWindow();
            let mut pid = 0;
            GetWindowThreadProcessId(now, &mut pid);
            if now != self.before && pid == self.spotify && SetForegroundWindow(self.before) != 0 {
                // The top-level window is active again, but WebView2 keeps keyboard focus
                // only if Waves hands it back to the page and its search box.
                if let Some(proxy) = &self.waves { let _ = proxy.send_event(crate::Action::Refocus); }
            }
        }
    }

    // Spotify can take focus a little after the call that caused it.
    pub(crate) fn settle(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.restore();
            std::thread::sleep(Duration::from_millis(15));
        }
        self.restore();
    }
}

pub(crate) fn name(el: &IUIAutomationElement) -> String {
    unsafe { el.CachedName().map(|s| s.to_string()).unwrap_or_default() }
}

pub(crate) fn kind(el: &IUIAutomationElement) -> UIA_CONTROLTYPE_ID {
    unsafe { el.CachedControlType().unwrap_or_default() }
}

fn href(el: &IUIAutomationElement) -> Option<(Kind, String)> {
    let value = unsafe { el.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok()? };
    link(&BSTR::try_from(&value).ok()?.to_string())
}

pub(crate) fn children(el: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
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

#[derive(Default)]
pub(crate) struct Row { pub(crate) links: Vec<(Kind, String, String)>, pub(crate) play: Option<IUIAutomationElement>, plays: Vec<(String, IUIAutomationElement)> }

pub(crate) fn gather(el: &IUIAutomationElement, row: &mut Row) {
    let control = kind(el);
    if control == UIA_HyperlinkControlTypeId {
        if let Some((k, id)) = href(el) { row.links.push((k, id, name(el))); }
    } else if control == UIA_ButtonControlTypeId {
        let n = name(el);
        if n == "Play" || n.starts_with("Play ") {
            if row.play.is_none() { row.play = Some(el.clone()); }
            row.plays.push((n, el.clone()));
        }
    }
    for c in children(el) { gather(&c, row); }
}

fn from_row(row: Row) -> Option<Item> {
    if let Some((_, id, title)) = row.links.iter().find(|l| l.0 == Kind::Track) {
        let artists: Vec<_> = row.links.iter().filter(|l| l.0 == Kind::Artist).map(|l| l.2.clone()).collect();
        return Some(Item { kind: Kind::Track, id: id.clone(), name: title.clone(), sub: artists.join(", "), play: row.play });
    }
    let (k, id, n) = row.links.into_iter().next()?;
    Some(Item { kind: k, id, name: n, sub: String::new(), play: row.play })
}

// Rows of a DataGrid are one result each. Cards outside grids are matched to their
// "Play <name>" button by name.
fn collect(el: &IUIAutomationElement, items: &mut Vec<Item>, loose: &mut Row) {
    let control = kind(el);
    if control == UIA_DataGridControlTypeId {
        for row in children(el) {
            let mut r = Row::default();
            gather(&row, &mut r);
            if let Some(item) = from_row(r) { items.push(item); }
        }
        return;
    }
    if control == UIA_HyperlinkControlTypeId {
        if let Some((k, id)) = href(el) { loose.links.push((k, id, name(el))); }
    } else if control == UIA_ButtonControlTypeId {
        let n = name(el);
        if n.starts_with("Play ") { loose.plays.push((n, el.clone())); }
    }
    for c in children(el) { collect(&c, items, loose); }
}

fn parse(root: &IUIAutomationElement) -> Vec<Item> {
    let mut items = Vec::new();
    let mut loose = Row::default();
    collect(root, &mut items, &mut loose);
    for (k, id, n) in loose.links {
        if n.is_empty() || k == Kind::Track && items.iter().any(|i| i.kind == Kind::Track && i.id == id) { continue; }
        let play = loose.plays.iter().find(|(label, _)| *label == format!("Play {n}")).map(|p| p.1.clone());
        items.push(Item { kind: k, id, name: n, sub: String::new(), play });
    }
    let mut seen = Vec::new();
    let mut counts = [0usize; 4];
    items.retain(|i| {
        let key = (i.kind as usize, i.id.clone());
        let limit = if i.kind == Kind::Track { 8 } else { 5 };
        if seen.contains(&key) || counts[i.kind as usize] >= limit { return false; }
        counts[i.kind as usize] += 1;
        seen.push(key);
        true
    });
    items
}

fn json(term: &str, recent: bool, items: &[Item]) -> serde_json::Value {
    serde_json::json!({
        "term": term,
        "recent": recent,
        "items": items.iter().enumerate().map(|(i, it)| serde_json::json!({
            "i": i, "kind": it.kind.name(), "id": it.id, "name": it.name, "sub": it.sub,
        })).collect::<Vec<_>>(),
    })
}

fn failure(term: &str, text: &str) -> serde_json::Value {
    serde_json::json!({ "term": term, "error": text })
}

fn find(spotify: &Spotify, term: &str, proxy: &Proxy) -> Result<Vec<Item>, &'static str> {
    if !crate::park::awake(spotify.hwnd.0, spotify.pid) {
        return Err("Spotify is minimized. Restore its window and try again.");
    }
    let end = Instant::now() + Duration::from_secs(2);
    let field = loop {
        if let Some(field) = spotify.search_box() { break field; }
        if Instant::now() >= end { return Err("Spotify is still starting. Try again in a moment."); }
        std::thread::sleep(Duration::from_millis(200));
    };
    let guard = Focus::new(spotify.pid, proxy);
    let result = (|| unsafe {
        let value = field.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .map_err(|_| "Spotify's search box was not found.")?;
        value.SetValue(&BSTR::from(term)).map_err(|_| "Spotify did not accept the search.")?;
        guard.restore();
        if term.is_empty() {
            if let Ok(menu) = field.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                let _ = menu.Expand();
            }
            let Some(list) = spotify.wait_for(&guard, UIA_AutomationIdPropertyId, "search-dropdown", None, Duration::from_millis(1500))
                else { return Ok(Vec::new()) };
            return Ok(spotify.snapshot(&list).map(|s| parse(&s)).unwrap_or_default());
        }
        // The page keeps the previous results until this title appears.
        // The Document shares this name but also holds the Your Library sidebar, so only
        // the Group of the results page counts.
        // Spotify may spell the spaces of the term as "+" in that title.
        let title = format!("Search for {term} | Spotify");
        let plus = format!("Search for {} | Spotify", term.replace(' ', "+"));
        let page = spotify.wait_for_any(&guard, UIA_NamePropertyId, &[&title, &plus], Some(UIA_GroupControlTypeId), Duration::from_secs(4))
            .ok_or("Spotify did not return results in time.")?;
        // Rows render a moment after the title changes, and elements can vanish mid-read.
        // Right after the title changes the page can still hold the previous search's rows,
        // so wait for rows that differ from the last results and read the same twice.
        static PREVIOUS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let ids = |items: &[Item]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let previous = PREVIOUS.lock().unwrap().clone();
        let end = Instant::now() + Duration::from_millis(2500);
        let mut last: Option<Vec<String>> = None;
        loop {
            guard.restore();
            let items = spotify.snapshot(&page).map(|s| parse(&s)).unwrap_or_default();
            let now = ids(&items);
            let fresh = !items.is_empty() && now != previous && last.as_ref() == Some(&now);
            if fresh || Instant::now() >= end {
                *PREVIOUS.lock().unwrap() = now;
                return Ok(items);
            }
            last = Some(now);
            std::thread::sleep(Duration::from_millis(100));
        }
    })();
    guard.settle(Duration::from_millis(300));
    result
}

fn play(spotify: &Spotify, item: &Item, proxy: &Proxy) -> bool {
    let Some(button) = &item.play else { return false };
    let guard = Focus::new(spotify.pid, proxy);
    let ok = unsafe {
        button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p| p.Invoke()).is_ok()
    };
    guard.settle(Duration::from_millis(400));
    ok
}

// Only the newest search matters. Plays are never dropped.
fn next(rx: &Receiver<Job>, first: Job) -> Option<Job> {
    let mut job = first;
    loop {
        match rx.try_recv() {
            Ok(newer) => {
                if matches!(job, Job::Play(..) | Job::Like(..) | Job::Pick(..)) { return Some(job); }
                // Opening a view wins over a "load more" that arrives right behind it.
                if matches!(newer, Job::Shelf(_, crate::shelf::Want::More)) && matches!(job, Job::Shelf(..)) { continue; }
                job = newer;
            }
            Err(TryRecvError::Empty) => return Some(job),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

pub fn start(proxy: tao::event_loop::EventLoopProxy<crate::Action>) -> SyncSender<Job> {
    let (tx, rx) = sync_channel::<Job>(8);
    std::thread::spawn(move || {
        let ready = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let client: Option<IUIAutomation> = ready.then(|| unsafe {
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        }).flatten();
        let mut spotify: Option<Spotify> = None;
        let mut last: Vec<Item> = Vec::new();
        let mut shelf: Option<crate::shelf::Shelf> = None;
        while let Ok(first) = rx.recv() {
            let Some(job) = next(&rx, first) else { break };
            if spotify.as_ref().is_some_and(|s| !s.alive()) { spotify = None; last.clear(); shelf = None; }
            if spotify.is_none() { spotify = client.as_ref().and_then(Spotify::find); }
            let out = match (job, &spotify) {
                (Job::Find(n, term), None) => crate::Action::Search(n, failure(&term, "Open Spotify Desktop to search.")),
                (Job::Find(n, term), Some(s)) => match find(s, &term, &proxy) {
                    Ok(items) => { let v = json(&term, term.is_empty(), &items); last = items; crate::Action::Search(n, v) }
                    Err(text) => { last.clear(); crate::Action::Search(n, failure(&term, text)) }
                },
                (Job::Shelf(n, _), None) => crate::Action::Shelf(n, crate::shelf::failure("", "Open Spotify Desktop to see your music.")),
                (Job::Shelf(n, want), Some(s)) => crate::Action::Shelf(n, crate::shelf::run(s, want, &mut shelf, &proxy)),
                (Job::Pick(n, i, id), s) => {
                    let (ok, uri) = crate::shelf::pick(s.as_ref(), shelf.as_mut(), i, &id, &proxy);
                    crate::Action::Played(n, ok, uri)
                }
                (Job::Like(n, title), s) => crate::Action::Liked(n, crate::like::run(s.as_ref(), &title)),
                (Job::Play(n, i, id), s) => {
                    let item = last.get(i).filter(|it| it.id == id);
                    let ok = matches!((s, item), (Some(s), Some(it)) if play(s, it, &proxy));
                    // Fall back to opening the item in Spotify.
                    let uri = item.map(|it| format!("{}:{}", it.kind.name(), it.id));
                    crate::Action::Played(n, ok, uri)
                }
            };
            if proxy.send_event(out).is_err() { break; }
        }
    });
    tx
}

#[test]
fn spotify_links() {
    assert_eq!(link("https://xpui.app.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"), Some((Kind::Track, "4uLU6hMCjMI75M1A2tKUQC".into())));
    assert_eq!(link("https://xpui.app.spotify.com/playlist/37i9dQZF1DX?si=abc"), Some((Kind::Playlist, "37i9dQZF1DX".into())));
    assert_eq!(link("https://xpui.app.spotify.com/genre/rock"), None);
    assert_eq!(link("https://xpui.app.spotify.com/album/../x"), None);
    assert_eq!(link(""), None);
    assert!(valid_term("daft punk"));
    assert!(!valid_term("a\nb"));
    assert!(!valid_term(&"x".repeat(121)));
}
