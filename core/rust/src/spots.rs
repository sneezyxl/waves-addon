// A spot for each app: where the person keeps Waves while that app is in front, how wide, with
// lyrics open or not, and how many songs have played there. Once a place has earned enough
// songs Waves is confident and goes back to all of that by itself whenever that app comes to
// the front.
//
// Learning (step 5 of the adaptive container):
// - A small nudge is the same place: anchors within NUDGE of each other share one count.
// - Each app remembers up to PLACES places. Moving elsewhere doesn't wipe the old count, it
//   only drops it below trust, so going back resumes it after one more song.
// - A song counts only if the one before it ran at least MIN_LISTEN, so skipping through a
//   playlist doesn't teach anything.
//
// Apps are filed under a fingerprint of their exe name (see `key`), never the name itself or
// window titles, in %APPDATA%\Waves\spots.json. It never leaves the PC.
use crate::dock::{axis_json, axis_parse, Anchor, Axis};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

/// Songs in one place before it is trusted: about one album.
pub const CONFIDENT: u32 = 12;
// Keep the file small: forget the least used apps beyond this many.
const MAX_APPS: usize = 64;
/// Places remembered per app, the current one first.
const PLACES: usize = 3;
/// How far a floating anchor can drift, as a share of the screen, and still be the same place.
const NUDGE: f64 = 0.03;
/// A song shorter than this before the next one started was skipped.
pub const MIN_LISTEN: Duration = Duration::from_secs(30);

/// How Waves looks in a spot: its width in CSS px and whether lyrics are open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub width: f64,
    pub extra: f64,
    pub lyrics: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub anchor: Anchor,
    pub songs: u32,
    pub look: Look,
}

impl Spot {
    pub fn confident(&self) -> bool {
        self.songs >= CONFIDENT
    }
}

/// Whether two anchors are the same place, allowing for a small nudge.
pub fn same_place(a: Anchor, b: Anchor) -> bool {
    let axis = |x: Axis, y: Axis| match (x, y) {
        (Axis::Gap { end: e1, frac: f1 }, Axis::Gap { end: e2, frac: f2 }) => e1 == e2 && (f1 - f2).abs() <= NUDGE,
        (Axis::Free(f1), Axis::Free(f2)) => (f1 - f2).abs() <= NUDGE,
        _ => x == y,
    };
    a.monitor == b.monitor && axis(a.h, b.h) && axis(a.v, b.v)
}

#[derive(Default)]
pub struct Spots {
    // Each app's places, the current one first.
    apps: BTreeMap<String, Vec<Spot>>,
    persist: bool,
    // When the last song started, to tell listening from skipping.
    last_song: Option<Instant>,
}

impl Spots {
    pub fn load(persist: bool) -> Spots {
        let apps = persist
            .then(path)
            .flatten()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        Spots { apps, persist, last_song: None }
    }

    /// The app's current place.
    pub fn get(&self, app: &str) -> Option<&Spot> {
        self.apps.get(app).and_then(|p| p.first())
    }

    // Make the place at `anchor` the app's current one and return it. Leaving a place keeps
    // its songs but drops it just below trust; coming back to a known place resumes it.
    fn visit(&mut self, app: &str, anchor: Anchor, look: Look) -> &mut Spot {
        let places = self.apps.entry(app.to_owned()).or_default();
        match places.iter().position(|p| same_place(p.anchor, anchor)) {
            Some(0) => {}
            found => {
                if let Some(old) = places.first_mut() {
                    old.songs = (old.songs / 2).min(CONFIDENT - 1);
                }
                let place = match found {
                    Some(i) => places.remove(i),
                    None => Spot { anchor, songs: 0, look },
                };
                places.insert(0, place);
                places.truncate(PLACES);
            }
        }
        let here = &mut places[0];
        // Follow small nudges, so the place tracks where Waves really sits.
        here.anchor = anchor;
        here.look = look;
        here
    }

    /// The person put Waves somewhere with `app` in front.
    pub fn moved(&mut self, app: &str, anchor: Anchor, look: Look) {
        self.visit(app, anchor, look);
        self.trim();
        self.save();
    }

    /// A new song started at `now` with `app` in front and Waves at `anchor`, looking like
    /// `look`. Width and lyrics follow the latest song. Returns true when this song made the
    /// place confident.
    pub fn played(&mut self, app: &str, anchor: Anchor, look: Look, now: Instant) -> bool {
        let listened = self.last_song.map_or(true, |t| now.saturating_duration_since(t) >= MIN_LISTEN);
        self.last_song = Some(now);
        let spot = self.visit(app, anchor, look);
        let before = spot.songs;
        if listened {
            spot.songs = spot.songs.saturating_add(1);
        }
        let now = before < CONFIDENT && spot.songs >= CONFIDENT;
        self.trim();
        self.save();
        now
    }

