// Browse, Liked Songs and Playlists inside Waves, read from the Spotify Desktop app the
// person is signed in to. Same rules as search.rs: no Web API login, Waves only reads
// Spotify's accessibility tree, presses Spotify's own buttons and hands focus straight back.
//
// - Playlists come from Spotify's "Your Library" sidebar, which is always on screen, so
//   listing them doesn't change the page Spotify shows.
// - Liked Songs and Browse open that page inside Spotify (as a search does) and read it.
// - Spotify only renders the rows near its scroll position. "More" pages Spotify's own list
//   down and reads the rows that appeared, so the list in Waves can keep scrolling.
use crate::search::{children, kind, name, Focus, Proxy, Spotify};
use std::time::{Duration, Instant};
use windows::{
    core::{BSTR, VARIANT},
    Win32::UI::Accessibility::*,
};
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

type El = IUIAutomationElement;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View { Liked, Lists, Browse, Genre, Tracks, Artist }

impl View {
    fn name(self) -> &'static str {
        match self { View::Liked => "liked", View::Lists => "lists", View::Browse => "browse", View::Genre => "genre", View::Tracks => "tracks", View::Artist => "artist" }
    }
}

#[derive(Debug, PartialEq)]
pub enum Want {
    Open(View), Genre(String), More,
    // Open a playlist or album from the open view (Playlists or a Browse category), or from
    // the last search, and list its songs. Back returns to the view it was opened from.
    Item(usize, String), Found(usize, String), Back,
}

// A search result to open, handed over by the search worker (see search.rs).
pub struct Found {
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    pub open: Option<El>,
}

fn pair(s: &str) -> Option<(usize, String)> {
    let (i, id) = s.split_once(':')?;
    let i = i.parse().ok()?;
    safe_id(id, true).then(|| (i, id.to_owned()))
}

/// What the page asked for after "shelf:".
pub fn want(s: &str) -> Option<Want> {
    match s {
        "liked" => Some(Want::Open(View::Liked)),
        "lists" => Some(Want::Open(View::Lists)),
        "browse" => Some(Want::Open(View::Browse)),
        "more" => Some(Want::More),
        "back" => Some(Want::Back),
        _ if s.starts_with("open:") => pair(&s[5..]).map(|(i, id)| Want::Item(i, id)),
        _ if s.starts_with("found:") => pair(&s[6..]).map(|(i, id)| Want::Found(i, id)),
        _ => {
            let id = s.strip_prefix("genre:")?;
            safe_id(id, true).then(|| Want::Genre(id.to_owned()))
        }
    }
}

fn safe_id(id: &str, dashes: bool) -> bool {
    !id.is_empty() && id.len() <= 64 &&
        id.bytes().all(|b| b.is_ascii_alphanumeric() || dashes && (b == b'-' || b == b'_'))
}

const KINDS: &[&str] = &["track", "artist", "album", "playlist", "show", "episode", "audiobook", "genre"];

// Spotify links look like https://xpui.app.spotify.com/genre/0JQ5DAqbMKFSi39LMRT0Cy
fn link(url: &str) -> Option<(&'static str, String)> {
    let path = url.split(['?', '#']).next()?;
    let mut parts = path.rsplit('/');
    let id = parts.next()?;
    let kind = parts.next()?;
    let kind = *KINDS.iter().find(|k| **k == kind)?;
    safe_id(id, kind == "genre").then(|| (kind, id.to_owned()))
}

// Library rows carry their item in element ids: "listrow-title-spotify:playlist:<id>".
fn uri(text: &str) -> Option<(&'static str, String)> {
    let rest = text.strip_prefix("spotify:")?;
    let parts: Vec<&str> = rest.split(':').collect();
    if matches!(parts.as_slice(), ["collection", "tracks"] | ["user", _, "collection"] | ["collection"]) {
        return Some(("collection", "tracks".into()));
    }
    if parts.len() != 2 { return None; }
    let kind = *KINDS.iter().find(|k| **k == parts[0])?;
    safe_id(parts[1], false).then(|| (kind, parts[1].to_owned()))
}

struct Entry {
    kind: &'static str,
    id: String,
    name: String,
    sub: String,
    // Spotify's own Play button for this item, if it was on screen.
    play: Option<El>,
    // Something to click that opens the item inside Spotify (a library row or card link).
    open: Option<El>,
    // The heading Spotify shows it under on pages made of sections (an artist's page).
    section: String,
}

pub struct Shelf {
    view: View,
    title: String,
    items: Vec<Entry>,
    done: bool,
    // The live element Spotify scrolls (Liked Songs grid or library list).
    anchor: Option<El>,
    // Name of the song grid Spotify shows for this list (Liked Songs or a playlist page).
    grid: String,
    // The playlist or album whose songs this is, and the view it was opened from.
    list: Option<(&'static str, String)>,
    parent: Option<Box<Shelf>>,
}

impl Shelf {
    fn new(view: View, title: &str) -> Shelf {
        Shelf { view, title: title.into(), items: Vec::new(), done: false, anchor: None,
            grid: title.into(), list: None, parent: None }
    }
}

// ---------- small UIA helpers ----------

fn auto_id(el: &El) -> String {
    unsafe { el.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default() }
}

fn value(el: &El) -> String {
    unsafe {
        el.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok()
            .and_then(|v| BSTR::try_from(&v).ok()).map(|s| s.to_string()).unwrap_or_default()
    }
}

fn walk(el: &El, out: &mut Vec<El>) {
    out.push(el.clone());
    for c in children(el) { walk(&c, out); }
}

fn invoke(el: &El) -> bool {
    unsafe {
        el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p| p.Invoke()).is_ok()
    }
}

fn parent(s: &Spotify, el: &El) -> Option<El> {
    unsafe { s.client.ControlViewWalker().ok()?.GetParentElement(el).ok() }
}

// Click the nearest thing at or above `el` that Spotify made clickable.
fn invoke_up(s: &Spotify, el: &El) -> bool {
    let mut at = Some(el.clone());
    for _ in 0..5 {
        let Some(e) = at else { return false };
        if invoke(&e) { return true; }
        at = parent(s, &e);
    }
    false
}

