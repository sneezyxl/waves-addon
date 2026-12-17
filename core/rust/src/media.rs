use windows::Media::MediaPlaybackAutoRepeatMode as Repeat;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::{
    core::Result,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamReference},
};

fn spotify(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    matches!(
        id.as_str(),
        "spotify" | "spotify.exe" | "spotifyab.spotifymusic_zpdnekdrzrea0!spotify"
    ) || id.ends_with("\\spotify.exe")
}

fn select(manager: &Manager) -> Result<Option<Session>> {
    let sessions = manager.GetSessions()?;
    let mut found = None;
    for i in 0..sessions.Size()? {
        let s = sessions.GetAt(i)?;
        if spotify(&s.SourceAppUserModelId()?.to_string()) {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(s);
        }
    }
    Ok(found)
}

fn artwork(reference: IRandomAccessStreamReference) -> Result<Option<String>> {
    let stream = reference.OpenReadAsync()?.get()?;
    let size = stream.Size()?;
    if !(8..=2097152).contains(&size) {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    if reader.LoadAsync(size as u32)?.get()? != size as u32 {
        return Ok(None);
    }
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[255, 216, 255]) {
        "jpeg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12)==Some(b"WEBP") {
        "webp"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else {
        return Ok(None);
    };
    Ok(Some(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(bytes)
    )))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Toggle,
    Next,
    Prev,
    Seek(i64),
    Jump(i64),
    Shuffle,
    Repeat,
    Volume(u8),
    Mute,
}

pub fn parse(input: &str) -> Option<Control> {
    let v: Value = serde_json::from_str(input).ok()?;
    if v.as_object()?.len() != 2 {
        return None;
    }
    let p = v["payload"].as_object()?;
    match (v["type"].as_str()?, p.len()) {
        ("player_toggle_play", 0) => Some(Control::Toggle),
        ("player_next", 0) => Some(Control::Next),
        ("player_prev", 0) => Some(Control::Prev),
        ("player_seek", 1) => Some(Control::Seek(p.get("positionMs")?.as_i64().filter(|n| *n >= 0)?)),
        _ => None,
    }
}

fn position(raw: i64, stamp: i64, playing: bool, rate: f64, duration: i64) -> i64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let age = now
        .saturating_add(11644473600000)
        .saturating_sub(stamp / 10000);
    let advance = if playing && stamp > 0 && age > 0 {
        (age as f64 * rate) as i64
    } else {
        0
    };
    (raw / 10000).saturating_add(advance).clamp(0, duration)
}

#[derive(Default)]
pub struct Player {
    manager: Option<Manager>,
    key: Option<(String, String, String, String, i64)>,
    id: u64,
    retry: Option<Instant>,
    last_controls: Option<Value>,
    last_tick: Option<(i64, bool)>,
}

pub enum Output {
    Event(Value),
    Waiting,
    Rejected,
    Controls(Value),
}

impl Player {
    pub fn clear(&mut self) {
        self.manager = None;
        self.last_controls = None;
        self.key = None;
        self.last_tick = None;
        self.retry = None;
    }

    pub fn poll(&mut self, command: Option<Control>, mut emit: impl FnMut(Output)) {
        if !matches!(self.sample(command, &mut emit), Ok(true)) {
            self.clear();
            emit(Output::Waiting);
        }
    }

