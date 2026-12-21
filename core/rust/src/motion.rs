// Spring motion for the container: how Waves glides into a dock, follows a throw and
// stretches when a panel opens. Closed-form damped springs, so there is no physics engine,
// no per-frame state to drift and every frame is a pure function of time. Plain geometry in
// physical pixels with no Windows calls, so it can be tested anywhere.
use crate::dock::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Natural frequency in radians per second: higher is snappier.
    pub omega: f64,
    /// Damping ratio below 1: lower overshoots more before it settles.
    pub zeta: f64,
}

/// Gliding into a dock or an app's spot: quick, a hint of give, about 0.15 s for a short
/// slide and 0.3 s across a screen.
pub const DOCK: Spring = Spring { omega: 29., zeta: 0.90 };
/// Opening or closing a panel: softer, with a little elastic stretch past the new size.
pub const RESIZE: Spring = Spring { omega: 26., zeta: 0.84 };
/// No motion runs longer than this, whatever the distance or speed.
pub const LONGEST: f64 = 0.6;
/// How far ahead a throw is projected to pick its slot, in seconds of release speed.
pub const THROW: f64 = 0.12;
/// Furthest a throw can reach past the point of release, in physical px.
pub const THROW_REACH: f64 = 320.;

impl Spring {
    fn damped(&self) -> f64 {
        self.omega * (1. - self.zeta * self.zeta).sqrt()
    }

    // Weights of the cosine and sine terms for a start offset `a` and start velocity `v`.
    fn terms(&self, a: f64, v: f64) -> (f64, f64) {
        (a, (v + self.zeta * self.omega * a) / self.damped())
    }

    /// Distance from the target `t` seconds in, starting `a` px away and moving at `v` px/s.
    pub fn offset(&self, a: f64, v: f64, t: f64) -> f64 {
        let (c, s) = self.terms(a, v);
        let wd = self.damped();
        (-self.zeta * self.omega * t).exp() * (c * (wd * t).cos() + s * (wd * t).sin())
    }

    /// Seconds until the motion stays within half a pixel of the target, at most LONGEST.
    pub fn settle_time(&self, a: f64, v: f64) -> f64 {
        let (c, s) = self.terms(a, v);
        // With no initial speed the starting displacement is the largest excursion.
        if v == 0. && a.abs() <= 0.5 { return 0.; }
        let amp = c.hypot(s);
        if amp <= 0.5 {
            return 0.;
        }
        ((amp / 0.5).ln() / (self.zeta * self.omega)).min(LONGEST)
    }
}

/// One glide of the whole window rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub from: Rect,
    pub to: Rect,
    /// Start velocity of the position in px/s, from a throw.
    velocity: (f64, f64),
    spring: Spring,
    /// Waves may overshoot its slot, but never past the edge of this area.
    bounds: Rect,
    /// Seconds until it has landed.
    pub end: f64,
}

impl Motion {
    pub fn new(from: Rect, to: Rect, velocity: (f64, f64), spring: Spring, work: Rect) -> Motion {
        let edges = [
            (from.left - to.left, velocity.0),
            (from.top - to.top, velocity.1),
            (from.right - to.right, velocity.0),
            (from.bottom - to.bottom, velocity.1),
        ];
        let end = edges.iter().map(|&(a, v)| spring.settle_time(a as f64, v)).fold(0., f64::max);
        // Travel between monitors is allowed; overshoot beyond the destination's edges is not.
        let bounds = Rect {
            left: from.left.min(work.left),
            top: from.top.min(work.top),
            right: from.right.max(work.right),
            bottom: from.bottom.max(work.bottom),
        };
        Motion { from, to, velocity, spring, bounds, end }
    }

    pub fn done(&self, t: f64) -> bool {
        t >= self.end
    }