// The row (or card) an element sits in.
fn row_of(s: &Spotify, el: &El) -> Option<El> {
    let mut at = parent(s, el);
    for _ in 0..6 {
        let e = at?;
        let control = unsafe { e.CurrentControlType().unwrap_or_default() };
        if control == UIA_DataItemControlTypeId || control == UIA_ListItemControlTypeId || control == UIA_TreeItemControlTypeId {
            return Some(e);
        }
        at = parent(s, &e);
    }
    None
}

// Spotify's main page area, so the sidebar and now-playing bar never count as results.
fn main_view(s: &Spotify) -> Option<El> {
    let root = s.root()?;
    let landmark = s.condition(UIA_LandmarkTypePropertyId, VARIANT::from(UIA_MainLandmarkTypeId.0))?;
    unsafe { root.FindFirst(TreeScope_Descendants, &landmark).ok() }.or(Some(root))
}

fn main_name(s: &Spotify) -> String {
    main_view(s).map(|m| unsafe { m.CurrentName().map(|n| n.to_string()).unwrap_or_default() }).unwrap_or_default()
}

// Page a list inside Spotify: scroll its nearest scrollable ancestor by one screen, or to
// the top. Falls back to scrolling a row into view.
fn page(s: &Spotify, el: &El, step: i32, edge: Option<&El>) -> bool {
    let mut at = Some(el.clone());
    for _ in 0..12 {
        let Some(e) = at else { break };
        unsafe {
            if let Ok(scroll) = e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) {
                if scroll.CurrentVerticallyScrollable().map(|b| b.as_bool()).unwrap_or(false) {
                    let ok = match step {
                        0 => scroll.SetScrollPercent(UIA_ScrollPatternNoScroll, 0.0),
                        n if n > 0 => scroll.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
                        _ => scroll.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
                    };
                    if ok.is_ok() { return true; }
                }
            }
        }
        at = parent(s, &e);
    }
    edge.is_some_and(|row| unsafe {
        row.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
            .and_then(|p| p.ScrollIntoView()).is_ok()
    })
}

fn find_typed(s: &Spotify, scope: &El, control: UIA_CONTROLTYPE_ID) -> Vec<El> {
    let mut out = Vec::new();
    let Some(cond) = s.condition(UIA_ControlTypePropertyId, VARIANT::from(control.0)) else { return out };
    unsafe {
        let Ok(request) = s.client.CreateCacheRequest() else { return out };
        for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_AutomationIdPropertyId] {
            let _ = request.AddProperty(p);
        }
        let Ok(all) = scope.FindAllBuildCache(TreeScope_Descendants, &cond, &request) else { return out };
        for i in 0..all.Length().unwrap_or(0) {
            if let Ok(el) = all.GetElement(i) { out.push(el); }
        }
    }
    out
}

// ---------- Your Library sidebar ----------

struct LibRow {
    kind: &'static str, id: String, title: String, sub: String, el: El,
    // Only a Play control from this exact sidebar row, never a global title match.
    play: Option<El>,
}

// Some Spotify Desktop layouts omit listrow-title IDs. The accessible row
// names the playlist and its navigation button includes the type and owner.
// Strip the known title first: the title itself may contain "Playlist •".
fn playlist_label(title: &str, label: &str) -> Option<(String, String)> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let title = title.trim();
    if title.is_empty() || title.eq_ignore_ascii_case("Liked Songs") { return None; }
    let rest = label.trim().strip_prefix(title)?;
    if !rest.starts_with(char::is_whitespace) { return None; }
    let (kind, author) = rest.trim().split_once('•')?;
    if !matches!(kind.trim(), "Playlist" | "Pinned Playlist") { return None; }
    let author = author.trim();
    if author.is_empty() { return None; }
    let mut key = DefaultHasher::new();
    (title, author).hash(&mut key);
    // The dash excludes this local key from Spotify URI handoff in pick().
    Some((format!("list-{:016x}", key.finish()), author.to_owned()))
}

fn playlist_play(title: &str, button: &str) -> bool {
    button.strip_prefix("Play ").is_some_and(|t| t.trim() == title.trim())
}

fn sidebar_playlists(el: &El, rows: &mut Vec<LibRow>) {
    if kind(el) == UIA_DataItemControlTypeId || kind(el) == UIA_ListItemControlTypeId {
        let title = name(el).trim().to_owned();
        let mut nodes = Vec::new();
        walk(el, &mut nodes);
        let mut buttons = nodes.iter().filter(|e| kind(e) == UIA_ButtonControlTypeId);
        if let Some((nav, (id, author))) = buttons.clone().find_map(|b| {
            playlist_label(&title, &name(b)).map(|pair| (b, pair))
        }) {
            if !rows.iter().any(|r| r.id == id || (r.kind == "playlist" && r.title == title && owner(&r.sub) == author)) {
                let play = buttons.find(|b| playlist_play(&title, &name(b))).cloned();
                rows.push(LibRow { kind: "playlist", id, title, sub: format!("Playlist • {author}"), el: nav.clone(), play });
            }
            return;
        }
    }
    for child in children(el) { sidebar_playlists(&child, rows); }
}

fn library(s: &Spotify) -> (Option<El>, Vec<LibRow>) {
    let Some(root) = s.root() else { return (None, Vec::new()) };
    let mut best: (Option<El>, Vec<LibRow>) = (None, Vec::new());
    for control in [UIA_DataGridControlTypeId, UIA_ListControlTypeId, UIA_TreeControlTypeId] {
        for grid in find_typed(s, &root, control) {
            let Some(snap) = s.snapshot(&grid) else { continue };
            let mut all = Vec::new();
            walk(&snap, &mut all);
            let mut rows: Vec<LibRow> = Vec::new();
            for el in &all {
                let id = auto_id(el);
                if let Some(u) = id.strip_prefix("listrow-title-") {
                    let Some((kind, item)) = uri(u) else { continue };
                    if rows.iter().any(|r| r.kind == kind && r.id == item) { continue; }
                    rows.push(LibRow { kind, id: item, title: name(el).trim().to_owned(), sub: String::new(), el: el.clone(), play: None });
                } else if let Some(u) = id.strip_prefix("listrow-subtitle-") {
                    let Some((kind, item)) = uri(u) else { continue };
                    if let Some(r) = rows.iter_mut().find(|r| r.kind == kind && r.id == item) {
                        r.sub = name(el).trim().to_owned();
                    }
                }
            }
            if name(&grid).trim() == "Your Library" {
                sidebar_playlists(&snap, &mut rows);
                // Keep the scroll anchor even when the first screen contains only albums.
                return (Some(grid), rows);
            }
            if rows.len() > best.1.len() { best = (Some(grid), rows); }
        }
        if !best.1.is_empty() { break; }
    }
    best
}

