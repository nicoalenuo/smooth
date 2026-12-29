//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::fit_apps;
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

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in what `ctx` says about the bar. In the
/// middle is the most urgent of what goes on, in full, with the next two in circles and the batteries behind them; the other
/// islands are next to that.
/// `grown`: an island that has turned into a panel of that size.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let open = |i: Island| grown.filter(|g| g.0 == i).map(|g| g.1);
    ctx.main = grown.map(|g| g.0).filter(|i| i.central()).or(st.ongoing().first().copied());
    // What opens takes them in.
    let opens = grown.is_some_and(|g| g.0.central());
    let circles = if opens { vec![] } else { st.circles(ctx.main) };
    let batteries = (!opens && st.batteries_wait(ctx.main)).then(|| bar::size(st, sh, *ctx, Island::Batteries));
    let main = ctx.main.map(|i| (i, open(i).unwrap_or_else(|| bar::size(st, sh, *ctx, i))));
    // How far the middle reaches to either side. With nothing there the others are next to each other.
    let reach = |n: usize| main.map_or(-GAP / 2.0, |m| m.1 .0 / 2.0 + if circles.len() > n { GAP + bar::H } else { 0.0 });
    let (before, behind) = (reach(0), reach(1) + batteries.map_or(0.0, |s| GAP + s.0));

    let (mut left, mut right, mut after) = (vec![], vec![], false);
    for i in &st.cfg.bar.order {
        let w = if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 };
        after |= *i == Island::Pill;
        if !i.central() && (w > 0.0 || matches!(i, Island::Apps) || open(*i).is_some()) {
            if after { &mut right } else { &mut left }.push((*i, w));
        }
    }
    // From the middle outwards.
    left.reverse();
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    let least = 10.0 + bar::SLOT;
    loop {
        let others: f32 = left.iter().chain(&right).filter(|i| i.0 != Island::Apps).map(|i| i.1 + GAP).sum();
        let room = ctx.w - 2.0 * MARGIN - before - behind - others - GAP;
        ctx.apps = fit_apps(n, bar::SLOT, 10.0, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let out = |v: &[(Island, f32)]| v.iter().enumerate().filter(|(_, i)| !i.0.fixed() && open(i.0).is_none()).map(|(n, i)| (n, i.0)).next_back();
        let Some((_, gone)) = [out(&left), out(&right)].into_iter().flatten().max_by_key(|o| o.0) else { break };
        left.retain(|i| i.0 != gone);
        right.retain(|i| i.0 != gone);
    }
    let sizes = |v: Vec<(Island, f32)>| -> Vec<_> { v.into_iter().map(|(i, _)| (i, open(i).unwrap_or_else(|| bar::size(st, sh, *ctx, i)))).collect() };
    let (left, right) = (sizes(left), sizes(right));
    let long = |v: &[(Island, (f32, f32))]| v.iter().map(|i| i.1 .0 + GAP).sum::<f32>();
    // It leaves the middle of the screen only for want of room.
    let mid = (ctx.w / 2.0).min(ctx.w - MARGIN - behind - long(&right)).max(MARGIN + before + long(&left)).round();

    let mut out: Vec<(Island, f32, (f32, f32))> = vec![];
    let mut x = mid - before;
    for (i, s) in left {
        x -= GAP + s.0;
        out.insert(0, (i, x, s));
    }
    if let Some((i, s)) = main {
        let (from, to) = (mid - s.0 / 2.0, mid + s.0 / 2.0);
        out.extend(circles.first().map(|c| (*c, from - GAP - bar::H, (bar::H, bar::H))));
        out.push((i, from, s));
        out.extend(circles.get(1).map(|c| (*c, to + GAP, (bar::H, bar::H))));
        out.extend(batteries.map(|s| (Island::Batteries, mid + behind - s.0, s)));
    }
    let mut x = mid + behind + GAP;
    for (i, s) in right {
        out.push((i, x, s));
        x += s.0 + GAP;
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    // What a panel pushes over the end of the screen is left out. All of them grow away from the edge.
    let on = |x: f32, w: f32| x >= MARGIN && x + w <= ctx.w - MARGIN;
    out.into_iter()
        .filter(|(i, x, s)| open(*i).is_some() || on(*x, s.0))
        .map(|(i, x, (w, h))| (i, rect(x.min(ctx.w - MARGIN - w).max(MARGIN).round(), if bottom { ctx.h - MARGIN - h } else { MARGIN }, w, h)))
        .collect()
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

/// The pill, or what else is in the middle in full. Notifications hang below it, go into it, and come out of it.
pub fn main(ctx: Ctx, places: &[(Island, Rect)]) -> Option<Rect> {
    places.iter().find(|p| Some(p.0) == ctx.main).map(|p| p.1)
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
        (Ctx { apps: 0, main: None, monitor: 0, w, h }, State::new(Default::default(), look))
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
            let (mid, far) = (ctx.w / 2.0, inset(&st));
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
    fn the_pill_opens_up_for_what_is_dragged_there() {
        use crate::state::Catch;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let mut row = |st: &State| islands(st, &sh, &mut ctx, None);
        let of = |v: &[(Island, Rect)], i: Island| v.iter().find(|x| x.0 == i).unwrap().1;
        assert!(!row(&st).iter().any(|i| i.0 == Island::Pill), "nothing to say");
        // Whatever else goes on makes room for it.
        st.track = Some(song("Title", "Artist"));
        let mut last = 0.0;
        for (open, takes) in [(0.0, false), (0.5, false), (1.0, true)] {
            st.catching = Some(Catch { open, takes, count: 3 });
            let all = row(&st);
            let now = of(&all, Island::Pill);
            assert!(now.w > last && (now.cx() - 960.0).abs() <= 1.0 && !all.iter().any(|i| i.0 == Island::Music));
            last = now.w;
        }
        assert!(of(&row(&st), Island::Pill).h > bar::H);
    }

    fn song(title: &str, artist: &str) -> smooth_platform::media::Track {
        let at = std::time::Instant::now();
        smooth_platform::media::Track {
            app: "x".into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 0.0,
            at,
            can_seek: false,
        }
    }
    #[test]
    fn what_goes_on_shares_the_middle_and_leaves_no_holes() {
        use crate::state::Timer;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let close = |v: &[(Island, Rect)]| assert!(v.windows(2).all(|p| (p[1].1.x - p[0].1.right() - GAP).abs() <= 1.0), "{v:?}");
        let middle = |v: &[(Island, Rect)]| v.iter().copied().filter(|p| p.0.central()).collect::<Vec<_>>();
        let rest = islands(&st, &sh, &mut ctx, None);
        assert!(middle(&rest).is_empty() && ctx.main.is_none(), "with nothing to say there is no pill");
        close(&rest);
        let at = std::time::Instant::now();
        let soon = at + std::time::Duration::from_secs(60);
        let mut check = |st: &State, order: &[Island]| {
            let v = islands(st, &sh, &mut ctx, None);
            close(&v);
            let m = middle(&v);
            assert_eq!(m.iter().map(|p| p.0).collect::<Vec<_>>(), order);
            let main = main(ctx, &v).unwrap();
            assert!((main.cx() - 960.0).abs() <= 1.0 && main.w <= bar::LONGEST, "{main:?}");
            assert!(m.iter().all(|p| p.1 == main || (p.1.w, p.1.h) == (bar::H, bar::H)));
        };
        st.owner.insert(1, "A program with a very long name ".repeat(4));
        st.progress.insert(1, smooth_core::tasks::Progress::Going(0.5));
        check(&st, &[Island::Work]);
        st.progress.clear();
        st.track = Some(song(&"A very long name ".repeat(9), &"Someone and all of their friends ".repeat(4)));
        check(&st, &[Island::Music]);
        st.timers.push(Timer { id: 1, total: 600, ends: soon, paused: None, focus: false });
        check(&st, &[Island::Timer, Island::Music]);
        st.volume_until = Some(soon);
        check(&st, &[Island::Pill]);
        // What opens has the middle to itself as well.
        let v = islands(&st, &sh, &mut ctx, Some((Island::Timer, (420.0, 200.0))));
        close(&v);
        assert_eq!(middle(&v).iter().map(|p| p.0).collect::<Vec<_>>(), [Island::Timer]);
    }
    #[test]
    fn all_batteries_are_in_sight_and_leave_the_pill_where_it_is() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let device = |b| smooth_platform::net::Bluetooth { connected: true, battery: b, ..Default::default() };
        st.net.devices = [Some(80), None, Some(20), Some(55)].map(device).into();
        let mut middle = |st: &State| islands(st, &sh, &mut ctx, None).into_iter().filter(|p| p.0.central()).collect::<Vec<_>>();
        assert!(middle(&st).is_empty(), "nobody has asked for them");
        st.cfg.bar.batteries = true;
        let alone = middle(&st);
        assert_eq!((alone.len(), alone[0].0), (1, Island::Batteries));
        st.track = Some(song("A name", "Someone"));
        st.in_use.microphone = vec!["chat".into()];
        for more in [false, true] {
            if more {
                st.owner.insert(1, "x".into());
                st.progress.insert(1, smooth_core::tasks::Progress::Going(0.5));
            }
            let v = middle(&st);
            let (last, main) = (v.last().unwrap(), v.iter().find(|p| p.0 == Island::Music).unwrap());
            assert!(last.0 == Island::Batteries && last.1.w > 2.0 * bar::H && last.1.w < alone[0].1.w, "{v:?}");
            assert!((main.1.cx() - 960.0).abs() <= 1.0 && v.len() == 3 + more as usize, "{v:?}");
            assert!(v.windows(2).all(|p| (p[1].1.x - p[0].1.right() - GAP).abs() <= 1.0), "{v:?}");
        }
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert_eq!(middle(&st).len(), 1, "what has just happened takes them in");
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
                assert!(v.iter().any(|i| i.0.central()));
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
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            assert!(v[0].1.x >= MARGIN && v[v.len() - 1].1.right() <= w - MARGIN, "{v:?} on {w}");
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
