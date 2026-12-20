// Docking: where Waves sits on its monitor and the outline that goes with it.
//
// The spot is kept as an anchor (which sides touch the work area, or how far along the free
// room it sits), not as pixels, so Waves stays in its corner when the resolution, DPI, taskbar
// or its own height changes. Everything here is plain geometry in physical pixels, with no
// Windows calls, so it can be tested anywhere. native.rs reads and moves the real window.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Where Waves sits along one direction of the work area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    /// Flush against the left or top edge.
    Start,
    /// Centred along an edge that the other direction is flush against.
    Center,
    /// Flush against the right or bottom edge.
    End,
    /// Floating, from an older dock.json or spots.json: 0 is the start of the free room, 1 its
    /// end. Growing moves both edges in proportion. New anchors use `Gap` instead.
    Free(f64),
    /// Floating: the edge nearer the screen edge (`end` for right or bottom) stays this far from
    /// it, as a share of the work area's length. Waves grows away from that edge, toward the
    /// open space, and comes back to the same spot when it shrinks.
    Gap { end: bool, frac: f64 },
}

impl Axis {
    /// Which way a change of size moves Waves along this direction: -1 toward the start
    /// (up or left), 1 toward the end, 0 both ways.
    pub fn grows(&self) -> i8 {
        match *self {
            Axis::Start | Axis::Gap { end: false, .. } => 1,
            Axis::End | Axis::Gap { end: true, .. } => -1,
            Axis::Center => 0,
            Axis::Free(f) if f > 0.6 => -1,
            Axis::Free(f) if f < 0.4 => 1,
            Axis::Free(_) => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Top-left of the monitor (not its work area). Used to find the same monitor again.
    pub monitor: (i32, i32),
    pub h: Axis,
    pub v: Axis,
}

// How Waves sits along one direction, given the other direction is flush or not.
fn axis(lo: i32, hi: i32, area_lo: i32, area_hi: i32, other_flush: bool) -> Axis {
    let room = (area_hi - area_lo) - (hi - lo);
    if (lo - area_lo).abs() <= 1 {
        Axis::Start
    } else if (hi - area_hi).abs() <= 1 {
        Axis::End
    } else if other_flush && (lo - (area_lo + room / 2)).abs() <= 1 {
        Axis::Center
    } else if room <= 0 {
        Axis::Start
    } else {
        // Pin the edge with less room beyond it, so growing heads into the open space.
        let len = (area_hi - area_lo).max(1) as f64;
        let (before, after) = (lo - area_lo, area_hi - hi);
        let end = after < before;
        let gap = if end { after } else { before };
        Axis::Gap { end, frac: (gap.max(0) as f64 / len).clamp(0., 1.) }
    }
}

fn place(axis: Axis, size: i32, area_lo: i32, area_hi: i32) -> i32 {
    let room = (area_hi - area_lo) - size;
    if room <= 0 {
        return area_lo;
    }
    area_lo
        + match axis {
            Axis::Start => 0,
            Axis::End => room,
            Axis::Center => room / 2,
            Axis::Free(f) => (f.clamp(0., 1.) * room as f64).round() as i32,
            Axis::Gap { end, frac } => {
                let gap = (frac.clamp(0., 1.) * (area_hi - area_lo) as f64).round() as i32;
                // When the window outgrows its side, it gives up the gap and stays on screen.
                (if end { room - gap } else { gap }).clamp(0, room)
            }
        }
}

impl Anchor {
    pub fn of(window: Rect, work: Rect, monitor: (i32, i32)) -> Anchor {
        let near = |a: i32, b: i32| (a - b).abs() <= 1;
        let h_flush = near(window.left, work.left) || near(window.right, work.right);
        let v_flush = near(window.top, work.top) || near(window.bottom, work.bottom);
        Anchor {
            monitor,
            h: axis(window.left, window.right, work.left, work.right, v_flush),
            v: axis(window.top, window.bottom, work.top, work.bottom, h_flush),
        }
    }

    /// Top-left for a window of this size. Waves always lands fully inside the work area.
    pub fn place(&self, width: i32, height: i32, work: Rect) -> (i32, i32) {
        (place(self.h, width, work.left, work.right), place(self.v, height, work.top, work.bottom))
    }
}

/// Where a window that wants `size` (physical px) goes in `work`. The size is cut to the work
/// area first, so no part of Waves is ever off screen or under the taskbar. With an anchor it
/// keeps its docked sides; floating, it is nudged inside from where it is `now`.
pub fn fit(size: (i32, i32), work: Rect, anchor: Option<Anchor>, now: Rect) -> Rect {
    let w = size.0.min(work.width()).max(1);
    let h = size.1.min(work.height()).max(1);
    let inside = |at: i32, lo: i32, hi: i32, len: i32| at.min(hi - len).max(lo);
    let (x, y) = match anchor {
        Some(a) => a.place(w, h, work),
        None => (inside(now.left, work.left, work.right, w), inside(now.top, work.top, work.bottom, h)),
    };
    Rect { left: x, top: y, right: x + w, bottom: y + h }
}

/// Pull a window being dragged flush to the work area's edges, corners and edge middles once
/// it comes within `reach` pixels of them.
pub fn snap(window: Rect, work: Rect, reach: i32) -> Rect {
    let (w, h) = (window.width(), window.height());
    let near = |a: i32, b: i32| (a - b).abs() < reach;
    let (mut x, mut y) = (window.left, window.top);
    let v = if near(window.top, work.top) {
        y = work.top;
        true
    } else if near(window.bottom, work.bottom) {
        y = work.bottom - h;
        true
    } else {
        false
    };
    let hz = if near(window.left, work.left) {
        x = work.left;
        true
    } else if near(window.right, work.right) {
        x = work.right - w;
        true
    } else {
        false
    };
    // Along a docked edge, the middle is a snap point too.
    if v && !hz {
        let c = place(Axis::Center, w, work.left, work.right);
        if near(x, c) {
            x = c;
        }
    }
    if hz && !v {
        let c = place(Axis::Center, h, work.top, work.bottom);
        if near(y, c) {
            y = c;
        }
    }
    Rect { left: x, top: y, right: x + w, bottom: y + h }
}

/// Which edges of the work area Waves touches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sides {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Sides {
    pub fn of(a: &Anchor) -> Sides {
        Sides { left: a.h == Axis::Start, right: a.h == Axis::End, top: a.v == Axis::Start, bottom: a.v == Axis::End }
    }

    /// The sides a window would touch if it were let go here and slid into its slot.
    pub fn landing(window: Rect, work: Rect, reach: i32) -> Sides {
        Sides::of(&Anchor::of(snap(window, work, reach), work, (0, 0)))
    }

    pub fn any(&self) -> bool {
        self.left || self.right || self.top || self.bottom
    }

    pub fn kind(&self) -> &'static str {
        match (self.left || self.right, self.top || self.bottom) {
            (true, true) => "corner",
            (false, false) => "float",
            _ => "edge",
        }
    }