// "Playlist • Jose" reads better as just "Jose" in a list that only holds playlists.
fn owner(sub: &str) -> String {
    match sub.split_once('•') {
        Some((_, rest)) => rest.trim().to_owned(),
        None => sub.to_owned(),
    }
}

fn read_lists(s: &Spotify, shelf: &mut Shelf) -> usize {
    let (grid, rows) = library(s);
    if grid.is_some() { shelf.anchor = grid; }
    let before = shelf.items.len();
    for r in rows {
        if r.kind != "playlist" || r.title.is_empty() || shelf.items.iter().any(|e| e.id == r.id) { continue; }
        shelf.items.push(Entry { kind: "playlist", id: r.id, name: r.title, sub: owner(&r.sub), play: None, open: Some(r.el), section: String::new() });
    }
    shelf.items.len() - before
}

// ---------- Liked Songs ----------

// Some desktop builds expose two adjacent buttons and no listrow-title ID.
// Only the library navigation button is safe here. Never invoke Play or Add.
fn liked_navigation(label: &str) -> bool {
    let label = label.trim();
    label == "Liked Songs" || label.starts_with("Liked Songs Pinned Playlist •")
        || label.starts_with("Liked Songs Playlist •")
}

fn liked_button(s: &Spotify) -> bool {
    let Some(root) = s.root() else { return false };
    find_typed(s, &root, UIA_DataGridControlTypeId).into_iter()
        .filter(|grid| name(grid).trim() == "Your Library")
        .flat_map(|grid| find_typed(s, &grid, UIA_ButtonControlTypeId))
        .any(|button| liked_navigation(&name(&button)) && invoke(&button))
}

// In the linkless layout the title is only in the Play button's accessible
// name. A local key distinguishes recordings and is rechecked on every pick.
// It must never be handed to Spotify as a track URI.
fn local_track(label: &str, artists: &str, album: &str, row: &str) -> Option<(String, String)> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let description = label.strip_prefix("Play ").or_else(|| label.strip_prefix("Pause "))?.trim();
    let title = description.strip_suffix(&format!(" by {artists}"))
        .or_else(|| description.rsplit_once(" by ").map(|(t, _)| t))
        .unwrap_or(description).trim();
    if title.is_empty() || (artists.is_empty() && !description.contains(" by ")) { return None; }
    let position = row.split_whitespace().next().and_then(|n| n.parse::<usize>().ok());
    let mut hash = DefaultHasher::new();
    (position, description, artists, album).hash(&mut hash);
    Some((format!("row-{:016x}", hash.finish()), title.to_owned()))
}

fn liked_grid(s: &Spotify, title: &str) -> Option<El> {
    let scope = main_view(s)?;
    find_typed(s, &scope, UIA_DataGridControlTypeId).into_iter()
        .find(|g| name(g).trim().eq_ignore_ascii_case(title))
}

// Track rows currently rendered in the Liked Songs grid, in order.
fn liked_rows(s: &Spotify, grid: &El) -> Vec<Entry> {
    let mut out = Vec::new();
    let Some(snap) = s.snapshot(grid) else { return out };
    // Rows can sit one level down inside a row group.
    let mut rows = Vec::new();
    for c in children(&snap) {
        if kind(&c) == UIA_DataItemControlTypeId { rows.push(c) } else { rows.extend(children(&c)) }
    }
    for row in rows {
        let mut r = crate::search::Row::default();
        crate::search::gather(&row, &mut r);
        use crate::search::Kind;
        let artists = r.links.iter().filter(|l| l.0 == Kind::Artist)
            .map(|l| l.2.as_str()).collect::<Vec<_>>().join(", ");
        let (id, title) = if let Some((_, id, title)) = r.links.iter().find(|l| l.0 == Kind::Track) {
            (id.clone(), title.clone())
        } else {
            let album = r.links.iter().find(|l| l.0 == Kind::Album).map(|l| l.1.as_str()).unwrap_or("");
            let label = r.play.as_ref().map(name).unwrap_or_else(|| {
                // A currently playing song may show Pause. Display it but do not press Pause.
                let mut nodes = Vec::new();
                walk(&row, &mut nodes);
                nodes.iter().filter(|el| kind(el) == UIA_ButtonControlTypeId)
                    .map(name).find(|n| n.starts_with("Pause ")).unwrap_or_default()
            });
            let Some(track) = local_track(&label, &artists, album, &name(&row)) else { continue };
            track
        };
        if out.iter().any(|e: &Entry| e.id == id) { continue; }
        out.push(Entry { kind: "track", id, name: title, sub: artists, play: r.play, open: None, section: String::new() });
    }
    out
}

fn merge(shelf: &mut Shelf, rows: Vec<Entry>) -> usize {
    let before = shelf.items.len();
    for row in rows {
        if let Some(e) = shelf.items.iter_mut().find(|e| e.id == row.id) {
            // A fresh read has live buttons; older ones go stale once Spotify scrolls.
            e.play = row.play.or(e.play.take());
        } else {
            shelf.items.push(row);
        }
    }
    shelf.items.len() - before
}

