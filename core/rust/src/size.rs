// The window follows the page's content height. When the lyrics pane is open the person can
// drag the window taller and the pane takes the extra room. Width is always theirs to drag.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use crate::dock::{Anchor, Rect};
use tao::{
    dpi::{LogicalSize, PhysicalSize, PhysicalUnit, PixelUnit},
    window::{ResizeDirection, Window, WindowSizeConstraints},
};

pub const MIN_WIDTH: f64 = 280.;
// Wide enough to stretch across a screen edge as a banner (host.js switches layout at 720).
pub const MAX_WIDTH: f64 = 3840.;
const DEFAULT_WIDTH: f64 = 390.;
// Most height, in CSS px, that resizing can add to the lyrics pane.
pub const MAX_EXTRA: f64 = 480.;
// The lyrics pane (176 px) can shrink to about 60 px.
pub const MIN_EXTRA: f64 = -116.;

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
}

// Only explicit user choices belong in window.json. App-specific looks, screen
// constraints and temporary panels may change the live layout before a save.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Preferences {
    player: Chosen,
    // (measured default, chosen height) in logical pixels. A short drawer
    // must not reopen with a height learned from a different layout.
    library: Option<(u32, f64)>,
}

impl Preferences {
    fn parse(text: &str) -> Self {
        let data: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let library = data["libraryBase"].as_u64().zip(data["libraryHeight"].as_f64())
            .filter(|(base, height)| (56..=4096).contains(base)
                && height.is_finite() && (1.0..=7936.).contains(height))
            .map(|(base, height)| (base as u32, height));
        Self { player: Chosen::parse(text), library }
    }

    fn encode(&self) -> String {
        let mut data = serde_json::json!({
            "width": self.player.width.round(),
            "lyricsExtra": self.player.extra.round()
        });
        if let Some((base, height)) = self.library {
            data["libraryBase"] = base.into();
            data["libraryHeight"] = height.into();
        }
        data.to_string()
    }

    fn save(&self) {
        let Some(path) = Chosen::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.encode());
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
    pub chosen: Chosen,
    preferences: Preferences,
    pub from_top: bool,
    // Content height in CSS px and whether the lyrics pane can take extra height.
    natural: f64,
    pub grow: bool,
    // The library has its own session height. Browsing must never change lyric preferences.
    pub library: bool,
    pub wide_lyrics: bool,
    pub wide_player: bool,
    pub lyric_height: Option<f64>,
    pub corner: bool,
    library_height: Option<f64>,
    pub artwork_only: bool,
    // Start size (physical width, height) and time of a panel or idle spring.
    pub spring: Option<((i32, i32), Instant)>,
    zoom: f64,
    persist: bool,
    // Set when the page starts an edge drag, cleared when the button is released.
    pub sizing: bool,
    // The drag holds the left or right edge only.
    side: bool,
    pub save_at: Option<Instant>,
}

fn px(v: f64) -> Option<PixelUnit> {
    Some(PixelUnit::Physical(PhysicalUnit::new(v.round() as i32)))
}

impl Layout {
    pub fn new(chosen: Chosen, persist: bool) -> Layout {
        Layout { preferences: Preferences { player: chosen, library: None }, from_top: false, chosen, natural: 228., grow: false, wide_player: false, wide_lyrics: false, lyric_height: None, corner: false, library: false, library_height: None, artwork_only: false, spring: None, zoom: 1., persist, sizing: false, side: false, save_at: None }
    }

