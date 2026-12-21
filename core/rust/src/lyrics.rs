use serde_json::{json, Value};
use std::{ffi::c_void,ptr::{null,null_mut},time::Instant};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0); } }
}
fn handle(h: *mut c_void) -> Option<Handle> {
    if h.is_null() { None } else { Some(Handle(h)) }
}
fn wide(s:&str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

// Only the fixed HTTPS endpoint receives track metadata. No redirects or browser cookies.
fn get(path:&str, failure: &mut Outcome) -> Option<Value> {
    unsafe {
        let session = handle(WinHttpOpen(wide("Waves/0.1.0 (github.com/sneezyxl/waves-addon)").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,null(),null(),0))?;
        if WinHttpSetTimeouts(session.0,3000,3000,4000,7000)==0 { return None; }
        let connection = handle(WinHttpConnect(session.0,wide("lrclib.net").as_ptr(),443,0))?;
        let req = handle(WinHttpOpenRequest(connection.0,null(),wide(path).as_ptr(),
            null(),null(),null(),WINHTTP_FLAG_SECURE))?;
        let disable = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(req.0,WINHTTP_OPTION_DISABLE_FEATURE,(&disable as *const u32).cast(),4)==0
            || WinHttpSendRequest(req.0,null(),0,null(),0,0,0)==0
            || WinHttpReceiveResponse(req.0,null_mut())==0 { return None; }
        let mut status = 0u32;
        let mut size = 4;
        if WinHttpQueryHeaders(req.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,
            null(),(&mut status as *mut u32).cast(),&mut size,null_mut())==0 { return None; }
        if status==404 { return Some(Value::Null); }
        if status!=200 { *failure = Outcome::Http(status); return None; }
        let mut buf = [0u8;8192];
        let mut body = Vec::new();
        let start = Instant::now();
        while body.len() <= 512*1024 && start.elapsed().as_secs()<12 {
            let mut n = 0;
            if WinHttpReadData(req.0,buf.as_mut_ptr().cast(),8192,&mut n)==0 { return None; }
            if n==0 {
                let Ok(data) = serde_json::from_slice::<Value>(&body) else {
                    *failure = Outcome::Invalid;
                    return None;
                };
                if (path.starts_with("/api/search?") && data.is_array()) ||
                    (path.starts_with("/api/get?") && data.is_object()) { return Some(data); }
                *failure = Outcome::Invalid;
                return None;
            }
            body.extend_from_slice(&buf[..n as usize]);
        }
        *failure = Outcome::Limit;
    }
    None
}

fn stamp(s:&str) -> Option<u64> {
    let (m,rest)=s.split_once(':')?;
    let (sec,frac)=rest.split_once('.').unwrap_or((rest,""));
    let seconds=sec.parse::<u64>().ok()?;
    if seconds>=60 || frac.len()>3 || !frac.bytes().all(|c|c.is_ascii_digit()) { return None; }
    let ms=if frac.is_empty(){0}else{frac.parse::<u64>().ok()?*10u64.pow(3-frac.len() as u32)};
    m.parse::<u64>().ok()?.checked_mul(60000)?.checked_add(seconds*1000+ms)
}

fn parse(lrc:&str) -> Vec<Value> {
    let mut rows = vec![];
    for line in lrc.lines().take(4096) {
        let mut text=line.trim().trim_start_matches('\u{feff}');
        let mut times=Vec::new();
        while let Some((tag,tail))=text.strip_prefix('[').and_then(|s|s.split_once(']')) {
            let Some(time)=stamp(tag) else { break };
            if times.len()<8 { times.push(time); }
            text=tail;
        }
        let text=text.trim();
        if text.is_empty() || text.len()>1024 { continue; }
        for t in times {
            if rows.len()>=2048 { break; }
            rows.push((t,json!({"startMs":t,"text":text})));
        }
    }
    rows.sort_by_key(|r|r.0);
    rows.into_iter().map(|(_,v)|v).collect()
}

// A YAML scalar as LRCLIB writes it: plain, 'single quoted' or "double quoted".
fn scalar(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if raw.starts_with('"') {
        if let Ok(Value::String(text)) = serde_json::from_str(raw) { return text; }
    }
    raw.to_owned()
}

// LRCLIB's "lyricsfile" (YAML) for songs with word timing. Only its fixed layout
// is read: `lines:` entries with text/start_ms/end_ms and `words:` with
// text/start_ms. Each row gets endMs and parts (one per word), as the contract allows.
fn parse_lyricsfile(file: &str) -> Vec<Value> {
    let mut rows: Vec<Value> = vec![];
    let mut inside = false;
    let mut line_col = None;
    let mut in_words = false;
    let mut word_col = None;
    for line in file.lines().take(20_000) {
        let indent = line.len() - line.trim_start().len();
        let body = line.trim();
        if body.is_empty() || body.starts_with('#') { continue; }
        let item = body == "-" || body.starts_with("- ");
        if indent == 0 && !item {
            inside = body == "lines:";
            line_col = None;
            in_words = false;
            word_col = None;
            continue;
        }
        if !inside { continue; }
        // Both sequences may start flush with their key or indented under it.
        // A dash at the line column always starts a sibling, even after words:.
        if item && *line_col.get_or_insert(indent) == indent {
            if rows.len() >= 2048 { break; }
            rows.push(json!({"parts":[]}));
            in_words = false;
            word_col = None;
        }
        let Some(col) = line_col else { continue };
        let Some(row) = rows.last_mut() else { continue };
        let field = if item { body[1..].trim_start() } else { body };
        let (key, raw) = field.split_once(':').unwrap_or(("", ""));
        let is_line = if item { indent == col } else { indent == col + 2 };
        let target = if is_line {
            in_words = key == "words" && raw.trim().is_empty();
            word_col = None;
            row
        } else {
            if !in_words || indent < col + 2 { continue; }
            let Some(parts) = row["parts"].as_array_mut() else { continue };
            if item {
                if *word_col.get_or_insert(indent) != indent { continue; }
                if parts.len() >= 256 {
                    parts.clear();
                    in_words = false;
                    continue;
                }
                parts.push(json!({}));
            } else if word_col != indent.checked_sub(2) { continue; }
            let Some(part) = parts.last_mut() else { continue };
            part
        };
        match key {
            "text" => {
                let value = scalar(raw);
                target["text"] = if is_line { json!(value.trim()) } else { json!(value) };
            }
            "start_ms" => target["startMs"] = json!(scalar(raw).parse::<u64>().ok()),
            "end_ms" if is_line => {
                if let Ok(ms) = scalar(raw).parse::<u64>() { target["endMs"] = json!(ms); }
            }
            _ => {}
        }
    }
    rows.retain_mut(|row| {
        let text_ok = row["text"].as_str().is_some_and(|t| !t.is_empty() && t.len() <= 1024);
        let start = row["startMs"].as_u64();
        if row["endMs"].as_u64().zip(start).is_some_and(|(e, s)| e <= s) {
            if let Some(o) = row.as_object_mut() { o.remove("endMs"); }
        }
        text_ok && start.is_some()
    });
    rows.sort_by_key(|r| r["startMs"].as_u64());
    // The line is still usable if its optional word timings are broken.
    // Validate after sorting so a missing end can use the following line.
    for i in 0..rows.len() {
        let start = rows[i]["startMs"].as_u64().unwrap();
        let next = rows.get(i + 1).and_then(|r| r["startMs"].as_u64()).filter(|&ms| ms > start);
        let end = rows[i]["endMs"].as_u64().into_iter().chain(next).min().unwrap_or(u64::MAX);
        let valid = rows[i]["parts"].as_array().is_some_and(|parts| {
            // Match the player's whitespace tokens before ranking a word-synced result.
            let mut tokens = rows[i]["text"].as_str().unwrap().split_whitespace();
            !parts.is_empty() && parts.iter().all(|word| {
                word["text"].as_str().zip(tokens.next()).is_some_and(|(t, token)| t.trim().to_lowercase() == token.to_lowercase()) &&
                word["startMs"].as_u64().is_some_and(|ms| (start..end).contains(&ms))
            }) && tokens.next().is_none() && parts.windows(2).all(|w| w[0]["startMs"].as_u64() < w[1]["startMs"].as_u64())
        });
        if !valid {
            if let Some(row) = rows[i].as_object_mut() { row.remove("parts"); }
        }
    }
    rows
}

// Word-timed rows when LRCLIB has them for this entry, otherwise its line-timed rows.
fn rows_of(item: &Value) -> Vec<Value> {
    if item["hasWordSync"] == true {
        let rows = parse_lyricsfile(item["lyricsfile"].as_str().unwrap_or(""));
        if word_timed(&rows) { return rows; }
        let synced = parse(item["syncedLyrics"].as_str().unwrap_or(""));
        return if synced.len() > rows.len() { synced } else { rows };
    }
    parse(item["syncedLyrics"].as_str().unwrap_or(""))
}

fn word_timed(rows: &[Value]) -> bool { rows.iter().any(|r| r["parts"].is_array()) }

pub fn query(p:&Value) -> Option<String> {
    let mut q=url::form_urlencoded::Serializer::new(String::new());
    for (name,key) in [("track_name","title"),("artist_name","artist"),("album_name","album")] {
        let s=p[key].as_str()?.trim();
        if s.len()>512 || (s.is_empty() && key!="album") { return None; }
        if !s.is_empty() { q.append_pair(name,s); }
    }
    let seconds = p["durationMs"].as_u64()?.saturating_add(500) / 1000;
    if (1..=3600).contains(&seconds) { q.append_pair("duration",&seconds.to_string()); }
    Some(format!("/api/get?{}",q.finish()))
}

pub fn event(id:&str,lines:Vec<Value>) -> Value {
    json!({"type":"lyrics_updated","payload":{"trackId":id,"lines":lines}})
}

// Only fixed categories, numeric HTTP status and elapsed time leave the worker
// as diagnostic data. Never retain a URL, track name or lyric in a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Exact, Search, CacheHit, Plain, Instrumental, Mismatch, Missing, NoDuration,
    Invalid, Limit, Network, Http(u32),
}

