#![windows_subsystem = "windows"]
mod media;
mod motion;
mod audio;
mod bench;
mod dial;
mod dock;
mod like;
mod lyrics;
mod native;
mod page;
mod park;
mod search;
mod shelf;
mod size;
mod spots;
mod spotify_lyrics;
mod update;
mod worker;

use media::{Control, Output};
use std::{
    sync::mpsc::SyncSender,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowBuilderExtWindows,
    window::{Window, WindowBuilder},
};
use worker::Request;
use wry::WebView;

enum Action {
    Page(u64, String),
    Media(u64, Output),
    Key(Control),
    ClickThrough,
    Hide,
    CanRestore,
    Volume(u64, Option<u8>),
    LyricStatus,
    Lyrics(u64,String,Option<Vec<serde_json::Value>>,lyrics::Outcome,u128),
    Search(u64, serde_json::Value),
    Played(u64, bool, Option<String>),
    Shelf(u64, serde_json::Value),
    Liked(u64, like::Outcome),
    // The micro mode dial's page has loaded.
    DialReady,
    Refocus,
    SpotifyLyrics(spotify_lyrics::State),
    // Vocal/bass loudness from Spotify's audio during a timing benchmark.
    Bench(bench::Report),
    Dock(native::Placement),
    // The app now in front (its exe name), or None when it can't be read.
    Front(Option<String>),
    // A Waves Dev check finished.
    Update(update::Status),
    // The updated (or previous) player this one started did or didn't show its UI.
    Restarted(bool),
}

// Waves sliding into its dock slot: from, to, when it started.
type Glide = (motion::Motion, Instant);

struct Host {
    view: Option<WebView>,
    window: Window,
    proxy: EventLoopProxy<Action>,
    tx: Option<SyncSender<Request>>,
    epoch: u64,
    ready: bool,
    hidden: bool,
    locked: bool,
    // While click-through is on: the tile under the pointer takes the mouse for now.
    reachable: bool,
    connected: bool,
    idle: Option<Instant>,
    track: Option<(String,String)>,
    // Panel preference is separate from permission to query LRCLIB.
    show_lyrics: bool,
    reduce_motion: bool,
    // The next shape change comes from the page going idle or waking.
    idle_change: bool,
    lyrics_on: bool,
    // Spotify Desktop's own lyrics, read while the lyrics pane is open.
    spotify_tx: Option<std::sync::mpsc::Sender<bool>>,
    spotify_wanted: bool,
    spotify_lines: spotify_lyrics::Timing,
    // The person allowed LRCLIB lookups (remembered by the page), and the track last asked.
    lrclib_ok: bool,
    lrclib_asked: Option<String>,
    spotify_status: &'static str,
    lyric_status: Option<String>,
    // Last known playback clock: position, playing, when it was received, duration.
    clock: (u64, bool, Instant, u64),
    // Window size the page needs and the size the person chose by dragging an edge.
    layout: size::Layout,
    // Where the person docked Waves and the outline that goes with it.
    dock: dock::Dock,
    glide: Option<Glide>,
    // A spot for each app and the app in front now.
    spots: spots::Spots,
    front: Option<String>,
    // Set while Waves moves itself to an app's spot, so it isn't counted as the person's move.
    auto: Option<dock::Anchor>,
    song: String,
    // The ring of actions that opens around the held artwork tile.
    dial: dial::Dial,
    updates: Updates,
}

// Waves Dev in-app updates. See update.rs.
#[derive(Default)]
struct Updates {
    tx: Option<std::sync::mpsc::Sender<update::Job>>,
    on: bool,
    note: String,
    ready: Option<update::Build>,
    // The build the person said Later to. It is offered again on the next launch.
    later: Option<String>,
    // While the swapped-in player starts: the file it came from and whether it is a step back.
    restarting: Option<(std::path::PathBuf, bool)>,
    // Shown once the page is back after a failed restart.
    notice: Option<String>,
}

impl Host {
    fn show(&mut self) {
        self.epoch += 1;
        self.hidden = false;
        self.ready = false;
        self.idle = None;
        self.view = Some(
            page::create(&self.window, self.proxy.clone(), self.epoch).unwrap_or_else(|_| {
                native::alert("Cannot open the player. Check the Microsoft Edge WebView2 Runtime.");
                std::process::exit(1)
            }),
        );
    }

    fn sleep(&mut self, manual: bool) {
        self.layout.spring = None;
        self.layout.sizing = false;
        self.layout.save_now();
        self.dial.release();
        self.want_spotify(false);
        self.window.set_visible(false);
        self.view.take();
        self.track = None;
        self.epoch += 1;
        self.hidden = manual;
        self.ready = false;
        self.connected = false;
        self.idle = None;
        if manual {
            if let Some(tx) = &self.tx {
                let _ = tx.send(Request::Visible(self.epoch, false));
            }
        } else if let Some(tx) = &self.tx {
            let _ = tx.send(Request::Visible(self.epoch, true));
        }
    }

    fn want_spotify(&mut self, on: bool) {
        if self.spotify_wanted == on { return; }
        self.spotify_wanted = on;
        self.spotify_status = "waiting";
        self.lyric_status = None;
        self.spotify_lines.reset();
        if let Some(tx) = &self.spotify_tx { let _ = tx.send(on); }
    }

