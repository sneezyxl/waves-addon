// Like the song that is playing, through the signed-in Spotify Desktop app: Waves finds
// Spotify's own "Add to Liked Songs" button for the now-playing song and invokes it, the same
// way search uses Spotify's own Play buttons. No Web API, no login.
//
// Safety rules:
// - Only the button inside Spotify's now-playing widget counts ("Now playing: <title> by …"),
//   and that widget must name the song Waves shows. Track rows elsewhere in Spotify have the
//   same button, so nothing is ever picked by position or guessed.
// - A song that is already saved is left alone. Waves never un-likes from a gesture.
use crate::search::Spotify;
use windows::{core::VARIANT, Win32::UI::Accessibility::*};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Added,
    Already,
    NoSpotify,
    NotFound,
    Failed,
}

impl Outcome {
    /// The notice the page shows.
    pub fn notice(self) -> &'static str {
        match self {
            Outcome::Added => "Added to Liked Songs",
            Outcome::Already => "Already in Liked Songs",
            Outcome::NoSpotify => "Open Spotify Desktop to like songs",
            Outcome::NotFound => "Couldn't find the like button in Spotify",
            Outcome::Failed => "Spotify didn't take the like. Try again.",
        }
    }
}

/// What a button's accessible name says about the playing song, or None for other buttons.
/// Spotify's newer layout shows "Add to Liked Songs" until saved, then "Add to playlist";
/// the older heart said "Save to Your Library" / "Remove from Your Library".
fn saved(name: &str) -> Option<bool> {
    let n = name.trim().to_lowercase();
    match n.as_str() {
        "add to liked songs" | "save to your library" | "save to liked songs" => Some(false),
        "add to playlist" | "remove from liked songs" | "remove from your library" => Some(true),
        _ => None,
    }
}

/// Whether a container's name is Spotify's now-playing widget for `title`.
fn now_playing(name: &str, title: &str) -> bool {
    let n = name.trim().to_lowercase();
    let t = title.trim().to_lowercase();
    n.starts_with("now playing") && (t.is_empty() || n.contains(&t))
}

pub fn run(spotify: Option<&Spotify>, title: &str) -> Outcome {
    let Some(s) = spotify else { return Outcome::NoSpotify };
    let Some(found) = find(s, title) else { return Outcome::NotFound };
    match found {
        (_, true) => Outcome::Already,
        (button, false) => unsafe {
            let Ok(invoke) = button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                else { return Outcome::Failed };
            if invoke.Invoke().is_err() { return Outcome::Failed; }
            Outcome::Added
        },
    }
}

// The one like button inside the now-playing widget, and whether the song is already saved.
fn find(s: &Spotify, title: &str) -> Option<(IUIAutomationElement, bool)> {
    let root = s.root()?;
    let buttons = s.condition(UIA_ControlTypePropertyId, VARIANT::from(UIA_ButtonControlTypeId.0))?;
    unsafe {
        let walker = s.client.ControlViewWalker().ok()?;
        let all = root.FindAll(TreeScope_Descendants, &buttons).ok()?;
        let mut hit = None;
        for i in 0..all.Length().ok()? {
            let Ok(el) = all.GetElement(i) else { continue };
            let Some(state) = saved(&el.CurrentName().unwrap_or_default().to_string()) else { continue };
            // Walk up a few levels looking for the now-playing widget.
            let mut up = walker.GetParentElement(&el).ok();
            let mut inside = false;
            for _ in 0..6 {
                let Some(parent) = up else { break };
                if now_playing(&parent.CurrentName().unwrap_or_default().to_string(), title) {
                    inside = true;
                    break;
                }
                up = walker.GetParentElement(&parent).ok();
            }
            if !inside { continue; }
            // Two matches means the layout isn't what we expect: do nothing.
            if hit.is_some() { return None; }
            hit = Some((el, state));
        }
        hit
    }
}

#[test]
fn reads_spotify_like_buttons() {
    assert_eq!(saved("Add to Liked Songs"), Some(false));
    assert_eq!(saved(" add to playlist "), Some(true));
    assert_eq!(saved("Remove from Your Library"), Some(true));
    assert_eq!(saved("Play"), None);
    assert!(now_playing("Now playing: Tides by North Pier", "Tides"));
    assert!(!now_playing("Now playing: Other by North Pier", "Tides"));
    assert!(!now_playing("Tides", "Tides"));
}