fn open_liked(s: &Spotify, guard: &Focus) -> Result<Shelf, &'static str> {
    let already = liked_grid(s, "Liked Songs");
    let clicked_button = already.is_none() && liked_button(s);
    let row = if already.is_some() || clicked_button { None } else {
        library(s).1.into_iter().find(|r| r.kind == "collection")
    };
    let title = row.as_ref().map(|r| r.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Liked Songs".into());
    let mut grid = already.or_else(|| liked_grid(s, &title));
    if grid.is_none() {
        let clicked = clicked_button || match &row {
            Some(r) => invoke_up(s, &r.el),
            None => {
                // Older layouts link to it from the sidebar instead.
                let root = s.root().ok_or("Spotify isn't ready yet.")?;
                find_typed(s, &root, UIA_HyperlinkControlTypeId).into_iter()
                    .find(|l| value(l).trim_end_matches('/').ends_with("/collection/tracks"))
                    .is_some_and(|l| invoke(&l))
            }
        };
        if !clicked && !crate::native::open_spotify("liked") {
            return Err("Open Liked Songs in Spotify Desktop, then try again.");
        }
        let end = Instant::now() + Duration::from_secs(4);
        while grid.is_none() && Instant::now() < end {
            guard.restore();
            std::thread::sleep(Duration::from_millis(80));
            grid = liked_grid(s, &title);
        }
    }
    let grid = grid.ok_or("Spotify didn't open Liked Songs in time.")?;
    // Start from the top, whatever Spotify was scrolled to.
    if page(s, &grid, 0, None) { std::thread::sleep(Duration::from_millis(250)); }
    let mut shelf = Shelf::new(View::Liked, &title);
    shelf.anchor = Some(grid.clone());
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        guard.restore();
        if let Some(fresh) = liked_grid(s, &shelf.grid) { shelf.anchor = Some(fresh); }
        let rows = liked_rows(s, shelf.anchor.as_ref().unwrap_or(&grid));
        if !rows.is_empty() || Instant::now() >= end { merge(&mut shelf, rows); break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(shelf)
}

// ---------- Browse ----------

// Cards and links on Spotify's current page, in order, with their Play buttons matched by name.
fn page_links(s: &Spotify, kinds: &[&str]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let Some(scope) = main_view(s) else { return out };
    let plays: Vec<(String, El)> = find_typed(s, &scope, UIA_ButtonControlTypeId).into_iter()
        .filter_map(|b| { let n = name(&b); n.starts_with("Play ").then(|| (n, b)) }).collect();
    for l in find_typed(s, &scope, UIA_HyperlinkControlTypeId) {
        let Some((k, id)) = link(&value(&l)) else { continue };
        let n = name(&l).trim().to_owned();
        if !kinds.contains(&k) || n.is_empty() || out.iter().any(|e| e.kind == k && e.id == id) { continue; }
        let play = plays.iter().find(|(label, _)| *label == format!("Play {n}")).map(|p| p.1.clone());
        let sub = match k { "playlist" => "Playlist", "album" => "Album", "show" => "Podcast",
            "episode" => "Episode", "audiobook" => "Audiobook", "artist" => "Artist", _ => "" };
        out.push(Entry { kind: k, id, name: n, sub: sub.into(), play, open: Some(l), section: String::new() });
        if out.len() >= 80 { break; }
    }
    out
}

fn open_browse(s: &Spotify, guard: &Focus) -> Result<Shelf, &'static str> {
    let mut items = page_links(s, &["genre"]);
    if items.is_empty() {
        let root = s.root().ok_or("Spotify isn't ready yet.")?;
        // The Browse button sits next to Spotify's search box; older layouts link to /search.
        let browse = find_typed(s, &root, UIA_ButtonControlTypeId).into_iter().find(|b| name(b).trim() == "Browse")
            .or_else(|| find_typed(s, &root, UIA_HyperlinkControlTypeId).into_iter()
                .find(|l| value(l).trim_end_matches('/').ends_with("/search")));
        if !browse.is_some_and(|b| invoke(&b)) { return Err("Couldn't find Spotify's Browse page."); }
        let end = Instant::now() + Duration::from_secs(4);
        while items.is_empty() && Instant::now() < end {
            guard.restore();
            std::thread::sleep(Duration::from_millis(100));
            items = page_links(s, &["genre"]);
        }
    }
    if items.is_empty() { return Err("Spotify didn't show Browse in time."); }
    for e in &mut items { e.sub.clear(); }
    Ok(Shelf { items, done: true, ..Shelf::new(View::Browse, "Browse") })
}

const CARDS: &[&str] = &["playlist", "album", "show", "audiobook", "episode", "artist"];

fn open_genre(s: &Spotify, guard: &Focus, last: Option<&Shelf>, id: &str) -> Result<Shelf, &'static str> {
    let known = last.filter(|l| l.view == View::Browse).and_then(|l| l.items.iter().find(|e| e.id == id));
    let title = known.map(|e| e.name.clone()).unwrap_or_else(|| "Browse".into());
    // Use a fresh link: Spotify may have re-rendered the page since Browse was read.
    let link = page_links(s, &["genre"]).into_iter().find(|e| e.id == id).and_then(|e| e.open)
        .ok_or("Open Browse again, Spotify moved on from that page.")?;
    let before = main_name(s);
    if !invoke(&link) { return Err("Spotify didn't open that category."); }
    let end = Instant::now() + Duration::from_secs(4);
    let mut items = Vec::new();
    while Instant::now() < end {
        guard.restore();
        std::thread::sleep(Duration::from_millis(120));
        let moved = main_name(s) != before || !page_links(s, &["genre"]).iter().any(|e| e.id == id);
        if !moved { continue; }
        items = page_links(s, CARDS);
        if !items.is_empty() { break; }
    }
    if items.is_empty() { return Err("Spotify didn't show that category in time."); }
    Ok(Shelf { items, done: true, ..Shelf::new(View::Genre, &title) })
}

// ---------- jobs ----------

