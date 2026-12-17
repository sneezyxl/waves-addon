#![windows_subsystem = "windows"]
mod media;
mod audio;
mod dock;
mod lyrics;
mod native;
mod page;
mod search;
mod size;
mod spotify_lyrics;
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
    Lyrics(u64,String,Option<Vec<serde_json::Value>>),
    Search(u64, serde_json::Value),
    Played(u64, bool, Option<String>),
    Refocus,
    SpotifyLyrics(spotify_lyrics::State),
    Dock(native::Placement),
    Fullscreen(bool),
}

// Waves sliding into its dock slot: from, to, when it started.
type Glide = ((i32, i32), (i32, i32), Instant);

struct Host {
    view: Option<WebView>,
    window: Window,
    proxy: EventLoopProxy<Action>,
    tx: Option<SyncSender<Request>>,
    epoch: u64,
    ready: bool,
    hidden: bool,
    locked: bool,
    connected: bool,
    idle: Option<Instant>,
    track: Option<(String,String)>,
    // Lyrics stay on across page rebuilds until the person turns them off.
    lyrics_on: bool,
    // Spotify Desktop's own lyrics, read while the lyrics pane is open.
    spotify_tx: Option<std::sync::mpsc::Sender<bool>>,
    spotify_wanted: bool,
    spotify_lines: spotify_lyrics::Timing,
    // Last known playback clock: position, playing, when it was received, duration.
    clock: (u64, bool, Instant, u64),
    // Window size the page needs and the size the person chose by dragging an edge.
    layout: size::Layout,
    // Where the person docked Waves and the outline that goes with it.
    dock: dock::Dock,
    glide: Option<Glide>,
    // Hidden because a fullscreen app is in front (only when the person turned that on).
    tucked: bool,
    tuck_on: std::sync::Arc<std::sync::atomic::AtomicBool>,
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
        self.spotify_lines.reset();
        if let Some(tx) = &self.spotify_tx { let _ = tx.send(on); }
    }

    fn position(&self) -> u64 {
        let (at, playing, when, duration) = self.clock;
        let now = if playing { at + when.elapsed().as_millis() as u64 } else { at };
        if duration > 0 { now.min(duration) } else { now }
    }

    // Keep Waves on its anchor after its size, the screen or the taskbar changed.
    fn place(&self) {
        let Some(anchor) = self.dock.anchor.filter(|_| !self.dock.moving) else { return };
        let (Some(work), Some(now)) = (native::work_area_at(anchor.monitor), native::window_rect(&self.window)) else { return };
        let (x, y) = anchor.place(now.width(), now.height(), work);
        if (x, y) != (now.left, now.top) {
            native::move_to(&self.window, x, y);
        }
    }

    // Read where the person left Waves, save it and reshape the outline to match.
    fn settle(&mut self) {
        let (Some((work, monitor)), Some(now)) = (native::work_area(&self.window), native::window_rect(&self.window)) else { return };
        if self.dock.settle(dock::Anchor::of(now, work, monitor)) {
            self.reshape();
        }
        self.place();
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
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    if !smoke && !native::first_instance() {
        return;
    }
    // The smoke test always starts from the default size and never writes preferences.
    let chosen = if smoke { size::Chosen::default() } else { size::Chosen::load() };
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Waves")
        .with_window_icon(Some(tao::window::Icon::from_rgba(
            include_bytes!(concat!(env!("OUT_DIR"),"/waves.rgba")).to_vec(),32,32
        ).unwrap()))
        .with_transparent(true)
        .with_inner_size(LogicalSize::new(chosen.width, 228.))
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
        connected: false,
        idle: None,
        track: None,
        lyrics_on: false,
        spotify_tx: None,
        spotify_wanted: false,
        spotify_lines: Default::default(),
        clock: (0, false, Instant::now(), 0),
        layout: size::Layout::new(chosen, !smoke),
        dock,
        glide: None,
        tucked: false,
        tuck_on: std::sync::Arc::new((!smoke && native::load_tuck()).into()),
    };
    if !smoke { native::watch_fullscreen(app.proxy.clone(), app.tuck_on.clone()); }
    app.place();
    if !smoke { app.spotify_tx = Some(spotify_lyrics::start(app.proxy.clone())); }
    app.show();
    let volume_tx=audio::start(app.proxy.clone());
    let lyric_tx=lyrics::start(app.proxy.clone());
    let search_tx=search::start(app.proxy.clone());
    let mut can_restore = false;
    let mut phase = 0;
    let mut deadline = None;
    events.run(move |event,_,flow| {
        match event {
            Event::WindowEvent {event:WindowEvent::CloseRequested,..} => {
                app.layout.save_now();
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {event:WindowEvent::Resized(size),..} => {
                native::shape(&app.window, app.dock.region);
                if !app.layout.sizing { app.place(); }
                if let Some(view)=&app.view {
                    let _=view.set_bounds(page::bounds(&app.window));
                }
                // Only a drag that started on an edge changes the size the person chose.
                if app.layout.sizing && native::left_button_down() {
                    if app.layout.dragged(size, app.window.scale_factor()) {
                        app.script("window.growLyrics?.()");
                    }
                } else {
                    app.layout.sizing = false;
                }
            }
            Event::UserEvent(Action::Page(n,msg)) if n == app.epoch => {
                if app.layout.sizing && !native::left_button_down() { app.layout.sizing = false; }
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
                "lyrics:on" => app.lyrics_on = true,
                "lyrics:off" => app.lyrics_on = false,
                "lyrics" if !smoke => {
                    if let Some((id,path))=&app.track {
                        if lyric_tx.try_send((n,id.clone(),path.clone())).is_err() {
                            app.script("lyricError('Busy. Reopen lyrics to retry.')");
                        }
                    } else { app.script("lyricError('Missing artist or title')"); }
                }
                s if s.starts_with("find:") && !smoke => {
                    let term=s[5..].trim();
                    if search::valid_term(term) && search_tx.try_send(search::Job::Find(n,term.to_owned())).is_err() {
                        app.script("notify('Search busy. Keep typing.')");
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
                "tuck:on" | "tuck:off" => {
                    let on = msg == "tuck:on";
                    app.tuck_on.store(on, std::sync::atomic::Ordering::Relaxed);
                    if !smoke { native::save_tuck(on); }
                }
                "backdrop:blur" => { native::backdrop(&app.window, true); if app.dock.set_glass(true) { app.reshape(); } }
                "backdrop:none" => { native::backdrop(&app.window, false); if app.dock.set_glass(false) { app.reshape(); } }
                s if smoke && s.starts_with("smoke-fail:") => {
                    let name: String = s[11..].chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(80).collect();
                    mark(&format!("fail{phase}-{name}"));
                }
                "drag" => { let _ = app.window.drag_window(); }
                "resize-end" => {
                    app.layout.sizing = false;
                    app.layout.settle(&app.window);
                }
                s if s.starts_with("resize:") => {
                    if let Some(edge) = size::edge(&s[7..]) {
                        if app.window.drag_resize_window(edge).is_ok() { app.layout.start(); }
                    }
                }
                s if s.starts_with("height:") => {
                    // height:<css px>:<1 when the lyrics pane can take extra height>
                    let mut parts = s[7..].split(':');
                    if let Some(Ok(height)) = parts.next().map(str::parse::<u32>) {
                        let grow = parts.next() == Some("1");
                        let zoom = if smoke && phase > 0 { 1.25 } else { 1.0 };
                        app.layout.fit(&app.window, height, grow, zoom);
                    }
                }
                "ready" if !app.ready => {
                    app.ready = true;
                    app.script(&app.dock.script());
                    let tuck = app.tuck_on.load(std::sync::atomic::Ordering::Relaxed);
                    app.script(&format!("window.setTuck?.({tuck})"));
                    app.window.set_visible(true);
                    if app.lyrics_on { app.script("window.resumeLyrics?.()"); }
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
            Event::UserEvent(Action::SpotifyLyrics(state)) if app.spotify_wanted && app.ready => match state {
                spotify_lyrics::State::Lines(page) => {
                    if let Some(id)=app.track.as_ref().map(|t| t.0.clone()) {
                        // Spotify's highlight shows up a moment after the line starts.
                        let at=app.position().saturating_sub(250);
                        let fresh=app.spotify_lines.update(&id,page,at,app.clock.3,Instant::now());
                        if let Some(rows)=fresh {
                            app.script("window.spotifyLyrics?.(true)");
                            app.media(Output::Event(lyrics::event(&id,rows)));
                        }
                    }
                }
                spotify_lyrics::State::Off(why) => {
                    app.spotify_lines.reset();
                    let closed=why==spotify_lyrics::CLOSED;
                    app.script(&format!("window.spotifyLyrics?.(false,{},{closed})",serde_json::json!(why)));
                }
            },
            // LRCLIB is only the fallback while Spotify's own lyrics are showing.
            Event::UserEvent(Action::Lyrics(..)) if app.spotify_lines.active() => {}
            Event::UserEvent(Action::Lyrics(n,id,lines)) if n==app.epoch && app.ready &&
                app.track.as_ref().is_some_and(|(current,_)| *current==id) => {
                match lines {
                    Some(rows) => app.media(Output::Event(lyrics::event(&id,rows))),
                    None => app.script("lyricError('LRCLIB unavailable. Reopen lyrics to retry.')"),
                }
            }
            Event::UserEvent(Action::Search(n,result)) if n==app.epoch => {
                app.script(&format!("window.searchResults?.({result})"));
            }
            Event::UserEvent(Action::Refocus) => {
                if let Some(view)=&app.view {
                    let _=view.focus();
                    app.script("window.refocusSearch?.()");
                }
            }
            Event::UserEvent(Action::Played(n,ok,uri)) if n==app.epoch => {
                if !ok {
                    // Spotify's Play button was not reachable. Open the result instead.
                    let opened=uri.is_some_and(|u| native::open_spotify(&u));
                    app.script(if opened { "notify('Opened in Spotify')" } else { "notify('Could not play that. Search again.')" });
                }
            }
            Event::UserEvent(Action::Media(n,output)) if n == app.epoch && !app.hidden => app.media(output),
            Event::UserEvent(Action::Key(c)) => app.command(c),
            Event::UserEvent(Action::ClickThrough) if app.view.is_some() => {
                if app.window.set_ignore_cursor_events(!app.locked).is_ok() {
                    app.locked = !app.locked;
                    app.script(if app.locked { "notify('Click-through on · Ctrl+Alt+W to unlock')" }
                        else { "notify('Click-through off')" });
                }
            }
            Event::UserEvent(Action::Dock(native::Placement::Moving)) => app.dock.moving = true,
            Event::UserEvent(Action::Dock(native::Placement::Preview(bits))) if app.dock.moving => {
                let sides = (bits != 0).then(|| dock::Sides::from_bits(bits));
                if app.dock.set_preview(sides) { app.reshape(); }
            }
            Event::UserEvent(Action::Dock(native::Placement::Settled)) => {
                let resized = std::mem::take(&mut app.layout.sizing);
                let slot = app.dock.preview.filter(|s| s.any() && !resized)
                    .and_then(|_| Some((native::work_area(&app.window)?.0, native::window_rect(&app.window)?)))
                    .map(|(work, now)| (now, dock::snap(now, work, native::reach(&app.window))));
                match slot {
                    // Let go near a slot: slide into it, then dock.
                    Some((now, to)) if to != now => {
                        app.glide = Some(((now.left, now.top), (to.left, to.top), Instant::now()));
                    }
                    _ => {
                        app.dock.moving = false;
                        app.dock.preview = None;
                        app.settle();
                    }
                }
            }
            Event::UserEvent(Action::Dock(native::Placement::Screen)) => app.place(),
            Event::UserEvent(Action::Fullscreen(busy)) => {
                if busy && app.view.is_some() && app.ready && !app.tucked {
                    app.tucked = true;
                    app.window.set_visible(false);
                } else if !busy && app.tucked {
                    app.tucked = false;
                    if app.view.is_some() { app.window.set_visible(true); }
                }
            }
            Event::UserEvent(Action::CanRestore) => can_restore = true,
            Event::UserEvent(Action::Hide) => {
                app.tucked = false;
                if app.view.is_some() { app.sleep(true); } else { app.show(); }
            }
            _ => {}
        }
        if app.idle.is_some_and(|at| Instant::now()>=at) { app.idle = None; if can_restore { app.sleep(false); } }
        if smoke && deadline.is_some_and(|at| Instant::now()>=at) {
            deadline = None;
            match phase {
                0 | 2 | 4 | 6 => {
                    assert!(native::has_webview(&app.window), "missing WebView container");
                    app.sleep(true);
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
        if app.dock.morph_due() { native::shape(&app.window, app.dock.region); }
        let mut frame = None;
        if let Some((from, to, start)) = app.glide {
            let t = start.elapsed().as_secs_f64() / dock::GLIDE.as_secs_f64();
            let (x, y) = dock::glide(from, to, t);
            native::move_to(&app.window, x, y);
            if t >= 1. {
                app.glide = None;
                app.dock.moving = false;
                app.dock.preview = None;
                app.settle();
                app.script("window.dockLanded?.()");
            } else {
                frame = Some(Instant::now() + Duration::from_millis(8));
            }
        }
        let wake = [deadline, app.idle, app.layout.save_at, app.dock.morph_at, frame].into_iter().flatten().min();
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