    pub fn bits(&self) -> u8 {
        self.left as u8 | (self.right as u8) << 1 | (self.top as u8) << 2 | (self.bottom as u8) << 3
    }

    pub fn from_bits(b: u8) -> Sides {
        Sides { left: b & 1 != 0, right: b & 2 != 0, top: b & 4 != 0, bottom: b & 8 != 0 }
    }
}

/// Corner radii in CSS px, clockwise from top-left. Corners against the screen go square and
/// the open corners curve. Windows 10 draws the glass blur as a plain rectangle that ignores
/// the window region, so with glass on the open corners stay at the small 8px radius.
pub fn radii(sides: Sides, glass: bool) -> [f64; 4] {
    const FLOAT: f64 = 8.;
    let Sides { left, right, top, bottom } = sides;
    let open = match sides.kind() {
        "float" => return [FLOAT; 4],
        _ if glass => FLOAT,
        "corner" => 28.,
        _ => 16.,
    };
    let r = |a: bool, b: bool| if a || b { 0. } else { open };
    [r(top, left), r(top, right), r(bottom, right), r(bottom, left)]
}

/// How long Waves takes to slide into its slot after it is let go.
pub const GLIDE: Duration = Duration::from_millis(150);

/// Critically damped spring step, normalized to land exactly at the deadline.
pub fn glide(from: (i32, i32), to: (i32, i32), t: f64) -> (i32, i32) {
    let t = t.clamp(0., 1.);
    let spring = |x: f64| 1. - (1. + x) * (-x).exp();
    let e = spring(t * 7.) / spring(7.);
    let mix = |a: i32, b: i32| a + ((b - a) as f64 * e).round() as i32;
    (mix(from.0, to.0), mix(from.1, to.1))
}