    fn sample(&mut self, command: Option<Control>, emit: &mut impl FnMut(Output)) -> Result<bool> {
        if self.manager.is_none() {
            self.manager = Some(Manager::RequestAsync()?.get()?);
        }
        let Some(s) = select(self.manager.as_ref().unwrap())? else {
            return Ok(false);
        };
        let media = s.TryGetMediaPropertiesAsync()?.get()?;
        let info = s.GetPlaybackInfo()?;
        let time = s.GetTimelineProperties()?;
        let duration = time.EndTime()?.Duration / 10000;
        let playing = match info.PlaybackStatus()? {
            Status::Playing => true,
            Status::Paused => false,
            _ => return Ok(false),
        };
        let rate = info
            .PlaybackRate()
            .and_then(|r| r.Value())
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(1.);
        let pos = position(
            time.Position()?.Duration,
            time.LastUpdatedTime()?.UniversalTime,
            playing,
            rate,
            duration.max(0),
        );
        let key = (
            s.SourceAppUserModelId()?.to_string(),
            media.Title()?.to_string(),
            media.Artist()?.to_string(),
            media.AlbumTitle()?.to_string(),
            duration,
        );
        if key.1.trim().is_empty() || duration <= 0 {
            return Ok(false);
        }
        let changed = self.key.as_ref() != Some(&key);
        let controls = info.Controls().ok();
        let shuffle = info.IsShuffleActive().and_then(|v|v.Value()).ok()
            .filter(|_|controls.as_ref().is_some_and(|v|v.IsShuffleEnabled().unwrap_or(false)));
        let repeat = info.AutoRepeatMode().and_then(|v|v.Value()).ok()
            .filter(|_|controls.as_ref().is_some_and(|v|v.IsRepeatEnabled().unwrap_or(false)));
        if let Some(c) = command {
            let accepted = (|| -> Result<bool> {
                match c {
                    Control::Shuffle => match shuffle {
                        Some(on) => s.TryChangeShuffleActiveAsync(!on)?.get(),
                        None => Ok(false),
                    },
                    Control::Repeat => match repeat {
                        Some(mode) => s.TryChangeAutoRepeatModeAsync(match mode {
                            Repeat::None => Repeat::List, Repeat::List => Repeat::Track, _ => Repeat::None,
                        })?.get(),
                        None => Ok(false),
                    },
                    Control::Volume(n) => crate::audio::change(Some(n)),
                    Control::Mute => crate::audio::change(None),
                    Control::Toggle => s.TryTogglePlayPauseAsync()?.get(),
                    Control::Next => s.TrySkipNextAsync()?.get(),
                    Control::Prev => s.TrySkipPreviousAsync()?.get(),
                    Control::Seek(_) if changed => Ok(false),
                    Control::Seek(n) | Control::Jump(n) => {
                        let target = if matches!(c, Control::Jump(_)) {
                            pos.saturating_add(n)
                        } else {
                            n
                        };
                        s.TryChangePlaybackPositionAsync(target.clamp(0, duration) * 10000)?
                            .get()
                    }
                }
            })();
            if !accepted.unwrap_or(false) {
                emit(Output::Rejected);
            }
        }
        if changed {
            self.id += 1;
            self.last_tick = None;
            self.retry = Some(Instant::now());
        }
        let id = self.id.to_string();
        if self.retry.is_some_and(|at| Instant::now() >= at) {
            let url = media.Thumbnail().and_then(artwork).ok().flatten();
            self.retry = url
                .is_none()
                .then(|| Instant::now() + Duration::from_secs(15));
            if changed || url.is_some() {
                emit(Output::Event(track(&id, &key.1, &key.2, &key.3, duration, url)));
            }
        }
        let state=json!({"shuffle":shuffle,"repeat":repeat.map(|v|v.0),"volume":crate::audio::read()});
        if self.last_controls.as_ref()!=Some(&state) || command.is_some() || changed {
            self.last_controls=Some(state.clone());
            emit(Output::Controls(state));
        }
        self.key = Some(key);
        if self.last_tick != Some((pos, playing)) {
            emit(Output::Event(tick(&id, pos, playing)));
            self.last_tick = Some((pos, playing));
        }
        Ok(true)
    }
}

#[test]
fn identity_and_commands() {
    assert!(spotify(r"C:\Music\Spotify.exe"));
    assert!(!spotify("notspotify.exe"));
    assert!(!spotify("chrome.exe"));
    assert_eq!(
        parse(r#"{"type":"player_next","payload":{"extra":1}}"#),
        None
    );
    assert_eq!(position(300000, 0, true, 1., 20), 20);
    assert_eq!(position(-1, 0, false, 1., 20), 0);
}

fn track(id: &str, title: &str, artist: &str, album: &str, duration: i64, url: Option<String>) -> Value {
    json!({"type":"track_updated","payload":{"trackId":id,"title":title,
        "artist":artist,"album":album,"durationMs":duration,"artworkUrl":url}})
}

fn tick(id: &str, position: i64, playing: bool) -> Value {
    json!({"type":"timeline_tick","payload":{"trackId":id,"positionMs":position,"playing":playing}})
}

#[test]
fn outgoing_contract() {
    let mut fixtures = crate::fixtures();
    assert_eq!(track("t1", "Tides", "North Pier", "Shore", 210000, None), fixtures.next().unwrap());
    assert_eq!(tick("t1", 12500, true), fixtures.next().unwrap());
}

#[test]
fn invalid_seek() {
    for n in ["-1", "1.5", "null", "true", "9223372036854775808"] {
        let msg = r#"{"type":"player_seek","payload":{"positionMs":VALUE}}"#.replace("VALUE", n);
        assert_eq!(parse(&msg), None);
    }
}