    pub fn load() -> Self {
        let preferences = Chosen::path().and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| Preferences::parse(&text)).unwrap_or_default();
        Self { preferences, ..Self::new(preferences.player, true) }
    }

    // Keep the preferred logical dimensions intact when a monitor temporarily
    // limits the physical window. A panel change is not a resize preference.
    fn target(&self, scale: f64, work: (u32, u32)) -> PhysicalSize<u32> {
        let factor = scale * self.zoom;
        // A temporary square leaves the saved width and lyrics height untouched.
        if self.artwork_only {
            let side = ((self.natural * factor).ceil() as u32).min(work.0).min(work.1).max(1);
            return PhysicalSize::new(side, side);
        }
        PhysicalSize::new(
            ((self.chosen.width * factor).round() as u32).clamp(1, work.0.max(1)),
            ((self.height() * factor).ceil() as u32).clamp(1, work.1.max(1)),
        )
    }

    fn height(&self) -> f64 {
        if self.wide_lyrics {
            // The slim bar must not inherit the height of the full karaoke view.
            return self.lyric_height.unwrap_or(self.natural).clamp(74., 4096.);
        }
        if self.library {
            let (lo, hi) = self.limits();
            return self.library_height.unwrap_or(self.natural).clamp(self.natural + lo, self.natural + hi);
        }
        self.natural + if self.grow { self.chosen.extra } else { 0. }
    }

    fn limits(&self) -> (f64, f64) {
        if self.wide_lyrics { (74. - self.natural, 4096. - self.natural) }
        else if self.wide_player { (74. - self.natural, 260. - self.natural) }
        else if self.library { (-80., 3840.) }
        else if self.grow { (MIN_EXTRA, MAX_EXTRA) }
        else { (0., 0.) }
    }

    pub fn start(&mut self, side: bool) {
        // Keep a width drag from shrinking a list when it reflows into columns.
        if self.library && side && self.library_height.is_none() {
            self.library_height = Some(self.height());
        }
        self.corner = false;
        self.from_top = false;
        self.side = side;
        self.spring = None;
        self.sizing = true;
    }

    // Apply the page's content height. The extra height goes to the lyrics pane.
    pub fn fit(&mut self, height: u32, grow: bool, zoom: f64) {
        // The monitor work area is the final bound. A fixed 540px cap cropped
        // wide players and longer settings panels before they reached it.
        self.natural = height.clamp(56, 4096) as f64;
        if self.library && self.library_height.is_none() {
            self.library_height = self.preferences.library
                .filter(|(base, _)| *base == self.natural as u32)
                .map(|(_, height)| height);
        }
        self.grow = grow;
        self.zoom = zoom;
    }

    /// The work area Waves belongs to and that monitor's scale. With an anchor, that is the
    /// anchor's monitor, read at its own DPI, so a glide onto a 150% screen is sized for it
    /// before Windows has moved the window there.
    pub fn screen(window: &Window, anchor: Option<Anchor>) -> Option<(Rect, f64)> {
        let (work, scale) = match anchor {
            Some(a) => (
                crate::native::work_area_at(a.monitor)?,
                crate::native::scale_at(a.monitor).unwrap_or_else(|| window.scale_factor()),
            ),
            None => (crate::native::work_area(window)?.0, window.scale_factor()),
        };
        (work.width() > 0 && work.height() > 0).then_some((work, scale))
    }

    /// Where the window belongs: the preferred size, cut to the work area, at its anchor.
    pub fn frame(&self, scale: f64, work: Rect, anchor: Option<Anchor>, now: Rect) -> Rect {
        let mut target = self.target(scale, (work.width() as u32, work.height() as u32));
        if let Some((from, start)) = self.spring {
            // Opening or closing a panel, or going idle, stretches a little past the new size
            // and settles. The anchor keeps the docked edges still, so only free edges move.
            let t = start.elapsed().as_secs_f64();
            let ease = |from: i32, to: u32| {
                let to = to as f64;
                (to + crate::motion::RESIZE.offset(from as f64 - to, 0., t)).round().max(1.) as u32
            };
            target.width = ease(from.0, target.width);
            target.height = ease(from.1, target.height);
        }
        crate::dock::fit((target.width as i32, target.height as i32), work, anchor, now)
    }

    /// Start a spring from the window's current size. The size limits are opened up for
    /// its duration, so Windows doesn't hold the window at the old minimum on the way to a
    /// smaller shape; the next settle without a spring sets them again.
    pub fn spring_from(&mut self, window: &Window) {
        let size = window.inner_size();
        window.set_inner_size_constraints(WindowSizeConstraints::new(px(1.), px(1.), None, None));
        self.spring = Some(((size.width as i32, size.height as i32), Instant::now()));
    }

    // The closed-form spring supplies its own half-pixel stopping time. Avoid
    // waking the renderer for the rest of the 600 ms safety timeout.
    pub fn spring_done(&self, scale: f64, elapsed: f64) -> bool {
        let Some(((w, h), _)) = self.spring else { return true };
        let to = self.target(scale, (u32::MAX, u32::MAX));
        let duration = |start: i32, end: u32| crate::motion::RESIZE.settle_time(start as f64 - end as f64, 0.);
        elapsed >= duration(w, to.width).max(duration(h, to.height))
    }

    pub fn settle(&self, window: &Window, anchor: Option<Anchor>) {
        let Some((work, scale)) = Self::screen(window, anchor) else { return };
        let tall = scale * self.zoom;
        let w = work.width() as f64;
        let h = work.height() as f64;
        if self.spring.is_none() {
            // Windows' own sizing loop can never drag Waves past the work area either.
            let (min_extra, max_extra) = self.limits();
            let bottom = self.natural + min_extra;
            let target = self.target(scale, (work.width() as u32, work.height() as u32));
            window.set_inner_size_constraints(WindowSizeConstraints::new(
                px(if self.artwork_only { target.width as f64 } else { (MIN_WIDTH * tall).min(w) }),
                px(if self.artwork_only { target.height as f64 } else { (bottom * tall).ceil().clamp(1., h) }),
                px(if self.artwork_only { target.width as f64 } else { (MAX_WIDTH * tall).min(w) }),
                px(if self.artwork_only { target.height as f64 } else { ((self.natural + max_extra) * tall).ceil().min(h) }),
            ));
        }
        if self.spring.is_none() {
            let (lo, hi, pin) = self.height_rule(tall, h);
            let grow_up = anchor.is_some_and(|a| a.v.grows() < 0);
            if self.artwork_only {
                // Both sides of a tile are bounded by the shorter work-area dimension.
                let side = self.target(scale, (work.width() as u32, work.height() as u32)).width as i32;
                crate::native::set_height_rule(side, side, side, grow_up);
            } else {
                crate::native::set_height_rule(lo, hi, pin, grow_up);
            }
        }
        if self.sizing {
            // The content height follows the width the person is dragging to.
            crate::native::enforce_height(window, self.side, self.from_top);
            return;
        }
        let Some(now) = crate::native::window_rect(window) else { return };
        // Move and resize together. The fixed edge never jumps between
        // WebView measurements, even when the panel grows up or left.
        let to = self.frame(scale, work, anchor, now);
        if to != now {
            crate::native::place_sized(window, to.left, to.top, to.width(), to.height());
        }
    }

    /// Physical height limits for an edge drag at `tall` (scale x zoom) on a work area `work_h`
    /// high: (min, max, pin). Side drags with lyrics closed pin the height to the content, so
    /// it follows the width. Only an open list or lyrics pane accepts height changes.
    fn height_rule(&self, tall: f64, work_h: f64) -> (i32, i32, i32) {
        let px = |css: f64| (css * tall).ceil().clamp(1., work_h.max(1.)) as i32;
        if self.artwork_only {
            let side = px(self.natural);
            return (side, side, side);
        }
        let (min_extra, max_extra) = self.limits();
        let pin = if self.grow || self.library { 0 } else { px(self.natural) };
        (px(self.natural + min_extra), px(self.natural + max_extra), pin)
    }

    // Edges edit one dimension. A corner edits both, without toggling a feature.
    pub fn dragged(&mut self, size: PhysicalSize<u32>, scale: f64) {
        if self.artwork_only || size.width == 0 || size.height == 0 || !scale.is_finite() || scale <= 0. { return; }
        let old = self.preferences;
        let logical: LogicalSize<f64> = size.to_logical(scale * self.zoom);
        let added = logical.height - self.natural;
        let mut next = self.chosen;
        if self.side || self.corner { next.width = logical.width.clamp(MIN_WIDTH, MAX_WIDTH); }
        if self.wide_lyrics && !self.side {
            self.lyric_height = Some(logical.height.clamp(74., 4096.));
        } else if self.library && !self.side {
            let (lo, hi) = self.limits();
            let height = self.natural + added.clamp(lo, hi);
            self.library_height = Some(height);
            self.preferences.library = Some((self.natural as u32, height));
        } else if self.grow && !self.side {
            next.extra = added.clamp(MIN_EXTRA, MAX_EXTRA);
        }
        if next.width != self.chosen.width { self.preferences.player.width = next.width; }
        if next.extra != self.chosen.extra { self.preferences.player.extra = next.extra; }
        self.chosen = next;
        if old != self.preferences { self.queue_save(); }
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
            self.preferences.save();
        }
    }
}

