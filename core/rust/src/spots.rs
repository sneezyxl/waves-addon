// A spot for each app: where the person keeps Waves while that app is in front, and how many
// songs have played there without Waves being moved. After about two albums in the same spot
// Waves is confident and goes there by itself whenever that app comes to the front.
//
// Only the app's exe name (like "wow.exe") is kept, in %APPDATA%\Waves\spots.json, never
// window titles or anything else. It never leaves the PC.
use crate::dock::{Anchor, Axis};
use std::{collections::BTreeMap, path::PathBuf};

/// Songs in one spot, without moving Waves, before it is trusted: about two albums.
pub const CONFIDENT: u32 = 24;
// Keep the file small: forget the least used apps beyond this many.
const MAX_APPS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub anchor: Anchor,
    pub songs: u32,
}

impl Spot {
    pub fn confident(&self) -> bool {
        self.songs >= CONFIDENT
    }
}

#[derive(Default)]
pub struct Spots {
    apps: BTreeMap<String, Spot>,
    persist: bool,
}

impl Spots {
    pub fn load(persist: bool) -> Spots {
        let apps = persist
            .then(path)
            .flatten()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        Spots { apps, persist }
    }

    pub fn get(&self, app: &str) -> Option<&Spot> {
        self.apps.get(app)
    }

    /// The person put Waves somewhere with `app` in front. A new place starts counting again.
    pub fn moved(&mut self, app: &str, anchor: Anchor) {
        let spot = self.apps.entry(app.to_owned()).or_insert(Spot { anchor, songs: 0 });
        if spot.anchor != anchor {
            *spot = Spot { anchor, songs: 0 };
        }
        self.save();
    }

    /// A new song started with `app` in front and Waves at `anchor`. Returns true when this
    /// song made the spot confident.
    pub fn played(&mut self, app: &str, anchor: Anchor) -> bool {
        let spot = self.apps.entry(app.to_owned()).or_insert(Spot { anchor, songs: 0 });
        if spot.anchor != anchor {
            *spot = Spot { anchor, songs: 0 };
        }
        spot.songs = spot.songs.saturating_add(1);
        let now = spot.songs == CONFIDENT;
        self.trim();
        self.save();
        now
    }

    fn trim(&mut self) {
        while self.apps.len() > MAX_APPS {
            let least = self.apps.iter().min_by_key(|(_, s)| s.songs).map(|(k, _)| k.clone());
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

/// The name to file an app under: its exe name in lower case, without the folder.
pub fn app_name(image_path: &str) -> Option<String> {
    let name = image_path.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    (!name.is_empty() && name.len() <= 128).then_some(name)
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("spots.json"))
}

fn axis_json(a: Axis) -> serde_json::Value {
    match a {
        Axis::Start => "start".into(),
        Axis::Center => "center".into(),
        Axis::End => "end".into(),
        Axis::Free(f) => ((f * 10000.).round() / 10000.).into(),
    }
}

fn axis_parse(v: &serde_json::Value) -> Option<Axis> {
    Some(match v.as_str() {
        Some("start") => Axis::Start,
        Some("center") => Axis::Center,
        Some("end") => Axis::End,
        Some(_) => return None,
        None => Axis::Free(v.as_f64().filter(|f| f.is_finite())?.clamp(0., 1.)),
    })
}

fn to_json(apps: &BTreeMap<String, Spot>) -> String {
    let map: serde_json::Map<String, serde_json::Value> = apps
        .iter()
        .map(|(app, s)| {
            let a = &s.anchor;
            let v = serde_json::json!({
                "monitor": [a.monitor.0, a.monitor.1],
                "h": axis_json(a.h),
                "v": axis_json(a.v),
                "songs": s.songs,
            });
            (app.clone(), v)
        })
        .collect();
    serde_json::Value::Object(map).to_string()
}

fn parse(text: &str) -> BTreeMap<String, Spot> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(text) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(app, v)| {
            let m = &v["monitor"];
            let coord = |i: usize| m[i].as_i64().and_then(|n| i32::try_from(n).ok());
            let anchor = Anchor { monitor: (coord(0)?, coord(1)?), h: axis_parse(&v["h"])?, v: axis_parse(&v["v"])? };
            let songs = v["songs"].as_u64().map_or(0, |n| n.min(u32::MAX as u64) as u32);
            Some((app, Spot { anchor, songs }))
        })
        .take(MAX_APPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BR: Anchor = Anchor { monitor: (0, 0), h: Axis::End, v: Axis::End };
    const TL: Anchor = Anchor { monitor: (0, 0), h: Axis::Start, v: Axis::Start };

    #[test]
    fn two_albums_in_one_spot_make_it_stick() {
        let mut s = Spots::default();
        s.moved("wow.exe", BR);
        for _ in 1..CONFIDENT {
            assert!(!s.played("wow.exe", BR));
        }
        assert!(!s.get("wow.exe").unwrap().confident());
        assert!(s.played("wow.exe", BR));
        assert!(s.get("wow.exe").unwrap().confident());
        // Only reported once.
        assert!(!s.played("wow.exe", BR));
    }

    #[test]
    fn moving_starts_the_count_again() {
        let mut s = Spots::default();
        for _ in 0..30 {
            s.played("chrome.exe", BR);
        }
        s.moved("chrome.exe", BR);
        assert_eq!(s.get("chrome.exe").unwrap().songs, 30);
        s.moved("chrome.exe", TL);
        assert_eq!(s.get("chrome.exe").unwrap(), &Spot { anchor: TL, songs: 0 });
        // A song while Waves sits somewhere else also starts over there.
        s.played("chrome.exe", BR);
        assert_eq!(s.get("chrome.exe").unwrap(), &Spot { anchor: BR, songs: 1 });
    }

    #[test]
    fn names_and_file_round_trip() {
        assert_eq!(app_name(r"C:\Games\World of Warcraft\Wow.exe").as_deref(), Some("wow.exe"));
        assert_eq!(app_name(""), None);
        let mut s = Spots::default();
        s.moved("wow.exe", BR);
        s.played("wow.exe", BR);
        let back = parse(&to_json(&s.apps));
        assert_eq!(back.get("wow.exe"), Some(&Spot { anchor: BR, songs: 1 }));
        assert!(parse("[1,2]").is_empty());
    }
}
