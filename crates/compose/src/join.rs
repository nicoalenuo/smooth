//! One piece going into another, or coming out of it. Everything in the shell that does either does it here, so it always takes
//! two: the one that goes hangs on the other like a drop, and the other reaches out for it, swells with it and settles.
//!
//! The neck between them is not made here but by `goo`, for all pieces that have joined it.
use crate::glass::{Glass, Shape};
use crate::play::Carrier;
use smooth_motion::{Flow, Motion};
use smooth_shapes::{rect, Rect};
use std::time::{Duration, Instant};
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    In,
    Out,
}

/// On which side of it the other one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Top,
    Right,
    Bottom,
}
impl Side {
    /// Where `guest` is, seen from `host`.
    pub fn of(host: Rect, guest: Rect) -> Side {
        let (dx, dy) = (guest.cx() - host.cx(), guest.cy() - host.cy());
        // Beside it is only what overlaps with it from top to bottom.
        match dy.abs() * 2.0 < host.h.max(guest.h) {
            true if dx < 0.0 => Side::Left,
            true => Side::Right,
            false if dy < 0.0 => Side::Top,
            false => Side::Bottom,
        }
    }
    fn sideways(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// How far the side next to the other piece reaches out for it: more than the gap between them. And how far
/// the others go out as it is taken in: less than what is left to the edge of the screen and to a circle.
const REACH: f32 = 12.0;
const SWELL: f32 = 3.0;
/// How deep inside a drop ends, if the other is deep enough, and how large it is there.
const DEEP: f32 = 20.0;
const DROP: (f32, f32) = (44.0, 6.0);

/// What each side does, as parts of the time and of how far it goes at most: the near one, and the others.
fn steps(way: Way, near: bool) -> &'static [(f32, f32)] {
    match (way, near) {
        // It is there first, holds on, and springs back with what it has got.
        (Way::In, true) => &[(0.14, 1.0), (0.34, 0.9), (0.48, 0.65), (0.67, -0.25), (0.84, 0.08), (1.0, 0.0)],
        (Way::In, false) => &[(0.28, 0.0), (0.48, 1.0), (0.67, -0.35), (0.84, 0.12), (1.0, 0.0)],
        // It is squeezed out at one side, and that springs back once it has let go.
        (Way::Out, true) => &[(0.14, 1.0), (0.34, 0.8), (0.58, -0.3), (0.8, 0.1), (1.0, 0.0)],
        (Way::Out, false) => &[(0.16, -0.6), (0.42, 0.4), (0.7, -0.12), (1.0, 0.0)],
    }
}

/// The drop inside `host` which `guest` turns into, or comes from. `k`: pixels per unit.
fn drop_in(host: Rect, guest: Rect, side: Side, k: f32) -> Rect {
    let deep = |all: f32| (all / 2.0).min(DEEP * k);
    if side.sideways() {
        // Around the middle of the round end.
        let (w, h) = (guest.w.min(host.h) / 2.0, guest.h.min(host.h) / 2.0);
        let x = if side == Side::Left { host.x + deep(host.w) } else { host.right() - deep(host.w) };
        return rect(x - w / 2.0, guest.cy() - h / 2.0, w, h);
    }
    let (w, h) = ((DROP.0 * k).min(host.w), DROP.1 * k);
    let x = (guest.cx() - w / 2.0).clamp(host.x, host.right() - w);
    rect(x, if side == Side::Top { host.y + deep(host.h) - h } else { host.bottom() - deep(host.h) }, w, h)
}

/// What `host` does as something goes into it or comes out of it at that side. `after`: when that sets out.
pub fn answer(way: Way, host: &Glass, side: Side, motion: Motion, k: f32, after: Duration) -> Result<()> {
    let Some(spring) = motion.gulp() else { return Ok(()) };
    let all = [Side::Left, Side::Top, Side::Right, Side::Bottom].map(|s| {
        // What is beside it is as high, and would stick out above it if that got any lower.
        let least = if side.sideways() && !s.sideways() { 0.0 } else { f32::MIN };
        let most = if s == side { REACH } else { SWELL };
        steps(way, s == side).iter().map(|(t, v)| (*t, (v * most * k).max(least))).collect()
    });
    host.bulge(all, after, motion.answering())?;
    if way == Way::In {
        host.swell(spring, after + motion.gulping(), k)?;
    }
    Ok(())
}

/// Does one that turns from `now` into `then` run over `guest` by itself?
fn covers(now: Rect, then: Rect, guest: Rect) -> bool {
    then.contains(guest.cx(), guest.cy()) && !now.contains(guest.cx(), guest.cy())
}

/// `guest` goes into `host`, or comes out of it to where it belongs. Says how long that takes. `turns`: the host turns into
/// something else at the same time, and has enough to do with that.
pub fn join(way: Way, host: &Glass, guest: (&Glass, &Carrier), motion: Motion, k: f32, turns: bool) -> Result<Duration> {
    let (glass, carrier) = guest;
    let (now, h, there) = (host.shape(Instant::now()).rect, host.target().rect, glass.target());
    if way == Way::In && covers(now, h, there.rect) {
        // It only waits to be run over, lower than what comes or it would be a wave on top of that, and what is on it is gone by then, or it would be seen through the other.
        if let Some(flow) = motion.soak() {
            let r = there.rect;
            glass.flow_to(Shape { rect: r.inset(r.w / 4.0, r.h / 4.0), radius: there.radius }, flow, true)?;
        }
        carrier.merge(motion.soaking(), motion.content_out())?;
        return Ok(motion.soaking());
    }
    let side = Side::of(h, there.rect);
    let r = drop_in(h, there.rect, side, k);
    let inside = Shape { rect: r, radius: there.radius };
    if !turns && (now.w - h.w).abs().max((now.h - h.h).abs()) <= REACH * k {
        answer(way, host, side, motion, k, Duration::ZERO)?;
    }
    match way {
        Way::In => {
            match motion.soak() {
                Some(flow) => glass.flow_to(inside, flow, side.sideways())?,
                None => glass.move_to(inside, None)?,
            }
            carrier.merge(motion.soaking(), motion.soaking() / 2)?;
            Ok(motion.soaking())
        }
        Way::Out => {
            if let Some(flow) = motion.pour() {
                glass.move_to(inside, None)?;
                // Beside the other it gets as high as that only once it is out.
                let flow = if side.sideways() { Flow { sides: flow.near, ..flow } } else { flow };
                glass.flow_to(there, flow, side.sideways())?;
            }
            carrier.drip(motion.dripping())?;
            Ok(motion.dripping())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: Rect = Rect { x: 100.0, y: 8.0, w: 230.0, h: 40.0 };

    #[test]
    fn a_drop_ends_inside_the_other_piece_whatever_side_it_comes_from() {
        let all = [
            (rect(30.0, 56.0, 370.0, 60.0), Side::Bottom),
            (rect(30.0, -60.0, 370.0, 60.0), Side::Top),
            (rect(52.0, 8.0, 40.0, 40.0), Side::Left),
            (rect(338.0, 8.0, 40.0, 40.0), Side::Right),
            (rect(600.0, 300.0, 200.0, 120.0), Side::Bottom),
        ];
        for (guest, side) in all {
            assert_eq!(Side::of(PILL, guest), side);
            let d = drop_in(PILL, guest, side, 1.0);
            assert_eq!(PILL.union(d), PILL, "{d:?}");
        }
    }
    #[test]
    fn a_notice_runs_over_the_circles_beside_the_pill() {
        let (notice, circle) = (rect(20.0, 8.0, 390.0, 40.0), rect(52.0, 8.0, 40.0, 40.0));
        assert!(covers(PILL, notice, circle));
        assert!(!covers(PILL, PILL, circle) && !covers(notice, PILL, circle));
    }
    #[test]
    fn both_take_part_and_all_sides_end_where_they_were() {
        for way in [Way::In, Way::Out] {
            for near in [true, false] {
                let s = steps(way, near);
                assert_eq!(s.last(), Some(&(1.0, 0.0)));
                assert!(s.windows(2).all(|w| w[0].0 < w[1].0));
            }
            assert_eq!(steps(way, true)[0].1, 1.0, "the near side sets out first");
        }
        let m = Motion::default();
        let arrives = m.gulping().as_secs_f32() / m.answering().as_secs_f32();
        let swells = steps(Way::In, false).iter().find(|s| s.1 == 1.0).unwrap().0;
        assert!(arrives < swells && swells < arrives + 0.15, "it swells with what it gets, and not before: {arrives}");
    }
}