impl Outcome {
    pub fn label(self) -> String {
        match self {
            Self::Exact => "exact match",
            Self::Search => "search match",
            Self::CacheHit => "cache hit",
            Self::Plain => "plain lyrics only",
            Self::Instrumental => "instrumental",
            Self::Mismatch => "recording mismatch",
            Self::Missing => "no lyrics found",
            Self::NoDuration => "duration unavailable",
            Self::Invalid => "invalid response or timing",
            Self::Limit => "response limit reached",
            Self::Network => "connection failed",
            Self::Http(429) => "rate limited (429)",
            Self::Http(code) => return format!("HTTP {code}"),
        }.into()
    }
}

fn unavailable(item: &Value) -> Outcome {
    let present = |key: &str| item[key].as_str().is_some_and(|s| !s.trim().is_empty());
    if item["instrumental"] == true { Outcome::Instrumental }
    else if present("syncedLyrics") { Outcome::Invalid }
    else if present("plainLyrics") { Outcome::Plain }
    else { Outcome::Missing }
}

fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn lookup(path: &str, mut fetch: impl FnMut(&str) -> Option<Value>) -> Option<(Vec<Value>, Outcome)> {
    let exact = fetch(path)?;
    let mut reason = unavailable(&exact);
    if reason == Outcome::Instrumental { return Some((vec![], reason)); }
    let rows = rows_of(&exact);
    if word_timed(&rows) { return Some((rows, Outcome::Exact)); }

    // One album-independent search after a miss or unsynced result. Never
    // retry network failures/rate limits or guess a version without duration.
    let Some(query) = path.strip_prefix("/api/get?") else {
        return (!rows.is_empty()).then_some((rows, Outcome::Exact));
    };
    let fields: std::collections::HashMap<_,_> = url::form_urlencoded::parse(query.as_bytes()).collect();
    let Some(seconds) = fields.get("duration").and_then(|s| s.parse::<f64>().ok()) else {
        if !rows.is_empty() { return Some((rows, Outcome::Exact)); }
        if reason == Outcome::Missing { reason = Outcome::NoDuration; }
        return Some((vec![], reason));
    };
    // Line-timed already: one search for another upload of the same recording
    // that has word timing. Keep the line times when there is none.
    let fallback = rows;
    let title = fields.get("track_name")?;
    let artist = fields.get("artist_name")?;
    let mut search = url::form_urlencoded::Serializer::new(String::new());
    search.append_pair("track_name", title).append_pair("artist_name", artist);
    let Some(results) = fetch(&format!("/api/search?{}", search.finish())) else {
        return (!fallback.is_empty()).then(|| (fallback, Outcome::Exact));
    };
    let (title, artist) = (normalized(title), normalized(artist));
    if exact.is_null() && results.as_array().is_some_and(|items| !items.is_empty()) {
        reason = Outcome::Mismatch;
    }
    let mut best = Vec::new();
    let mut distance = f64::INFINITY;
    let mut words = false;
    for item in results.as_array().into_iter().flatten().take(20) {
        let Some(duration) = item["duration"].as_f64() else { continue };
        let delta = (duration - seconds).abs();
        if delta > 2.0 || normalized(item["trackName"].as_str().unwrap_or("")) != title ||
            normalized(item["artistName"].as_str().unwrap_or("")) != artist { continue; }
        if matches!(reason, Outcome::Missing | Outcome::Mismatch) {
            reason = unavailable(item);
        }
        if item["instrumental"] == true { continue; }
        let lines = rows_of(item);
        // A sync flag alone cannot upgrade a result with unusable words.
        let timed = word_timed(&lines);
        let better = if timed == words { delta < distance } else { timed };
        if !lines.is_empty() && better {
            words = timed;
            best = lines;
            distance = delta;
        }
    }
    if !fallback.is_empty() && !words { return Some((fallback, Outcome::Exact)); }
    if !best.is_empty() { reason = Outcome::Search; }
    Some((best, reason))
}