/// The same glide for a whole rectangle, so Waves can change size on the way to its slot
/// (for example onto a smaller or differently scaled monitor) instead of jumping at the end.
pub fn glide_rect(from: Rect, to: Rect, t: f64) -> Rect {
    let (left, top) = glide((from.left, from.top), (to.left, to.top), t);
    let (right, bottom) = glide((from.right, from.bottom), (to.right, to.bottom), t);
    Rect { left, top, right, bottom }
}

// The page animates its outline for 180 ms. See host.css.
const MORPH: Duration = Duration::from_millis(220);

pub struct Dock {
    pub anchor: Option<Anchor>,
    pub glass: bool,
    /// True while the person drags or resizes Waves. The anchor waits until they let go.
    pub moving: bool,
    /// While dragging: the sides Waves would dock to if let go now. The outline previews them.
    pub preview: Option<Sides>,
    persist: bool,
    /// Radii the window region uses right now.
    pub region: [f64; 4],
    target: [f64; 4],
    /// When a corner gets rounder, the region keeps the squarer corner until the page's
    /// animation ends, so the curve is never cut off part way.
    pub morph_at: Option<Instant>,
}

impl Dock {
    pub fn load(persist: bool) -> Dock {
        let anchor = persist
            .then(path)
            .flatten()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| parse(&t));
        let r = radii(anchor.as_ref().map(Sides::of).unwrap_or_default(), false);
        Dock { anchor, glass: false, moving: false, preview: None, persist, region: r, target: r, morph_at: None }
    }

    /// Record where the person left Waves. Returns true when the outline changes.
    pub fn settle(&mut self, anchor: Anchor) -> bool {
        // A floating move can flip the growth direction without changing the outline.
        let grew = self.anchor.map(|a| (a.h.grows(), a.v.grows())) != Some((anchor.h.grows(), anchor.v.grows()));
        if self.anchor != Some(anchor) {
            self.anchor = Some(anchor);
            if self.persist {
                if let Some(p) = path() {
                    if let Some(dir) = p.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(p, to_json(&anchor));
                }
            }
        }
        self.restyle() | grew
    }

    /// Show the outline Waves would have if dropped now. None goes back to the saved one.
    pub fn set_preview(&mut self, sides: Option<Sides>) -> bool {
        self.preview = sides;
        self.restyle()
    }

    fn sides(&self) -> Sides {
        self.preview.or(self.anchor.as_ref().map(Sides::of)).unwrap_or_default()
    }

    pub fn set_glass(&mut self, glass: bool) -> bool {
        self.glass = glass;
        self.restyle()
    }

    fn restyle(&mut self) -> bool {
        let next = radii(self.sides(), self.glass);
        if next == self.target {
            return false;
        }
        self.target = next;
        for (now, to) in self.region.iter_mut().zip(next) {
            *now = now.min(to);
        }
        self.morph_at = (self.region != next).then(|| Instant::now() + MORPH);
        true
    }

    /// True when the delayed region change is due and has been applied to `region`.
    pub fn morph_due(&mut self) -> bool {
        if self.morph_at.is_some_and(|at| Instant::now() >= at) {
            self.morph_at = None;
            self.region = self.target;
            return true;
        }
        false
    }

    /// The call that tells the page its dock and outline.
    pub fn script(&self) -> String {
        let sides = self.sides();
        let kind = sides.kind();
        let [tl, tr, br, bl] = self.target;
        // Compass letters of the edges against the screen, which can't be grabbed to resize.
        let flush: String = [(sides.top, 'n'), (sides.bottom, 's'), (sides.left, 'w'), (sides.right, 'e')]
            .into_iter().filter(|s| s.0).map(|s| s.1).collect();
        format!("window.setDock?.('{kind}',[{tl},{tr},{br},{bl}],'{flush}','{}')", self.grows())
    }

    /// Compass letters for the way Waves grows when a panel opens: 'n' grows upward, 's'
    /// downward, 'w' leftward, 'e' rightward. None for a direction means it grows both ways.
    /// The page sets html[data-grow] from this, so the player UI can open panels that way.
    pub fn grows(&self) -> String {
        // While dragging, the previewed dock decides; flush sides grow away from the screen.
        let flush = |start: bool, end: bool| if start { 1 } else if end { -1 } else { 0 };
        let (h, v) = if let Some(s) = self.preview {
            (flush(s.left, s.right), flush(s.top, s.bottom))
        } else if let Some(a) = self.anchor {
            (a.h.grows(), a.v.grows())
        } else {
            (0, 0)
        };
        let mut out = String::new();
        if v < 0 { out.push('n') } else if v > 0 { out.push('s') }
        if h < 0 { out.push('w') } else if h > 0 { out.push('e') }
        out
    }
}

