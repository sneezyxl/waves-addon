// Read Spotify Desktop's own lyrics page so Waves can show the same lines in its own
// lyrics design. A background thread reads the lines and which one Spotify highlights
// through UI Automation. Spotify exposes no timestamps, so the main thread records the
// playback position each time the highlight moves and sends ordinary lyrics_updated
// events. Lines Spotify has not reached yet sit at the end of the song until it does.
// Reading needs Spotify open and not minimized; covered or off-screen is fine. Without
// it, Waves shows its LRCLIB lyrics instead.
use crate::search::{Focus, Proxy, Spotify};
use serde_json::{json, Value};
use std::{
    sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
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
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

#[derive(Clone, PartialEq, Debug)]
pub struct Page { pub lines: Vec<String>, pub current: Option<usize> }

pub enum State { Lines(Page), Off(&'static str) }

pub const MINIMIZED: &str = "Spotify is minimized. Showing LRCLIB lyrics.";

// The person closed lyrics in Spotify. Spotify is the main source, so Waves closes its
// lyrics pane too instead of falling back to LRCLIB.
pub const CLOSED: &str = "Lyrics were closed in Spotify.";

// ---------- Main thread: turn highlight changes into line start times ----------

#[derive(Default)]
pub struct Timing {
    track: String, lines: Vec<String>, times: Vec<Option<u64>>, current: Option<usize>,
    // When Spotify's lines last changed, and when Waves first saw a new song with old lines.
    lines_at: Option<Instant>, switch_at: Option<Instant>,
    missing_since: Option<Instant>, fallback: bool,
    // LRCLIB's timed lines for this track, and their times matched to Spotify's lines.
    // Each reference row keeps its word timing (parts, endMs) when LRCLIB has it.
    reference: Option<(String, Vec<(u64, String)>, Vec<Value>)>, matched: Option<Vec<Option<usize>>>,
    sent: Vec<Value>,
}

// Spotify's page and Windows' media info change songs within a few seconds of each other.
const SWITCH: Duration = Duration::from_secs(3);

pub enum SyncUpdate { Keep, Show(Vec<Value>), Fallback }

impl Timing {
    // Forget what the page showed, but keep LRCLIB's lines: they are fetched once per
    // song, and Spotify's lyrics page can blink out and back mid-song. update() drops
    // them as soon as a different track shows up.
    pub fn reset(&mut self) {
        let reference = self.reference.take();
        *self = Timing { reference, ..Timing::default() };
    }

    // LRCLIB's timed lines for a track. When they match Spotify's lines, their times
    // replace the ones Waves sees, so lines start and end on time instead of after
    // Spotify's highlight, and the next line's start is known before it is reached.
    pub fn set_reference(&mut self, track: &str, rows: &[Value], duration: u64) -> Option<Vec<Value>> {
        let (rows, extra) = rows.iter().filter_map(|r| Some(((r["startMs"].as_u64()?, r["text"].as_str()?.to_owned()), r.clone()))).unzip();
        self.reference = Some((track.to_owned(), rows, extra));
        if self.track != track { return None; }
        self.rematch();
        self.emit(duration)
    }

    fn rematch(&mut self) {
        self.matched = match &self.reference {
            Some((t, rows, _)) if *t == self.track => align_index(&self.lines, rows),
            _ => None,
        };
    }

    fn emit(&mut self, duration: u64) -> Option<Vec<Value>> {
        let rows = self.rows(duration);
        (rows != self.sent).then(|| { self.sent = rows.clone(); rows })
    }

    // How far Spotify's highlight runs from LRCLIB's times, from lines seen on both.
    // A different recording or edit can shift every line, so follow Spotify when the
    // two disagree by more than a moment.
    fn offset(&self, matched: &[Option<u64>]) -> i64 {
        let mut d: Vec<i64> = self.times.iter().zip(matched)
            .filter_map(|(seen, lrc)| Some(*seen.as_ref()? as i64 - *lrc.as_ref()? as i64)).collect();
        if d.len() < 2 { return 0; }
        d.sort_unstable();
        let m = d[d.len() / 2];
        if m.abs() >= 1500 { m } else { 0 }
    }

    pub fn synced(&self, track: &str) -> bool {
        self.track == track && self.current.is_some() && !self.fallback
    }

    // A stationary highlight may be a long verse. Only a missing highlight
    // triggers fallback, and only after the page has had time to settle.
    pub fn observe(&mut self, track: &str, page: Page, position: u64, duration: u64, now: Instant) -> SyncUpdate {
        let highlighted = page.current.is_some_and(|i| i < page.lines.len());
        let rows = self.update(track, page, position, duration, now);
        if self.track != track { return SyncUpdate::Keep; }
        if highlighted {
            self.missing_since = None;
            let recovered = std::mem::take(&mut self.fallback);
            return match rows {
                Some(lines) => SyncUpdate::Show(lines),
                None if recovered => SyncUpdate::Show(self.rows(duration)),
                None => SyncUpdate::Keep,
            };
        }
        let since = *self.missing_since.get_or_insert(now);
        if !self.fallback && now.duration_since(since) >= GAP {
            self.fallback = true;
            return SyncUpdate::Fallback;
        }
        SyncUpdate::Keep
    }

    // Returns the lines to send when anything the page shows changed.
    pub fn update(&mut self, track: &str, page: Page, position: u64, duration: u64, now: Instant) -> Option<Vec<Value>> {
        let mut changed = false;
        if self.track != track && self.lines == page.lines && !self.lines.is_empty() {
            // Same lines after a song change. If they changed just before it, Spotify was
            // first and they are the new song's. Otherwise they are the old song's: wait
            // for Spotify to catch up, but not forever (a song can repeat).
            let fresh = self.lines_at.is_some_and(|t| now.duration_since(t) < SWITCH);
            let since = *self.switch_at.get_or_insert(now);
            if !fresh && now.duration_since(since) < SWITCH { return None; }
        }
        if self.track != track || self.lines != page.lines {
            let lines_at = if self.lines != page.lines { Some(now) } else { self.lines_at };
            let reference = self.reference.take().filter(|(t, _, _)| t == track);
            // Spotify sometimes re-renders the same song's lines (one added or
            // dropped). Keep the times already seen for lines that are still there,
            // so upcoming lines don't fall back to the song's end.
            let same = self.track == track;
            let times = if same { carry(&self.lines, &self.times, &page.lines) } else { vec![None; page.lines.len()] };
            // The highlighted line too, so seeing it again doesn't count as a new start.
            let current = self.current.filter(|_| same).and_then(|i| {
                let mut marks = vec![None; self.lines.len()];
                marks[i] = Some(0);
                carry(&self.lines, &marks, &page.lines).iter().position(Option::is_some)
            });
            *self = Timing { track: track.to_owned(), times, lines: page.lines,
                lines_at, reference, current, ..Self::default() };
            self.rematch();
            changed = true;
        }
        if let Some(i) = page.current.filter(|i| *i < self.lines.len()) {
            if self.current != Some(i) {
                self.current = Some(i);
                // Keep times consistent with this one, which matters after a seek.
                for (j, t) in self.times.iter_mut().enumerate() {
                    if t.is_some_and(|t| if j < i { t > position } else { t < position }) { *t = None; }
                }
                self.times[i] = Some(position);
                changed = true;
            }
        }
        if changed { self.emit(duration) } else { None }
    }

    fn rows(&self, duration: u64) -> Vec<Value> {
        let end = if duration > 0 { duration } else { 24 * 3600 * 1000 };
        // LRCLIB's times when they match, otherwise the times Waves saw Spotify highlight.
        let shifted: Vec<Option<u64>>;
        let mut shift = 0;
        let empty = (vec![], vec![]);
        let (reference, extra) = self.reference.as_ref().map(|(_, r, e)| (r, e)).unwrap_or((&empty.0, &empty.1));
        let times = match &self.matched {
            Some(m) => {
                let lrc: Vec<Option<u64>> = m.iter().map(|j| j.map(|j| reference[j].0)).collect();
                shift = self.offset(&lrc);
                shifted = lrc.iter().map(|t| t.map(|t| (t as i64 + shift).max(0) as u64)).collect();
                &shifted
            }
            None => &self.times,
        };
        let moved = |ms: &Value| ms.as_u64().map(|t| json!((t as i64 + shift).max(0) as u64));
        // Each known timestamp closes one gap. Advance through the known
        // times just once, including after a seek over many unseen lines.
        let mut known = times.iter().enumerate()
            .filter_map(|(i, t)| t.map(|ms| (i + 1, ms)));
        let mut next = known.next();
        let (mut left, mut base) = (0, 0);
        let mut out = Vec::with_capacity(self.lines.len());
        for (i, text) in self.lines.iter().enumerate() {
            let index = i + 1;
            let start = match next {
                Some((right, at)) if index == right => {
                    (left, base) = (right, at);
                    next = known.next();
                    at
                }
                Some((right, at)) => base + (at - base) * (index - left) as u64 / (right - left) as u64,
                None => end,
            };
            let mut row = json!({"startMs": start.min(end), "text": text});
            // LRCLIB's word timing for this line, moved the same way as its start.
            if let Some(source) = self.matched.as_ref().and_then(|m| m[i]).map(|j| &extra[j]) {
                if let Some(e) = moved(&source["endMs"]) { row["endMs"] = e; }
                if let Some(parts) = source["parts"].as_array() {
                    row["parts"] = parts.iter().map(|p| json!({"startMs": moved(&p["startMs"]), "text": p["text"]})).collect();
                    row["partsEstimated"] = json!(false);
                }
            }
            out.push(row);
        }
        out
    }
}

// Times from the old lines for the same text in the new lines, matched in order.
fn carry(old: &[String], times: &[Option<u64>], new: &[String]) -> Vec<Option<u64>> {
    let (n, m) = (old.len(), new.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[i] == new[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut out = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] && dp[i][j] == dp[i + 1][j + 1] + 1 {
            out[j] = times.get(i).copied().flatten();
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] { i += 1 } else { j += 1 }
    }
    out
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

// Lines match when most of their words do. Spotify and LRCLIB differ in punctuation,
// spelling of ad-libs and sometimes a word or two.
fn same_line(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() { return false; }
    if a == b { return true; }
    let common = a.iter().filter(|w| b.contains(w)).count();
    common * 10 >= a.len().max(b.len()) * 7
}

// Match Spotify's lines to LRCLIB's in order (longest common subsequence). Returns
// LRCLIB's start time for each Spotify line it matched, or None when too few match to
// trust it.
#[cfg(test)]
pub fn align(lines: &[String], reference: &[(u64, String)]) -> Option<Vec<Option<u64>>> {
    align_index(lines, reference).map(|m| m.into_iter().map(|j| j.map(|j| reference[j].0)).collect())
}

// Same match, as the index of the LRCLIB row for each Spotify line.
fn align_index(lines: &[String], reference: &[(u64, String)]) -> Option<Vec<Option<usize>>> {
    let a: Vec<Vec<String>> = lines.iter().map(|l| words(l)).collect();
    let b: Vec<(usize, Vec<String>)> = reference.iter().enumerate().map(|(j, (_, l))| (j, words(l))).filter(|(_, w)| !w.is_empty()).collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 { return None; }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if same_line(&a[i], &b[j].1) { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j, mut hits) = (0, 0, 0usize);
    while i < n && j < m {
        if same_line(&a[i], &b[j].1) && dp[i][j] == dp[i + 1][j + 1] + 1 {
            out[i] = Some(b[j].0);
            hits += 1;
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] { i += 1 } else { j += 1 }
    }
    (hits >= 3 && hits * 10 >= n * 7).then_some(out)
}

// ---------- Worker thread: read Spotify's lyrics page ----------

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
// share one parent. The parent with the most such lines is the lyrics.
fn line_text(el: &IUIAutomationElement) -> Option<(String, IUIAutomationElement)> {
    if control(el) != UIA_GroupControlTypeId || !invokable(el) { return None; }
    children(el).into_iter().find_map(|c| {
        if control(&c) != UIA_TextControlTypeId { return None; }
        let name = unsafe { c.CachedName() }.ok()?.to_string();
        (!name.trim().is_empty()).then_some((name, c))
    })
}

fn lines_of(el: &IUIAutomationElement) -> Vec<(String, IUIAutomationElement)> {
    children(el).iter().filter_map(line_text).collect()
}

fn largest(el: &IUIAutomationElement, best: &mut Option<(usize, IUIAutomationElement)>) {
    let n = lines_of(el).len();
    if n >= 3 && best.as_ref().map_or(true, |(m, _)| n > *m) { *best = Some((n, el.clone())); }
    for k in children(el) { largest(&k, best); }
}

struct Reader { spotify: Spotify, request: IUIAutomationCacheRequest, content: Option<IUIAutomationElement>, text: Option<IUIAutomationTextPattern> }

impl Reader {
    fn new(spotify: Spotify) -> Option<Reader> {
        let request = unsafe {
            let r = spotify.client.CreateCacheRequest().ok()?;
            for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_IsInvokePatternAvailablePropertyId] { r.AddProperty(p).ok()?; }
            r.SetTreeScope(TreeScope_Subtree).ok()?;
            r.SetTreeFilter(&spotify.client.ControlViewCondition().ok()?).ok()?;
            r
        };
        Some(Reader { spotify, request, content: None, text: None })
    }

    // Find the lines' parent and the page's text pattern, which reports line colors.
    fn scan(&mut self) -> bool {
        self.content = None;
        let Some(root) = self.spotify.root() else { return false };
        let Ok(snap) = (unsafe { root.BuildUpdatedCache(&self.request) }) else { return false };
        let mut best = None;
        largest(&snap, &mut best);
        self.content = best.map(|b| b.1);
        if self.text.is_none() {
            let doc = self.spotify.condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_DocumentControlTypeId.0));
            self.text = doc.and_then(|d| unsafe { root.FindFirst(TreeScope_Descendants, &d).ok() })
                .and_then(|d| unsafe { d.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok() });
        }
        self.content.is_some()
    }

    // Spotify replaces line elements as the highlight moves, so read them fresh each time.
    fn read(&mut self) -> Option<Page> {
        let content = self.content.as_ref()?;
        let fresh = unsafe { content.BuildUpdatedCache(&self.request).ok()? };
        let lines = lines_of(&fresh);
        if lines.len() < 3 { self.content = None; return None; }
        let colors: Vec<Option<i32>> = lines.iter().map(|(_, el)| self.color(el)).collect();
        Some(Page { current: highlighted(&colors), lines: lines.into_iter().map(|l| l.0).collect() })
    }

    fn color(&self, el: &IUIAutomationElement) -> Option<i32> {
        let text = self.text.as_ref()?;
        unsafe {
            let range = text.RangeFromChild(el).ok()?;
            let v = range.GetAttributeValue(UIA_ForegroundColorAttributeId).ok()?;
            i32::try_from(&v).ok()
        }
    }
}

// Spotify draws the current line in its own color. Past and upcoming lines can differ
// from each other, so take the brightest color that only one line uses.
pub fn highlighted(colors: &[Option<i32>]) -> Option<usize> {
    let unique = |c: i32| colors.iter().filter(|x| **x == Some(c)).count() == 1;
    let bright = |c: i32| (c & 0xff) + (c >> 8 & 0xff) + (c >> 16 & 0xff);
    colors.iter().enumerate()
        .filter_map(|(i, c)| c.filter(|c| unique(*c)).map(|c| (i, c)))
        .max_by_key(|(_, c)| bright(*c))
        .filter(|_| colors.len() >= 3)
        .map(|(i, _)| i)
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

// Spotify's lyrics page belongs to the person. Waves opens it once when its own lyrics
// pane opens and never again until the pane is reopened, so closing lyrics in Spotify
// sticks and Waves falls back to LRCLIB. Spotify takes focus for a moment when the page
// opens, and the focus guard hands it back.
#[derive(PartialEq)]
enum LyricsPage { Open, Closed, Missing }

fn open_lyrics(spotify: &Spotify, proxy: &Proxy, may_open: &mut bool) -> LyricsPage {
    let Some(toggle) = lyrics_button(spotify) else { return LyricsPage::Missing };
    let on = unsafe { toggle.CurrentToggleState() }.map(|s| s == ToggleState_On).unwrap_or(false);
    if on { *may_open = false; return LyricsPage::Open; }
    if !*may_open { return LyricsPage::Closed; }
    *may_open = false;
    let guard = Focus::new(spotify.pid, proxy);
    let ok = unsafe { toggle.Toggle() }.is_ok();
    guard.settle(Duration::from_millis(300));
    if ok { LyricsPage::Open } else { LyricsPage::Missing }
}

const POLL: Duration = Duration::from_millis(250);
const GAP: Duration = Duration::from_millis(2000);
// Spotify may navigate away or change songs. Look for the lyrics again this often.
const RESCAN: Duration = Duration::from_secs(2);

fn step(reader: &mut Option<Reader>, client: &IUIAutomation, scanned: &mut Instant, may_open: &mut bool, proxy: &Proxy) -> State {
    if reader.as_ref().is_some_and(|r| !r.spotify.alive()) { *reader = None; }
    if reader.is_none() { *reader = Spotify::find(client).and_then(Reader::new); }
    let Some(r) = reader.as_mut() else { return State::Off("Open Spotify Desktop for its lyrics.") };
    if unsafe { IsIconic(r.spotify.hwnd.0) } != 0 { return State::Off(MINIMIZED) }
    if r.content.is_none() || scanned.elapsed() >= RESCAN {
        *scanned = Instant::now();
        match open_lyrics(&r.spotify, proxy, may_open) {
            LyricsPage::Open => {}
            LyricsPage::Closed => { r.content = None; return State::Off(CLOSED) }
            LyricsPage::Missing => { r.content = None; return State::Off("Spotify's lyrics are not available right now.") }
        }
        if !r.scan() { return State::Off("Spotify has no lyrics for this song.") }
    }
    match r.read() {
        Some(page) => State::Lines(page),
        // The lines vanish first when the person closes lyrics in Spotify. Check the
        // button right away so Waves closes its pane instead of flashing a fallback.
        None => {
            *scanned = Instant::now() - RESCAN;
            match open_lyrics(&r.spotify, proxy, &mut false) {
                LyricsPage::Closed => State::Off(CLOSED),
                _ => State::Off("Spotify has no lyrics for this song."),
            }
        }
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
    let (mut reader, mut scanned, mut may_open) = (None, Instant::now(), false);
    let mut want = false;
    let mut last: Option<Result<(), &'static str>> = None;
    let mut failing: Option<Instant> = None;
    loop {
        let wait = if want { rx.recv_timeout(POLL) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match wait {
            Ok(w) => {
                // Use only the newest request.
                want = w;
                while let Ok(w) = rx.try_recv() { want = w; }
                last = None;
                failing = None;
                if !want { continue; }
                scanned = Instant::now() - RESCAN;
                may_open = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = match step(&mut reader, &client, &mut scanned, &mut may_open, &proxy) {
            State::Lines(p) => Ok(p),
            State::Off(why) => Err(why),
        };
        // Spotify redraws its lyrics when a song changes. Ride out a short gap instead of
        // flashing the LRCLIB fallback, unless the person closed lyrics in Spotify.
        if let (Err(why), Some(Ok(_))) = (&now, &last) {
            let since = *failing.get_or_insert_with(Instant::now);
            if *why != CLOSED && since.elapsed() < GAP { continue; }
        }
        if now.is_ok() { failing = None; }
        // Lines go out on every read so the main thread notices a song change at once.
        // Remember only availability and the error reason, never a second page.
        let status = now.as_ref().map(|_| ()).map_err(|why| *why);
        if status.is_ok() || last != Some(status) {
            last = Some(status);
            let out = match now { Ok(p) => State::Lines(p), Err(why) => State::Off(why) };
            if proxy.send_event(crate::Action::SpotifyLyrics(out)).is_err() { return; }
        }
    }
}

#[test]
fn current_line_by_color() {
    let (white, grey, teal) = (Some(0xffffff), Some(0xcdcdcd), Some(0x8a8a20));
    assert_eq!(highlighted(&[grey, grey, white, grey]), Some(2));
    // Past and upcoming lines in different colors: the brightest single one wins.
    assert_eq!(highlighted(&[teal, white, grey, grey]), Some(1));
    assert_eq!(highlighted(&[grey, grey, grey]), None);
    assert_eq!(highlighted(&[white, grey]), None);
}

#[test]
fn start_times_follow_the_highlight() {
    let page = |current| Page { lines: vec!["a".into(), "b".into(), "c".into(), "d".into()], current };
    let starts = |rows: Vec<Value>| rows.iter().map(|r| r["startMs"].as_u64().unwrap()).collect::<Vec<_>>();
    let mut t = Timing::default();
    let start = Instant::now();
    let at = |s: u64| start + Duration::from_secs(s);
    // Joined mid-song on line 2: earlier lines spread before it, later ones wait at the end.
    assert_eq!(starts(t.update("t1", page(Some(2)), 9000, 60000, at(0)).unwrap()), [3000, 6000, 9000, 60000]);
    assert!(t.update("t1", page(Some(2)), 9500, 60000, at(1)).is_none());
    assert_eq!(starts(t.update("t1", page(Some(3)), 12000, 60000, at(10)).unwrap()), [3000, 6000, 9000, 12000]);
    // Seek back to line 1: later times stay valid, the seen ones are kept.
    assert_eq!(starts(t.update("t1", page(Some(1)), 5000, 60000, at(20)).unwrap()), [2500, 5000, 9000, 12000]);
    // A new song with the old lines still showing waits for Spotify's page to change.
    assert!(t.update("t2", page(None), 0, 1000, at(30)).is_none());
    let other = || Page { lines: vec!["x".into(), "y".into(), "z".into()], current: None };
    assert_eq!(starts(t.update("t2", other(), 0, 1000, at(31)).unwrap()), [1000, 1000, 1000]);
    // Spotify switched first: its new lines arrive under the old song, then the song
    // changes and the same lines are used at once.
    assert!(t.update("t3", other(), 0, 1000, at(32)).is_some());
    // A repeated song keeps its lines after a short wait.
    assert!(t.update("t4", other(), 0, 1000, at(40)).is_none());
    assert!(t.update("t4", other(), 0, 1000, at(44)).is_some());
}

#[test]
fn missing_highlight_yields_once_and_recovers_even_on_the_same_line() {
    use SyncUpdate::*;
    let mut t = Timing::default();
    let now = Instant::now();
    let mut sample = |track: &str, current, seconds| {
        let page = Page { lines: vec!["a".into(), "b".into(), "c".into()], current };
        t.observe(track, page, seconds * 1000, 180000, now + Duration::from_secs(seconds))
    };
    assert!(matches!(sample("one", None, 0), Keep));
    assert!(matches!(sample("one", None, 2), Fallback));
    assert!(matches!(sample("one", None, 3), Keep));
    assert!(matches!(sample("one", Some(0), 4), Show(_)));
    assert!(matches!(sample("one", Some(0), 60), Keep));
    assert!(matches!(sample("one", None, 61), Keep));
    assert!(matches!(sample("one", Some(0), 62), Keep));
    assert!(matches!(sample("one", None, 63), Keep));
    assert!(matches!(sample("one", None, 65), Fallback));
    assert!(matches!(sample("one", Some(0), 66), Show(_)));
    assert!(t.synced("one"));
    assert!(!t.synced("two"));
}

#[test]
fn timing_gaps_preserve_order_and_exact_anchors() {
    // Exhaust every combination of observed and missed highlights on a short page.
    for mask in 0..256 {
        let times: Vec<_> = (0..8).map(|i| {
            (mask & (1 << i) != 0).then_some((i + 1) as u64 * 101)
        }).collect();
        let timing = Timing { lines: vec!["line".into(); 8], times, ..Timing::default() };
        let rows = timing.rows(1000);
        for (i, row) in rows.iter().enumerate() {
            let expected = if mask >> i != 0 { (i + 1) * 101 } else { 1000 };
            assert_eq!(row["startMs"], expected as u64, "mask {mask} line {i}");
        }
    }
}

#[test]
fn playback_stress() {
    use SyncUpdate::*;
    let mut timing = Timing::default();
    let mut samples = Vec::new();
    let start = Instant::now();
    let lines: Vec<_> = (0..256).map(|i| format!("Test line {i}")).collect();
    for song in 0..16 {
        let id = format!("track{song}");
        let mut page = Page { lines: lines.clone(), current: None };
        page.lines[0] = id.clone();
        let now = start + Duration::from_secs(song * 600);
        for i in 0..256 {
            page.current = Some(i);
            let position = i as u64 * 2000;
            let at = now + Duration::from_millis(position);
            let snapshot = page.clone();
            let before = Instant::now();
            let Show(rows) = timing.observe(&id, snapshot, position, 512000, at) else { panic!("missed line") };
            samples.push(before.elapsed().as_micros());
            assert_eq!(rows[i]["startMs"], position);
            assert_eq!(rows[0]["text"], id);
            assert!(matches!(timing.observe(&id, page.clone(), position + 250, 512000,
                at + Duration::from_millis(250)), Keep));
        }
        page.current = None;
        assert!(matches!(timing.observe(&id, page.clone(), 1000, 512000, now + Duration::from_secs(511)), Keep));
        assert!(matches!(timing.observe(&id, page.clone(), 3000, 512000, now + Duration::from_secs(513)), Fallback));
        page.current = Some(1);
        let Show(rows) = timing.observe(&id, page, 3500, 512000, now + Duration::from_secs(514)) else {
            panic!("failed recovery")
        };
        assert_eq!(rows[1]["startMs"], 3500);
        assert!(rows.windows(2).all(|pair| pair[0]["startMs"].as_u64() <= pair[1]["startMs"].as_u64()));
    }
    samples.sort_unstable();
    println!("WAVES PERF 256-line updates n={} p50={}us p95={}us", samples.len(),
        samples[samples.len()/2], samples[samples.len()*95/100]);
}

#[test]
fn lrclib_times_line_up_with_spotify_lines() {
    let lines: Vec<String> = ["It's such a shame", "That we weren't", "The same at all", "La, la-la-la-la", "(Oh yeah)"]
        .iter().map(|s| s.to_string()).collect();
    let reference: Vec<(u64, String)> = vec![(1000, "It's such a shame".into()), (2000, "".into()), (3000, "that we weren't".into()),
        (4000, "the same at all!".into()), (5000, "La la la la la".into())];
    let m = align(&lines, &reference).unwrap();
    assert_eq!(m, [Some(1000), Some(3000), Some(4000), Some(5000), None]);
    // Too little in common: don't trust it.
    assert!(align(&lines, &[(1000, "something else".into())]).is_none());

    let mut t = Timing::default();
    let page = Page { lines: lines.clone(), current: Some(0) };
    let rows = t.update("t1", page.clone(), 900, 9000, Instant::now()).unwrap();
    assert_eq!(rows[0]["startMs"], 900);
    let rows = t.set_reference("t1", &reference.iter().map(|(ms, s)| json!({"startMs": ms, "text": s})).collect::<Vec<_>>(), 9000).unwrap();
    let starts: Vec<u64> = rows.iter().map(|r| r["startMs"].as_u64().unwrap()).collect();
    assert_eq!(starts, [1000, 3000, 4000, 5000, 9000]);
    // Following Spotify's highlight changes nothing while LRCLIB's times hold.
    assert!(t.update("t1", Page { lines, current: Some(1) }, 3100, 9000, Instant::now()).is_none());
}
#[test]
fn word_timing_follows_matched_lines() {
    let mut t = Timing::default();
    let page = Page { lines: vec!["one two".into(), "three four".into(), "five six".into(), "seven".into()], current: Some(0) };
    t.update("t1", page.clone(), 1000, 9000, Instant::now());
    let rows = vec![
        json!({"startMs":1000,"text":"one two","endMs":1800,"parts":[{"startMs":1000,"text":"one "},{"startMs":1400,"text":"two"}]}),
        json!({"startMs":2000,"text":"three four"}),
        json!({"startMs":3000,"text":"five six"}),
        json!({"startMs":4000,"text":"seven"}),
    ];
    let out = t.set_reference("t1", &rows, 9000).unwrap();
    assert_eq!(out[0]["parts"][1]["startMs"], 1400);
    assert_eq!(out[0]["endMs"], 1800);
    assert_eq!(out[0]["partsEstimated"], false);
    assert!(out[1].get("parts").is_none());
}

#[test]
fn lrclib_times_survive_the_page_blinking_out() {
    let mut t = Timing::default();
    let page = Page { lines: vec!["one two".into(), "three four".into(), "five six".into(), "seven".into()], current: Some(0) };
    t.update("t1", page.clone(), 1000, 9000, Instant::now());
    let rows: Vec<Value> = [(1000, "one two"), (2000, "three four"), (3000, "five six"), (4000, "seven")]
        .iter().map(|(ms, s)| json!({"startMs": ms, "text": s})).collect();
    t.set_reference("t1", &rows, 9000).unwrap();
    // Spotify's lyrics page is unreadable for a moment, then comes back mid-song.
    t.reset();
    let out = t.update("t1", Page { current: Some(1), ..page.clone() }, 2050, 9000, Instant::now()).unwrap();
    assert_eq!(out[3]["startMs"], 4000);
    // A different song never inherits them.
    t.reset();
    let out = t.update("t2", Page { current: Some(1), ..page }, 2050, 9000, Instant::now()).unwrap();
    assert_eq!(out[3]["startMs"], 9000);
}

#[test]
fn re_rendered_lines_keep_their_times() {
    let lines = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut t = Timing::default();
    let now = Instant::now();
    t.update("t1", Page { lines: lines(&["a", "b", "c"]), current: Some(0) }, 1000, 9000, now);
    t.update("t1", Page { lines: lines(&["a", "b", "c"]), current: Some(1) }, 3000, 9000, now);
    // Spotify adds a line at the top; "a" and "b" keep their times.
    let out = t.update("t1", Page { lines: lines(&["intro", "a", "b", "c"]), current: Some(2) }, 3100, 9000, now).unwrap();
    assert_eq!(out[1]["startMs"], 1000);
    assert_eq!(out[2]["startMs"], 3000);
    assert_eq!(carry(&lines(&["x", "y"]), &[Some(1), Some(2)], &lines(&["z"])), vec![None]);
}