// Keep a playlist in memory without retaining a JSON object tree per song.
// At most 8 MiB of encoded rows plus bounded lookup keys and container overhead.
const SONGS: usize = 128;
const MAX_BYTES: usize = 64 * 1024;

#[derive(Default)]
struct Cache(std::collections::VecDeque<(String, Box<[u8]>)>);

impl Cache {
    fn resolve(&mut self, path: String, fetch: impl FnMut(&str) -> Option<Value>) -> Option<(Vec<Value>, Outcome)> {
        if let Some(index) = self.0.iter().position(|(key, _)| key == &path) {
            let entry = self.0.remove(index)?;
            if let Ok(rows) = serde_json::from_slice(&entry.1) {
                self.0.push_back(entry);
                return Some((rows, Outcome::CacheHit));
            }
        }
        let (rows, outcome) = lookup(&path, fetch)?;
        if !rows.is_empty() {
            if let Ok(bytes) = serde_json::to_vec(&rows) {
                if bytes.len() <= MAX_BYTES {
                    if self.0.len() == SONGS { self.0.pop_front(); }
                    self.0.push_back((path, bytes.into_boxed_slice()));
                }
            }
        }
        Some((rows, outcome))
    }
}

pub fn start(proxy:tao::event_loop::EventLoopProxy<crate::Action>)
    -> std::sync::mpsc::SyncSender<(u64,String,String)> {
    let (tx,rx)=std::sync::mpsc::sync_channel::<(u64,String,String)>(4);
    std::thread::spawn(move || {
        let mut cache = Cache::default();
        while let Ok(mut job)=rx.recv() {
            while let Ok(newer)=rx.try_recv() { job=newer; }
            let (epoch,id,path)=job;
            let start = Instant::now();
            let mut outcome = Outcome::Network;
            let lines = cache.resolve(path, |url| get(url, &mut outcome)).map(|(rows, result)| {
                outcome = result;
                rows
            });
            let _=proxy.send_event(crate::Action::Lyrics(epoch,id,lines,outcome,start.elapsed().as_millis()));
        }
    });
    tx
}