fn json(shelf: &Shelf, from: usize) -> serde_json::Value {
    serde_json::json!({
        "view": shelf.view.name(),
        "title": shelf.title,
        "kind": shelf.list.as_ref().map(|l| l.0),
        "parent": shelf.parent.as_ref().map(|p| p.view.name()),
        "from": from,
        "done": shelf.done,
        "items": shelf.items.iter().enumerate().skip(from).map(|(i, e)| serde_json::json!({
            "i": i, "kind": e.kind, "id": e.id, "name": e.name, "sub": e.sub, "section": e.section,
        })).collect::<Vec<_>>(),
    })
}

pub fn failure(view: &str, text: &str) -> serde_json::Value {
    serde_json::json!({ "view": view, "error": text })
}

fn usable(s: &Spotify) -> Result<(), &'static str> {
    if unsafe { IsIconic(s.hwnd.0) } != 0 {
        return Err("Spotify is minimized. Restore its window and try again.");
    }
    Ok(())
}

/// Open a view, or load more rows of the open one. Returns the rows the page hasn't seen.
pub fn run(s: &Spotify, want: Want, shelf: &mut Option<Shelf>, found: Option<Found>, proxy: &Proxy) -> serde_json::Value {
    let label = match &want {
        Want::Open(v) => v.name(),
        Want::Genre(_) => "genre",
        // The page replies with the view it opened; an error goes to whichever is waiting.
        Want::Item(..) | Want::Found(..) => "open",
        Want::Back => shelf.as_ref().and_then(|t| t.parent.as_ref()).map(|p| p.view.name()).unwrap_or("back"),
        Want::More => shelf.as_ref().map(|x| x.view.name()).unwrap_or("more"),
    };
    if let Err(text) = usable(s) { return failure(label, text); }
    let guard = Focus::new(s.pid, proxy);
    let out = match want {
        Want::Open(View::Lists) => {
            let mut fresh = Shelf::new(View::Lists, "Playlists");
            // Start the sidebar from the top so the list in Waves starts there too.
            let (grid, _) = library(s);
            if let Some(g) = &grid { if page(s, g, 0, None) { std::thread::sleep(Duration::from_millis(200)); } }
            read_lists(s, &mut fresh);
            if fresh.items.is_empty() && fresh.anchor.is_some() {
                // Spotify virtualizes the sidebar. Look beyond a first screen of non-playlists.
                let _ = more(s, &guard, &mut fresh);
            }
            if fresh.items.is_empty() {
                failure(label, "Waves couldn't read any playlists. In Spotify, expand Your Library and select Playlists, then retry.")
            } else {
                let v = json(&fresh, 0);
                *shelf = Some(fresh);
                v
            }
        }
        Want::Open(View::Liked) => match open_liked(s, &guard) {
            Ok(fresh) if fresh.items.is_empty() => failure(label, "Liked Songs opened, but Waves couldn't read any tracks. Reload the list."),
            Ok(fresh) => { let v = json(&fresh, 0); *shelf = Some(fresh); v }
            Err(text) => failure(label, text),
        },
        Want::Open(_) => match open_browse(s, &guard) {
            Ok(fresh) => { let v = json(&fresh, 0); *shelf = Some(fresh); v }
            Err(text) => failure(label, text),
        },
        Want::Genre(id) => match open_genre(s, &guard, shelf.as_ref(), &id) {
            Ok(fresh) => { let v = json(&fresh, 0); *shelf = Some(fresh); v }
            Err(text) => failure(label, text),
        },
        Want::Item(i, id) => match shelf.take() {
            None => failure(label, "Open Playlists or Browse again."),
            Some(parent) => match open_item(s, &guard, &parent, i, &id) {
                Ok(mut fresh) => {
                    fresh.parent = Some(Box::new(parent));
                    let v = json(&fresh, 0);
                    *shelf = Some(fresh);
                    v
                }
                Err(text) => { *shelf = Some(parent); failure(label, text) }
            },
        },
        Want::Found(..) => match found {
            None => failure(label, "Search again, Spotify moved on from those results."),
            Some(f) if !opens(f.kind) => failure(label, "Only playlists, albums and artists open here."),
            Some(f) => match open_any(s, &guard, f.kind, &f.id, &f.name, f.open) {
                Ok(fresh) => { let v = json(&fresh, 0); *shelf = Some(fresh); v }
                Err(text) => failure(label, text),
            },
        },
        Want::Back => back(s, &guard, shelf),
        Want::More => match shelf.as_mut() {
            None => failure(label, "Pick Liked Songs or Playlists again."),
            Some(open) if open.done => json(open, open.items.len()),
            Some(open) => more(s, &guard, open),
        },
    };
    guard.settle(Duration::from_millis(250));
    out
}

fn more(s: &Spotify, guard: &Focus, open: &mut Shelf) -> serde_json::Value {
    let from = open.items.len();
    let anchor = match open.view {
        View::Liked | View::Tracks => liked_grid(s, &open.grid).or(open.anchor.clone()),
        _ => library(s).0.or(open.anchor.clone()),
    };
    let Some(anchor) = anchor else {
        return failure(open.view.name(), "Spotify moved on from this list. Open it again.");
    };
    open.anchor = Some(anchor.clone());
    // Two tries: Spotify renders new rows a moment after it scrolls.
    let mut added = 0;
    for _ in 0..2 {
        let edge = match open.view { View::Liked | View::Tracks => open.items.last().and_then(|e| e.play.clone()), _ => open.items.last().and_then(|e| e.open.clone()) };
        if !page(s, &anchor, 1, edge.as_ref()) { break; }
        let end = Instant::now() + Duration::from_millis(700);
        while added == 0 && Instant::now() < end {
            guard.restore();
            std::thread::sleep(Duration::from_millis(120));
            added = match open.view {
                View::Liked | View::Tracks => { let rows = liked_rows(s, &anchor); merge(open, rows) }
                _ => read_lists(s, open),
            };
        }
        if added > 0 { break; }
    }
    if added == 0 { open.done = true; }
    json(open, from)
}

