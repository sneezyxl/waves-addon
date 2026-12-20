//! The micro mode dial: holding the artwork tile opens a ring of actions around the outside of
//! the tile, in its own see-through window, so nothing is squeezed into the tile itself. The page
//! (host.js) owns the list of actions, so the ring takes any number of them. Near a screen edge
//! the ring keeps to the side with room, the way Waves grows toward open space.

use crate::dock::Rect;

/// Where the actions sit: degrees clockwise from straight up, and the ring's radius and centre in
/// physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub angles: Vec<f64>,
    pub radius: f64,
    pub center: (f64, f64),
}

/// Space each action needs along the ring, as a multiple of its size.
const ROOM: f64 = 1.2;

/// Lay `count` actions of `item` px around `tile`, a `gap` px clear of it, inside `work`.
pub fn arrange(tile: Rect, work: Rect, count: usize, item: f64, gap: f64) -> Ring {
    let (w, h) = (tile.width() as f64, tile.height() as f64);
    let center = (tile.left as f64 + w / 2., tile.top as f64 + h / 2.);
    let base = w.hypot(h) / 2. + gap + item / 2.;
    let count = count.max(1);
    let mut best = None;
    // A ring squeezed into a corner may need to sit further out to fit everything.
    for step in 0..6 {
        let radius = base * (1. + 0.25 * step as f64);
        let fits = |deg: f64| {
            let (x, y) = point(center, radius, deg);
            let half = item / 2.;
            x - half >= work.left as f64 && x + half <= work.right as f64 &&
                y - half >= work.top as f64 && y + half <= work.bottom as f64
        };
        let open: Vec<bool> = (0..360).map(|d| fits(d as f64)).collect();
        let spacing = (item * ROOM / radius).to_degrees();
        if open.iter().all(|&o| o) {
            let even = 360. / count as f64;
            return Ring { angles: (0..count).map(|i| i as f64 * even).collect(), radius, center };
        }
        let Some((start, len)) = widest(&open) else { continue };
        let ring = Ring {
            angles: (0..count).map(|i| (start as f64 + (i as f64 + 0.5) * len as f64 / count as f64) % 360.).collect(),
            radius,
            center,
        };
        if len as f64 >= spacing * count as f64 { return ring; }
        best.get_or_insert(ring);
    }
    // Nothing fits even far out (a tiny screen): use the closest arc found, or a full circle.
    best.unwrap_or_else(|| {
        let even = 360. / count as f64;
        Ring { angles: (0..count).map(|i| i as f64 * even).collect(), radius: base, center }
    })
}

/// The action's centre at `deg` clockwise from up.
pub fn point(center: (f64, f64), radius: f64, deg: f64) -> (f64, f64) {
    let r = deg.to_radians();
    (center.0 + radius * r.sin(), center.1 - radius * r.cos())
}

/// The longest run of open degrees, wrapping around: (first degree, length).
fn widest(open: &[bool]) -> Option<(usize, usize)> {
    let n = open.len();
    let first_closed = open.iter().position(|&o| !o)?;
    let (mut best, mut run): (Option<(usize, usize)>, Option<(usize, usize)>) = (None, None);
    for k in 1..=n {
        let d = (first_closed + k) % n;
        if open[d] {
            let r = run.get_or_insert((d, 0));
            r.1 += 1;
            if best.is_none_or(|b| r.1 > b.1) { best = Some(*r); }
        } else {
            run = None;
        }
    }
    best
}

#[cfg(windows)]
pub use view::Dial;

#[cfg(windows)]
mod view {
    use super::arrange;
    use crate::{native, Action};
    use std::time::{Duration, Instant};
    use tao::{
        event_loop::{EventLoopProxy, EventLoopWindowTarget},
        platform::windows::WindowBuilderExtWindows,
        window::{Window, WindowBuilder},
    };
    use wry::{WebView, WebViewBuilder};

    /// Size of one action and its clearance from the tile, in CSS px.
    const ITEM: f64 = 40.;
    const GAP: f64 = 6.;
    /// How long the chosen action stays lit after letting go.
    const FADE: Duration = Duration::from_millis(180);
    /// An unused dial gives its memory back after this long.
    const KEEP: Duration = Duration::from_secs(60);

    #[derive(Default)]
    pub struct Dial {
        window: Option<Window>,
        view: Option<WebView>,
        ready: bool,
        // Scripts sent before the dial page finished loading.
        pending: Vec<String>,
        pub hide_at: Option<Instant>,
        pub drop_at: Option<Instant>,
    }