#[test]
fn lyric_contract_and_order() {
    assert_eq!(event("t1",parse("[00:12.00]The tide rolls in")),crate::fixtures().nth(2).unwrap());
    let rows=parse("[00:12.345][00:02.1] repeated\n[ar:artist]\n[00:60]invalid\n[00:03]OK");
    assert_eq!(rows.len(),3);
    assert_eq!(rows[0]["startMs"],2100);
    assert_eq!(rows[2]["startMs"],12345);
    assert!(parse("[9999999999999999999:00]x").is_empty());
    let path=query(&json!({"title":"a&b","artist":"A+B","album":"","durationMs":12500})).unwrap();
    assert!(path.contains("a%26b") && path.contains("A%2BB") && path.ends_with("duration=13"));
}

#[test]
fn search_ignores_album_but_checks_artist_version_and_duration() {
    let path = query(&json!({"title":"A&B","artist":"A+B","album":"Deluxe","durationMs":120000})).unwrap();
    let candidate = |title: &str, artist: &str, duration: f64, text: &str| json!({
        "trackName":title,"artistName":artist,"duration":duration,"syncedLyrics":format!("[00:03]{text}")
    });
    let rows = lookup(&path, |url| {
        if url == path.as_str() { return Some(json!({"plainLyrics":"untimed"})); }
        assert_eq!(url, "/api/search?track_name=A%26B&artist_name=A%2BB");
        Some(json!([
            candidate("A&B","A+B",122.0,"close"),
            candidate("A&B","A+B",117.9,"too short"),
            candidate("A&B (Live)","A+B",120.0,"live"),
            candidate("A&B","Other",120.0,"cover"),
            candidate(" a&b ","a+b",120.3,"best")
        ]))
    }).unwrap();
    assert_eq!(rows, (parse("[00:03]best"), Outcome::Search));
}

