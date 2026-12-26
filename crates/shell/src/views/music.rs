//! What opens from the music on the bar: every player there is, and nothing else.
use super::bar::cover_color;
use crate::state::*;
use crate::ui::*;
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd, Player, Track};
use space::{GAP, PAD};

const W: f32 = 440.0;
const COVER: f32 = 92.0;
/// How tall a player is.
const PLAYER: f32 = COVER + 2.0 * space::CARD;

/// The players with something to show. Some offer controls without ever having played.
fn players(st: &State) -> impl Iterator<Item = (&Player, &Track)> {
    st.players.iter().filter_map(|p| Some((p, p.track.as_ref()?))).filter(|(p, t)| p.playing || !t.title.is_empty())
}
/// The players besides the one on the bar, those that are playing first.
pub(super) fn others(st: &State) -> Vec<(&Player, &Track)> {
    let mut v: Vec<_> = players(st).collect();
    if let Some(main) = &st.track {
        // Another tab of the same browser is another player. Titles tell them apart, but may be a moment apart too.
        let app = |t: &Track| t.app == main.app;
        if let Some(i) = v.iter().position(|(_, t)| app(t) && t.title == main.title).or_else(|| v.iter().position(|(_, t)| app(t))) {
            v.remove(i);
        }
    }
    v.sort_by_key(|(p, _)| !p.playing);
    v
}
fn tall(st: &State) -> f32 {
    players(st).count().max(1) as f32 * (PLAYER + GAP) - GAP
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, (tall(st) + PAD * 2.0).min(ctx.h - 90.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, a) = (ui.st, ui.p.area().inset(PAD, PAD));
    if players(st).next().is_none() {
        return ui.center(tr("Nothing is playing"), a, font::BODY, 400, ui.c.dim);
    }
    ui.out.body = Some((a, tall(st)));
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for (p, t) in players(st) {
        card(ui, a.cut_top(PLAYER), p, t);
        a.cut_top(GAP);
    }
}

fn card(ui: &mut Ui, r: Rect, p: &Player, t: &Track) {
    let (st, c) = (ui.st, ui.c);
    let app = st.player_owner(p).unwrap_or(&p.app);
    let art = st.covers.get(&p.key);
    let tint = cover_color(st, art);
    ui.p.fill_gradient(r, space::ROUND, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    // Under the buttons, which come later.
    ui.spot(r, &format!("{}: {}", tr("Open"), st.app_name(app)), space::ROUND, Act::Player(p.key));
    let mut a = r.inset(space::CARD, space::CARD);
    let cover = a.cut_left(COVER);
    match art {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(app.into()), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(space::CARD);
    let mut top = a.cut_top(40.0);
    // Whose it is.
    ui.picture(&IconRef::App(app.into()), top.cut_right(28.0).center(20.0, 20.0));
    let name = st.app_name(app);
    let title = if t.title.is_empty() { &name } else { &t.title };
    if t.artist.is_empty() {
        ui.text(title, top, font::TITLE, 600, c.text);
    } else {
        ui.text(title, rect(top.x, top.y, top.w, 21.0), font::TITLE, 600, c.text);
        ui.text(&t.artist, rect(top.x, top.y + 20.0, top.w, 18.0), font::SMALL, 400, c.dim);
    }
    let mut keys = a.cut_bottom(32.0);
    if t.duration > 0.0 {
        let now = t.now();
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Player(p.key)));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), font::SMALL, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), font::SMALL, 400, c.dim);
    }
    transport_keys(ui, keys, p);
}

/// The buttons a player offers, here and under the previews of its windows.
pub(super) fn transport_keys(ui: &mut Ui, keys: Rect, p: &Player) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    let [back, k, on] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    let press = |b| Act::Media(Cmd::Preview(p.key, b));
    if p.can_prev {
        ui.icon_button(back, g::PREV, tr("Previous"), press(Button::Previous));
    }
    if p.can_play_pause {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
        let (gl, l, b) = if p.playing { (g::PAUSE, tr("Pause"), Button::Pause) } else { (g::PLAY, tr("Play"), Button::Play) };
        ui.p.icon(gl, k, 14.0, ink);
        ui.spot(k, l, 16.0, press(b));
    }
    if p.can_next {
        ui.icon_button(on, g::NEXT, tr("Next"), press(Button::Next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_player_has_its_own_card() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let empty = size(&st, ctx).1;
        for (key, title, playing) in [(1, "Song", true), (2, "Video", false), (3, "", true), (4, "", false)] {
            let at = std::time::Instant::now();
            let track = Track { app: "x".into(), title: title.into(), artist: String::new(), cover: None, playing, position: 0.0, duration: 0.0, at, can_seek: false };
            st.players.push(Player { key, app: "x".into(), playing, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) });
        }
        assert_eq!(players(&st).map(|p| p.0.key).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(size(&st, ctx).1, empty + 2.0 * (PLAYER + GAP));
        // The one on the bar is not among the others, and what plays comes first.
        assert_eq!(others(&st).iter().map(|p| p.0.key).collect::<Vec<_>>(), [1, 3, 2]);
        st.track = st.players[0].track.clone();
        assert_eq!(others(&st).iter().map(|p| p.0.key).collect::<Vec<_>>(), [3, 2]);
    }
    #[test]
    fn a_player_leads_to_its_window() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, lang: Default::default(), accent: None };
        let mut st = State::new(Default::default(), look);
        let at = std::time::Instant::now();
        let track = Track { app: "web.exe".into(), title: "A Video".into(), artist: String::new(), cover: None, playing: true, position: 0.0, duration: 0.0, at, can_seek: false };
        let mut p = Player { key: 1, app: "web.exe".into(), playing: true, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) };
        assert_eq!(st.player_window(&p), None);
        for (hwnd, exe, title) in [(1, r"C:\Other.exe", "a video"), (2, r"C:\Web.exe", "News"), (3, r"C:\Web.exe", "a video - Web")] {
            st.wins.push(smooth_platform::wins::Win { hwnd, exe: exe.into(), title: title.into(), ..Default::default() });
            st.owner.insert(hwnd, exe.into());
        }
        assert_eq!(st.player_window(&p), Some(3));
        // Another page is in front there; then the window used last has to do.
        p.track = None;
        assert_eq!(st.player_window(&p), Some(2));
        // Two apps from one program: nobody can say whose it is, but a window there is.
        st.owner.insert(3, "work".into());
        assert_eq!(st.player_window(&p), Some(2));
    }
}
