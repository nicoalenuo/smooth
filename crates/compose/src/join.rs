//! One piece going into another, or coming out of it. Everything in the shell that does either does it here, so it always takes
//! two: the one that goes hangs on the other like a drop, and the other puts out a lip for it, swells with it and settles.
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
    pub(crate) fn sideways(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Top => Side::Bottom,
            Side::Right => Side::Left,
            Side::Bottom => Side::Top,
        }
    }
}

/// How far the lip it puts out reaches for the other piece: more than the gap between them. Only there does it leave its shape,
/// like a drop. And how far all its sides go out as it takes the other in: less than what is left to the edge of the screen and to a
/// circle.
const REACH: f32 = 15.0;
const SWELL: f32 = 3.0;
/// How large the lip is at most, along the side it comes out of and across.
const LIP: (f32, f32) = (64.0, 30.0);
/// How deep inside a drop ends, if the other is deep enough, and how large it is there.
const DEEP: f32 = 20.0;
const DROP: (f32, f32) = (44.0, 6.0);

/// Over how much of a piece its light fades towards one that has none.
const DIM: f32 = 40.0;

/// What the lip and the sides do, as parts of the time and of how far they go at most.
fn steps(way: Way, lip: bool) -> &'static [(f32, f32)] {
    match (way, lip) {
        // It is there first, holds on, and goes back with what it has got.
        (Way::In, true) => &[(0.14, 1.0), (0.32, 0.85), (0.56, 0.0), (1.0, 0.0)],
        (Way::In, false) => &[(0.28, 0.0), (0.48, 1.0), (0.67, -0.35), (0.84, 0.12), (1.0, 0.0)],
        // It is squeezed out, and goes back once it has let go.
        (Way::Out, true) => &[(0.14, 1.0), (0.3, 0.8), (0.56, 0.0), (1.0, 0.0)],
        (Way::Out, false) => &[(0.16, -0.6), (0.42, 0.4), (0.7, -0.12), (1.0, 0.0)],
    }
}

