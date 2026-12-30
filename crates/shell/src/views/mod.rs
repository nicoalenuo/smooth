//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub mod home;
pub mod menu;
pub mod music;
pub mod quick;
pub mod settings;
pub mod start;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{font, space, Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const DRIVES: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const PLAYERS: u32 = 1 << 24;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::Music => tr("Music").into(),
        What::Start => tr("Start").into(),
        What::Shot => tr("Screenshot").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) => t.clone(),
        What::Note(_) => settings::island_name(smooth_core::config::Island::Pill).into(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | ICONS | CLOCK | SOUND | LISTS,
        What::Note(_) => NOTES | EDIT | ICONS,
        What::Island(I::Music) => MEDIA | PLAYERS | ICONS,
        What::Island(I::InUse) => PRIVACY | SOUND | APPS,
        What::Island(I::Drives) => DRIVES,
        What::Widget(I::Drives) => DRIVES | VIEW,
        What::Island(I::Timer) => TIMER,
        What::Widget(I::Timer) => TIMER | EDIT | VIEW,
        What::Island(I::Work) | What::Widget(I::Work) => APPS | ICONS,
        What::Island(I::Notes | I::Phone) => NOTES | ICONS,
        What::Widget(I::Notes | I::Phone) => NOTES | ICONS | CLOCK | EDIT | VIEW,
        What::Island(I::Status) => CLOCK | NOTES | NET | SOUND | POWER | WEATHER | TRAY | ICONS | LISTS,
        What::Island(I::Batteries) => NET,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::System | I::Network) => STATS,
        What::Widget(I::System | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Widget(_) => VIEW,
        What::Home => TRAY | NOTES | NET | ICONS | CLOCK | LISTS | EDIT | VIEW | PRIVACY | APPS,
        What::Music => PLAYERS | MEDIA | ICONS | APPS | VIEW,
        What::Start => SEARCH | NET | ICONS | APPS | EDIT | VIEW,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Quick(crate::state::Quick::Timer) => TIMER | EDIT | VIEW,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT,
        What::Weather => WEATHER,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(_) => VIEW,
        What::Tip(_) => 0,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | TRAY,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, ctx: Ctx, w: &What) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(i) if bar::circle(ctx, *i) => (format!("circle{i:?}{:?}", bar::more(st, ctx, *i)), String::new()),
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Alarm => st.alarm.as_ref().map_or(String::new(), |h| format!("a{}", h.more)),
                Pill::Hint => st.hint.as_ref().map_or(String::new(), |h| format!("h{:?}{}{}", h.shows, h.text, h.more)),
                Pill::Catch => format!("c{}", st.catching.is_some_and(|c| c.takes)),
                p => format!("{p:?}"),
            },
            String::new(),
        ),
        What::Island(I::Music) => (format!("music{}", st.track.as_ref().map_or("", |t| t.title.as_str())), String::new()),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        // What is found takes the place of the list. The field stays, as somebody is writing in it.
        What::Start => ("start".into(), start::searching(st).to_string()),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Note(k) => st.told_by(*k).map_or((0.0, 0.0), |t| bar::note_size(st, sh, t)),
        What::Home => home::size(st, sh, ctx),
        What::Music => music::size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Shot => clips::shot_size(st),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(smooth_core::config::Island::Notes) => home::notes_size(st, sh, ctx, Whose::Pc),
        What::Widget(smooth_core::config::Island::Phone) => home::notes_size(st, sh, ctx, Whose::Phone),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Tip(t) => (sh.measure(t, font::SMALL, 400, None).0.min(420.0).ceil() + 22.0, 30.0),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Corner radius of the glass.
pub fn radius(w: &What, h: f32) -> f32 {
    let q = if matches!(w, What::Tip(_)) { space::ROUND } else { space::GLASS };
    q.min(h / 2.0)
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Note(k) => bar::draw_note(ui, *k),
        What::Home => home::draw(ui),
        What::Music => music::draw(ui),
        What::Start => start::draw(ui),
        What::Shot => clips::shot(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(smooth_core::config::Island::Notes) => home::draw_notes(ui, Whose::Pc),
        What::Widget(smooth_core::config::Island::Phone) => home::draw_notes(ui, Whose::Phone),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::Tip(t) => ui.center(t, ui.p.area().inset(6.0, 0.0), font::SMALL, 400, ui.c.text),
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::Music => music::body(ui),
        What::Start => start::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Widget(smooth_core::config::Island::Notes) => home::notes(ui, Whose::Pc),
        What::Widget(smooth_core::config::Island::Phone) => home::notes(ui, Whose::Phone),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        let key = |st: &State, w: &What| key(st, Ctx { apps: 0, main: None, monitor: 0, w: 1920.0, h: 1080.0 }, w);
        let home = key(&st, &What::Home);
        st.tab = Tab::Stash;
        let notes = key(&st, &What::Home);
        assert_eq!(change(&home, &notes), Change::Content);
        st.month = true;
        assert_eq!(change(&notes, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
        let start = key(&st, &What::Start);
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("a"));
        assert_eq!(change(&start, &key(&st, &What::Start)), Change::Content);
    }
}
