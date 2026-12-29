//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, join, row, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar, with as much between it and the windows as between it and the edge.
pub const STRIP: f32 = bar::H + MARGIN * 2.0;

/// The part of the edge that brings a hidden bar back, on a screen this wide: the middle half. What windows have in
/// their corners, such as the button that closes them, stays out of it.
pub fn calling(w: i32) -> (i32, i32) {
    (w / 4, w - w / 4)
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    around(st, sh, ctx, grown, None)
}
/// The same, where the pill does not move `still` when it comes: the island under the pointer.
pub fn around(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, still: Option<Island>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| !matches!(i.kind, Island::Music | Island::Timer | Island::Batteries) || i.w > 0.0 || grown.is_some_and(|g| g.0 == i.kind));
    if st.pill_rests() && grown.is_none_or(|g| g.0 != Island::Pill) {
        items.retain(|i| i.kind != Island::Pill);
    }
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && grown.is_none_or(|g| g.0 != i.kind)).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let line = |items: &[Item<Island>]| in_line(items, ctx.w, still, grown.is_none());
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The others stay as
    // they are without it. Where there is no room for that, it is one of them.
    let corner = items.last().filter(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let fits = |row: &[Placed<Island>], c: &Placed<Island>| row.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
    let (mut placed, corner) = match corner.map(|c| (line(&items[..items.len() - 1]), c)) {
        Some((rest, c)) if fits(&rest, &c) => (rest, Some(c)),
        _ => (line(&items), None),
    };
    if let Some((i, s)) = grown {
        // It opens to both sides of where it was, and the others make room.
        placed = grow(&placed, i, s.0, 0.5, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    let corner = corner.filter(|c| fits(&placed, c));
    placed.extend(corner);
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let place = |p: Placed<Island>| {
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Status => bar::size(st, sh, *ctx, p.kind).1,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { ctx.h - MARGIN - h } else { MARGIN }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// The islands side by side, in the middle. `comes`: what the pill says for a moment does not move the island somebody
/// points at, or else the music. Those on the other side of it make room.
fn in_line(items: &[Item<Island>], w: f32, still: Option<Island>, comes: bool) -> Vec<Placed<Island>> {
    let placed = row(items, w, GAP);
    let Some(at) = items.iter().position(|i| i.kind == Island::Pill).filter(|_| comes) else { return placed };
    let mut others = items.to_vec();
    let pill = others.remove(at);
    let find = |k: Island| others.iter().position(|i| i.kind == k);
    let held = still.and_then(find).or_else(|| find(Island::Music));
    let rest = row(&others, w, GAP);
    join(&rest, at, pill, held.is_some_and(|h| h >= at), w, GAP, MARGIN).unwrap_or_else(|| {
        // No room on that side. Then all of them move, as little as possible.
        let (Some(h), Some(end)) = (held, placed.last().map(|p| p.x + p.w)) else { return placed };
        let now = placed[if h >= at { h + 1 } else { h }].x;
        let by = (rest[h].x - now).min(w - MARGIN - end).max(MARGIN - placed[0].x);
        placed.into_iter().map(|p| Placed { x: p.x + by, ..p }).collect()
    })
}

/// How far from the edge that begins which opens from the bar.
pub fn inset(st: &State) -> f32 {
    MARGIN + bar::H + if st.cfg.bar.magnify { 16.0 } else { 10.0 }
}
/// A panel always has the same place below its button. Notifications make room for it, see `stack`.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let inset = inset(st);
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// What notifications are in line with while the bar is there: the clock, as they are in the panel behind it afterwards.
pub fn hang(st: &State, sh: &Shared, ctx: Ctx, places: &[(Island, Rect)]) -> f32 {
    match places.iter().find(|p| p.0 == Island::Status) {
        Some((_, r)) if r.h == bar::H => r.x + bar::clock(st, sh, ctx),
        Some((_, r)) => r.cx(),
        None => ctx.w / 2.0,
    }
}
/// Where notifications go: one after the other, away from the bar, around `mid`, from `far` off the edge on. Those that do
/// not fit are left out. `over`: an open panel; where it would cover them they go next to it.
pub fn stack(st: &State, sh: &Shared, ctx: Ctx, mid: f32, mut far: f32, over: Option<Rect>) -> Vec<(u32, Rect)> {
    let sizes: Vec<_> = st.told().iter().map(|t| (t.key, bar::note_size(st, sh, t))).collect();
    let widest = sizes.iter().map(|s| s.1 .0).fold(0.0, f32::max);
    let place = |w: f32| (mid - w / 2.0).round().clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let over = over.filter(|p| p.x < place(widest) + widest + GAP && place(widest) - GAP < p.right());
    // On the right of it, or else on the left. Without room on either side it covers them.
    let beside = over.and_then(|p| if p.right() + GAP + widest <= ctx.w - MARGIN { Some((p, true)) } else { (p.x - GAP - widest >= MARGIN).then_some((p, false)) });
    let mut out = vec![];
    for (key, (w, h)) in sizes {
        if far + h > ctx.h - MARGIN {
            break;
        }
        let x = match beside {
            Some((p, true)) => p.right() + GAP,
            Some((p, false)) => p.x - GAP - w,
            None => place(w),
        };
        out.push((key, rect(x, if st.cfg.bar.edge == Edge::Bottom { ctx.h - far - h } else { far }, w, h)));
        far += h + GAP;
    }
    out
}
/// Is this point at one of them, or in a gap between them?
pub fn among(mut parts: impl Iterator<Item = Rect>, x: f32, y: f32) -> bool {
    let Some(first) = parts.next() else { return false };
    let (l, t, r, b) = parts.fold((first.x, first.y, first.right(), first.bottom()), |a, p| (a.0.min(p.x), a.1.min(p.y), a.2.max(p.right()), a.3.max(p.bottom())));
    rect(l, t, r - l, b - t).inset(-GAP, -GAP).contains(x, y)
}
/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom) - gap - s.1 } else { from.bottom().max(MARGIN + bar::H) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook::default();
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn the_corners_do_not_call_the_bar() {
        assert_eq!(calling(2560), (640, 1920));
        assert_eq!(calling(1366), (341, 1025));
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Status, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Without room to stand apart, and anywhere else in the order, it is one of the row.
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
    }
    #[test]
    fn notifications_go_one_below_the_other() {
        let sh = shared();
        for edge in [Edge::Top, Edge::Bottom] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            for (title, field) in [("One", None), ("Two", Some("Reply".to_string())), ("A much longer title than that of the others", None)] {
                let offer = smooth_core::toast::Offer { field, ..Default::default() };
                let note = smooth_platform::notify::Note {
                    id: 1,
                    app: "x".into(),
                    aumid: "x".into(),
                    title: title.into(),
                    body: String::new(),
                    at: 0,
                    face: None,
                    lasts: Default::default(),
                    later: Default::default(),
                    offer,
                };
                st.toast(note, std::time::Duration::from_secs(60));
            }
            let places = islands(&st, &sh, &mut ctx, None);
            let (mid, far) = (hang(&st, &sh, ctx, &places), inset(&st));
            let list = stack(&st, &sh, ctx, mid, far, None);
            assert_eq!(list.iter().map(|n| n.0).collect::<Vec<_>>(), st.toasts.iter().map(|t| t.key).collect::<Vec<_>>());
            let all: Vec<Rect> = list.iter().map(|n| n.1).collect();
            // None of them reaches the bar.
            assert!(places.iter().all(|p| if edge == Edge::Top { all[0].y >= p.1.bottom() + GAP } else { all[0].bottom() <= p.1.y - GAP }));
            for w in all.windows(2) {
                let gap = if edge == Edge::Top { w[1].y - w[0].bottom() } else { w[0].y - w[1].bottom() };
                assert!((gap - GAP).abs() < 0.01, "{gap}");
                assert!((w[0].cx() - w[1].cx()).abs() <= 1.0);
            }
            // A panel that opens there has its usual place, and they go next to it: on the right, or else on the left.
            for (x, right) in [(mid, true), (ctx.w, false)] {
                let r = popover(&st, ctx, rect(x, 0.0, 0.0, 0.0), (400.0, 600.0));
                let list = stack(&st, &sh, ctx, x, far, Some(r));
                assert!(list.len() == 3 && list.iter().all(|n| if right { n.1.x == r.right() + GAP } else { n.1.right() == r.x - GAP }));
                assert!(if edge == Edge::Top { list[0].1.y == r.y } else { list[0].1.bottom() == r.bottom() });
            }
            // One at the side leaves them alone.
            assert_eq!(stack(&st, &sh, ctx, mid, far, Some(rect(MARGIN, 60.0, 200.0, 600.0))), list);
            // On a very low screen there is no room for all of them.
            assert!(stack(&st, &sh, Ctx { h: 260.0, ..ctx }, mid, far, None).len() < 3);
            // Without the bar they begin right at the edge.
            let first = stack(&st, &sh, ctx, mid, MARGIN, None)[0].1;
            assert_eq!(if edge == Edge::Top { first.y } else { ctx.h - first.bottom() }, MARGIN);
            // From one to the next the pointer stays among them.
            let (low, high) = all.iter().fold((f32::MAX, 0f32), |a, r| (a.0.min(r.y), a.1.max(r.bottom())));
            assert!((low as i32..high as i32).all(|y| among(all.iter().copied(), all[0].cx(), y as f32)));
            assert!(!among(all.iter().copied(), all[0].cx(), low - 20.0) && !among(all.iter().copied(), all[0].cx(), high + 20.0) && !among(all.iter().copied(), 10.0, all[0].cy()));
        }
    }
    #[test]
    fn notifications_hang_below_the_clock() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for order in [[Island::System, Island::Status, Island::Apps], [Island::Apps, Island::System, Island::Status]] {
            st.cfg.bar.order = order.to_vec();
            let v = islands(&st, &sh, &mut ctx, None);
            let own = v.iter().find(|p| p.0 == Island::Status).unwrap().1;
            let mid = hang(&st, &sh, ctx, &v);
            // It is the last button of its island.
            assert!(mid > own.cx() && mid < own.right(), "{mid} in {own:?}");
        }
        assert_eq!(hang(&st, &sh, ctx, &[]), ctx.w / 2.0);
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let width = |st: &State| bar::size(st, &sh, ctx, Island::Status).0;
        let one = width(&st);
        st.tray[0].hidden = true;
        let none = width(&st);
        assert!(one > none);
        st.tray[0].hidden = false;
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let all = width(&st) - none;
        assert!(all > one - none && all <= ctx.w * 0.2);
        // Without pins there are none, unless all of them belong there.
        st.cfg.bar.tray_pins.clear();
        assert_eq!(width(&st), none);
        st.cfg.bar.all_tray = true;
        assert_eq!(width(&st), none + all);
    }

    #[test]
    fn a_pill_with_nothing_to_say_is_not_on_the_bar() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let mut there = |st: &State, grown: Option<(Island, (f32, f32))>| islands(st, &sh, &mut ctx, grown).iter().any(|i| i.0 == Island::Pill);
        assert!(st.cfg.home.stash && !there(&st, None), "not even with a stash");
        assert!(there(&st, Some((Island::Pill, (456.0, 700.0)))), "a panel grows out of it");
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert!(there(&st, None));
    }

    #[test]
    fn the_clock_opens_up_for_what_is_dragged_there() {
        use crate::state::Catch;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let mut row = |st: &State| islands(st, &sh, &mut ctx, None);
        let of = |v: &[(Island, Rect)], i: Island| v.iter().find(|x| x.0 == i).unwrap().1;
        let (usual, mut last) = (row(&st), 0.0);
        for c in [Catch::Near(0.0), Catch::Near(0.5), Catch::Above(1.0)] {
            st.catching = Some((0, c));
            let now = of(&row(&st), Island::Status);
            assert!(now.w > last && now.w >= of(&usual, Island::Status).w);
            last = now.w;
        }
        let open = row(&st);
        assert!(of(&open, Island::Status).h > bar::H);
        assert_ne!(of(&open, Island::Apps).x, of(&usual, Island::Apps).x, "the others make room");
        st.catching = Some((7, Catch::Above(1.0)));
        assert_eq!(row(&st), usual, "on another screen");
    }

    #[test]
    fn a_timer_has_an_island_of_its_own() {
        use crate::state::Timer;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.home.stash = false;
        let mut there = |st: &State, i: Island| islands(st, &sh, &mut ctx, None).iter().find(|x| x.0 == i).map(|x| x.1.w);
        assert_eq!(there(&st, Island::Timer), None);
        let at = std::time::Instant::now();
        let timer = |id, secs| Timer { id, total: 600, ends: at + std::time::Duration::from_secs(secs), paused: None, focus: false };
        st.timers.push(timer(1, 600));
        assert!(there(&st, Island::Pill).is_none() && there(&st, Island::Timer).is_some());
        let one = there(&st, Island::Timer);
        st.timers.push(timer(2, 60));
        assert!(there(&st, Island::Timer) > one, "it says that there are more");
    }

    #[test]
    fn nothing_else_touches_the_music() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.home.stash = false;
        let mut place = |st: &State, i: Island| islands(st, &sh, &mut ctx, None).iter().find(|x| x.0 == i).map(|x| x.1);
        assert_eq!(place(&st, Island::Music), None);
        let at = std::time::Instant::now();
        st.track = Some(smooth_platform::media::Track {
            app: "x".into(),
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 0.0,
            at,
            can_seek: false,
        });
        for music_first in [true, false] {
            st.volume_until = None;
            let alone = place(&st, Island::Music);
            assert!(alone.is_some() && place(&st, Island::Pill).is_none());
            st.volume_until = Some(at + std::time::Duration::from_secs(60));
            // There is something next to it, and it stays where it is.
            let (music, pill) = (place(&st, Island::Music), place(&st, Island::Pill).unwrap());
            assert_eq!(music, alone);
            assert_eq!(pill.x > music.unwrap().x, music_first);
            smooth_core::layout::move_to(&mut st.cfg.bar.order, &Island::Music, &Island::Pill);
        }
        let t = st.track.as_mut().unwrap();
        (t.title, t.artist) = ("A very long name ".repeat(9), "Someone and all of their friends ".repeat(4));
        assert_eq!(place(&st, Island::Music).unwrap().w, crate::ui::space::WIDE, "as wide as what it opens, and no wider");
    }

    #[test]
    fn the_pill_does_not_move_what_is_under_the_pointer() {
        let sh = shared();
        let (mut ctx, mut st) = screen(2560.0, 1440.0);
        st.cfg.home.stash = false;
        st.cfg.bar.order = vec![Island::System, Island::Apps, Island::Status, Island::Pill, Island::Music];
        let at = std::time::Instant::now();
        st.track = Some(smooth_platform::media::Track {
            app: "x".into(),
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 0.0,
            at,
            can_seek: false,
        });
        let rest = islands(&st, &sh, &mut ctx, None);
        st.volume_until = Some(at + std::time::Duration::from_secs(60));
        let least: f32 = rest.iter().map(|r| r.1.w + GAP).sum::<f32>() + bar::size(&st, &sh, ctx, Island::Pill).0 + 2.0 * MARGIN;
        for (w, exact) in [(2560.0, true), (least + 40.0, false)] {
            ctx.w = w;
            st.volume_until = None;
            let rest = islands(&st, &sh, &mut ctx, None);
            st.volume_until = Some(at + std::time::Duration::from_secs(60));
            for (i, r) in &rest {
                let v = around(&st, &sh, &mut ctx, None, Some(*i));
                assert_eq!(v.len(), rest.len() + 1);
                assert!(v[0].1.x >= MARGIN && v[v.len() - 1].1.right() <= w - MARGIN, "{v:?}");
                let x = v.iter().find(|p| p.0 == *i).unwrap().1.x;
                assert!(if exact { x == r.x } else { (x - r.x).abs() < 200.0 }, "{i:?} went from {} to {x}", r.x);
            }
        }
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [
                None,
                Some((Island::Pill, (456.0, 700.0))),
                Some((Island::Status, (384.0, 500.0))),
                Some((Island::Apps, (420.0, 640.0))),
                Some((Island::Timer, (420.0, 200.0))),
                Some((Island::System, (420.0, 600.0))),
            ] {
                let (mut ctx, mut st) = screen(w, h);
                st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::H - 10.0);
        }
    }
    #[test]
    fn all_islands_are_equally_tall() {
        let sh = shared();
        let (mut ctx, mut st) = screen(2560.0, 1440.0);
        st.cfg.bar.order = Island::ALL.to_vec();
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            let v = islands(&st, &sh, &mut ctx, None);
            assert!(v.iter().all(|(_, r)| (r.y, r.h) == (v[0].1.y, bar::H)), "{v:?}");
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // The one that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