    fn position(&self) -> u64 {
        let (at, playing, when, duration) = self.clock;
        let now = if playing { at + when.elapsed().as_millis() as u64 } else { at };
        if duration > 0 { now.min(duration) } else { now }
    }

    // Read where the person left Waves, save it and reshape the outline to match.
    // Windows can deliver the last resize after the mouse button is up.
    // Sample the native client size once before fitting back to the anchor.
    fn finish_resize(&mut self) -> bool {
        if !std::mem::take(&mut self.layout.sizing) { return false; }
        self.layout.dragged(self.window.inner_size(), self.window.scale_factor());
        true
    }

    fn settle(&mut self) {
        let (Some((work, monitor)), Some(now)) = (native::work_area(&self.window), native::window_rect(&self.window)) else { return };
        if self.dock.settle(dock::Anchor::of(now, work, monitor)) {
            self.reshape();
        }
        self.fit_screen();
    }

    fn fit_screen(&self) {
        if !self.dock.moving || self.layout.sizing {
            self.layout.settle(&self.window, self.dock.anchor);
        }
    }

    fn look(&self) -> spots::Look {
        let chosen = self.layout.chosen;
        spots::Look { width: chosen.width, extra: chosen.extra, lyrics: self.show_lyrics }
    }

    // The person docked, moved or resized Waves: that is now the spot for the app in front.
    fn moved(&mut self) {
        if let (Some(front), Some(anchor)) = (&self.front, self.dock.anchor) {
            self.spots.moved(&spots::key(front), anchor, self.look());
        }
    }

    // A new song started: one more for the app's spot, if Waves is still where it was.
    fn new_song(&mut self, id: &str) {
        if id.is_empty() || id == self.song { return; }
        self.song = id.to_owned();
        // The reader deduplicates consecutive Off events across songs.
        // Keep that state until a page arrives, but never reuse old timing.
        if matches!(self.spotify_status, "synced" | "no timing") {
            self.spotify_status = "waiting";
        }
        self.lyric_status = None;
        if self.dock.moving || self.layout.sizing || self.hidden { return; }
        let (Some(front), Some(anchor)) = (self.front.clone(), self.dock.anchor) else { return };
        if self.spots.played(&spots::key(&front), anchor, self.look(), Instant::now()) {
            let name = front.trim_end_matches(".exe");
            self.script(&format!("notify({})", serde_json::json!(format!("Waves will keep this spot for {name}"))));
        }
    }

    // Another app came to the front: go to its spot once that spot is trusted.
    fn front(&mut self, app: Option<String>) {
        self.front = app;
        let Some(spot) = self.front.as_deref().and_then(|a| self.spots.get(&spots::key(a))).copied() else { return };
        if !spot.confident() || self.dock.moving || self.layout.sizing || !self.ready || self.hidden { return; }
        // Apply the app's preferred size, even if the last monitor clipped it.
        self.layout.chosen.width = spot.look.width.clamp(size::MIN_WIDTH, size::MAX_WIDTH);
        self.layout.chosen.extra = spot.look.extra;
        if self.show_lyrics != spot.look.lyrics {
            self.show_lyrics = spot.look.lyrics;
            self.script(&format!("window.setLyrics?.({})", self.show_lyrics));
        }
        self.fit_screen();
        if self.dock.anchor == Some(spot.anchor) { return; }
        let (Some((work, scale)), Some(now)) = (size::Layout::screen(&self.window, Some(spot.anchor)), native::window_rect(&self.window)) else { return };
        // Size the landing for the destination monitor, so the glide never overshoots a
        // smaller or differently scaled screen and there is no jump when it lands.
        let to = self.layout.frame(scale, work, Some(spot.anchor), now);
        self.dock.moving = true;
        self.auto = Some(spot.anchor);
        if self.dock.set_preview(Some(dock::Sides::of(&spot.anchor))) { self.reshape(); }
        let m = motion::Motion::new(now, to, (0., 0.), motion::DOCK, work);
        self.glide = Some((m, Instant::now()));
    }

    fn push_update(&self) {
        let u = &self.updates;
        let ready = u.ready.as_ref().filter(|b| u.later.as_deref() != Some(b.commit.as_str()));
        let previous = update::Files::here().is_some_and(|f| f.previous.is_file());
        let state = serde_json::json!({
            "build": update::short(update::COMMIT),
            "local": update::COMMIT.is_empty(),
            "on": u.on,
            "note": u.note,
            "ready": ready.map(|b| update::short(&b.commit)),
            "previous": previous && !update::COMMIT.is_empty(),
        });
        self.script(&format!("window.updateState?.({state})"));
    }

    fn set_updates(&mut self, on: bool) {
        let mut prefs = update::Prefs::load();
        prefs.enabled = Some(on);
        prefs.save();
        self.updates.on = on;
        if on && self.updates.tx.is_none() && !update::COMMIT.is_empty() {
            self.updates.tx = Some(update::start(self.proxy.clone(), true));
            self.updates.note = "Checking for a newer build".into();
        } else if !on {
            if let Some(tx) = self.updates.tx.take() { let _ = tx.send(update::Job::Stop); }
            self.updates.ready = None;
            self.updates.note = String::new();
        }
        self.push_update();
    }

