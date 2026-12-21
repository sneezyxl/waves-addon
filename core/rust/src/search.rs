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
    // One of Spotify's filters above its results (All, Songs, Playlists...).
    Filter(u64, String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Track, Artist, Album, Playlist, Show, Episode, Audiobook, User }

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Track=>"track", Kind::Artist=>"artist", Kind::Album=>"album", Kind::Playlist=>"playlist",
            Kind::Show=>"show", Kind::Episode=>"episode", Kind::Audiobook=>"audiobook", Kind::User=>"user",
        }
    }

    fn parse(text: &str) -> Option<Kind> {
        Some(match text {
            "track" => Kind::Track, "artist" => Kind::Artist, "album" => Kind::Album, "playlist" => Kind::Playlist,
            "show" => Kind::Show, "episode" => Kind::Episode, "audiobook" => Kind::Audiobook, "user" => Kind::User,
            _ => return None,
        })
    }

    // Heading for results whose section Spotify left unnamed.
    fn plural(self) -> &'static str {
        match self {
            Kind::Track=>"Songs", Kind::Artist=>"Artists", Kind::Album=>"Albums", Kind::Playlist=>"Playlists",
            Kind::Show=>"Podcasts", Kind::Episode=>"Episodes", Kind::Audiobook=>"Audiobooks", Kind::User=>"Profiles",
        }
    }
}

pub(crate) struct Item {
    pub(crate) kind: Kind,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) sub: String,
    // The heading Spotify shows this result under ("Top result", "Songs", "Featuring X"...).
    pub(crate) section: String,
    pub(crate) play: Option<IUIAutomationElement>,
    // The card or link that opens it inside Spotify.
    pub(crate) open: Option<IUIAutomationElement>,
}

// Spotify links look like https://xpui.app.spotify.com/track/<id>?si=...
fn link(url: &str) -> Option<(Kind, String)> {
    let path = url.split(['?', '#']).next()?;
    let mut parts = path.rsplit('/');
    let id = parts.next()?;
    let kind = Kind::parse(parts.next()?)?;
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
        } else if n.starts_with("Pause ") {
            // The playing row: shown, never pressed.
            row.plays.push((n, el.clone()));
        }
    }
    for c in children(el) { gather(&c, row); }
}

fn auto_id(el: &IUIAutomationElement) -> String {
    unsafe { el.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default() }
}

// Rows whose title isn't a link (an artist's Popular songs) only name the song in their
// "Play <song> by <artist>" button. A local key stands in for the track id; it never
// reaches Spotify as a URI.
fn unlinked_track(label: &str, artists: &str) -> Option<(String, String)> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let said = label.strip_prefix("Play ").or_else(|| label.strip_prefix("Pause "))?.trim();
    let (title, by) = said.rsplit_once(" by ")?;
    if title.trim().is_empty() { return None; }
    let mut key = DefaultHasher::new();
    (title.trim(), by.trim(), artists).hash(&mut key);
    Some((format!("song-{:016x}", key.finish()), title.trim().to_owned()))
}

fn from_row(row: Row) -> Option<Item> {
    if !row.links.iter().any(|l| l.0 == Kind::Track) {
        let artists: Vec<_> = row.links.iter().filter(|l| l.0 == Kind::Artist).map(|l| l.2.clone()).collect();
        let artists = artists.join(", ");
        if let Some((id, title)) = row.plays.iter().find_map(|(label, _)| unlinked_track(label, &artists)) {
            return Some(Item { kind: Kind::Track, id, name: title, sub: artists, section: String::new(), play: row.play, open: None });
        }
    }
    if let Some((_, id, title)) = row.links.iter().find(|l| l.0 == Kind::Track) {
        let artists: Vec<_> = row.links.iter().filter(|l| l.0 == Kind::Artist).map(|l| l.2.clone()).collect();
        return Some(Item { kind: Kind::Track, id: id.clone(), name: title.clone(), sub: artists.join(", "),
            section: String::new(), play: row.play, open: None });
    }
    let (k, id, n) = row.links.into_iter().next()?;
    Some(Item { kind: k, id, name: n, sub: String::new(), section: String::new(), play: row.play, open: None })
}

// Spotify's filters above the results link to /search/<term>/<filter>.
const FILTERS: &[(&str, &str)] = &[
    ("all", "All"), ("tracks", "Songs"), ("playlists", "Playlists"), ("albums", "Albums"), ("artists", "Artists"),
    ("users", "Profiles"), ("podcastAndEpisodes", "Podcasts & Shows"), ("audiobooks", "Audiobooks"), ("genres", "Genres & Moods"),
];