#[test]
fn screen_limits_do_not_replace_preferences() {
    let mut layout = Layout::new(Chosen { width: 1440., extra: 480. }, false);
    layout.fit(424, true, 1.);
    assert_eq!(layout.target(1.5, (1920,1032)), PhysicalSize::new(1920,1032));
    assert_eq!(layout.target(1.5, (3200,1800)), PhysicalSize::new(2160,1356));
    layout.chosen.extra = -60.;
    layout.fit(228, false, 1.);
    layout.fit(424, true, 1.);
    assert_eq!(layout.target(1.25, (2560,1440)).height, 455);
}

#[test]
fn idle_springs_both_ways_into_the_docked_corner() {
    use crate::dock::Axis;
    let work = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };
    let corner = Anchor { monitor: (0, 0), h: Axis::End, v: Axis::End };
    let mut layout = Layout::new(Chosen { width: 390., extra: 0. }, false);
    layout.artwork_only = true;
    layout.fit(88, false, 1.);
    // Just started from the full player: still full size, already tucked in the corner.
    layout.spring = Some(((390, 228), Instant::now()));
    let start = layout.frame(1., work, Some(corner), work);
    assert!((start.width() - 390).abs() <= 2 && (start.height() - 228).abs() <= 2, "{start:?}");
    assert_eq!((start.right, start.bottom), (1920, 1032));
    // Settled: the 88 px tile in the same corner.
    layout.spring = Some(((390, 228), Instant::now() - Duration::from_secs(1)));
    assert_eq!(layout.frame(1., work, Some(corner), work), Rect { left: 1832, top: 944, right: 1920, bottom: 1032 });
}