    fn trim(&mut self) {
        while self.apps.len() > MAX_APPS {
            let score = |p: &Vec<Spot>| p.iter().map(|s| s.songs).max().unwrap_or(0);
            let least = self.apps.iter().min_by_key(|(_, p)| score(p)).map(|(k, _)| k.clone());
            if let Some(k) = least {
                self.apps.remove(&k);
            }
        }
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, to_json(&self.apps));
    }
}

/// The app's exe name in lower case, without the folder, like "wow.exe".
pub fn app_name(image_path: &str) -> Option<String> {
    let name = image_path.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    (!name.is_empty() && name.len() <= 128).then_some(name)
}

/// What an app is filed under: a fingerprint of its exe name (64-bit FNV-1a), so the file
/// doesn't list which apps the person uses. It is a scramble, not encryption.
pub fn key(app: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in app.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("spots.json"))
}

fn spot_json(s: &Spot) -> serde_json::Value {
    let a = &s.anchor;
    serde_json::json!({
        "monitor": [a.monitor.0, a.monitor.1],
        "h": axis_json(a.h),
        "v": axis_json(a.v),
        "songs": s.songs,
        "width": s.look.width.round(),
        "lyricsExtra": s.look.extra.round(),
        "lyrics": s.look.lyrics,
    })
}

// The current place keeps the original top-level fields, so older builds still read it;
// earlier places go in "alts".
fn to_json(apps: &BTreeMap<String, Vec<Spot>>) -> String {
    let map: serde_json::Map<String, serde_json::Value> = apps
        .iter()
        .filter_map(|(app, places)| {
            let mut v = spot_json(places.first()?);
            if places.len() > 1 {
                v["alts"] = places[1..].iter().map(spot_json).collect();
            }
            Some((app.clone(), v))
        })
        .collect();
    serde_json::Value::Object(map).to_string()
}

fn spot_parse(v: &serde_json::Value) -> Option<Spot> {
    let m = &v["monitor"];
    let coord = |i: usize| m[i].as_i64().and_then(|n| i32::try_from(n).ok());
    let anchor = Anchor { monitor: (coord(0)?, coord(1)?), h: axis_parse(&v["h"])?, v: axis_parse(&v["v"])? };
    let songs = v["songs"].as_u64().map_or(0, |n| n.min(u32::MAX as u64) as u32);
    let width = v["width"].as_f64().filter(|w| w.is_finite() && *w > 0.).unwrap_or(390.);
    let extra = v["lyricsExtra"].as_f64().unwrap_or(0.)
        .clamp(crate::size::MIN_EXTRA, crate::size::MAX_EXTRA);
    let look = Look { width, extra, lyrics: v["lyrics"].as_bool().unwrap_or(false) };
    Some(Spot { anchor, songs, look })
}