fn path() -> Option<PathBuf> {
    // Separate from window.json: size.rs rewrites that file whole on every resize.
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("dock.json"))
}

fn round4(f: f64) -> f64 {
    (f * 10000.).round() / 10000.
}

/// How an axis is written to dock.json and spots.json. A plain number is the older `Free`
/// form; `{"from":"end","gap":0.04}` is a pinned gap.
pub fn axis_json(a: Axis) -> serde_json::Value {
    match a {
        Axis::Start => "start".into(),
        Axis::Center => "center".into(),
        Axis::End => "end".into(),
        Axis::Free(f) => round4(f).into(),
        Axis::Gap { end, frac } => serde_json::json!({ "from": if end { "end" } else { "start" }, "gap": round4(frac) }),
    }
}

pub fn axis_parse(v: &serde_json::Value) -> Option<Axis> {
    if v.is_object() {
        let end = match v["from"].as_str()? { "end" => true, "start" => false, _ => return None };
        let frac = v["gap"].as_f64().filter(|f| f.is_finite())?.clamp(0., 1.);
        return Some(Axis::Gap { end, frac });
    }
    Some(match v.as_str() {
        Some("start") => Axis::Start,
        Some("center") => Axis::Center,
        Some("end") => Axis::End,
        Some(_) => return None,
        None => Axis::Free(v.as_f64().filter(|f| f.is_finite())?.clamp(0., 1.)),
    })
}

fn to_json(a: &Anchor) -> String {
    serde_json::json!({
        "monitor": [a.monitor.0, a.monitor.1],
        "h": axis_json(a.h),
        "v": axis_json(a.v),
    })
    .to_string()
}