#[test]
fn side_drags_follow_the_content_height() {
    let mut layout = Layout::new(Chosen::default(), false);
    layout.fit(252, false, 1.);
    // Closed panels keep their content height.
    assert_eq!(layout.height_rule(1.5, 1032.), (378, 378, 378));
    layout.fit(328, true, 1.);
    // Lyrics open: the pane absorbs the difference within its range.
    assert_eq!(layout.height_rule(1., 1032.), (212, 808, 0));
    layout.artwork_only = true;
    layout.fit(88, false, 1.);
    assert_eq!(layout.height_rule(1.25, 1032.), (110, 110, 110));
}

#[test]
fn artwork_preserves_banner_size() {
    let mut layout = Layout::new(Chosen { width: 840., extra: 100. }, false);
    layout.artwork_only = true;
    layout.fit(88, false, 1.);
    assert_eq!(layout.target(1.25, (1920,1080)), PhysicalSize::new(110,110));
    layout.artwork_only = false;
    layout.fit(300, true, 1.);
    assert_eq!(layout.target(1.25, (1920,1080)), PhysicalSize::new(1050,500));
}

#[test]
fn frames_fit_the_destination_monitor() {
    use crate::dock::Axis;
    // A 1,440 CSS px banner at 150% on a 1080p screen with the taskbar at the bottom.
    let mut layout = Layout::new(Chosen { width: 1440., extra: 0. }, false);
    layout.fit(64, false, 1.);
    let work = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };
    let top = Anchor { monitor: (0, 0), h: Axis::Center, v: Axis::Start };
    let far = Rect { left: 3000, top: 900, right: 3200, bottom: 1000 };
    assert_eq!(layout.frame(1.5, work, Some(top), far), Rect { left: 0, top: 0, right: 1920, bottom: 96 });
    // The same preference on a 4K screen at 150% has room, so it keeps its full width.
    let wide = Rect { left: 1920, top: 0, right: 4480, bottom: 1400 };
    let r = layout.frame(1.5, wide, Some(Anchor { monitor: (1920, 0), ..top }), far);
    assert_eq!((r.width(), r.left), (2160, 1920 + 200));
    // Floating on a 1366x728 laptop: pulled fully inside.
    let laptop = Rect { left: 0, top: 0, right: 1366, bottom: 728 };
    let r = layout.frame(1.25, laptop, None, far);
    assert!(r.left >= 0 && r.right <= 1366 && r.top >= 0 && r.bottom <= 728);
}