    impl Dial {
        /// Create the dial window ahead of time: the hold that opens it takes 350 ms, enough to
        /// have it ready.
        pub fn warm(&mut self, target: &EventLoopWindowTarget<Action>, proxy: EventLoopProxy<Action>) {
            self.drop_at = None;
            if self.window.is_some() { return; }
            let Ok(window) = WindowBuilder::new()
                .with_title("Waves dial")
                .with_transparent(true)
                .with_decorations(false)
                .with_undecorated_shadow(false)
                .with_resizable(false)
                .with_always_on_top(true)
                .with_visible(false)
                .with_focused(false)
                .with_focusable(false)
                .with_skip_taskbar(true)
                .build(target)
            else { return };
            // Clicks and the mouse go to whatever is underneath; the held tile keeps the pointer.
            let _ = window.set_ignore_cursor_events(true);
            let view = WebViewBuilder::new()
                .with_html(PAGE)
                .with_transparent(true)
                .with_background_color((0, 0, 0, 0))
                .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:text/html"))
                .with_ipc_handler(move |_| { let _ = proxy.send_event(Action::DialReady); })
                .with_bounds(crate::page::bounds(&window))
                .build_as_child(&window);
            let Ok(view) = view else { return };
            self.window = Some(window);
            self.view = Some(view);
            self.ready = false;
        }

        pub fn loaded(&mut self) {
            self.ready = true;
            for s in std::mem::take(&mut self.pending) { self.script(&s); }
        }

        fn script(&mut self, s: &str) {
            let Some(view) = &self.view else { return };
            if self.ready { let _ = view.evaluate_script(s); } else { self.pending.push(s.to_owned()); }
        }

        /// Open the ring around the tile. `request` is the page's
        /// {"tile":[x,y,w,h] physical px inside Waves, "items":[{"icon","label"}]}.
        /// Returns the angles the page should match the swipe against.
        pub fn open(&mut self, main: &Window, request: &str) -> Option<Vec<f64>> {
            let v: serde_json::Value = serde_json::from_str(request).ok()?;
            let items = v["items"].as_array()?;
            let tile: Vec<f64> = v["tile"].as_array()?.iter().filter_map(|n| n.as_f64()).collect();
            let [x, y, w, h] = tile[..] else { return None };
            if items.is_empty() || items.len() > 12 { return None; }
            let origin = main.inner_position().ok()?;
            let (work, _) = native::work_area(main)?;
            let scale = main.scale_factor();
            let tile = crate::dock::Rect {
                left: origin.x + x.round() as i32,
                top: origin.y + y.round() as i32,
                right: origin.x + (x + w).round() as i32,
                bottom: origin.y + (y + h).round() as i32,
            };
            let (item, gap) = (ITEM * scale, GAP * scale);
            let ring = arrange(tile, work, items.len(), item, gap);
            // Room for the labels, which sit just outside the ring.
            let reach = (ring.radius + item * 3.).ceil();
            let left = (ring.center.0 - reach).round() as i32;
            let top = (ring.center.1 - reach).round() as i32;
            let side = (reach * 2.).round() as i32;
            {
                let window = self.window.as_ref()?;
                native::place_sized(window, left, top, side, side);
                if let Some(view) = &self.view { let _ = view.set_bounds(crate::page::bounds(window)); }
            }
            let setup = serde_json::json!({
                "items": items,
                "angles": ring.angles,
                "radius": ring.radius,
                "item": item,
                "center": [ring.center.0 - left as f64, ring.center.1 - top as f64],
            });
            self.script(&format!("dialOpen({setup})"));
            if let Some(window) = &self.window { native::show_quietly(window, true); }
            self.hide_at = None;
            self.drop_at = None;
            Some(ring.angles)
        }

        /// Where the pointer is from where the hold started, physical px. Dropped until the page
        /// has loaded: only the newest position matters.
        pub fn aim(&mut self, x: i32, y: i32) {
            if let (true, Some(view)) = (self.ready, &self.view) {
                let _ = view.evaluate_script(&format!("dialAim({x},{y})"));
            }
        }

        pub fn pick(&mut self, i: Option<usize>) {
            self.script(&format!("dialPick({})", i.map_or(-1, |i| i as i64)));
        }

