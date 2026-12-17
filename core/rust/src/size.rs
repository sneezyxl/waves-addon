// The window follows the page's content height. When the lyrics pane is open the person can
// drag the window taller and the pane takes the extra room. Width is always theirs to drag.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalSize, PhysicalUnit, PixelUnit},
    window::{ResizeDirection, Window, WindowSizeConstraints},
};

pub const MIN_WIDTH: f64 = 320.;
// Wide enough to stretch across a screen edge as a banner (host.js switches layout at 720).
pub const MAX_WIDTH: f64 = 3840.;
const DEFAULT_WIDTH: f64 = 390.;
// Most height, in CSS px, that resizing can add to the lyrics pane.
pub const MAX_EXTRA: f64 = 480.;
// The lyrics pane (176 px) can shrink to about 60 px. host.js closes it at -100.
pub const MIN_EXTRA: f64 = -116.;
// Dragging this much taller with lyrics closed opens them.
const OPEN_LYRICS: f64 = 60.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chosen {
    pub width: f64,
    pub extra: f64,
}

impl Default for Chosen {
    fn default() -> Self {
        Chosen { width: DEFAULT_WIDTH, extra: 0. }
    }
}

impl Chosen {
    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("window.json"))
    }

    fn parse(text: &str) -> Chosen {
        let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let width = v["width"].as_f64().filter(|w| w.is_finite()).unwrap_or(DEFAULT_WIDTH);
        let extra = v["lyricsExtra"].as_f64().filter(|e| e.is_finite()).unwrap_or(0.);
        Chosen { width: width.clamp(MIN_WIDTH, MAX_WIDTH), extra: extra.clamp(MIN_EXTRA, MAX_EXTRA) }
    }

    pub fn load() -> Chosen {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map_or_else(Chosen::default, |t| Chosen::parse(&t))
    }

    fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let json = serde_json::json!({"width": self.width.round(), "lyricsExtra": self.extra.round()});
        let _ = std::fs::write(path, json.to_string());
    }
}

pub fn edge(name: &str) -> Option<ResizeDirection> {
    Some(match name {
        "n" => ResizeDirection::North,
        "s" => ResizeDirection::South,
        "e" => ResizeDirection::East,
        "w" => ResizeDirection::West,
        "ne" => ResizeDirection::NorthEast,
        "nw" => ResizeDirection::NorthWest,
        "se" => ResizeDirection::SouthEast,
        "sw" => ResizeDirection::SouthWest,
        _ => return None,
    })
}

pub struct Layout {
    chosen: Chosen,
    // Content height in CSS px and whether the lyrics pane can take extra height.
    natural: f64,
    grow: bool,
    zoom: f64,
    persist: bool,
    // Set when the page starts an edge drag, cleared when the button is released.
    pub sizing: bool,
    // Lyrics were already requested during this drag.
    asked: bool,
    pub save_at: Option<Instant>,
}

fn px(v: f64) -> Option<PixelUnit> {
    Some(PixelUnit::Physical(PhysicalUnit::new(v.round() as i32)))
}

impl Layout {
    pub fn new(chosen: Chosen, persist: bool) -> Layout {
        Layout { chosen, natural: 228., grow: false, zoom: 1., persist, sizing: false, asked: false, save_at: None }
    }

    fn height(&self) -> f64 {
        self.natural + if self.grow { self.chosen.extra } else { 0. }
    }

    pub fn start(&mut self) {
        self.sizing = true;
        self.asked = false;
    }

    // Apply the page's content height. The extra height goes to the lyrics pane.
    pub fn fit(&mut self, window: &Window, height: u32, grow: bool, zoom: f64) {
        self.natural = height.clamp(56, 540) as f64;
        self.grow = grow;
        self.zoom = zoom;
        if !grow && self.chosen.extra < 0. {
            // Lyrics closed after being dragged small. Reopen them at the normal size.
            self.chosen.extra = 0.;
            self.queue_save();
        }
        let scale = window.scale_factor();
        let tall = scale * zoom;
        let bottom = if grow { self.natural + MIN_EXTRA } else { self.natural };
        window.set_inner_size_constraints(WindowSizeConstraints::new(
            px(MIN_WIDTH * scale),
            px((bottom * tall).ceil()),
            px(MAX_WIDTH * scale),
            px(((self.natural + MAX_EXTRA) * tall).ceil()),
        ));
        // Mid-drag, the person's pointer sets the size.
        if !self.sizing { self.settle(window); }
    }

    // Snap the window to the height its content wants.
    pub fn settle(&self, window: &Window) {
        let tall = window.scale_factor() * self.zoom;
        let size = window.inner_size();
        let target = (self.height() * tall).ceil() as u32;
        if size.height != target {
            window.set_inner_size(PhysicalSize::new(size.width, target));
        }
    }

    // Record a size the person dragged to. Returns true when lyrics should open to fill it.
    pub fn dragged(&mut self, size: PhysicalSize<u32>, scale: f64) -> bool {
        let logical: LogicalSize<f64> = size.to_logical(scale);
        let added = logical.height / self.zoom - self.natural;
        let mut next = self.chosen;
        next.width = logical.width.clamp(MIN_WIDTH, MAX_WIDTH);
        if self.grow {
            next.extra = added.clamp(MIN_EXTRA, MAX_EXTRA);
        }
        if next != self.chosen {
            self.chosen = next;
            self.queue_save();
        }
        let open = !self.grow && !self.asked && added > OPEN_LYRICS;
        self.asked |= open;
        open
    }

    fn queue_save(&mut self) {
        if self.persist {
            self.save_at = Some(Instant::now() + Duration::from_millis(800));
        }
    }

    pub fn save_due(&mut self) {
        if self.save_at.is_some_and(|at| Instant::now() >= at) {
            self.save_now();
        }
    }

    pub fn save_now(&mut self) {
        if self.save_at.take().is_some() {
            self.chosen.save();
        }
    }
}

#[test]
fn saved_sizes_stay_in_range() {
    assert_eq!(Chosen::parse("not json"), Chosen::default());
    assert_eq!(Chosen::parse(r#"{"width":5000,"lyricsExtra":-400}"#), Chosen { width: MAX_WIDTH, extra: MIN_EXTRA });
    assert_eq!(Chosen::parse(r#"{"width":420,"lyricsExtra":120}"#), Chosen { width: 420., extra: 120. });
    assert!(edge("se").is_some() && edge("x").is_none());
}