/// The lip of `host` while it is inside, right behind that side, and which way it goes. `at`: the middle of what it is for.
fn lip(host: Rect, at: (f32, f32), side: Side, k: f32) -> (Rect, (f32, f32)) {
    let (long, high) = (LIP.0 * k, LIP.1 * k);
    if side.sideways() {
        let d = high.min(host.h * 0.7).min(host.w);
        let y = (at.1 - d / 2.0).clamp(host.y, (host.bottom() - d).max(host.y));
        return match side {
            Side::Left => (rect(host.x, y, d, d), (-REACH * k, 0.0)),
            _ => (rect(host.right() - d, y, d, d), (REACH * k, 0.0)),
        };
    }
    // Clear of the round ends, where it would stick out.
    let (w, h) = (long.min(host.w - host.h.min(host.w / 2.0)), high.min(host.h));
    let end = (host.h / 2.0).min((host.w - w) / 2.0);
    let x = (at.0 - w / 2.0).clamp(host.x + end, host.right() - end - w);
    match side {
        Side::Top => (rect(x, host.y, w, h), (0.0, -REACH * k)),
        _ => (rect(x, host.bottom() - h, w, h), (0.0, REACH * k)),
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

/// What `host` does as `guest`, in pixels, goes into it or comes out of it. `after`: when that sets out.
pub fn answer(way: Way, host: (&Glass, &Carrier), guest: Rect, motion: Motion, k: f32, after: Duration) -> Result<()> {
    let Some(spring) = motion.gulp() else { return Ok(()) };
    let (glass, carrier) = host;
    let r = glass.target().rect;
    let side = Side::of(r, guest);
    glass.dim(side, DIM * k, after, motion.answering())?;
    let all = [Side::Left, Side::Top, Side::Right, Side::Bottom].map(|s| {
        // What is beside it is as high, and would stick out above it if that got any lower.
        let least = if side.sideways() && !s.sideways() { 0.0 } else { f32::MIN };
        steps(way, false).iter().map(|(t, v)| (*t, (v * SWELL * k).max(least))).collect()
    });
    glass.bulge(all, after, motion.answering())?;
    if let Some(b) = &*carrier.bead.borrow() {
        let (r, to) = lip(r, (guest.cx(), guest.cy()), side, k);
        b.reach(r, to, steps(way, true), after, motion.answering())?;
    }
    if way == Way::In {
        glass.swell(spring, after + motion.gulping(), k)?;
    }
    Ok(())
}
/// Does one that turns from `now` into `then` run over `guest` by itself?
fn covers(now: Rect, then: Rect, guest: Rect) -> bool {
    then.contains(guest.cx(), guest.cy()) && !now.contains(guest.cx(), guest.cy())
}

/// `guest` goes into `host`, or comes out of it to where it belongs. Says how long that takes. `turns`: the host turns into
/// something else at the same time, and has enough to do with that.
pub fn join(way: Way, host: (&Glass, &Carrier), guest: (&Glass, &Carrier), motion: Motion, k: f32, turns: bool) -> Result<Duration> {
    let (glass, carrier) = guest;
    let (now, h, there) = (host.0.shape(Instant::now()).rect, host.0.target().rect, glass.target());
    // The host may have risen towards the pointer, and they have to meet where it is.
    glass.lift(host.0.lifted(), motion.follow().filter(|_| !carrier.hidden()))?;
    if way == Way::In && covers(now, h, there.rect) {
        // It goes to meet the other one, lower than that or it would be a wave on top of it. What is on it is gone by then, or it
        // would be seen through what comes.
        if let Some(flow) = motion.soak() {
            let side = Side::of(now, there.rect);
            host.0.dim(side, DIM * k, Duration::ZERO, motion.answering())?;
            glass.dim(side.opposite(), DIM * k, Duration::ZERO, motion.answering())?;
            glass.flow_to(Shape { rect: drop_in(now, there.rect, side, k), radius: there.radius }, flow, side.sideways())?;
        }
        carrier.merge(motion.soaking(), motion.content_out())?;
        return Ok(motion.soaking());
    }
    let side = Side::of(h, there.rect);
    let r = drop_in(h, there.rect, side, k);
    let inside = Shape { rect: r, radius: there.radius };
    if !turns && (now.w - h.w).abs().max((now.h - h.h).abs()) <= REACH * k {
        answer(way, host, there.rect, motion, k, Duration::ZERO)?;
    } else if motion.gulp().is_some() {
        host.0.dim(side, DIM * k, Duration::ZERO, motion.answering())?;
    }
    if motion.gulp().is_some() {
        glass.dim(side.opposite(), DIM * k, Duration::ZERO, motion.answering())?;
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
    fn a_lip_is_hidden_until_it_comes_out_where_the_other_is() {
        for guest in [rect(30.0, 56.0, 370.0, 60.0), rect(300.0, -60.0, 370.0, 60.0), rect(52.0, 8.0, 40.0, 40.0), rect(338.0, 8.0, 40.0, 40.0)] {
            let side = Side::of(PILL, guest);
            let (r, (dx, dy)) = lip(PILL, (guest.cx(), guest.cy()), side, 1.0);
            assert_eq!(PILL.union(r), PILL);
            let out = r.offset(dx, dy);
            assert!(out.w < PILL.w / 3.0 && PILL.union(out) != PILL);
            assert_eq!(Side::of(PILL, out), if side.sideways() { side } else { Side::of(PILL, PILL.offset(0.0, dy * 4.0)) });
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
            for lip in [true, false] {
                let s = steps(way, lip);
                assert_eq!(s.last(), Some(&(1.0, 0.0)));
                assert!(s.windows(2).all(|w| w[0].0 < w[1].0));
            }
            assert_eq!(steps(way, true)[0].1, 1.0, "the lip sets out first");
        }
        let m = Motion::default();
        let arrives = m.gulping().as_secs_f32() / m.answering().as_secs_f32();
        let swells = steps(Way::In, false).iter().find(|s| s.1 == 1.0).unwrap().0;
        assert!(arrives < swells && swells < arrives + 0.15, "it swells with what it gets, and not before: {arrives}");
    }
}