/// Play an item from the open view. Returns false (and a Spotify URI to open instead) when
/// Spotify's own Play button can't be reached.
pub fn pick(s: Option<&Spotify>, shelf: Option<&mut Shelf>, i: usize, id: &str, proxy: &Proxy) -> (bool, Option<String>) {
    let Some(open) = shelf else { return (false, None) };
    if id == "*" { return play_all(s, open, proxy); }
    let Some(entry) = open.items.get(i).filter(|e| e.id == id) else { return (false, None) };
    let uri = (matches!(entry.kind, "track" | "artist" | "album" | "playlist") && safe_id(&entry.id, false)).then(|| format!("{}:{}", entry.kind, entry.id));
    let Some(s) = s else { return (false, uri) };
    if usable(s).is_err() { return (false, uri); }
    let guard = Focus::new(s.pid, proxy);
    let ok = match open.view {
        View::Liked | View::Tracks => play_liked(s, &guard, open, i),
        View::Lists => play_list(s, &guard, open, i),
        // The artist page re-renders as Spotify plays; use the row's live button.
        View::Artist => {
            let e = &open.items[i];
            page_entries(s).into_iter().find(|f| f.kind == e.kind && f.id == e.id && f.section == e.section)
                .and_then(|f| f.play).or(e.play.clone()).is_some_and(|b| invoke(&b))
        }
        _ => open.items[i].play.as_ref().is_some_and(invoke),
    };
    guard.settle(Duration::from_millis(400));
    (ok, uri)
}

// Play inside Liked Songs, so the songs after it keep playing from there.
fn play_liked(s: &Spotify, guard: &Focus, open: &mut Shelf, i: usize) -> bool {
    let id = open.items[i].id.clone();
    let Some(grid) = liked_grid(s, &open.grid) else { return false };
    // Spotify drops rows that are scrolled far away. Page toward the song until it's back.
    for _ in 0..40 {
        guard.restore();
        let rows = liked_rows(s, &grid);
        if let Some(row) = rows.iter().find(|r| r.id == id) {
            return row.play.as_ref().is_some_and(invoke);
        }
        let shown: Vec<usize> = rows.iter().filter_map(|r| open.items.iter().position(|e| e.id == r.id)).collect();
        let step = match (shown.iter().min(), shown.iter().max()) {
            (Some(&lo), _) if i < lo => -1,
            (_, Some(&hi)) if i > hi => 1,
            (None, _) => 0,
            _ => return false,
        };
        if !page(s, &grid, step, None) { return false; }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

// Find a playlist's current row in the Your Library sidebar, paging the sidebar toward it.
// Spotify recycles sidebar controls as it scrolls, so the title and owner are checked again.
fn lib_row(s: &Spotify, guard: &Focus, open: &Shelf, i: usize) -> Option<LibRow> {
    let target = &open.items[i];
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        guard.restore();
        let (grid, mut rows) = library(s);
        let hashed = target.id.starts_with("list-");
        if let Some(at) = rows.iter().position(|r| r.id == target.id &&
            (!hashed || r.title == target.name && owner(&r.sub) == target.sub)) {
            return Some(rows.swap_remove(at));
        }
        let grid = grid?;
        let shown: Vec<_> = rows.iter().filter_map(|r| open.items.iter().position(|e| e.id == r.id)).collect();
        let step = match (shown.iter().min(), shown.iter().max()) {
            (Some(&lo), _) if i < lo => -1,
            (_, Some(&hi)) if i > hi => 1,
            (None, _) => 0,
            _ => return None,
        };
        if !page(s, &grid, step, None) { return None; }
        std::thread::sleep(Duration::from_millis(150));
    }
    None
}

fn play_list(s: &Spotify, guard: &Focus, open: &mut Shelf, i: usize) -> bool {
    let title = open.items[i].name.clone();
    let wanted = format!("Play {title}");
    let found = lib_row(s, guard, open, i);
    if open.items[i].id.starts_with("list-") {
        return found.and_then(|r| r.play).is_some_and(|b| invoke(&b));
    }
    let Some(row_el) = found.map(|r| r.el).or(open.items[i].open.clone()) else { return false };
    // A Play button on the library row itself plays without changing Spotify's page.
    if let Some(row) = row_of(s, &row_el).and_then(|r| s.snapshot(&r)) {
        let mut all = Vec::new();
        walk(&row, &mut all);
        if let Some(b) = all.iter().find(|e| kind(e) == UIA_ButtonControlTypeId && name(e) == wanted) {
            if invoke(b) { return true; }
        }
    }
    // Otherwise open the playlist in Spotify and press its big Play button.
    if !invoke_up(s, &row_el) { return false; }
    let Some(button) = s.wait_for(guard, UIA_NamePropertyId, &wanted, Some(UIA_ButtonControlTypeId), Duration::from_secs(3)) else { return false };
    invoke(&button)
}

// "Play <playlist>" at the top of an opened list: Spotify's own big Play button on that page.
fn play_all(s: Option<&Spotify>, open: &mut Shelf, proxy: &Proxy) -> (bool, Option<String>) {
    if !matches!(open.view, View::Tracks | View::Artist) { return (false, None) }
    let uri = open.list.as_ref().filter(|(_, id)| safe_id(id, false)).map(|(k, id)| format!("{k}:{id}"));
    let Some(s) = s else { return (false, uri) };
    if usable(s).is_err() { return (false, uri); }
    let guard = Focus::new(s.pid, proxy);
    let ok = press_play(s, &open.title, open.view == View::Artist);
    guard.settle(Duration::from_millis(400));
    (ok, uri)
}

// The big Play button of the page Spotify shows. An artist's is labelled just "Play".
fn press_play(s: &Spotify, title: &str, bare: bool) -> bool {
    let wanted = format!("Play {}", title.trim());
    main_view(s).is_some_and(|scope| {
        let buttons = find_typed(s, &scope, UIA_ButtonControlTypeId);
        buttons.iter().find(|b| name(b).trim() == wanted)
            .or_else(|| bare.then(|| buttons.iter().find(|b| name(b).trim() == "Play")).flatten())
            .is_some_and(invoke)
    })
}

// ---------- a playlist or album's songs ----------

fn grid_names(s: &Spotify) -> Vec<String> {
    main_view(s).map(|scope| find_typed(s, &scope, UIA_DataGridControlTypeId).iter().map(name).collect()).unwrap_or_default()
}

// The song grid of the page Spotify just opened: named like the list, or else the one grid
// that wasn't on the page before the click.
fn opened_grid(s: &Spotify, title: &str, before: &[String]) -> Option<El> {
    let scope = main_view(s)?;
    let grids = find_typed(s, &scope, UIA_DataGridControlTypeId);
    if let Some(g) = grids.iter().find(|g| name(g).trim().eq_ignore_ascii_case(title.trim())) { return Some(g.clone()); }
    grids.into_iter().find(|g| {
        let n = name(g);
        n.trim() != "Your Library" && n.trim() != "Search results" && !before.contains(&n)
    })
}

// A card or link for this item on Spotify's current page.
fn find_link(s: &Spotify, kind: &str, id: &str) -> Option<El> {
    let scope = main_view(s)?;
    find_typed(s, &scope, UIA_HyperlinkControlTypeId).into_iter()
        .find(|l| link(&value(l)).is_some_and(|(k, i)| k == kind && i == id))
}

fn opens(kind: &str) -> bool { matches!(kind, "playlist" | "album" | "artist") }

// What Spotify's artist page shows, in its sections: Popular songs, Discography, Featuring,
// Fans also like, Appears on... read with the same section reader as search results.
fn page_entries(s: &Spotify) -> Vec<Entry> {
    let Some(snap) = main_view(s).and_then(|m| s.snapshot(&m)) else { return Vec::new() };
    crate::search::parse(&snap).0.into_iter()
        .filter_map(|it| {
            let kind = *KINDS.iter().find(|k| **k == it.kind.name())?;
            Some(Entry { kind, id: it.id, name: it.name, sub: it.sub, play: it.play, open: it.open, section: it.section })
        }).collect()
}

fn open_artist(s: &Spotify, guard: &Focus, id: &str, title: &str, el: Option<El>) -> Result<Shelf, &'static str> {
    let before: Vec<(String, String)> = page_entries(s).into_iter().map(|e| (e.kind.to_owned(), e.id)).collect();
    let clicked = el.is_some_and(|e| invoke_up(s, &e)) || find_link(s, "artist", id).is_some_and(|l| invoke(&l));
    if !clicked { return Err("Spotify moved on from that page. Search again."); }
    // The page is ready once its songs are on screen and it isn't the page we left.
    let end = Instant::now() + Duration::from_secs(5);
    let mut items = Vec::new();
    let mut last = 0;
    while Instant::now() < end {
        guard.restore();
        std::thread::sleep(Duration::from_millis(150));
        let now = page_entries(s);
        let changed = now.iter().map(|e| (e.kind.to_owned(), e.id.clone())).collect::<Vec<_>>() != before;
        let songs = now.iter().any(|e| e.kind == "track");
        // Two reads in a row with the same count: Spotify finished drawing the sections.
        if changed && songs && now.len() == last { items = now; break; }
        last = if changed { now.len() } else { 0 };
        if changed && songs { items = now; }
    }
    if items.is_empty() { return Err("Spotify didn't open that artist in time."); }
    // Picking an artist plays them too, like Spotify's Play on their page.
    let _ = press_play(s, title, true);
    let mut shelf = Shelf::new(View::Artist, title);
    shelf.items = items;
    shelf.done = true;
    shelf.list = Some(("artist", id.to_owned()));
    Ok(shelf)
}