#[test]
fn misses_retry_successes_cache_and_errors_stop() {
    let mut cache = Cache::default();
    let path = "/api/get?track_name=a&artist_name=b&duration=60";
    assert!(cache.resolve(path.into(), |url| { assert_eq!(url, path); None }).is_none());
    assert!(cache.resolve(path.into(), |url| {
        assert_eq!(url, path);
        Some(json!({"instrumental":true}))
    }).unwrap().0.is_empty());
    let mut count = 0;
    assert!(cache.resolve(path.into(), |_| { count += 1; Some(Value::Null) }).unwrap().0.is_empty());
    assert_eq!(count, 2);
    let rows = cache.resolve(path.into(), |url| {
        if url != path { assert!(url.starts_with("/api/search?")); return Some(json!([])); }
        Some(json!({"syncedLyrics":"[00:01]ok"}))
    }).unwrap();
    assert_eq!(rows.1, Outcome::Exact);
    assert_eq!(rows.0, parse("[00:01]ok"));
    assert_eq!(cache.resolve(path.into(), |_| panic!("cache miss")), Some((rows.0, Outcome::CacheHit)));
}

#[test]
fn playlist_cache_refreshes_hits_and_evicts_the_least_recent_song() {
    let mut cache = Cache::default();
    let song = |i: usize| format!("/api/get?track_name=song{i}&artist_name=band&duration=120");
    for i in 0..128 {
        cache.resolve(song(i), |_| Some(json!({"syncedLyrics":format!("[00:01]song{i}")}))).unwrap();
    }
    for i in 0..100 {
        let hit = cache.resolve(song(i), |_| panic!("unnecessary network request")).unwrap();
        assert_eq!(hit.0[0]["text"], format!("song{i}"));
    }
    cache.resolve(song(128), |_| Some(json!({"syncedLyrics":"[00:01]new"}))).unwrap();
    assert_eq!(cache.0.len(), 128);
    assert_eq!(cache.resolve(song(0), |_| panic!("recent song evicted")), Some((parse("[00:01]song0"), Outcome::CacheHit)));
    assert!(cache.resolve(song(100), |_| None).is_none());
}