    // Put the new (or previous) build in place, start it, and hand over once it shows its UI.
    fn restart(&mut self, back: bool) {
        if self.updates.restarting.is_some() { return; }
        let Some(files) = update::Files::here() else { return };
        let candidate = if back {
            if !files.previous.is_file() { self.script("notify('No previous build here')"); return; }
            files.previous.clone()
        } else {
            match &self.updates.ready {
                Some(b) if update::still_valid(&files.staged, b) => files.staged.clone(),
                _ => {
                    self.updates.ready = None;
                    self.push_update();
                    self.script("notify('Update not ready. Check again.')");
                    return;
                }
            }
        };
        if files.swap_in(&candidate).is_err() {
            self.script("notify('Cannot replace Waves here. Is the folder read-only?')");
            return;
        }
        self.layout.save_now();
        self.sleep(true);
        native::release_instance();
        self.updates.restarting = Some((candidate, back));
        update::launch(files.current, self.proxy.clone());
    }

    fn restarted(&mut self, ok: bool) -> bool {
        let Some((candidate, back)) = self.updates.restarting.take() else { return false };
        let mut prefs = update::Prefs::load();
        if ok {
            // After stepping back, don't offer the build just left until a newer one exists.
            if back { prefs.skip = Some(update::COMMIT.to_owned()); prefs.save(); }
            return true;
        }
        let restored = update::Files::here().is_some_and(|f| f.swap_back(&candidate).is_ok());
        if !back {
            if let Some(b) = self.updates.ready.take() { prefs.skip = Some(b.commit); prefs.save(); }
        }
        native::first_instance();
        self.updates.notice = Some(if restored {
            format!("That build didn't start. Still on {}", update::short(update::COMMIT))
        } else {
            "That build didn't start. Reopen Waves".into()
        });
        self.show();
        false
    }

    fn reshape(&self) {
        native::shape(&self.window, self.dock.region);
        self.script(&self.dock.script());
    }

    fn script(&self, script: &str) {
        if let Some(view) = &self.view {
            let _ = view.evaluate_script(script);
        }
    }

    fn lyric_report(&self) -> String {
        if !self.connected { return "Waiting for Spotify playback".into(); }
        if !self.spotify_wanted { return "Open lyrics to check sync".into(); }
        if self.track.is_none() { return "Missing track metadata".into(); }
        let mut report = format!("Spotify {}", self.spotify_status);
        if let Some(status) = &self.lyric_status {
            report.push_str(" · LRCLIB ");
            report.push_str(status);
        } else if !self.lyrics_on && self.spotify_status != "synced" {
            report.push_str(" · LRCLIB off");
        }
        report
    }

    fn command(&self, c: Control) {
        if let Some(tx) = &self.tx {
            if tx.try_send(Request::Command(c)).is_err() {
                self.script("notify('Player busy')");
            }
        }
    }