fn parse(text: &str) -> Option<Anchor> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let m = &v["monitor"];
    let coord = |i: usize| m[i].as_i64().and_then(|n| i32::try_from(n).ok());
    Some(Anchor { monitor: (coord(0)?, coord(1)?), h: axis_parse(&v["h"])?, v: axis_parse(&v["v"])? })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A 1920x1080 monitor with a 48px taskbar at the bottom.
    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };

    fn at(x: i32, y: i32) -> Rect {
        Rect { left: x, top: y, right: x + 400, bottom: y + 240 }
    }

    #[test]
    fn snaps_to_corners_edges_and_middles() {
        assert_eq!(snap(at(10, 12), WORK, 24), at(0, 0));
        assert_eq!(snap(at(1510, 780), WORK, 24), at(1520, 792));
        // Near the top edge, near its middle.
        assert_eq!(snap(at(770, 5), WORK, 24), at(760, 0));
        // Near the right edge, near its middle.
        assert_eq!(snap(at(1515, 400), WORK, 24), at(1520, 396));
        // Out of reach stays put.
        assert_eq!(snap(at(300, 300), WORK, 24), at(300, 300));
    }

    #[test]
    fn anchors_survive_a_new_screen() {
        let corner = Anchor::of(at(1520, 792), WORK, (0, 0));
        assert_eq!((corner.h, corner.v, Sides::of(&corner).kind()), (Axis::End, Axis::End, "corner"));
        // Taskbar moved, resolution changed and Waves got taller: still bottom-right.
        let small = Rect { left: 0, top: 40, right: 1280, bottom: 720 };
        assert_eq!(corner.place(400, 300, small), (880, 420));

        let middle = Anchor::of(at(760, 0), WORK, (0, 0));
        assert_eq!((middle.h, middle.v, Sides::of(&middle).kind()), (Axis::Center, Axis::Start, "edge"));

        let free = Anchor::of(at(760, 396), WORK, (0, 0));
        assert_eq!(Sides::of(&free).kind(), "float");
        assert_eq!(free.place(400, 240, WORK), (760, 396));
        // Dragged half off screen: brought back inside.
        let off = Anchor::of(at(1800, 500), WORK, (0, 0));
        assert_eq!(off.place(400, 240, WORK).0, 1520);
    }

    #[test]
    fn expansion_keeps_the_docked_edges_on_a_negative_monitor() {
        let work = Rect { left:-1600, top:40, right:0, bottom:900 };
        let a = Anchor { monitor:(-1600,0), h:Axis::End, v:Axis::End };
        assert_eq!(a.place(390,228,work), (-390,672));
        assert_eq!(a.place(620,600,work), (-620,300));
        assert_eq!(a.place(1600,860,work), (-1600,40));
    }

    #[test]
    fn fit_never_leaves_the_work_area() {
        // 1,440 CSS px at 150% wants 2,160 physical px; a 1080p work area has 1,920.
        let work = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };
        let corner = Anchor { monitor: (0, 0), h: Axis::End, v: Axis::End };
        assert_eq!(fit((2160, 342), work, Some(corner), work), Rect { left: 0, top: 690, right: 1920, bottom: 1032 });
        // Floating and partly off the right edge: pulled back in, size kept when it fits.
        let now = Rect { left: 1800, top: -50, right: 2190, bottom: 178 };
        assert_eq!(fit((390, 228), work, None, now), Rect { left: 1530, top: 0, right: 1920, bottom: 228 });
        // Too big both ways while floating: it fills the work area exactly.
        assert_eq!(fit((4000, 4000), work, None, now), work);
        // A secondary monitor left of the main one, with negative coordinates.
        let left = Rect { left: -1280, top: 0, right: 0, bottom: 984 };
        let top = Anchor { monitor: (-1280, 0), h: Axis::Center, v: Axis::Start };
        assert_eq!(fit((2160, 96), left, Some(top), now), Rect { left: -1280, top: 0, right: 0, bottom: 96 });
        // A degenerate work area never panics.
        let empty = Rect { left: 10, top: 10, right: 10, bottom: 10 };
        assert_eq!(fit((390, 228), empty, None, now).width(), 1);
    }

    #[test]
    fn rect_glide_shrinks_on_the_way() {
        let from = Rect { left: 2000, top: 600, right: 3440, bottom: 696 };
        let to = Rect { left: 0, top: 0, right: 1280, bottom: 64 };
        assert_eq!(glide_rect(from, to, 0.), from);
        assert_eq!(glide_rect(from, to, 1.), to);
        let mut width = from.width();
        for step in 0..=20 {
            let r = glide_rect(from, to, step as f64 / 20.);
            assert!(r.width() <= width && r.width() >= to.width());
            width = r.width();
        }
    }

    #[test]
    fn outline_hugs_the_dock() {
        let a = |h, v| Sides::of(&Anchor { monitor: (0, 0), h, v });
        assert_eq!(radii(a(Axis::End, Axis::End), false), [28., 0., 0., 0.]);
        assert_eq!(radii(a(Axis::Start, Axis::Start), false), [0., 0., 28., 0.]);
        assert_eq!(radii(a(Axis::Center, Axis::Start), false), [0., 0., 16., 16.]);
        assert_eq!(radii(a(Axis::Start, Axis::Start), true), [0., 0., 8., 0.]);
        assert_eq!(radii(a(Axis::Free(0.5), Axis::Free(0.5)), false), [8.; 4]);
        assert_eq!(radii(Sides::default(), false), [8.; 4]);
    }

    #[test]
    fn region_waits_for_rounder_corners() {
        let mut d = Dock { anchor: None, glass: false, moving: false, preview: None, persist: false, region: [8.; 4], target: [8.; 4], morph_at: None };
        assert!(d.settle(Anchor { monitor: (0, 0), h: Axis::Start, v: Axis::Start }));
        assert_eq!(d.region, [0., 0., 8., 0.]);
        assert!(d.morph_at.is_some());
        d.morph_at = Some(Instant::now());
        assert!(d.morph_due());
        assert_eq!(d.region, [0., 0., 28., 0.]);
        assert!(d.script().contains("'corner',[0,0,28,0],'nw','se'"));
    }

    #[test]
    fn drag_previews_the_slot_then_glides_in() {
        // 30px from the top-left corner: previews the corner shape at the 48px reach.
        let near = Sides::landing(at(30, 20), WORK, 48);
        assert_eq!((near.kind(), Sides::from_bits(near.bits())), ("corner", near));
        assert_eq!(Sides::landing(at(300, 300), WORK, 48).kind(), "float");
        let mut d = Dock::load(false);
        assert!(d.set_preview(Some(near)));
        assert!(d.script().contains("'corner',[0,0,28,0]"));
        assert!(d.set_preview(None));
        assert!(d.script().contains("'float',[8,8,8,8]"));
        assert_eq!(glide((30, 20), (0, 0), 0.), (30, 20));
        let mut previous = 0;
        for step in 0..=100 {
            let (x, y) = glide((0, 0), (1000, -1000), step as f64 / 100.);
            assert!(x >= previous && x <= 1000 && y == -x);
            previous = x;
        }
        assert_eq!(glide((30, 20), (0, 0), 1.), (0, 0));
    }

    #[test]
    fn floating_grows_toward_open_space_and_comes_back() {
        // Floating 40px above the taskbar and 60px from the right edge.
        let a = Anchor::of(Rect { left: 1470, top: 764, right: 1860, bottom: 992 }, WORK, (0, 0));
        assert!(matches!((a.h, a.v), (Axis::Gap { end: true, .. }, Axis::Gap { end: true, .. })));
        assert_eq!(Sides::of(&a).kind(), "float");
        // Lyrics open: taller and wider, but the bottom and right gaps stay put.
        assert_eq!(a.place(390, 228, WORK), (1470, 764));
        assert_eq!(a.place(620, 700, WORK), (1240, 292));
        // Taller than the room above it: it gives up the gap rather than leave the screen.
        assert_eq!(a.place(390, 1010, WORK), (1470, 0));
        // Closed again: exactly where it started.
        assert_eq!(a.place(390, 228, WORK), (1470, 764));
        // Near the top-left instead: grows down and right.
        let b = Anchor::of(Rect { left: 30, top: 50, right: 420, bottom: 278 }, WORK, (0, 0));
        assert_eq!(b.place(620, 700, WORK), (30, 50));
        let mut d = Dock::load(false);
        d.anchor = Some(a);
        assert_eq!(d.grows(), "nw");
        d.anchor = Some(b);
        assert_eq!(d.grows(), "se");
        d.anchor = Some(Anchor { monitor: (0, 0), h: Axis::Center, v: Axis::Start });
        assert_eq!(d.grows(), "s");
        d.preview = Some(Sides { right: true, bottom: true, ..Sides::default() });
        assert_eq!(d.grows(), "nw");
    }

    #[test]
    fn old_proportional_anchors_still_load() {
        let old = parse(r#"{"monitor":[0,0],"h":0.5,"v":0.9}"#).unwrap();
        assert_eq!((old.h, old.v), (Axis::Free(0.5), Axis::Free(0.9)));
        assert_eq!(old.v.grows(), -1);
        let gap = Anchor { monitor: (0, 0), h: Axis::Gap { end: false, frac: 0.0156 }, v: Axis::Gap { end: true, frac: 0.0388 } };
        assert_eq!(parse(&to_json(&gap)), Some(gap));
        assert_eq!(parse(r#"{"monitor":[0,0],"h":{"from":"middle","gap":0.1},"v":"end"}"#), None);
    }

    #[test]
    fn saved_anchor_round_trips() {
        let a = Anchor { monitor: (-1920, 0), h: Axis::Free(0.25), v: Axis::End };
        assert_eq!(parse(&to_json(&a)), Some(a));
        assert_eq!(parse("nope"), None);
        assert_eq!(parse(r#"{"monitor":[0,0],"h":"left","v":"end"}"#), None);
        assert_eq!(parse(r#"{"monitor":[0,0],"h":7,"v":"end"}"#).unwrap().h, Axis::Free(1.));
    }
}