fn filter_link(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next()?.trim_end_matches('/');
    let (head, last) = path.rsplit_once('/')?;
    if let Some((id, _)) = FILTERS.iter().find(|f| f.0 == last && f.0 != "all") {
        return head.rsplit_once('/').is_some_and(|(h, _)| h.ends_with("/search")).then_some(*id);
    }
    head.ends_with("/search").then_some("all")
}

pub(crate) struct Chip { id: &'static str, name: String, el: IUIAutomationElement }

#[derive(Default)]
struct Page {
    // In Spotify's order. `loose` marks a plain link outside any card or row.
    found: Vec<(Item, bool)>,
    plays: Vec<(String, IUIAutomationElement)>,
    chips: Vec<Chip>,
    cards: bool,
    // Texts that may head what follows them: (depth, order seen, text).
    texts: Vec<(usize, usize, String)>,
    seen: usize,
}

// Names that only wrap the page, never a section heading.
fn heading_name(n: &str, item: &str) -> bool {
    !n.is_empty() && n != item.trim() && !n.starts_with("Search for ") && !n.ends_with("| Spotify")
        && !n.starts_with("Play ") && !n.starts_with("Pause ") && n != "Search results"
        && n != "Main" && n != "Spotify" && n != "Your Library"
}

// The latest heading above an item: a named group around it ("Discography") or a text just
// before it at its level ("Popular" sits beside its rows, not around them). Both carry the
// order they were seen in; the newer one is the nearer heading.
fn heading<'a>(path: &'a [(usize, String)], texts: &'a [(usize, usize, String)], item: &str) -> Option<&'a str> {
    let group = path.iter().rev().find(|(_, n)| heading_name(n.trim(), item)).map(|(o, n)| (*o, n));
    let text = texts.iter().rev().find(|(_, _, n)| heading_name(n.trim(), item)).map(|(_, o, n)| (*o, n));
    [group, text].into_iter().flatten().max_by_key(|x| x.0).map(|x| x.1.trim())
}

fn add(page: &mut Page, mut item: Item, path: &[(usize, String)], loose: bool) {
    item.section = heading(path, &page.texts, &item.name).unwrap_or(item.kind.plural()).to_owned();
    page.found.push((item, loose));
}

// Rows (in a DataGrid or loose) are one result each. Cards carry their item in an element id
// ("card-title-spotify:playlist:<id>-0"); older layouts only have links. Named containers
// on the way down and texts beside the results are candidate headings, so results keep
// Spotify's sections.
fn collect(el: &IUIAutomationElement, depth: usize, path: &mut Vec<(usize, String)>, page: &mut Page) {
    // A text heading only covers what follows it at its own level or deeper.
    while page.texts.last().is_some_and(|t| t.0 > depth) { page.texts.pop(); }
    page.seen += 1;
    let order = page.seen;
    let control = kind(el);
    if control == UIA_DataGridControlTypeId || control == UIA_DataItemControlTypeId {
        let rows = if control == UIA_DataGridControlTypeId {
            path.push((order, name(el)));
            let mut rows = Vec::new();
            for c in children(el) { if kind(&c) == UIA_DataItemControlTypeId { rows.push(c) } else { rows.extend(children(&c)) } }
            rows
        } else { vec![el.clone()] };
        for row in rows {
            let mut r = Row::default();
            gather(&row, &mut r);
            page.plays.extend(r.plays.iter().map(|(n, e)| (n.clone(), e.clone())));
            if let Some(item) = from_row(r) { add(page, item, path, false); }
        }
        if control == UIA_DataGridControlTypeId { path.pop(); }
        return;
    }
    if control == UIA_TextControlTypeId {
        let n = name(el).trim().to_owned();
        if !n.is_empty() { page.texts.push((depth, order, n)); }
    }
    let id = auto_id(el);
    if let Some(rest) = id.strip_prefix("card-title-spotify:") {
        let mut parts = rest.splitn(2, ':');
        let k = parts.next().and_then(Kind::parse);
        let item = parts.next().map(|i| i.rsplit_once('-').map_or(i, |(i, _)| i));
        if let (Some(k), Some(item)) = (k, item) {
            let n = name(el).trim().to_owned();
            let valid = item.bytes().all(|b| b.is_ascii_alphanumeric()) && item.len() <= 64;
            // Some cards leave the id holder unnamed; the card's own link, just before it, names it.
            let link = page.found.iter_mut().rev().take(4).find(|(i, loose)| *loose && i.kind == k && i.id == item);
            let named = !n.is_empty();
            if let (true, Some((found, loose))) = (valid, link) {
                page.cards = true;
                *loose = false;
                if named { found.name = n; }
            } else if valid && named {
                page.cards = true;
                add(page, Item { kind: k, id: item.into(), name: n, sub: String::new(), section: String::new(),
                    play: None, open: Some(el.clone()) }, path, false);
            }
        }
    } else if id.starts_with("card-subtitle-spotify:") {
        let sub = name(el).trim().to_owned();
        if let Some((last, _)) = page.found.last_mut() { if last.sub.is_empty() { last.sub = sub; } }
    }
    if control == UIA_HyperlinkControlTypeId {
        let url = unsafe { el.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok()
            .and_then(|v| BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default() };
        if let Some((k, item)) = link(&url) {
            let n = name(el).trim().to_owned();
            if !n.is_empty() {
                add(page, Item { kind: k, id: item, name: n, sub: String::new(), section: String::new(),
                    play: None, open: Some(el.clone()) }, path, true);
            }
        } else if let Some(f) = filter_link(&url) {
            if !page.chips.iter().any(|c| c.id == f) {
                page.chips.push(Chip { id: f, name: name(el).trim().to_owned(), el: el.clone() });
            }
        }
    } else if control == UIA_ButtonControlTypeId || control == UIA_RadioButtonControlTypeId || control == UIA_CheckBoxControlTypeId {
        let n = name(el);
        if n.starts_with("Play ") { page.plays.push((n.clone(), el.clone())); }
        // Some layouts make the filters buttons instead of links.
        if let Some(f) = FILTERS.iter().find(|f| f.1 == n.trim()) {
            if !page.chips.iter().any(|c| c.id == f.0) {
                page.chips.push(Chip { id: f.0, name: n.trim().to_owned(), el: el.clone() });
            }
        }
    }
    let named = control == UIA_GroupControlTypeId || control == UIA_ListControlTypeId
        || control == UIA_PaneControlTypeId || control == UIA_CustomControlTypeId;
    if named { path.push((order, name(el))); }
    for c in children(el) { collect(&c, depth + 1, path, page); }
    if named { path.pop(); }
}

// Spotify shows up to a handful per section on "All"; a filter page is one long section.
const PER_SECTION: usize = 12;
const MOST: usize = 80;

// Also reads other Spotify pages made of the same sections, like an artist's (see shelf.rs).
pub(crate) fn parse(root: &IUIAutomationElement) -> (Vec<Item>, Vec<Chip>) {
    let mut page = Page::default();
    collect(root, 0, &mut Vec::new(), &mut page);
    let Page { found, plays, mut chips, cards, .. } = page;
    // With cards on the page, plain links are their subtitles ("By X") except in sections
    // that hold no cards or rows at all, like the big Top result.
    let solid: Vec<String> = found.iter().filter(|(_, loose)| !loose).map(|(i, _)| i.section.clone()).collect();
    let mut items: Vec<Item> = Vec::new();
    for (mut item, loose) in found {
        if loose && cards && solid.contains(&item.section) { continue; }
        let in_section = items.iter().filter(|i| i.section == item.section).count();
        let top = item.section.eq_ignore_ascii_case("Top result");
        if in_section >= if top { 1 } else { PER_SECTION } { continue; }
        if items.iter().any(|i| i.section == item.section && i.kind == item.kind && i.id == item.id) { continue; }
        if item.play.is_none() {
            item.play = plays.iter().find(|(label, _)| *label == format!("Play {}", item.name)).map(|p| p.1.clone());
        }
        items.push(item);
        if items.len() >= MOST { break; }
    }
    // A filter row needs more than one choice.
    if chips.len() < 2 { chips.clear(); }
    (items, chips)
}

fn json(term: &str, recent: bool, items: &[Item], chips: &[Chip], filter: &str) -> serde_json::Value {
    serde_json::json!({
        "term": term,
        "recent": recent,
        "filter": filter,
        "filters": chips.iter().map(|c| serde_json::json!({
            "id": c.id, "name": if c.name.is_empty() { FILTERS.iter().find(|f| f.0 == c.id).map_or("", |f| f.1) } else { &c.name },
        })).collect::<Vec<_>>(),
        "items": items.iter().enumerate().map(|(i, it)| serde_json::json!({
            "i": i, "kind": it.kind.name(), "id": it.id, "name": it.name, "sub": it.sub, "section": it.section,
        })).collect::<Vec<_>>(),
    })
}

fn failure(term: &str, text: &str) -> serde_json::Value {
    serde_json::json!({ "term": term, "error": text })
}

type Results = (Vec<Item>, Vec<Chip>);

fn find(spotify: &Spotify, term: &str, proxy: &Proxy) -> Result<Results, &'static str> {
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
                else { return Ok(Default::default()) };
            // Recent searches are one list, without filters.
            return Ok((spotify.snapshot(&list).map(|s| parse(&s).0).unwrap_or_default(), Vec::new()));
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
            let found = spotify.snapshot(&page).map(|s| parse(&s)).unwrap_or_default();
            let now = ids(&found.0);
            let fresh = !found.0.is_empty() && now != previous && last.as_ref() == Some(&now);
            if fresh || Instant::now() >= end {
                *PREVIOUS.lock().unwrap() = now;
                return Ok(found);
            }
            last = Some(now);
            std::thread::sleep(Duration::from_millis(100));
        }
    })();
    guard.settle(Duration::from_millis(300));
    result
}