#[test]
fn oversized_lyrics_are_returned_but_not_retained() {
    let mut cache = Cache::default();
    let lrc = format!("[00:01]{}\n", "x".repeat(1000)).repeat(70);
    let rows = cache.resolve("large".into(), |_| Some(json!({"syncedLyrics":lrc}))).unwrap();
    assert_eq!(rows.0.len(), 70);
    assert!(cache.0.is_empty());
}

#[test]
fn playlist_churn_stays_bounded() {
    let mut cache = Cache::default();
    let lrc = format!("[00:01]{}\n", "x".repeat(990)).repeat(62);
    let mut samples = Vec::new();
    for i in 0..512 {
        let key = format!("/api/get?track_name={i}&artist_name=band&duration=120");
        let rows = cache.resolve(key.clone(), |_| Some(json!({"syncedLyrics":lrc}))).unwrap();
        let before = Instant::now();
        let hit = cache.resolve(key, |_| panic!("unexpected network request")).unwrap();
        samples.push(before.elapsed().as_micros());
        assert_eq!(hit.1, Outcome::CacheHit);
        assert_eq!(hit.0, rows.0);
        assert_eq!(cache.0.len(), (i + 1).min(SONGS));
        assert!(cache.0.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() <= 8 * 1024 * 1024);
    }
    samples.sort_unstable();
    println!("WAVES PERF cache hits n={} p95={}us retained={} bytes", samples.len(),
        samples[samples.len()*95/100], cache.0.iter().map(|(_, bytes)| bytes.len()).sum::<usize>());
}

#[test]
fn diagnostic_reasons_do_not_expose_search_data() {
    let path = "/api/get?track_name=private&artist_name=secret&duration=120";
    let reason = |exact: Value, candidates: Value| {
        let (rows, outcome) = lookup(path, |url| {
            Some(if url == path { exact.clone() } else { candidates.clone() })
        }).unwrap();
        assert!(rows.is_empty());
        assert!(!outcome.label().contains("private"));
        outcome
    };
    assert_eq!(reason(Value::Null,json!([])),Outcome::Missing);
    assert_eq!(reason(json!({"plainLyrics":"private"}),json!([])),Outcome::Plain);
    assert_eq!(reason(json!({"instrumental":true}),json!([])),Outcome::Instrumental);
    assert_eq!(reason(json!({"syncedLyrics":"invalid"}),json!([])),Outcome::Invalid);
    assert_eq!(reason(Value::Null,json!([{"trackName":"private","artistName":"secret",
        "duration":124,"plainLyrics":"private"}])),Outcome::Mismatch);
    assert_eq!(reason(Value::Null,json!([{"trackName":"private","artistName":"secret",
        "duration":120,"plainLyrics":"private"}])),Outcome::Plain);
    assert_eq!(Outcome::Http(429).label(),"rate limited (429)");
    assert_ne!(Outcome::Http(503).label(),Outcome::Network.label());
}

#[cfg(test)]
const WORD_FILE: &str = "version: '1.0'
metadata:
  title: Song
  artist: Band
plain: |
  - text: not a line
lines:
- text: Yeah
  start_ms: 14280
  end_ms: 15711
  words:
  - text: Yeah
    start_ms: 14319
- text: I've been tryna call
  start_ms: 27880
  end_ms: 28978
  words:
  - text: 'I''ve '
    start_ms: 27919
  - text: \"been \"
    start_ms: 28308
  - text: 'tryna '
    start_ms: 28599
  - text: call
    start_ms: 28910
";

#[test]
fn word_timed_lyricsfile_becomes_parts() {
    let rows = parse_lyricsfile(WORD_FILE);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], json!({"startMs":27880,"endMs":28978,"text":"I've been tryna call","parts":[
        {"text":"I've ","startMs":27919},{"text":"been ","startMs":28308},
        {"text":"tryna ","startMs":28599},{"text":"call","startMs":28910}]}));
    // A word without a time drops the word timing but keeps the line.
    let broken = WORD_FILE.replace("    start_ms: 28599\n", "");
    let rows = parse_lyricsfile(&broken);
    assert!(rows[1].get("parts").is_none() && rows[1]["startMs"] == 27880);
}

