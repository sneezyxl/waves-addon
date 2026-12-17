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
    /// Floating: 0 is the start of the free room, 1 its end.
    Free(f64),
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
        Axis::Free(((lo - area_lo) as f64 / room as f64).clamp(0., 1.))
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
        }
}

fn flush(a: Axis) -> bool {
    matches!(a, Axis::Start | Axis::End)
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

    pub fn kind(&self) -> &'static str {
        match (flush(self.h), flush(self.v)) {
            (true, true) => "corner",
            (true, false) | (false, true) => "edge",
            _ => "float",
        }
    }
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

/// Corner radii in CSS px, clockwise from top-left. Corners against the screen go square and
/// the open corners curve. Windows 10 draws the glass blur as a plain rectangle that ignores
/// the window region, so with glass on the open corners stay at the small 8px radius.
pub fn radii(anchor: Option<&Anchor>, glass: bool) -> [f64; 4] {
    const FLOAT: f64 = 8.;
    let Some(a) = anchor else { return [FLOAT; 4] };
    let (left, right) = (a.h == Axis::Start, a.h == Axis::End);
    let (top, bottom) = (a.v == Axis::Start, a.v == Axis::End);
    let open = match a.kind() {
        "float" => return [FLOAT; 4],
        _ if glass => FLOAT,
        "corner" => 28.,
        _ => 16.,
    };
    let r = |a: bool, b: bool| if a || b { 0. } else { open };
    [r(top, left), r(top, right), r(bottom, right), r(bottom, left)]
}

// The page animates its outline for 180 ms. See host.css.
const MORPH: Duration = Duration::from_millis(220);

pub struct Dock {
    pub anchor: Option<Anchor>,
    pub glass: bool,
    /// True while the person drags or resizes Waves. The anchor waits until they let go.
    pub moving: bool,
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
        let r = radii(anchor.as_ref(), false);
        Dock { anchor, glass: false, moving: false, persist, region: r, target: r, morph_at: None }
    }

    /// Record where the person left Waves. Returns true when the outline changes.
    pub fn settle(&mut self, anchor: Anchor) -> bool {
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
        self.restyle()
    }

    pub fn set_glass(&mut self, glass: bool) -> bool {
        self.glass = glass;
        self.restyle()
    }

    fn restyle(&mut self) -> bool {
        let next = radii(self.anchor.as_ref(), self.glass);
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
        let kind = self.anchor.as_ref().map_or("float", Anchor::kind);
        let [tl, tr, br, bl] = self.target;
        format!("window.setDock?.('{kind}',[{tl},{tr},{br},{bl}])")
    }
}

fn path() -> Option<PathBuf> {
    // Separate from window.json: size.rs rewrites that file whole on every resize.
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Waves").join("dock.json"))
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
        assert_eq!((corner.h, corner.v, corner.kind()), (Axis::End, Axis::End, "corner"));
        // Taskbar moved, resolution changed and Waves got taller: still bottom-right.
        let small = Rect { left: 0, top: 40, right: 1280, bottom: 720 };
        assert_eq!(corner.place(400, 300, small), (880, 420));

        let middle = Anchor::of(at(760, 0), WORK, (0, 0));
        assert_eq!((middle.h, middle.v, middle.kind()), (Axis::Center, Axis::Start, "edge"));

        let free = Anchor::of(at(760, 396), WORK, (0, 0));
        assert_eq!(free.kind(), "float");
        assert_eq!(free.place(400, 240, WORK), (760, 396));
        // Dragged half off screen: brought back inside.
        let off = Anchor::of(at(1800, 500), WORK, (0, 0));
        assert_eq!(off.place(400, 240, WORK).0, 1520);
    }

    #[test]
    fn outline_hugs_the_dock() {
        let a = |h, v| Anchor { monitor: (0, 0), h, v };
        assert_eq!(radii(Some(&a(Axis::End, Axis::End)), false), [28., 0., 0., 0.]);
        assert_eq!(radii(Some(&a(Axis::Start, Axis::Start)), false), [0., 0., 28., 0.]);
        assert_eq!(radii(Some(&a(Axis::Center, Axis::Start)), false), [0., 0., 16., 16.]);
        assert_eq!(radii(Some(&a(Axis::Start, Axis::Start)), true), [0., 0., 8., 0.]);
        assert_eq!(radii(Some(&a(Axis::Free(0.5), Axis::Free(0.5))), false), [8.; 4]);
        assert_eq!(radii(None, false), [8.; 4]);
    }

    #[test]
    fn region_waits_for_rounder_corners() {
        let mut d = Dock { anchor: None, glass: false, moving: false, persist: false, region: [8.; 4], target: [8.; 4], morph_at: None };
        assert!(d.settle(Anchor { monitor: (0, 0), h: Axis::Start, v: Axis::Start }));
        assert_eq!(d.region, [0., 0., 8., 0.]);
        assert!(d.morph_at.is_some());
        d.morph_at = Some(Instant::now());
        assert!(d.morph_due());
        assert_eq!(d.region, [0., 0., 28., 0.]);
        assert!(d.script().contains("'corner',[0,0,28,0]"));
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