// Spotify's results page for this term, or its main area once a filter changed the page.
fn results_page(spotify: &Spotify, term: &str) -> Option<IUIAutomationElement> {
    let root = spotify.root()?;
    for title in [format!("Search for {term} | Spotify"), format!("Search for {} | Spotify", term.replace(' ', "+"))] {
        let cond = spotify.condition(UIA_NamePropertyId, VARIANT::from(BSTR::from(title)))?;
        let group = spotify.condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_GroupControlTypeId.0))?;
        let both = unsafe { spotify.client.CreateAndCondition(&cond, &group).ok()? };
        if let Ok(found) = unsafe { root.FindFirst(TreeScope_Descendants, &both) } { return Some(found); }
    }
    let main = spotify.condition(UIA_LandmarkTypePropertyId, VARIANT::from(UIA_MainLandmarkTypeId.0))?;
    unsafe { root.FindFirst(TreeScope_Descendants, &main).ok() }
}

// Press one of Spotify's filters and read the page it shows.
fn filter(spotify: &Spotify, term: &str, chips: &[Chip], last: &[Item], id: &str, proxy: &Proxy) -> Result<Results, &'static str> {
    let chip = chips.iter().find(|c| c.id == id).ok_or("Search again, Spotify moved on from those results.")?;
    let guard = Focus::new(spotify.pid, proxy);
    let before: Vec<(Kind, String)> = last.iter().map(|i| (i.kind, i.id.clone())).collect();
    let pressed = unsafe {
        chip.el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()).is_ok()
        || chip.el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.Select()).is_ok()
        || chip.el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).and_then(|p| p.Toggle()).is_ok()
    };
    if !pressed { guard.settle(Duration::from_millis(200)); return Err("Spotify didn't take that filter."); }
    // The page swaps its results a moment later. Wait for a different set, then a settled one.
    let end = Instant::now() + Duration::from_secs(3);
    let mut found: Results = Default::default();
    while Instant::now() < end {
        guard.restore();
        std::thread::sleep(Duration::from_millis(150));
        let Some(page) = results_page(spotify, term) else { continue };
        found = spotify.snapshot(&page).map(|s| parse(&s)).unwrap_or_default();
        let now: Vec<(Kind, String)> = found.0.iter().map(|i| (i.kind, i.id.clone())).collect();
        if !found.0.is_empty() && now != before { break; }
    }
    guard.settle(Duration::from_millis(250));
    // Keep the filter row even if this page re-rendered it out of reach.
    if found.1.is_empty() { found.1 = chips.iter().map(|c| Chip { id: c.id, name: c.name.clone(), el: c.el.clone() }).collect(); }
    Ok(found)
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
        let mut chips: Vec<Chip> = Vec::new();
        let mut searched = String::new();
        let mut shelf: Option<crate::shelf::Shelf> = None;
        while let Ok(first) = rx.recv() {
            let Some(job) = next(&rx, first) else { break };
            if spotify.as_ref().is_some_and(|s| !s.alive()) { spotify = None; last.clear(); chips.clear(); shelf = None; }
            if spotify.is_none() { spotify = client.as_ref().and_then(Spotify::find); }
            let out = match (job, &spotify) {
                (Job::Find(n, term), None) => crate::Action::Search(n, failure(&term, "Open Spotify Desktop to search.")),
                (Job::Find(n, term), Some(s)) => match find(s, &term, &proxy) {
                    Ok((items, found)) => {
                        let v = json(&term, term.is_empty(), &items, &found, "all");
                        (last, chips, searched) = (items, found, term);
                        crate::Action::Search(n, v)
                    }
                    Err(text) => { last.clear(); chips.clear(); crate::Action::Search(n, failure(&term, text)) }
                },
                (Job::Filter(n, _), None) => crate::Action::Search(n, failure(&searched, "Open Spotify Desktop to search.")),
                (Job::Filter(n, id), Some(s)) => match filter(s, &searched, &chips, &last, &id, &proxy) {
                    Ok((items, found)) => {
                        let v = json(&searched, false, &items, &found, &id);
                        (last, chips) = (items, found);
                        crate::Action::Search(n, v)
                    }
                    Err(text) => crate::Action::Search(n, failure(&searched, text)),
                },
                (Job::Shelf(n, _), None) => crate::Action::Shelf(n, crate::shelf::failure("", "Open Spotify Desktop to see your music.")),
                (Job::Shelf(n, want), Some(s)) => {
                    // A playlist or album from the results: hand over what was read for it.
                    let found = match &want {
                        crate::shelf::Want::Found(i, id) => last.get(*i).filter(|it| it.id == *id).map(|it| crate::shelf::Found {
                            kind: it.kind.name(), id: it.id.clone(), name: it.name.clone(), open: it.open.clone(),
                        }),
                        _ => None,
                    };
                    crate::Action::Shelf(n, crate::shelf::run(s, want, &mut shelf, found, &proxy))
                }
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

#[test]
fn search_sections_and_filters() {
    assert_eq!(filter_link("https://xpui.app.spotify.com/search/suicide%20boys/playlists"), Some("playlists"));
    assert_eq!(filter_link("https://xpui.app.spotify.com/search/suicide%20boys/tracks?x=1"), Some("tracks"));
    assert_eq!(filter_link("https://xpui.app.spotify.com/search/suicide%20boys"), Some("all"));
    assert_eq!(filter_link("https://xpui.app.spotify.com/search"), None);
    assert_eq!(filter_link("https://xpui.app.spotify.com/playlist/abc"), None);
    let path = |names: &[&str]| names.iter().enumerate().map(|(i, n)| (i * 10, n.to_string())).collect::<Vec<_>>();
    let none: Vec<(usize, usize, String)> = Vec::new();
    assert_eq!(heading(&path(&["Search for suicide+boys | Spotify", "Featuring $uicideboy$", "Grey Day"]), &none, "Grey Day"), Some("Featuring $uicideboy$"));
    assert_eq!(heading(&path(&["Search for x | Spotify", "Songs", "Search results"]), &none, "Kill Yourself"), Some("Songs"));
    assert_eq!(heading(&path(&["Search for x | Spotify", "Search results"]), &none, "a"), None);
    // Artist page: "Popular" is a text beside its rows; "Discography" a group opened after it.
    let artist = path(&["Listen to The Marías Songs | Spotify"]);
    let popular = vec![(3, 5, "Popular".to_string())];
    assert_eq!(heading(&artist, &popular, "No One Noticed"), Some("Popular"));
    let mut inside = artist.clone();
    inside.push((40, "Discography".into()));
    assert_eq!(heading(&inside, &popular, "Submarine"), Some("Discography"));
    assert_eq!(unlinked_track("Play No One Noticed by The Marías", "The Marías").unwrap().1, "No One Noticed");
    assert!(unlinked_track("Pause Sienna by The Marías", "The Marías").unwrap().0.starts_with("song-"));
    assert!(unlinked_track("Play The Marías", "").is_none());
    assert_eq!(Kind::parse("user").map(Kind::plural), Some("Profiles"));
    assert_eq!(link("https://xpui.app.spotify.com/show/5CfCWKI5pZ28U0uOzXkDHe"), Some((Kind::Show, "5CfCWKI5pZ28U0uOzXkDHe".into())));
}