        pub fn close(&mut self, chosen: Option<usize>) {
            if self.window.is_none() { return; }
            self.script(&format!("dialClose({})", chosen.map_or(-1, |i| i as i64)));
            self.hide_at = Some(Instant::now() + FADE);
        }

        /// Hide after the fade, and free the window once it has gone unused for a while.
        pub fn tick(&mut self, now: Instant) {
            if self.hide_at.is_some_and(|at| now >= at) {
                self.hide_at = None;
                if let Some(w) = &self.window { native::show_quietly(w, false); }
                self.drop_at = Some(now + KEEP);
            }
            if self.drop_at.is_some_and(|at| now >= at) { self.release(); }
        }

        pub fn release(&mut self) {
            self.view = None;
            self.window = None;
            self.ready = false;
            self.pending.clear();
            self.hide_at = None;
            self.drop_at = None;
        }
    }

    const PAGE: &str = r##"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
html,body{margin:0;height:100%;background:transparent;overflow:hidden;user-select:none;
  font:600 12px "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
#ring{position:absolute;inset:0}
.item{position:absolute;display:grid;place-items:center;border-radius:50%;box-sizing:border-box;
  background:rgba(18,18,18,.86);color:#fff;border:1px solid rgba(255,255,255,.16);
  box-shadow:0 4px 14px rgba(0,0,0,.45);font-size:17px;line-height:1;
  transform:scale(.6);opacity:0;transition:transform .16s cubic-bezier(.3,1.4,.5,1),opacity .12s,background .1s,color .1s,scale .09s ease-out}
#ring.open .item{transform:scale(1);opacity:1}
.item{scale:var(--mag,1)}
.item.on{background:#1ed760;color:#000;border-color:#1ed760}
/* While one is lit the others step back, so the ring stays quiet. */
#ring.open.picking .item:not(.on){opacity:.45}
#aim{position:absolute;inset:0;overflow:visible;pointer-events:none;opacity:0;transition:opacity .12s}
#aim.on{opacity:1}
#aim line{stroke:url(#fade);stroke-width:3;stroke-linecap:round}
#aim circle{fill:#fff}
#aim.lit circle{fill:#1ed760}
.label{position:absolute;padding:3px 8px;border-radius:999px;background:rgba(18,18,18,.92);color:#fff;
  white-space:nowrap;opacity:0;transition:opacity .1s;pointer-events:none}
.label.on{opacity:1}
#ring.closing .item:not(.on){opacity:0;transform:scale(.7)}
#ring.closing .item.on{scale:1.35;opacity:0;transition:scale .18s,opacity .18s ease-in}
#ring.closing~#aim{opacity:0}
@media (prefers-reduced-motion:reduce){.item,.label,#aim,#ring.closing .item.on{transition:none}}
</style></head><body><div id="ring"></div>
<svg id="aim"><defs><linearGradient id="fade" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff" stop-opacity="0"/>
<stop offset="1" stop-color="#fff" stop-opacity=".85"/></linearGradient></defs><line/><circle r="4"/></svg><script>
const ring=document.getElementById('ring'),aim=document.getElementById('aim'),line=aim.querySelector('line'),dot=aim.querySelector('circle'),fade=document.getElementById('fade');
let items=[],labels=[],setup=null,lit=-1;
function dialOpen(s){
  const k=1/devicePixelRatio,size=s.item*k,[cx,cy]=s.center;
  setup=s;lit=-1;aim.setAttribute('class','');
  ring.className='';ring.textContent='';items=[];labels=[];
  s.items.forEach((it,i)=>{
    const a=s.angles[i]*Math.PI/180,x=(cx+s.radius*Math.sin(a))*k,y=(cy-s.radius*Math.cos(a))*k;
    const b=document.createElement('div');b.className='item';b.textContent=String(it.icon||'');
    Object.assign(b.style,{left:(x-size/2)+'px',top:(y-size/2)+'px',width:size+'px',height:size+'px',transitionDelay:(i*18)+'ms'});
    // The label sits just outside the action on the same line, its near edge toward the tile.
    const far=(s.radius+s.item*0.72)*k,l=document.createElement('div');l.className='label';l.textContent=String(it.label||'');
    Object.assign(l.style,{left:(cx*k+far*Math.sin(a))+'px',top:(cy*k-far*Math.cos(a))+'px',
      translate:(-50+50*Math.sin(a))+'% '+(-50-50*Math.cos(a))+'%'});
    ring.append(b,l);items.push(b);labels.push(l);
  });
  requestAnimationFrame(()=>requestAnimationFrame(()=>{ring.className='open';items.forEach(b=>b.style.transitionDelay='0ms')}));
}
// The guide line: from the tile toward the pointer, reaching out further than the hand moves,
// and stopping short of the ring. The actions nearest its direction grow a little.
function dialAim(dx,dy){
  if(!setup)return;
  const k=1/devicePixelRatio,[cx,cy]=setup.center.map(v=>v*k),d=Math.hypot(dx,dy)*k;
  if(d<2){aim.setAttribute('class','');items.forEach(b=>b.style.setProperty('--mag',1));return}
  const reach=Math.min(d*2.4,(setup.radius-setup.item*0.62)*k),ux=dx*k/d,uy=dy*k/d,x=cx+ux*reach,y=cy+uy*reach;
  for(const [el,v] of [[line,{x1:cx,y1:cy,x2:x,y2:y}],[fade,{x1:cx,y1:cy,x2:x,y2:y}],[dot,{cx:x,cy:y}]])for(const n in v)el.setAttribute(n,v[n]);
  aim.setAttribute('class',lit>=0?'on lit':'on');
  const a=(Math.atan2(dx,-dy)*180/Math.PI+360)%360,strength=Math.min(1,d/(setup.item*k*0.6));
  items.forEach((b,i)=>{
    const g=Math.abs(((a-setup.angles[i])%360+540)%360-180),near=Math.max(0,1-g/55)*strength;
    b.style.setProperty('--mag',(1+(i===lit?0.28:0.16*near)).toFixed(3));
  });
}
function dialPick(i){
  lit=i;
  items.forEach((b,j)=>b.classList.toggle('on',j===i));labels.forEach((l,j)=>l.classList.toggle('on',j===i));
  ring.classList.toggle('picking',i>=0);aim.classList.toggle('lit',i>=0);
}
function dialClose(i){dialPick(i);ring.className='closing'+(i>=0?' picking':'');aim.setAttribute('class','')}
window.ipc.postMessage('ready');
</script></body></html>"##;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect { Rect { left, top, right, bottom } }
    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn on_screen(ring: &Ring, item: f64) -> bool {
        ring.angles.iter().all(|&a| {
            let (x, y) = point(ring.center, ring.radius, a);
            x - item / 2. >= 0. && x + item / 2. <= 1920. && y - item / 2. >= 0. && y + item / 2. <= 1040.
        })
    }

    #[test]
    fn with_room_the_ring_is_even_and_starts_straight_up() {
        let ring = arrange(rect(900, 400, 1020, 520), WORK, 4, 40., 6.);
        assert_eq!(ring.angles, vec![0., 90., 180., 270.]);
        // Clear of the tile's corners.
        assert!(ring.radius >= (120f64).hypot(120.) / 2. + 26.);
    }

    #[test]
    fn in_a_corner_the_ring_keeps_to_the_open_side() {
        // Docked into the bottom-right corner: only up and left have room.
        let ring = arrange(rect(1800, 920, 1920, 1040), WORK, 4, 40., 6.);
        assert!(on_screen(&ring, 40.), "{ring:?}");
        // Nothing toward the right or bottom edge.
        assert!(ring.angles.iter().all(|&a| !(60. ..=210.).contains(&a)), "{ring:?}");
        let mut sorted = ring.angles.clone();
        sorted.sort_by(f64::total_cmp);
        for pair in sorted.windows(2) {
            let (a, b) = (point(ring.center, ring.radius, pair[0]), point(ring.center, ring.radius, pair[1]));
            assert!((a.0 - b.0).hypot(a.1 - b.1) >= 40., "actions overlap: {ring:?}");
        }
    }

    #[test]
    fn more_actions_still_fit_by_moving_further_out() {
        let ring = arrange(rect(1800, 920, 1920, 1040), WORK, 8, 40., 6.);
        assert_eq!(ring.angles.len(), 8);
        assert!(on_screen(&ring, 40.), "{ring:?}");
        let near = arrange(rect(1800, 920, 1920, 1040), WORK, 2, 40., 6.);
        assert!(ring.radius > near.radius);
    }

    #[test]
    fn against_the_top_edge_the_ring_opens_downward() {
        let ring = arrange(rect(900, 0, 1020, 120), WORK, 3, 40., 6.);
        assert!(on_screen(&ring, 40.), "{ring:?}");
        assert!(ring.angles.iter().all(|&a| a > 90. && a < 270.), "{ring:?}");
    }
}
