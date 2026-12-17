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

// The person closed lyrics in Spotify. Spotify is the main source, so Waves closes its
// lyrics pane too instead of falling back to LRCLIB.
pub const CLOSED: &str = "Lyrics were closed in Spotify.";

// ---------- Main thread: turn highlight changes into line start times ----------

#[derive(Default)]
pub struct Timing {
    track: String, lines: Vec<String>, times: Vec<Option<u64>>, current: Option<usize>,
    // When Spotify's lines last changed, and when Waves first saw a new song with old lines.
    lines_at: Option<Instant>, switch_at: Option<Instant>,
    // LRCLIB's timed lines for this track, and their times matched to Spotify's lines.
    reference: Option<(String, Vec<(u64, String)>)>, matched: Option<Vec<Option<u64>>>,
    sent: Vec<Value>,
}

// Spotify's page and Windows' media info change songs within a few seconds of each other.
const SWITCH: Duration = Duration::from_secs(3);

impl Timing {
    pub fn reset(&mut self) { *self = Timing::default(); }

    pub fn active(&self) -> bool { !self.lines.is_empty() }

    pub fn track(&self) -> Option<&str> { self.active().then_some(self.track.as_str()) }

    // LRCLIB's timed lines for a track. When they match Spotify's lines, their times
    // replace the ones Waves sees, so the highlight lands on time instead of after it.
    pub fn set_reference(&mut self, track: &str, rows: &[Value], duration: u64) -> Option<Vec<Value>> {
        let rows = rows.iter().filter_map(|r| Some((r["startMs"].as_u64()?, r["text"].as_str()?.to_owned()))).collect();
        self.reference = Some((track.to_owned(), rows));
        if self.track != track { return None; }
        self.rematch();
        self.emit(duration)
    }

    fn rematch(&mut self) {
        self.matched = match &self.reference {
            Some((t, rows)) if *t == self.track => align(&self.lines, rows),
            _ => None,
        };
    }

    fn emit(&mut self, duration: u64) -> Option<Vec<Value>> {
        let rows = self.rows(duration);
        (rows != self.sent).then(|| { self.sent = rows.clone(); rows })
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
            let reference = self.reference.take().filter(|(t, _)| t == track);
            *self = Timing { track: track.to_owned(), times: vec![None; page.lines.len()], lines: page.lines,
                current: None, lines_at, switch_at: None, reference, matched: None, sent: Vec::new() };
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

    fn rows(&self, duration: u64) -> Vec<Value> {
        let end = if duration > 0 { duration } else { 24 * 3600 * 1000 };
        // LRCLIB's times when they match, otherwise the times Waves saw Spotify highlight.
        let times: Vec<Option<u64>> = match &self.matched {
            Some(m) => {
                let shift = self.offset(m);
                m.iter().map(|t| t.map(|t| (t as i64 + shift).max(0) as u64)).collect()
            }
            None => self.times.clone(),
        };
        let known: Vec<(usize, u64)> = times.iter().enumerate().filter_map(|(i, t)| t.map(|t| (i, t))).collect();
        let mut out = Vec::with_capacity(self.lines.len());
        for (i, text) in self.lines.iter().enumerate() {
            let start = match times[i] {
                Some(t) => t,
                None => {
                    let before = known.iter().rev().find(|(j, _)| *j < i).copied();
                    let after = known.iter().find(|(j, _)| *j > i).copied();
                    match (before, after) {
                        // Not reached yet.
                        (_, None) => end,
                        // Spread lines Waves did not see between the times it did see.
                        (b, Some((aj, at))) => {
                            let (bj, bt) = b.map(|(j, t)| (j as i64, t)).unwrap_or((-1, 0));
                            bt + (at - bt) * (i as i64 - bj) as u64 / (aj as i64 - bj) as u64
                        }
                    }
                }
            };
            out.push(json!({"startMs": start.min(end), "text": text}));
        }
        out
    }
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
pub fn align(lines: &[String], reference: &[(u64, String)]) -> Option<Vec<Option<u64>>> {
    let a: Vec<Vec<String>> = lines.iter().map(|l| words(l)).collect();
    let b: Vec<(u64, Vec<String>)> = reference.iter().map(|(t, l)| (*t, words(l))).filter(|(_, w)| !w.is_empty()).collect();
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
    if unsafe { IsIconic(r.spotify.hwnd.0) } != 0 { return State::Off("Spotify is minimized. Showing LRCLIB lyrics.") }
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
    let mut last: Option<Result<Page, &'static str>> = None;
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
        if now.is_ok() || last.as_ref() != Some(&now) {
            last = Some(now.clone());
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