fn parse(text: &str) -> BTreeMap<String, Vec<Spot>> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(text) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(app, v)| {
            let mut places = vec![spot_parse(&v)?];
            if let Some(alts) = v["alts"].as_array() {
                places.extend(alts.iter().filter_map(spot_parse));
            }
            places.truncate(PLACES);
            Some((app, places))
        })
        .take(MAX_APPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BR: Anchor = Anchor { monitor: (0, 0), h: Axis::End, v: Axis::End };
    const TL: Anchor = Anchor { monitor: (0, 0), h: Axis::Start, v: Axis::Start };
    const CARD: Look = Look { width: 390., extra: 0., lyrics: false };
    const WIDE: Look = Look { width: 620., extra: 160., lyrics: true };

    // `count` songs 200 s apart, so each one counts.
    fn songs(s: &mut Spots, app: &str, anchor: Anchor, count: u32, t0: &mut Instant) -> bool {
        let mut reached = false;
        for _ in 0..count {
            *t0 += Duration::from_secs(200);
            reached |= s.played(app, anchor, CARD, *t0);
        }
        reached
    }

    #[test]
    fn an_album_in_one_place_makes_it_stick() {
        let mut s = Spots::default();
        let mut t = Instant::now();
        s.moved("wow.exe", BR, CARD);
        assert!(!songs(&mut s, "wow.exe", BR, CONFIDENT - 1, &mut t));
        assert!(!s.get("wow.exe").unwrap().confident());
        assert!(songs(&mut s, "wow.exe", BR, 1, &mut t));
        assert!(s.get("wow.exe").unwrap().confident());
        // Only reported once.
        assert!(!songs(&mut s, "wow.exe", BR, 1, &mut t));
    }

    #[test]
    fn skipping_through_songs_teaches_nothing() {
        let mut s = Spots::default();
        let t = Instant::now();
        for i in 0..40 {
            s.played("wow.exe", BR, CARD, t + Duration::from_secs(5 * i));
        }
        // Only the first song counted; the rest were skipped after 5 s.
        assert_eq!(s.get("wow.exe").unwrap().songs, 1);
    }

    #[test]
    fn a_small_nudge_is_the_same_place() {
        let float = |f: f64| Anchor { monitor: (0, 0), h: Axis::Gap { end: true, frac: f }, v: Axis::End };
        let mut s = Spots::default();
        let mut t = Instant::now();
        songs(&mut s, "chrome.exe", float(0.05), 10, &mut t);
        s.moved("chrome.exe", float(0.07), WIDE);
        let here = s.get("chrome.exe").unwrap();
        assert_eq!((here.songs, here.anchor, here.look), (10, float(0.07), WIDE));
        assert!(same_place(BR, BR) && !same_place(BR, TL));
        assert!(!same_place(float(0.05), float(0.2)));
        assert!(!same_place(BR, Anchor { monitor: (1920, 0), ..BR }));
    }

    #[test]
    fn moving_away_fades_trust_and_coming_back_resumes_it() {
        let mut s = Spots::default();
        let mut t = Instant::now();
        songs(&mut s, "wow.exe", BR, 30, &mut t);
        assert!(s.get("wow.exe").unwrap().confident());
        // Moved to the top-left: a fresh place, and the corner is no longer trusted.
        s.moved("wow.exe", TL, CARD);
        assert_eq!(s.get("wow.exe").unwrap().songs, 0);
        // Back to the corner: it keeps what it had (just under trust) and one song restores it.
        s.moved("wow.exe", BR, CARD);
        assert_eq!(s.get("wow.exe").unwrap().songs, CONFIDENT - 1);
        assert!(songs(&mut s, "wow.exe", BR, 1, &mut t));
        // The top-left is remembered too, with nothing earned.
        assert_eq!(s.apps["wow.exe"].len(), 2);
        // Keeps moving between many places: only the last few are kept.
        for x in 0..6 {
            s.moved("wow.exe", Anchor { monitor: (x * 1920, 0), ..BR }, CARD);
        }
        assert_eq!(s.apps["wow.exe"].len(), PLACES);
    }

    #[test]
    fn remember_panel_height_and_read_old_preferences() {
        let mut s = Spots::default();
        s.moved("one", TL, WIDE);
        s.moved("two", BR, CARD);
        let saved = to_json(&s.apps);
        assert_eq!(parse(&saved)["one"][0].look, WIDE);
        let mut old: serde_json::Value = serde_json::from_str(&saved).unwrap();
        old["one"].as_object_mut().unwrap().remove("lyricsExtra");
        assert_eq!(parse(&old.to_string())["one"][0].look.extra, 0.);
        for i in 0..100 { s.moved(&i.to_string(), BR, CARD); }
        assert_eq!(s.apps.len(), MAX_APPS);
    }

    #[test]
    fn names_and_file_round_trip() {
        assert_eq!(app_name(r"C:\Games\World of Warcraft\Wow.exe").as_deref(), Some("wow.exe"));
        assert_eq!(app_name(""), None);
        let mut s = Spots::default();
        let mut t = Instant::now();
        s.moved("wow.exe", BR, CARD);
        songs(&mut s, "wow.exe", BR, 1, &mut t);
        s.moved("wow.exe", TL, WIDE);
        let back = parse(&to_json(&s.apps));
        assert_eq!(back["wow.exe"], vec![
            Spot { anchor: TL, songs: 0, look: WIDE },
            Spot { anchor: BR, songs: 0, look: CARD },
        ]);
        // A file from before alternates reads as one place.
        let old = r#"{"k":{"monitor":[0,0],"h":"end","v":"end","songs":30,"width":390,"lyrics":false}}"#;
        assert_eq!(parse(old)["k"], vec![Spot { anchor: BR, songs: 30, look: CARD }]);
        assert_eq!(key("wow.exe"), key("wow.exe"));
        assert_ne!(key("wow.exe"), key("chrome.exe"));
        assert_eq!(key("wow.exe").len(), 16);
        assert!(!key("wow.exe").contains("wow"));
        assert!(parse("[1,2]").is_empty());
    }
}