// A playlist, album or artist: its song list, or the artist's page.
fn open_any(s: &Spotify, guard: &Focus, kind: &'static str, id: &str, title: &str, el: Option<El>) -> Result<Shelf, &'static str> {
    if kind == "artist" { open_artist(s, guard, id, title, el) } else { open_tracks(s, guard, kind, id, title, el) }
}

fn open_tracks(s: &Spotify, guard: &Focus, kind: &'static str, id: &str, title: &str, el: Option<El>) -> Result<Shelf, &'static str> {
    let before = grid_names(s);
    let clicked = el.is_some_and(|e| invoke_up(s, &e))
        || find_link(s, kind, id).is_some_and(|l| invoke(&l));
    if !clicked { return Err("Spotify moved on from that page. Open the list again."); }
    let end = Instant::now() + Duration::from_secs(5);
    let mut grid = None;
    while grid.is_none() && Instant::now() < end {
        guard.restore();
        std::thread::sleep(Duration::from_millis(100));
        grid = opened_grid(s, title, &before);
    }
    let grid = grid.ok_or("Spotify didn't open that list in time.")?;
    if page(s, &grid, 0, None) { std::thread::sleep(Duration::from_millis(200)); }
    let mut shelf = Shelf::new(View::Tracks, title);
    shelf.grid = name(&grid).trim().to_owned();
    shelf.anchor = Some(grid.clone());
    shelf.list = Some((kind, id.to_owned()));
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        guard.restore();
        if let Some(fresh) = liked_grid(s, &shelf.grid) { shelf.anchor = Some(fresh); }
        let rows = liked_rows(s, shelf.anchor.as_ref().unwrap_or(&grid));
        if !rows.is_empty() || Instant::now() >= end { merge(&mut shelf, rows); break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    if shelf.items.is_empty() { return Err("That list opened, but Waves couldn't read any songs."); }
    Ok(shelf)
}

// Open item i of Playlists or a Browse category.
fn open_item(s: &Spotify, guard: &Focus, open: &Shelf, i: usize, id: &str) -> Result<Shelf, &'static str> {
    let entry = open.items.get(i).filter(|e| e.id == id).ok_or("Open the list again.")?;
    if !opens(entry.kind) { return Err("Only playlists, albums and artists open here."); }
    let el = match open.view {
        View::Lists => lib_row(s, guard, open, i).map(|r| r.el).or(entry.open.clone()),
        // Spotify re-renders cards: a fresh link beats the one read earlier.
        _ => find_link(s, entry.kind, &entry.id).or(entry.open.clone()),
    };
    open_any(s, guard, entry.kind, &entry.id, &entry.name, el)
}

// Spotify's own Back button, so its page matches the list Waves goes back to.
fn go_back(s: &Spotify) -> bool {
    let Some(root) = s.root() else { return false };
    find_typed(s, &root, UIA_ButtonControlTypeId).iter().find(|b| name(b).trim() == "Go back").is_some_and(invoke)
}

fn back(s: &Spotify, guard: &Focus, shelf: &mut Option<Shelf>) -> serde_json::Value {
    let Some(mut parent) = shelf.as_mut().and_then(|t| t.parent.take()).map(|b| *b) else {
        return failure("back", "Nothing to go back to.");
    };
    let pressed = go_back(s);
    if pressed && matches!(parent.view, View::Genre | View::Artist) {
        // The page's cards render again; pick up their live Play buttons and links.
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            guard.restore();
            std::thread::sleep(Duration::from_millis(120));
            let fresh = if parent.view == View::Artist { page_entries(s) } else { page_links(s, CARDS) };
            if fresh.is_empty() { continue; }
            for e in &mut parent.items {
                if let Some(f) = fresh.iter().find(|f| f.kind == e.kind && f.id == e.id) {
                    e.play = f.play.clone();
                    e.open = f.open.clone();
                }
            }
            break;
        }
    }
    let v = json(&parent, 0);
    *shelf = Some(parent);
    v
}

#[test]
fn shelf_wants() {
    assert_eq!(want("liked"), Some(Want::Open(View::Liked)));
    assert_eq!(want("more"), Some(Want::More));
    assert_eq!(want("genre:0JQ5DAqbMKFSi39LMRT0Cy"), Some(Want::Genre("0JQ5DAqbMKFSi39LMRT0Cy".into())));
    assert_eq!(want("genre:../x"), None);
    assert_eq!(want("genre:"), None);
    assert_eq!(want("nope"), None);
    assert_eq!(want("open:3:37i9dQZF1DX"), Some(Want::Item(3, "37i9dQZF1DX".into())));
    assert_eq!(want("open:0:list-00ff"), Some(Want::Item(0, "list-00ff".into())));
    assert_eq!(want("found:2:abc"), Some(Want::Found(2, "abc".into())));
    assert_eq!(want("back"), Some(Want::Back));
    assert_eq!(want("open:x:abc"), None);
    assert_eq!(want("open:1:a/b"), None);
    assert!(opens("playlist") && opens("album") && opens("artist") && !opens("track"));
}

#[test]
fn shelf_links_and_uris() {
    assert_eq!(link("https://xpui.app.spotify.com/genre/0JQ5DAqbMKFSi39LMRT0Cy"), Some(("genre", "0JQ5DAqbMKFSi39LMRT0Cy".into())));
    assert_eq!(link("https://xpui.app.spotify.com/show/5CfCWKI5pZ28U0uOzXkDHe?si=x"), Some(("show", "5CfCWKI5pZ28U0uOzXkDHe".into())));
    assert_eq!(link("https://xpui.app.spotify.com/playlist/a-b"), None);
    assert_eq!(link("https://xpui.app.spotify.com/user/abc"), None);
    assert_eq!(uri("spotify:playlist:37i9dQZF1DX"), Some(("playlist", "37i9dQZF1DX".into())));
    assert_eq!(uri("spotify:collection:tracks"), Some(("collection", "tracks".into())));
    assert_eq!(uri("spotify:user:jose:collection"), Some(("collection", "tracks".into())));
    assert_eq!(uri("spotify:user:jose:folder:abc"), None);
    assert_eq!(owner("Playlist • Jose"), "Jose");
    assert_eq!(owner("Jose"), "Jose");
}

#[test]
fn liked_navigation_avoids_play_and_like_buttons() {
    assert!(liked_navigation("Liked Songs Pinned Playlist • Listener"));
    assert!(liked_navigation("Liked Songs Playlist • Listener"));
    assert!(!liked_navigation("Play Liked Songs"));
    assert!(!liked_navigation("Add to Liked Songs"));
    assert!(!liked_navigation("Liked Songs Mix Playlist • Listener"));
    assert_eq!(uri("spotify:collection:albums"), None);
}

#[test]
fn liked_track_without_href() {
    let parse = |label: &str, row: &str| local_track(label, "A, B", "album", row);
    let (id, title) = parse("Play Stand by Me by A, B", "12 Play Stand by Me").unwrap();
    assert_eq!(title, "Stand by Me");
    assert!(!safe_id(&id, false));
    assert_eq!(parse("Pause Stand by Me by A, B", "12 Pause").unwrap().0, id);
    assert_ne!(parse("Play Stand by Me by A, B", "13 Play").unwrap().0, id);
    assert_ne!(parse("Play Another by A, B", "12 Play").unwrap().0, id);
    assert!(parse("Add to playlist", "12").is_none());
    assert!(parse("Play", "").is_none());
}

#[test]
fn playlist_rows_without_ids() {
    let (key, author) = playlist_label("Night Drive", "Night Drive Playlist • Listener").unwrap();
    assert_eq!(author, "Listener");
    assert!(!safe_id(&key, false));
    assert_eq!(playlist_label("Night Drive ", "Night Drive  Pinned Playlist • Listener").unwrap().0, key);
    assert_ne!(playlist_label("Night Drive", "Night Drive Playlist • DJ").unwrap().0, key);
    assert_eq!(playlist_label("My Playlist • Vol 2", "My Playlist • Vol 2 Playlist • Team").unwrap().1, "Team");
    assert!(playlist_label("Liked Songs", "Liked Songs Pinned Playlist • Listener").is_none());
    assert!(playlist_label("Record", "Record Album • Artist").is_none());
    assert!(playlist_label("Artist", "Artist Artist").is_none());
    assert!(playlist_label("Mix", "Mix Two Playlist • Team").is_none());
    assert!(playlist_label("", "Playlist • Team").is_none());
    assert!(playlist_play("Night Drive", "Play Night Drive "));
    assert!(!playlist_play("Night Drive", "Pause Night Drive"));
    assert!(!playlist_play("Night Drive", "Play Night Drive 2"));
}