    /// Where the window is `t` seconds in.
    pub fn at(&self, t: f64) -> Rect {
        if self.done(t) {
            return self.to;
        }
        let s = self.spring;
        let edge = |from: i32, to: i32, v: f64| to + s.offset((from - to) as f64, v, t).round() as i32;
        let mut r = Rect {
            left: edge(self.from.left, self.to.left, self.velocity.0),
            top: edge(self.from.top, self.to.top, self.velocity.1),
            right: edge(self.from.right, self.to.right, self.velocity.0),
            bottom: edge(self.from.bottom, self.to.bottom, self.velocity.1),
        };
        if r.width() < 1 { r.right = r.left + 1; }
        if r.height() < 1 { r.bottom = r.top + 1; }
        // Hitting a screen edge stops the overshoot there instead of squashing the window.
        let shift = |lo: i32, hi: i32, a: i32, b: i32| if a < lo { lo - a } else if b > hi { (hi - b).max(lo - a) } else { 0 };
        let dx = shift(self.bounds.left, self.bounds.right, r.left, r.right);
        let dy = shift(self.bounds.top, self.bounds.bottom, r.top, r.bottom);
        Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
    }
}

/// Release speed in px/s from recent window positions (x, y, seconds), oldest first, at
/// time `now`. A pause before letting go means no throw.
pub fn velocity(trail: &[(i32, i32, f64)], now: f64) -> (f64, f64) {
    const WINDOW: f64 = 0.1;
    const STILL: f64 = 0.06;
    const FASTEST: f64 = 6000.;
    let Some(&(x1, y1, t1)) = trail.last() else { return (0., 0.) };
    if now - t1 > STILL {
        return (0., 0.);
    }
    let Some(&(x0, y0, t0)) = trail.iter().find(|s| t1 - s.2 <= WINDOW) else { return (0., 0.) };
    let dt = t1 - t0;
    if dt < 0.015 {
        return (0., 0.);
    }
    let v = |a: i32, b: i32| ((b - a) as f64 / dt).clamp(-FASTEST, FASTEST);
    (v(x0, x1), v(y0, y1))
}

/// Where a window let go at `now` with `velocity` would coast to, for picking its slot.
pub fn projected(now: Rect, velocity: (f64, f64)) -> Rect {
    let d = |v: f64| (v * THROW).clamp(-THROW_REACH, THROW_REACH).round() as i32;
    let (dx, dy) = (d(velocity.0), d(velocity.1));
    Rect { left: now.left + dx, top: now.top + dy, right: now.right + dx, bottom: now.bottom + dy }
}