#[test]
fn saved_sizes_stay_in_range() {
    assert_eq!(Chosen::parse("not json"), Chosen::default());
    assert_eq!(Chosen::parse(r#"{"width":5000,"lyricsExtra":-400}"#), Chosen { width: MAX_WIDTH, extra: MIN_EXTRA });
    assert_eq!(Chosen::parse(r#"{"width":420,"lyricsExtra":120}"#), Chosen { width: 420., extra: 120. });
    assert!(edge("s").is_some() && edge("e").is_some());
    for name in ["se", "sw", "ne", "nw"] { assert!(edge(name).is_some()); }
    assert!(edge("x").is_none());
}

#[test]
fn library_grows_independently_of_lyrics() {
    let mut layout = Layout::new(Chosen { width: 1732., extra: -59. }, false);
    layout.library = true;
    layout.fit(570, false, 1.);
    assert_eq!(layout.height_rule(1., 1032.), (490, 1032, 0));
    layout.start(false);
    layout.dragged(PhysicalSize::new(1732, 760), 1.);
    assert_eq!(layout.height(), 760.);
    assert_eq!(layout.chosen.extra, -59.);
    layout.library = false;
    layout.fit(461, true, 1.);
    assert_eq!(layout.height(), 402.);
    layout.library = true;
    layout.fit(360, false, 1.);
    assert_eq!(layout.height(), 760.);
    assert_eq!(layout.target(1.5, (1920, 720)).height, 720);
}

#[test]
fn library_width_changes_preserve_height_when_space_allows() {
    let mut layout = Layout::new(Chosen::default(), false);
    layout.library = true;
    layout.fit(570, false, 1.);
    layout.start(true);
    layout.fit(370, false, 1.);
    assert_eq!(layout.height(), 570.);
    layout.start(false);
    layout.dragged(PhysicalSize::new(900, 340), 1.);
    layout.fit(570, false, 1.);
    assert_eq!(layout.height(), 490.);
    layout.fit(370, false, 1.);
    assert_eq!(layout.height(), 340.);
}

#[test]
fn a_drag_changes_only_its_own_axis() {
    let mut layout = Layout::new(Chosen::default(), false);
    layout.start(true);
    layout.fit(64, false, 1.);
    layout.dragged(PhysicalSize::new(730, 250), 1.);
    assert_eq!(layout.chosen.width, 730.);
    assert_eq!(layout.height(), 64.);
    layout.start(false);
    layout.dragged(PhysicalSize::new(810, 400), 1.);
    assert_eq!(layout.chosen.width, 730.);
    assert_eq!(layout.height(), 64.);
    layout.fit(620, false, 1.);
    assert_eq!(layout.height(), 620.);
}

#[test]
fn slim_lyrics_and_full_lyrics_share_a_drag_but_not_the_saved_card_height() {
    let mut layout = Layout::new(Chosen { width: 1120., extra: -115. }, false);
    layout.wide_lyrics = true;
    layout.fit(74, true, 1.);
    assert_eq!(layout.height(), 74.);
    assert_eq!(layout.height_rule(1.25, 1040.), (93,1040,0));
    layout.start(false);
    layout.corner = true;
    layout.dragged(PhysicalSize::new(1250, 260), 1.25);
    assert_eq!(layout.chosen.width, 1000.);
    assert_eq!(layout.height(), 208.);
    layout.fit(442, true, 1.);
    layout.dragged(PhysicalSize::new(1250, 835), 1.25);
    assert_eq!(layout.height(), 668.);
    layout.dragged(PhysicalSize::new(1250, 93), 1.25);
    layout.fit(74, true, 1.);
    assert_eq!(layout.target(1.25, (1920,1040)).height, 93);
    assert_eq!(layout.chosen.extra, -115.);
}

#[test]
fn saved_geometry_survives_temporary_panels_and_delayed_writes() {
    let legacy = Preferences::parse(r#"{"width":390,"lyricsExtra":-60}"#);
    assert_eq!(legacy.library, None);
    let mut layout = Layout::new(legacy.player, true);
    layout.start(true);
    layout.dragged(PhysicalSize::new(920, 300), 1.);
    assert!(layout.save_at.is_some());
    // A different foreground app applies its look before the debounce expires.
    layout.chosen = Chosen { width: 1120., extra: 50. };
    layout.library = true;
    layout.fit(285, false, 1.);
    layout.start(false);
    layout.dragged(PhysicalSize::new(1120, 335), 1.);
    layout.library = false;
    layout.fit(470, false, 1.);
    let saved = Preferences::parse(&layout.preferences.encode());
    assert_eq!(saved.player, Chosen { width: 920., extra: -60. });
    assert_eq!(saved.library, Some((285, 335.)));
    let mut reopened = Layout::new(saved.player, false);
    reopened.preferences = saved;
    reopened.library = true;
    reopened.fit(570, false, 1.);
    assert_eq!(reopened.height(), 570.);
    reopened.fit(285, false, 1.);
    assert_eq!(reopened.height(), 335.);
    assert_eq!(Preferences::parse(r#"{"libraryBase":285,"libraryHeight":-1}"#).library, None);
}

#[test]
fn slim_bar_and_tile_never_replace_card_preferences() {
    for width in [720., 920., 1745.] {
        for scale in [1., 1.25, 1.5, 2.] {
            let chosen = Chosen { width, extra: 230. };
            let mut l = Layout::new(chosen, false);
            l.wide_player = true;
            l.fit(74, false, 1.);
            let before = l.target(scale, (4096, 2160));
            l.wide_player = false;
            l.wide_lyrics = true;
            l.fit(74, true, 1.);
            assert_eq!(l.target(scale, (4096, 2160)), before);
            l.wide_lyrics = false;
            l.artwork_only = true;
            l.fit(88, false, 1.);
            l.start(true);
            l.dragged(PhysicalSize::new(100, 100), scale);
            assert_eq!(l.target(scale, (64, 110)), PhysicalSize::new(64, 64));
            assert_eq!(l.chosen, chosen);
        }
    }
}

#[test]
fn breakpoints_fit_negative_origin_monitors_at_each_scale() {
    use crate::dock::Axis;
    let work = Rect { left: -1366, top: -700, right: 0, bottom: 28 };
    let anchor = Anchor { monitor: (-1366, -700), h: Axis::End, v: Axis::End };
    for width in [280., 320., 359., 360., 361., 390., 519., 520., 521., 719., 720., 721., 799., 800., 801., 1745.] {
        let chosen = Chosen { width, extra: 0. };
        let mut l = Layout::new(chosen, false);
        for scale in [1., 1.25, 1.5, 2.] {
            for h in [74, 143, 144, 145, 228, 285, 383, 384, 385, 493, 570, 4096] {
                l.fit(h, false, 1.);
                let r = l.frame(scale, work, Some(anchor), work);
                assert_eq!((r.right, r.bottom), (work.right, work.bottom));
                assert!(r.left >= work.left && r.top >= work.top);
                assert_eq!(r.height(), ((h as f64 * scale).ceil() as i32).min(work.height()));
                assert_eq!(r.width(), ((width * scale).round() as i32).min(work.width()));
                assert_eq!(l.chosen, chosen);
            }
        }
    }
}

#[test]
fn resize_stops_waking_after_settling() {
    let mut l = Layout::new(Chosen::default(), false);
    l.spring = Some(((390, 228), Instant::now()));
    assert!(l.spring_done(1., 0.));
    l.fit(461, true, 1.);
    assert!(!l.spring_done(1., 0.));
    assert!(l.spring_done(1., 0.5));
}
