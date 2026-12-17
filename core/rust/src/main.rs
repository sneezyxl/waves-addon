#![windows_subsystem = "windows"]
mod media;
mod native;
mod page;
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
}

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
        self.window.set_visible(false);
        self.view.take();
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
                self.script("deliver(null)");
            }
            Output::Waiting => {}
            Output::Rejected => self.script("notify('Unavailable in Spotify')"),
            Output::Event(v) => {
                if self.view.is_none() {
                    // Re-sample after the new page has installed its listener.
                    self.show();
                } else if self.ready {
                    self.connected = true;
                    self.idle = None;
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
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Waves")
        .with_inner_size(LogicalSize::new(390., 228.))
        .with_visible(false)
        .with_decorations(false)
        .with_resizable(false)
        .with_always_on_top(true)
        .build(&events)
        .unwrap();
    native::round(&window);
    let proxy = events.create_proxy();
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
    };
    app.show();
    let mut can_restore = false;
    let mut phase = 0;
    let mut deadline = None;
    events.run(move |event,_,flow| {
        match event {
            Event::WindowEvent {event:WindowEvent::CloseRequested,..} => {
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {event:WindowEvent::Resized(_),..} => native::round(&app.window),
            Event::UserEvent(Action::Page(n,msg)) if n == app.epoch => match msg.as_str() {
                "close" => { *flow = ControlFlow::Exit; return; }
                "drag" => { let _ = app.window.drag_window(); }
                s if s.starts_with("height:") => {
                    if let Ok(height) = s[7..].parse::<u32>() {
                        let zoom = if smoke && phase > 0 { 1.25 } else { 1.0 };
                        let scale = app.window.scale_factor() * zoom;
                        let size = app.window.inner_size();
                        let target = (height.clamp(228, 540) as f64 * scale).ceil() as u32;
                        if size.height != target {
                            app.window.set_inner_size(tao::dpi::PhysicalSize::new(size.width, target));
                        }
                    }
                }
                "ready" if !app.ready => {
                    app.ready = true;
                    app.window.set_visible(true);
                    if let Some(tx) = &app.tx {
                        let _ = tx.send(Request::Visible(n,true));
                    } else {
                        for v in fixtures().take(2) { app.media(Output::Event(v)); }
                        app.script(include_str!("layout-smoke.js"));
                    }
                }
                _ => if let Some(c) = media::parse(&msg) {
                    if smoke && c == Control::Toggle {
                        let label = if phase==0 { "visible" } else { "restored" };
                        mark(label);
                        deadline = Some(Instant::now()+Duration::from_secs(5));
                    } else { app.command(c); }
                }
            },
            Event::UserEvent(Action::Media(n,output)) if n == app.epoch && !app.hidden => app.media(output),
            Event::UserEvent(Action::Key(c)) => app.command(c),
            Event::UserEvent(Action::ClickThrough) if app.view.is_some() => {
                if app.window.set_ignore_cursor_events(!app.locked).is_ok() {
                    app.locked = !app.locked;
                    app.script(if app.locked { "notify('Click-through on · Ctrl+Alt+W to unlock')" }
                        else { "notify('Click-through off')" });
                }
            }
            Event::UserEvent(Action::CanRestore) => can_restore = true,
            Event::UserEvent(Action::Hide) => {
                if app.view.is_some() { app.sleep(true); } else { app.show(); }
            }
            _ => {}
        }
        if app.idle.is_some_and(|at| Instant::now()>=at) { app.idle = None; if can_restore { app.sleep(false); } }
        if smoke && deadline.is_some_and(|at| Instant::now()>=at) {
            deadline = None;
            match phase {
                0 => {
                    app.sleep(true);
                    mark("hidden");
                    deadline = Some(Instant::now()+Duration::from_secs(6));
                }
                1 => {
                    // Exercise fractional rounding on restore, even on 100% CI desktops.
                    app.window.set_inner_size(LogicalSize::new(390. * 1.25, 228. * 1.25));
                    app.show();
                    app.view.as_ref().unwrap().zoom(1.25).unwrap();
                }
                _ => { *flow = ControlFlow::Exit; return; }
            }
            phase += 1;
        }
        *flow = deadline.or(app.idle).map_or(ControlFlow::Wait,ControlFlow::WaitUntil);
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