/// Magnetism is perpendicular to each edge. Never project the free axis
/// along a dock. Only a deliberate flick can reach beyond the preview.
pub fn landing(now: Rect, work: Rect, reach: i32, velocity: (f64, f64)) -> (Rect, (f64, f64)) {
    let ahead = projected(now, velocity);
    let axis = |pos: i32, projected: i32, low: i32, high: i32, speed: f64| {
        let fast = speed.abs() >= 22. * reach as f64;
        if fast && speed < 0. && projected <= low + reach { low }
        else if fast && speed > 0. && projected >= high - reach { high }
        else { pos }
    };
    let x = axis(now.left, ahead.left, work.left, work.right - now.width(), velocity.0);
    let y = axis(now.top, ahead.top, work.top, work.bottom - now.height(), velocity.1);
    let slot = crate::dock::snap(Rect { left: x, top: y, right: x + now.width(), bottom: y + now.height() }, work, reach);
    // Do not carry a throw away from the target or overshoot short corrections.
    let carry = |dist: i32, speed: f64| {
        let d = dist as f64;
        if d * speed > 0. { speed.signum() * speed.abs().min(d.abs() * DOCK.omega) } else { 0. }
    };
    (slot, (carry(slot.left - now.left, velocity.0), carry(slot.top - now.top, velocity.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };

    fn at(x: i32, y: i32) -> Rect {
        Rect { left: x, top: y, right: x + 390, bottom: y + 228 }
    }

    #[test]
    fn springs_settle_gently_and_quickly() {
        for s in [DOCK, RESIZE] {
            assert_eq!(s.offset(100., 0., 0.), 100.);
            assert!(s.offset(100., 0., LONGEST).abs() < 0.5);
            // Some give, but only a little overshoot.
            let lowest = (1..200).map(|i| s.offset(100., 0., i as f64 * 0.003)).fold(0., f64::min);
            assert!(lowest < 0. && lowest > -8., "{lowest}");
        }
        // Short slides are quicker than long ones.
        assert!(DOCK.settle_time(30., 0.) < 0.2);
        assert!(DOCK.settle_time(800., 0.) > DOCK.settle_time(30., 0.));
        assert!(DOCK.settle_time(5000., 9000.) <= LONGEST);
        assert_eq!(DOCK.settle_time(0.3, 0.), 0.);
    }

    #[test]
    fn glides_land_exactly_and_never_leave_the_screen() {
        // Thrown hard toward the bottom-right corner from 40 px away.
        let from = at(1490, 764);
        let to = at(1530, 804);
        let m = Motion::new(from, to, (3000., 3000.), DOCK, WORK);
        assert_eq!(m.at(0.), from);
        assert_eq!(m.at(m.end), to);
        for i in 0..=120 {
            let r = m.at(i as f64 * 0.005);
            assert!(r.right <= 1920 && r.bottom <= 1032, "{r:?}");
            assert_eq!((r.width(), r.height()), (390, 228));
        }
    }

    #[test]
    fn a_throw_carries_into_the_glide() {
        let from = at(600, 400);
        let to = at(0, 0);
        let still = Motion::new(from, to, (0., 0.), DOCK, WORK);
        let thrown = Motion::new(from, to, (-4000., -2500.), DOCK, WORK);
        // Moving with the throw, it is further along early on.
        assert!(thrown.at(0.03).left < still.at(0.03).left);
        assert_eq!(thrown.at(thrown.end), to);
    }

    #[test]
    fn glides_between_monitors_and_resizes_on_the_way() {
        let left = Rect { left: -1280, top: 0, right: 0, bottom: 984 };
        let from = Rect { left: 400, top: 300, right: 1840, bottom: 396 };
        let to = Rect { left: -1280, top: 0, right: 0, bottom: 64 };
        let m = Motion::new(from, to, (0., 0.), DOCK, left);
        let mid = m.at(m.end / 3.);
        assert!(mid.left < from.left && mid.left >= -1280);
        assert_eq!(m.at(m.end), to);
    }

    #[test]
    fn magnetic_drop_preserves_the_free_axis() {
        assert_eq!(landing(at(500, 12), WORK, 28, (3000., 0.)), (at(500, 0), (0., 0.)));
        assert_eq!(landing(at(40, 300), WORK, 28, (-400., 0.)).0, at(40, 300));
        assert_eq!(landing(at(150, 300), WORK, 28, (-2000., 0.)).0, at(0, 300));
        assert_eq!(landing(at(150, 130), WORK, 28, (-2000., -1800.)).0, at(0, 0));
        assert_eq!(landing(at(1, 300), WORK, 28, (-3000., 0.)).1, (-29., 0.));
        assert_eq!(landing(at(780, 10), WORK, 28, (0., 0.)).0, at(765, 0));
    }

    #[test]
    fn release_speed_needs_recent_movement() {
        let trail = [(0, 0, 0.00), (10, 5, 0.02), (40, 20, 0.05), (100, 50, 0.08)];
        let (vx, vy) = velocity(&trail, 0.09);
        assert_eq!((vx.round(), vy.round()), (1250., 625.));
        // Held still for a moment before letting go: no throw.
        assert_eq!(velocity(&trail, 0.2), (0., 0.));
        assert_eq!(velocity(&[], 0.), (0., 0.));
        assert_eq!(velocity(&[(5, 5, 0.)], 0.), (0., 0.));
        // Projection is capped.
        assert_eq!(projected(at(500, 500), (100000., 0.)).left, 820);
        assert_eq!(projected(at(500, 500), (-1000., 500.)), at(380, 560));
    }
}
