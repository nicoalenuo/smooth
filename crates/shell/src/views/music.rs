//! What opens from the music on the bar: every player there is, and nothing else.
use super::bar::cover_color;
use crate::state::*;
use crate::ui::*;
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd, Player, Track};
use space::{PAD, ROUND, ROW};

const W: f32 = space::WIDE;
const COVER: f32 = 92.0;
/// How tall a player is.
const PLAYER: f32 = COVER + 2.0 * ROW;

/// The players with something to show. Some offer controls without ever having played.
fn players(st: &State) -> impl Iterator<Item = (&Player, &Track)> {
    st.players_shown().into_iter().filter_map(|p| Some((p, p.track.as_ref()?))).filter(|(p, t)| p.playing || !t.title.is_empty())
}
/// The player on the bar.
pub(super) fn on_bar(st: &State) -> Option<&Player> {
    let main = st.track.as_ref()?;
    // Another tab of the same browser is another player. Titles tell them apart, but may be a moment apart too.
    let mine = || players(st).filter(|(_, t)| t.app == main.app);
    mine().find(|(_, t)| t.title == main.title).or_else(|| mine().next()).map(|p| p.0)
}
/// The players besides that one, those that are playing first.
pub(super) fn others(st: &State) -> Vec<(&Player, &Track)> {
    let main = on_bar(st).map(|p| p.key);
    let mut v: Vec<_> = players(st).filter(|(p, _)| Some(p.key) != main).collect();
    v.sort_by_key(|(p, _)| !p.playing);
    v
}
fn tall(st: &State) -> f32 {
    players(st).count().max(1) as f32 * PLAYER
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, (PAD - space::HEAD_SLACK + space::HEAD + space::GAP + tall(st) + space::SIDE).min(ctx.h - 90.0))
}

pub fn draw(ui: &mut Ui) {
    // What is below the last cover is part of its row.
    let (st, mut a) = (ui.st, ui.panel_in((space::HEAD_SLACK, ROW)));
    ui.head(&mut a, tr("Music"), None);
    if players(st).next().is_none() {
        return ui.empty(a, g::PLAY, tr("Nothing is playing"), "");
    }
    ui.out.body = Some((a, tall(st)));
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for (p, t) in players(st) {
        player(ui, a.cut_top(PLAYER), p, t);
    }
}

fn player(ui: &mut Ui, r: Rect, p: &Player, t: &Track) {
    let (st, c) = (ui.st, ui.c);
    let app = st.player_owner(p).unwrap_or(&p.app);
    let art = st.covers.get(&p.key);
    let from = ui.out.spots.len();
    // Under the buttons, which come later.
    ui.spot(r.inset(0.0, space::APART), &format!("{}: {}", tr("Open"), st.app_name(app)), space::ROW_ROUND, Act::Player(p.key));
    let mut a = r.inset(ROW, ROW);
    let cover = a.cut_left(COVER);
    match art {
        Some(k) => ui.p.image(&k.1, cover, ROUND, 1.0),
        None => {
            ui.p.fill(cover, ROUND, c.track);
            ui.picture(&IconRef::App(app.into()), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(14.0);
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
        let line = rect(a.x, a.y + 1.0, a.w, 18.0);
        let v = (now / t.duration) as f32;
        let color = cover_color(st, art);
        if t.can_seek {
            ui.slider_in(color, line, v, tr("Position"), Slide::Player(p.key));
        } else {
            ui.bar(line, v, color, c.track);
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), font::SMALL, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), font::SMALL, 400, c.dim);
    }
    transport_keys(ui, keys, p);
    ui.about(from, Menu::Track(p.key));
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
        let (gl, l, b) = if p.playing { (g::PAUSE, tr("Pause"), Button::Pause) } else { (g::PLAY, tr("Play"), Button::Play) };
        ui.p.icon(gl, k, 18.0, c.text);
        ui.spot(k, l, space::ROW_ROUND, press(b)).tip = Some(l.into());
    }
    if p.can_next {
        ui.icon_button(on, g::NEXT, tr("Next"), press(Button::Next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_player_has_its_own_place() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let empty = size(&st, ctx).1;
        for (key, app, title, playing) in
            [(1, "x", "Song", true), (2, "y", "Video", false), (3, "z", "", true), (4, "w", "", false), (5, "x", "", true), (6, "x", "Before", false), (7, "y", "Before", false)]
        {
            let at = std::time::Instant::now();
            let track = Track { app: app.into(), title: title.into(), artist: String::new(), album: String::new(), cover: None, playing, position: 0.0, duration: 0.0, at, can_seek: false };
            st.players.push(Player { key, app: app.into(), of: None, playing, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) });
        }
        assert_eq!(players(&st).map(|p| p.0.key).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(size(&st, ctx).1, empty + 2.0 * PLAYER);
        // The one on the bar is not among the others, and what plays comes first.
        assert_eq!(others(&st).iter().map(|p| p.0.key).collect::<Vec<_>>(), [1, 3, 2]);
        st.track = st.players[0].track.clone();
        assert_eq!(others(&st).iter().map(|p| p.0.key).collect::<Vec<_>>(), [3, 2]);
        // Of those an app has paused, the one on the bar.
        st.track = st.players[6].track.clone();
        assert_eq!(players(&st).map(|p| p.0.key).collect::<Vec<_>>(), [1, 3, 7]);
    }
    #[test]
    fn a_helper_is_no_player_of_its_own() {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
        let at = std::time::Instant::now();
        for (key, app, of) in [(1, "tool.exe", Some(r"C:\Films\films.exe")), (2, "films.id", None), (3, "other.exe", Some(r"C:\Other\Main.exe"))] {
            let track = Track { app: app.into(), title: app.into(), artist: String::new(), album: String::new(), cover: None, playing: false, position: 0.0, duration: 0.0, at, can_seek: false };
            st.players.push(Player { key, app: app.into(), of: of.map(Into::into), playing: false, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) });
        }
        let shown = |st: &State| players(st).map(|p| p.0.key).collect::<Vec<_>>();
        assert!(st.join_players().is_empty(), "nobody knows yet whose the others are");
        st.wins.push(smooth_platform::wins::Win { hwnd: 1, exe: r"C:\Films\Films.exe".into(), ..Default::default() });
        st.owner.insert(1, "films.id".into());
        assert_eq!(st.join_players(), [(1, 2)]);
        // The third one is all that its app has to show.
        assert_eq!(shown(&st), [2, 3]);
        st.wins.clear();
        assert!(st.join_players().is_empty() && shown(&st) == [2, 3], "without its window");
        st.players.remove(1);
        st.join_players();
        assert_eq!(shown(&st), [1, 3], "nobody else is left to show it");
    }
    #[test]
    fn a_player_leads_to_its_window() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        let at = std::time::Instant::now();
        let track =
            Track { app: "web.exe".into(), title: "A Video".into(), artist: String::new(), album: String::new(), cover: None, playing: true, position: 0.0, duration: 0.0, at, can_seek: false };
        let mut p = Player { key: 1, app: "web.exe".into(), of: None, playing: true, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) };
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