    fn media(&mut self, output: Output) {
        match output {
            Output::Waiting if self.connected => {
                self.connected = false;
                self.idle = Some(Instant::now() + Duration::from_secs(10));
                self.track=None;
                self.lyric_status = None;
                self.spotify_status = "waiting";
                self.script("deliver(null)");
            }
            Output::Waiting => {}
            Output::Rejected => self.script("notify('Unavailable in Spotify')"),
            Output::Controls(state) => self.script(&format!("window.setControls?.({state})")),
            Output::Event(v) => {
                if self.view.is_none() {
                    // Re-sample after the new page has installed its listener.
                    self.show();
                } else if self.ready {
                    self.connected = true;
                    self.idle = None;
                    if v["type"]=="timeline_tick" {
                        let p=&v["payload"];
                        self.clock=(p["positionMs"].as_u64().unwrap_or(0),p["playing"].as_bool().unwrap_or(false),Instant::now(),self.clock.3);
                    }
                    if v["type"]=="track_updated" {
                        let p=&v["payload"];
                        self.new_song(p["trackId"].as_str().unwrap_or(""));
                        self.clock.3=p["durationMs"].as_u64().unwrap_or(0);
                        self.track=lyrics::query(p).map(|q|(p["trackId"].as_str().unwrap_or("").to_owned(),q));
                    }
                    self.script(&format!("deliver({v})"));
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--park-guard") {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse().ok()) { park::run_guard(pid); }
        return;
    }
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    if !smoke && !native::first_instance() {
        return;
    }
    // The smoke test always starts from the default size and never writes preferences.
    let layout = if smoke { size::Layout::new(size::Chosen::default(), false) } else { size::Layout::load() };
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Waves")
        .with_window_icon(Some(tao::window::Icon::from_rgba(
            include_bytes!(concat!(env!("OUT_DIR"),"/waves.rgba")).to_vec(),32,32
        ).unwrap()))
        .with_transparent(true)
        .with_inner_size(LogicalSize::new(layout.chosen.width, 228.))
        .with_visible(false)
        .with_decorations(false)
        // tao keeps an invisible resize frame around undecorated windows with a shadow. The
        // rounded region starts at the window edge, so that frame showed as a light strip on
        // the left. Without the shadow the client area fills the whole window.
        .with_undecorated_shadow(false)
        // Edges resize the window. Double-clicking the header must not maximize it.
        .with_resizable(true)
        .with_maximizable(false)
        .with_always_on_top(true)
        .build(&events)
        .unwrap();
    let proxy = events.create_proxy();
    let dock = dock::Dock::load(!smoke);
    native::shape(&window, dock.region);
    native::hide_caption(&window);
    native::watch_placement(&window, proxy.clone());
    if !smoke {
        native::hotkeys(proxy.clone());
    }
    let mut app = Host {
        view: None,
        window,
        tx: (!smoke).then(|| worker::start(proxy.clone())),
        proxy,
        epoch: 0,
        ready: false,
        hidden: false,
        locked: false,
        reachable: false,
        connected: false,
        idle: None,
        track: None,
        show_lyrics: false,
        reduce_motion: false,
        idle_change: false,
        lyrics_on: false,
        spotify_tx: None,
        spotify_wanted: false,
        spotify_lines: Default::default(),
        lrclib_ok: false,
        lrclib_asked: None,
        spotify_status: "waiting",
        lyric_status: None,
        clock: (0, false, Instant::now(), 0),
        layout,
        dock,
        glide: None,
        spots: spots::Spots::load(!smoke),
        front: None,
        auto: None,
        song: String::new(),
        dial: Default::default(),
        updates: Default::default(),
    };
    if !smoke {
        let on = update::Files::here().is_some_and(|f| update::default_on(update::Prefs::load().enabled, &f.current));
        app.updates.on = on;
        if update::COMMIT.is_empty() { app.updates.note = "Local build. Updates come with main builds".into(); }
        else if on { app.updates.tx = Some(update::start(app.proxy.clone(), true)); }
    }
    if !smoke { native::watch_front(app.proxy.clone()); park::watch(); }
    app.fit_screen();
    if !smoke { app.spotify_tx = Some(spotify_lyrics::start(app.proxy.clone())); }
    app.show();
    let volume_tx=audio::start(app.proxy.clone());
    let lyric_tx=lyrics::start(app.proxy.clone());
    // Captures audio only between bench:on and bench:off (one benchmark song).
    let bench_tx=(!smoke).then(|| {
        let proxy=app.proxy.clone();
        bench::start(move |report| { let _=proxy.send_event(Action::Bench(report)); })
    });
    let capture_control = bench_tx.clone();
    let stop_capture = move || {
        if let Some(tx) = &capture_control { let _ = tx.try_send(false); }
    };
    let search_tx=search::start(app.proxy.clone());
    let mut can_restore = false;
    let mut phase = 0;
    let mut deadline = None;
    events.run(move |event,target,flow| {
        // Waves is closing: a Spotify it kept awake goes back to minimized.
        if matches!(event, Event::LoopDestroyed) { park::release(); }
        match event {
            Event::WindowEvent {event:WindowEvent::CloseRequested,window_id,..} if window_id == app.window.id() => {
                app.layout.save_now();
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {event:WindowEvent::Resized(size),window_id,..} if window_id == app.window.id() => {
                native::shape(&app.window, app.dock.region);
                // Keep Waves on its anchor and inside the screen whatever resized it, including
                // Windows rescaling it for a new DPI.
                if !app.layout.sizing && app.layout.spring.is_none() { app.fit_screen(); }
                if let Some(view)=&app.view {
                    let _=view.set_bounds(page::bounds(&app.window));
                }
                // Only a drag that started on an edge changes the size the person chose.
                if app.layout.sizing && native::left_button_down() {
                    app.layout.dragged(size, app.window.scale_factor());
                }
            }
            Event::UserEvent(Action::Page(n,msg)) if n == app.epoch => {
                match msg.as_str() {
                "close" => { app.layout.save_now(); *flow = ControlFlow::Exit; return; }
                "shuffle" => app.command(Control::Shuffle),
                "repeat" => app.command(Control::Repeat),
                "volume?" if app.connected && !smoke => {
                    let _ = volume_tx.try_send((n,None));
                }
                s if app.connected && !smoke && s.starts_with("volume:") => {
                    if let Ok(level @ 0..=100)=s[7..].parse::<u8>() {
                        if volume_tx.try_send((n,Some(level))).is_err() {
                            app.script("notify('Volume busy. Try again.')");
                        }
                    }
                }
                // The page's idle state changes next; its height message follows.
                "state:idle" | "state:active" => app.idle_change = true,
                "motion:reduce" => app.reduce_motion = true,
                "motion:normal" => app.reduce_motion = false,
                "pane:on" | "pane:off" => {
                    app.show_lyrics = msg == "pane:on";
                    if !app.dock.moving && !app.layout.sizing { app.moved(); }
                }
                "lyrics:on" => app.lyrics_on = true,
                "lyrics:off" => app.lyrics_on = false,
                "bench:on" | "bench:off" => if let Some(tx)=&bench_tx { let _=tx.try_send(msg == "bench:on"); },
                s if s.starts_with("bench:save:") => {
                    let saved = bench::save(&s["bench:save:".len()..]).map(|p| p.display().to_string());
                    app.script(&format!("window.benchSaved && benchSaved({})", serde_json::json!(saved)));
                }
                "lrclib:allow" => app.lrclib_ok = true,
                "lrclib:deny" => { app.lrclib_ok = false; app.lrclib_asked = None; }
                "lyrics" if !smoke => {
                    if let Some((id,path))=&app.track {
                        if lyric_tx.try_send((n,id.clone(),path.clone())).is_err() {
                            app.lyric_status = Some("busy".into());
                            app.script("lyricError('Busy. Reopen lyrics to retry.')");
                        } else {
                            app.lyric_status = Some("loading".into());
                        }
                    } else { app.script("lyricError('Missing artist or title')"); }
                }
                s if s.starts_with("find:") && !smoke => {
                    let term=s[5..].trim();
                    if search::valid_term(term) && search_tx.try_send(search::Job::Find(n,term.to_owned())).is_err() {
                        app.script("notify('Search busy. Keep typing.')");
                    }
                }
                s if s.starts_with("filter:") && !smoke => {
                    let id=s[7..].trim();
                    if !id.is_empty() && id.len()<=32 && id.bytes().all(|b|b.is_ascii_alphabetic())
                        && search_tx.try_send(search::Job::Filter(n,id.to_owned())).is_err() {
                        app.script("notify('Search busy. Try again.')");
                    }
                }
                s if s.starts_with("like:") && !smoke => {
                    let title = s[5..].trim();
                    if title.chars().count() <= 300 && search_tx.try_send(search::Job::Like(n, title.to_owned())).is_err() {
                        app.script("notify('Spotify is busy. Try again.')");
                    }
                }
                s if s.starts_with("shelf:") && !smoke => {
                    if let Some(want)=shelf::want(&s[6..]) {
                        if search_tx.try_send(search::Job::Shelf(n,want)).is_err() {
                            app.script("notify('Spotify is busy. Try again.')");
                        }
                    }
                }
                s if s.starts_with("pick:") && !smoke => {
                    if let Some((i,id))=s[5..].split_once(':') {
                        if let Ok(i)=i.parse::<usize>() {
                            if search_tx.try_send(search::Job::Pick(n,i,id.to_owned())).is_err() {
                                app.script("notify('Spotify is busy. Try again.')");
                            }
                        }
                    }
                }
                s if s.starts_with("play:") && !smoke => {
                    if let Some((i,id))=s[5..].split_once(':') {
                        if let Ok(i)=i.parse::<usize>() {
                            if search_tx.try_send(search::Job::Play(n,i,id.to_owned())).is_err() {
                                app.script("notify('Search busy. Try again.')");
                            }
                        }
                    }
                }
                s if s.starts_with("spotify:") && !smoke => {
                    if !native::open_spotify(&s[8..]) { app.script("notify('Could not open Spotify')"); }
                }
                "spotify-lyrics:on" if !smoke => app.want_spotify(true),
                "spotify-lyrics:off" => app.want_spotify(false),
                "backdrop:blur" => { native::backdrop(&app.window, true); if app.dock.set_glass(true) { app.reshape(); } }
                "backdrop:none" => { native::backdrop(&app.window, false); if app.dock.set_glass(false) { app.reshape(); } }
                s if smoke && s.starts_with("smoke-fail:") => {
                    let name: String = s[11..].chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(80).collect();
                    mark(&format!("fail{phase}-{name}"));
                }
                "update:check" if !smoke => {
                    if let Some(tx) = &app.updates.tx {
                        app.updates.later = None;
                        app.updates.note = "Checking for a newer build".into();
                        let _ = tx.send(update::Job::Check);
                        app.push_update();
                    }
                }
                "update:on" if !smoke => app.set_updates(true),
                "update:off" if !smoke => app.set_updates(false),
                "update:later" => {
                    app.updates.later = app.updates.ready.as_ref().map(|b| b.commit.clone());
                    app.push_update();
                }
                "update:restart" if !smoke => app.restart(false),
                "update:previous" if !smoke => app.restart(true),
                "drag" => { let _ = app.window.drag_window(); }
                "dial:warm" if !smoke => app.dial.warm(target, app.proxy.clone()),
                s if s.starts_with("dial:open:") => {
                    if let Some(angles) = app.dial.open(&app.window, &s[10..]) {
                        app.script(&format!("window.dialRing?.({})", serde_json::json!(angles)));
                    }
                }
                s if s.starts_with("dial:aim:") => {
                    if let Some((x, y)) = s[9..].split_once(',') {
                        if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) { app.dial.aim(x, y); }
                    }
                }
                s if s.starts_with("dial:pick:") => app.dial.pick(s[10..].parse::<usize>().ok()),
                s if s.starts_with("dial:close:") => app.dial.close(s[11..].parse::<usize>().ok()),
                "reset-lyric-height" => app.layout.lyric_height = None,
                "resize-end" => {
                    if !app.dock.moving {
                        app.finish_resize();
                        app.fit_screen();
                    }
                }
                s if s.starts_with("resize:") => {
                    if let Some(edge) = size::edge(&s[7..]) {
                        let side = matches!(&s[7..], "e" | "w");
                        app.layout.start(side);
                        app.layout.corner = s[7..].len() == 2;
                        app.layout.from_top = s[7..].starts_with('n');
                        if app.window.drag_resize_window(edge).is_err() {
                            app.layout.sizing = false;
                            app.script("window.endResize?.()");
                        }
                    }
                }
                s if s.starts_with("height:") => {
                    // Private page measurement: height:<css px>:<0 fixed | 1 lyrics | 2 library | 3 wide lyrics | 4 wide player>[:art]
                    let mut parts = s[7..].split(':');
                    if let Some(Ok(height)) = parts.next().map(str::parse::<u32>) {
                        let pane = parts.next();
                        let wide_lyrics = pane == Some("3");
                        let grow = pane == Some("1") || wide_lyrics;
                        let library = pane == Some("2");
                        let zoom = if smoke && phase > 0 { 1.25 } else { 1.0 };
                        // Animate pane expansion only. Direct manipulation follows
                        // the pointer, and screen corrections take effect immediately.
                        let artwork_only = parts.next() == Some("art");
                        let calm = !app.reduce_motion && !app.dock.moving && !app.layout.sizing && app.ready && app.connected;
                        let idle_change = std::mem::take(&mut app.idle_change);
                        if app.layout.artwork_only != artwork_only {
                            app.layout.artwork_only = artwork_only;
                            // Going idle or waking springs; the person's own tile switch is instant.
                            if idle_change && calm { app.layout.spring_from(&app.window); }
                            else { app.layout.spring = None; }
                        } else if (app.layout.grow != grow || app.layout.library != library) && calm {
                            app.layout.spring_from(&app.window);
                        }
                        app.layout.wide_lyrics = wide_lyrics;
                        app.layout.wide_player = pane == Some("4");
                        app.layout.library = library;
                        app.layout.fit(height, grow, zoom);
                        app.fit_screen();
                    }
                }
                "ready" if !app.ready => {
                    app.ready = true;
                    if !smoke {
                        let plans = bench::cache();
                        if !plans.is_empty() {
                            app.script(&format!("window.restoreTiming?.({})", serde_json::json!(plans)));
                        }
                    }
                    app.script(&app.dock.script());
                    // The smoke test checks the full player; nobody hovers it in CI.
                    if smoke { app.script("window.setIdleMode?.(false)"); }
                    app.window.set_visible(true);
                    if let Ok(id) = std::env::var("WAVES_DEV_READY") {
                        if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
                            let path = std::env::temp_dir().join(format!("waves-{id}.ready"));
                            let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(path);
                        }
                    }
                    if app.show_lyrics {
                        app.script(&format!("window.resumeLyrics?.({})", app.lyrics_on));
                    }
                    app.push_update();
                    if let Some(text) = app.updates.notice.take() {
                        app.script(&format!("notify({})", serde_json::json!(text)));
                    }
                    if let Some(tx) = &app.tx {
                        let _ = tx.send(Request::Visible(n,true));
                    } else {
                        for v in fixtures().take(3) { app.media(Output::Event(v)); }
                        app.script(include_str!("layout-smoke.js"));
                    }
                }
                _ => if let Some(c) = media::parse(&msg) {
                    if smoke && c == Control::Toggle {
                        mark(&format!("visible{phase}"));
                        deadline = Some(Instant::now()+Duration::from_secs(5));
                    } else { app.command(c); }
                }
            }},
            Event::UserEvent(Action::Volume(n,level)) if n==app.epoch && app.connected => {
                app.script(&format!("setSpotifyVolume({})",serde_json::json!(level)));
            }
            Event::UserEvent(Action::LyricStatus) if app.ready && !app.hidden => {
                app.script(&format!("notify({})", serde_json::json!(app.lyric_report())));
            }
            Event::UserEvent(Action::SpotifyLyrics(state)) if app.spotify_wanted && app.ready => match state {
                spotify_lyrics::State::Lines(page) => {
                    if let Some(id)=app.track.as_ref().map(|t| t.0.clone()) {
                        if matches!(app.spotify_status, "minimized" | "unavailable") {
                            app.spotify_status = "waiting";
                        }
                        // Spotify's highlight shows up a moment after the line starts.
                        let at=app.position().saturating_sub(250);
                        use spotify_lyrics::SyncUpdate;
                        match app.spotify_lines.observe(&id,page,at,app.clock.3,Instant::now()) {
                            SyncUpdate::Show(rows) => {
                                app.spotify_status = "synced";
                                app.lyric_status = None;
                                app.script("window.spotifyLyrics?.(true)");
                                app.media(Output::Event(lyrics::event(&id,rows)));
                            }
                            SyncUpdate::Fallback => {
                                app.spotify_status = "no timing";
                                app.script("window.spotifyLyrics?.(false)");
                            }
                            SyncUpdate::Keep => {}
                        }
                        // With the person's permission, fetch LRCLIB's timed lines once per
                        // song so lines start and end on time.
                        if app.lrclib_ok && !smoke && app.spotify_lines.synced(&id) &&
                            app.lrclib_asked.as_deref()!=Some(id.as_str()) {
                            if let Some((_,path))=app.track.as_ref().filter(|t| t.0==id) {
                                if lyric_tx.try_send((app.epoch,id.clone(),path.clone())).is_ok() {
                                    app.lrclib_asked=Some(id.clone());
                                }
                            }
                        }
                    }
                }
                spotify_lyrics::State::Off(why) => {
                    app.spotify_lines.reset();
                    app.spotify_status = if why == spotify_lyrics::MINIMIZED { "minimized" } else { "unavailable" };
                    let closed=why==spotify_lyrics::CLOSED;
                    app.script(&format!("window.spotifyLyrics?.(false,{},{closed})",serde_json::json!(why)));
                }
            },
            // While Spotify's own lyrics show, LRCLIB only supplies timing.
            Event::UserEvent(Action::Lyrics(n,id,lines,outcome,ms)) if n==app.epoch && app.ready &&
                app.spotify_wanted && app.spotify_lines.synced(&id) => {
                app.lyric_status = Some(format!("{} ({} ms, timing only)", outcome.label(), ms));
                if let Some(rows)=lines {
                    if let Some(out)=app.spotify_lines.set_reference(&id,&rows,app.clock.3) {
                        app.media(Output::Event(lyrics::event(&id,out)));
                    }
                }
            }
            // Discard late results after closing the pane or restoring Spotify sync.
            Event::UserEvent(Action::Lyrics(n,id,lines,outcome,ms)) if n==app.epoch && app.ready &&
                app.spotify_wanted && app.lyrics_on && !app.spotify_lines.synced(&id) &&
                app.track.as_ref().is_some_and(|(current,_)| *current==id) => {
                app.lyric_status = Some(format!("{} ({} ms)", outcome.label(), ms));
                match lines {
                    Some(rows) => app.media(Output::Event(lyrics::event(&id,rows))),
                    None => app.script("lyricError('LRCLIB unavailable. Reopen lyrics to retry.')"),
                }
            }
            Event::UserEvent(Action::Search(n,result)) if n==app.epoch => {
                app.script(&format!("window.searchResults?.({result})"));
            }
            Event::UserEvent(Action::Shelf(n,result)) if n==app.epoch => {
                app.script(&format!("window.shelfItems?.({result})"));
            }
            Event::UserEvent(Action::Refocus) => {
                if let Some(view)=&app.view {
                    let _=view.focus();
                    app.script("window.refocusSearch?.()");
                }
            }
            Event::UserEvent(Action::Liked(n,outcome)) if n==app.epoch => {
                app.script(&format!("window.liked?.({})", serde_json::json!(outcome.notice())));
            }
            Event::UserEvent(Action::DialReady) => app.dial.loaded(),
            Event::UserEvent(Action::Played(n,ok,uri)) if n==app.epoch => {
                if !ok {
                    // Spotify's Play button was not reachable. Open the result instead.
                    let opened=uri.is_some_and(|u| native::open_spotify(&u));
                    app.script(if opened { "notify('Opened in Spotify')" } else { "notify('Could not play that. Search again.')" });
                }
            }
            Event::UserEvent(Action::Bench(report)) if app.ready => {
                app.script(&format!("window.benchFrames && benchFrames({})",
                    serde_json::json!({"frames": report.frames, "ago": report.ago_ms, "taps": report.taps_ago_ms, "first": report.first_frame})));
            }
            Event::UserEvent(Action::Media(n,output)) if n == app.epoch && !app.hidden => app.media(output),
            Event::UserEvent(Action::Key(c)) => app.command(c),
            Event::UserEvent(Action::ClickThrough) if app.view.is_some() => {
                if app.window.set_ignore_cursor_events(!app.locked).is_ok() {
                    app.locked = !app.locked;
                    app.reachable = false;
                    app.script(if app.locked { "notify('Click-through on · Ctrl+Alt+W to unlock')" }
                        else { "notify('Click-through off')" });
                }
            }
            Event::UserEvent(Action::Dock(native::Placement::Moving)) => {
                app.layout.spring = None;
                app.glide = None;
                app.auto = None;
                app.dock.moving = true;
            }
            Event::UserEvent(Action::Dock(native::Placement::Preview(bits))) if app.dock.moving => {
                let sides = (bits != 0).then(|| dock::Sides::from_bits(bits));
                if app.dock.set_preview(sides) { app.reshape(); }
            }
            Event::UserEvent(Action::Dock(native::Placement::Settled)) => {
                let resized = app.finish_resize();
                app.script("window.endResize?.()");
                // A throw picks its slot from where it would coast to, so a quick flick
                // toward a corner docks there. A slow drop behaves as before.
                let velocity = if resized || app.reduce_motion { (0., 0.) } else { native::release_velocity() };
                let slot = (!resized && !native::alt_down())
                    .then(|| Some((native::work_area(&app.window)?.0, native::window_rect(&app.window)?)))
                    .flatten()
                    .and_then(|(work, now)| {
                        let reach = native::reach(&app.window);
                        let fitted = app.layout.frame(app.window.scale_factor(), work, None, now);
                        let (to, carry) = motion::landing(fitted, work, reach, velocity);
                        let sides = dock::Sides::landing(to, work, reach);
                        sides.any().then_some((now, to, sides, work, carry))
                    });
                match slot {
                    // Let go near a slot, or thrown toward one: spring into it, then dock.
                    Some((now, to, sides, work, carry)) if to != now => {
                        if app.dock.set_preview(Some(sides)) { app.reshape(); }
                        let m = motion::Motion::new(now, to, carry, motion::DOCK, work);
                        app.glide = Some((m, Instant::now()));
                    }
                    _ => {
                        app.dock.moving = false;
                        app.dock.preview = None;
                        app.settle();
                        app.moved();
                    }
                }
            }
            Event::UserEvent(Action::Dock(native::Placement::Screen)) => {
                app.layout.spring = None;
                app.fit_screen();
            }
            Event::UserEvent(Action::Front(front)) => app.front(front),
            Event::UserEvent(Action::CanRestore) => can_restore = true,
            Event::UserEvent(Action::Update(status)) if app.updates.on => {
                match status {
                    update::Status::Ready(build) => {
                        app.updates.note = format!("Update ready: {}", update::short(&build.commit));
                        app.updates.ready = Some(build);
                    }
                    update::Status::UpToDate => {
                        app.updates.note = "Up to date".into();
                        app.updates.ready = None;
                    }
                    update::Status::Failed(why) => app.updates.note = why.into(),
                }
                if app.ready { app.push_update(); }
            }
            Event::UserEvent(Action::Restarted(ok)) => {
                if app.restarted(ok) { *flow = ControlFlow::Exit; return; }
            }
            Event::UserEvent(Action::Hide) if app.updates.restarting.is_some() => {}
            Event::UserEvent(Action::Hide) => {
                if app.view.is_some() { stop_capture(); app.sleep(true); } else { app.show(); }
            }
            _ => {}
        }
        if app.idle.is_some_and(|at| Instant::now()>=at) { app.idle = None; if can_restore { stop_capture(); app.sleep(false); } }
        if smoke && deadline.is_some_and(|at| Instant::now()>=at) {
            deadline = None;
            match phase {
                0 | 2 | 4 | 6 => {
                    assert!(native::has_webview(&app.window), "missing WebView container");
                    stop_capture(); app.sleep(true);
                    assert!(!native::has_webview(&app.window), "orphaned WebView container");
                    mark(&format!("hidden{phase}"));
                    deadline = Some(Instant::now()+Duration::from_secs(6));
                }
                1 | 3 | 5 | 7 => {
                    // Exercise fractional rounding on restore, even on 100% CI desktops.
                    app.window.set_inner_size(LogicalSize::new(390. * 1.25, 228. * 1.25));
                    app.show();
                    app.view.as_ref().unwrap().zoom(1.25).unwrap();
                }
                _ => { *flow = ControlFlow::Exit; return; }
            }
            phase += 1;
        }
        app.layout.save_due();
        if app.dock.morph_due(app.reduce_motion) { native::shape(&app.window, app.dock.region); }
        let mut frame = None;
        if let Some((m, start)) = app.glide {
            let t = if app.reduce_motion { m.end } else { start.elapsed().as_secs_f64() };
            let r = m.at(t);
            // Always set the size too: crossing monitors mid-glide, Windows rescales the
            // window for the new DPI, and this keeps the planned size instead.
            native::place_sized(&app.window, r.left, r.top, r.width(), r.height());
            if m.done(t) {
                app.glide = None;
                app.dock.moving = false;
                app.dock.preview = None;
                if let Some(anchor) = app.auto.take() {
                    // Keep the app's anchor exactly, so its song count carries on.
                    if app.dock.settle(anchor) { app.reshape(); }
                    app.fit_screen();
                } else {
                    app.settle();
                    app.moved();
                }
            } else {
                frame = Some(Instant::now() + Duration::from_millis(8));
            }
        }
        if let Some((_, start)) = app.layout.spring {
            if app.reduce_motion || app.dock.moving || app.layout.spring_done(app.window.scale_factor(), start.elapsed().as_secs_f64()) {
                app.layout.spring = None;
            } else {
                frame = Some(Instant::now() + Duration::from_millis(16));
            }
            app.fit_screen();
        }
        // Click-through stays on for everything except the artwork tile under the pointer: with
        // the pointer on the tile it takes the mouse for gestures, and clicks anywhere else keep
        // going to the app behind. Checked every 60 ms only while both are true.
        if app.locked && app.view.is_some() {
            let tile = app.layout.artwork_only;
            let over = tile && native::cursor_over(&app.window);
            // Never turn click-through back on mid-gesture.
            let want = over || (app.reachable && native::left_button_down());
            if want != app.reachable && app.window.set_ignore_cursor_events(!want).is_ok() {
                app.reachable = want;
            }
            if tile {
                let next = Instant::now() + Duration::from_millis(60);
                frame = Some(frame.map_or(next, |f| f.min(next)));
            }
        }
        app.dial.tick(Instant::now());
        let wake = [deadline, app.idle, app.layout.save_at, app.dock.morph_at, frame, app.dial.hide_at, app.dial.drop_at].into_iter().flatten().min();
        *flow = wake.map_or(ControlFlow::Wait,ControlFlow::WaitUntil);
    });
}

fn fixtures() -> impl Iterator<Item = serde_json::Value> {
    include_str!("../../../docs/CONTRACT.md")
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|line| serde_json::from_str(line).unwrap())
}

#[test]
fn contract_commands() {
    let commands: Vec<_> = fixtures()
        .filter_map(|v| media::parse(&v.to_string()))
        .collect();
    assert_eq!(
        commands,
        [
            Control::Toggle,
            Control::Next,
            Control::Prev,
            Control::Seek(30000)
        ]
    );
}

fn mark(label: &str) {
    use std::fs::OpenOptions;
    OpenOptions::new().write(true).create_new(true).open(label).unwrap();
}