#[test]
fn search_prefers_an_upload_with_word_timing() {
    let path = "/api/get?track_name=Song&artist_name=Band&duration=200";
    let item = |duration: f64, words: bool| json!({"trackName":"Song","artistName":"Band","duration":duration,
        "syncedLyrics":"[00:14.28]Yeah","hasWordSync":words,"lyricsfile":if words { WORD_FILE } else { "" }});
    let (rows, outcome) = lookup(path, |url| Some(if url == path { item(200.0, false) }
        else { json!([item(200.0, false), item(201.5, true)]) })).unwrap();
    assert_eq!(outcome, Outcome::Search);
    assert!(word_timed(&rows));
    // No word-timed upload: keep the exact line times.
    let (rows, outcome) = lookup(path, |url| Some(if url == path { item(200.0, false) }
        else { json!([item(203.0, true)]) })).unwrap();
    assert_eq!(outcome, Outcome::Exact);
    assert!(!word_timed(&rows) && rows.len() == 1);
}

#[test]
fn bad_word_bounds_keep_the_line_and_its_track() {
    for invalid in ["14279", "15711", "29000"] {
        let rows = parse_lyricsfile(&WORD_FILE.replace("14319", invalid));
        let message = event("fixture", rows);
        assert_eq!(message["type"], "lyrics_updated");
        assert_eq!(message["payload"]["trackId"], "fixture");
        let lines = &message["payload"]["lines"];
        assert_eq!(lines[0]["startMs"], 14280);
        assert_eq!(lines[0]["text"], "Yeah");
        assert!(lines[0].get("parts").is_none());
        assert_eq!(lines[1]["parts"][0]["startMs"], 27919);
    }
    let missing_end = WORD_FILE.replace("  end_ms: 15711\n", "").replace("14319", "27880");
    assert!(parse_lyricsfile(&missing_end)[0].get("parts").is_none());
}

#[test]
fn nested_sequences_respect_scope_and_field_order() {
    for pad in ["", "  "] {
        for extra in ["", "  "] {
            let file = format!("lines:
{pad}- start_ms: 10
{pad}  text: one two
{pad}  words:
{pad}  {extra}- start_ms: 12
{pad}  {extra}  text: 'one '
{pad}  {extra}- text: two
{pad}  {extra}  start_ms: 20
{pad}  end_ms: 30
{pad}- text: next
{pad}  start_ms: 40
{pad}  metadata:
{pad}  - text: ignored
{pad}    start_ms: 41");
            let rows = parse_lyricsfile(&file);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["parts"], json!([{"text":"one ","startMs":12},{"text":"two","startMs":20}]));
            assert_eq!(rows[0]["endMs"], 30);
            assert!(rows[1].get("parts").is_none());
        }
    }
}

#[test]
fn broken_parts_do_not_replace_a_closer_recording() {
    let path = "/api/get?track_name=Song&artist_name=Band&duration=200";
    let close = json!({"trackName":"Song","artistName":"Band","duration":200,"syncedLyrics":"[00:01.00]close"});
    let far = json!({"trackName":"Song","artistName":"Band","duration":201,"syncedLyrics":"[00:01.00]far","hasWordSync":true});
    for results in [json!([close,far]), json!([far,close])] {
        let (rows, _) = lookup(path, |url| Some(if url == path { Value::Null } else { results.clone() })).unwrap();
        assert_eq!(rows[0]["text"], "close");
    }
    assert!(parse_lyricsfile(&WORD_FILE.replace("  - text: Yeah", "  - text: wrong"))[0].get("parts").is_none());
    let broken = WORD_FILE.replace("28308", "27919").replace("  - text: Yeah", "  - color: blue");
    assert!(!word_timed(&parse_lyricsfile(&broken)));
    let rows = rows_of(&json!({"hasWordSync":true,"lyricsfile":broken,
        "syncedLyrics":"[00:01.00]one\n[00:02.00]two\n[00:03.00]three"}));
    assert_eq!(rows.len(), 3);
}
