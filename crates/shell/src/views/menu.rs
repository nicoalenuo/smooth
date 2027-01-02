//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// From the edge of the menu to its rows.
const EDGE: f32 = space::SIDE;
/// Marks a line that only says something.
const QUESTION: char = ' ';
const TASKS: &str = "taskmgr.exe";

impl Menu {
    /// The menu of whatever has none of its own there: it is about what that piece of glass is about. No menu repeats
    /// what a panel has a button or a switch for, neither there nor on the bar.
    pub fn of(st: &State, w: &What) -> Option<Menu> {
        Some(match w {
            What::Island(Island::Pill) if st.pill() == Pill::Volume => Menu::sound(),
            What::Island(Island::Music) => super::music::on_bar(st).map_or(Menu::Bar, |p| Menu::Track(p.key)),
            What::Island(Island::Notes) | What::Widget(Island::Notes) => Menu::notifications(),
            What::Island(Island::InUse) | What::Widget(Island::InUse) => super::home::uses(st).first().map_or(Menu::Bar, |u| u.4.clone()),
            What::Island(Island::System) | What::Widget(Island::System) => Menu::System,
            What::Island(Island::Network) | What::Widget(Island::Network) | What::Quick(Quick::Wifi) => Menu::network(st),
            What::Island(Island::Batteries) | What::Quick(Quick::Bluetooth) => Menu::bluetooth(),
            What::Island(_) => Menu::Bar,
            What::Quick(Quick::Sound) => Menu::sound(),
            What::Quick(Quick::Power) => Menu::power(),
            What::Home | What::Quick(Quick::Timer) => Menu::Clock,
            What::Windows(id) => Menu::App(id.clone()),
            What::Note(key) => Menu::Told(st.told_by(*key)?.note.id),
            _ => return None,
        })
    }
    pub fn network(st: &State) -> Menu {
        Menu::Page(tr("Network"), if st.net.wireless { "ms-settings:network-wifi" } else { "ms-settings:network" })
    }
    pub fn bluetooth() -> Menu {
        Menu::Page("Bluetooth", "ms-settings:bluetooth")
    }
    pub fn sound() -> Menu {
        Menu::Page(tr("Sound"), "ms-settings:sound")
    }
    pub fn power() -> Menu {
        Menu::Page(tr("Power"), "ms-settings:powersleep")
    }
    pub fn display() -> Menu {
        Menu::Page(tr("Display"), "ms-settings:display")
    }
    pub fn notifications() -> Menu {
        Menu::Page(tr("Notifications"), "ms-settings:notifications")
    }
}

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    let page = |label: &str, to: &str| i(g::SETTINGS, label, Act::Url(to.into()));
    match m {
        Menu::OnBar(m) => {
            // What the bar itself has comes last, and only there.
            let mut v = items(st, monitor, m);
            v.retain(|i| !i.as_ref().is_some_and(|i| matches!(&i.act, Act::Url(u) if u == TASKS)));
            v.push(None);
            v.extend(items(st, monitor, &Menu::Bar));
            v
        }
        Menu::Page(label, to) => vec![page(label, to)],
        Menu::Wifi(ssid) => {
            let Some(w) = st.net.networks.iter().find(|w| w.ssid == *ssid) else { return vec![] };
            let mut v = vec![];
            if w.known {
                v.extend([bad(g::DELETE, tr("Forget this network"), Act::Forget(w.profile.clone())), None]);
            }
            v.push(page(tr("Known networks"), "ms-settings:network-wifisettings"));
            v
        }
        Menu::Waiting(all) => {
            let on = st.ongoing();
            let ctx = Ctx { apps: 0, main: None, monitor, w: 0.0, h: 0.0 };
            let row = |n: &Island| super::bar::waiting(st, ctx, *n).map(|(glyph, label, act)| i(glyph, &label, act));
            all.iter().filter(|n| on.contains(n)).filter_map(row).collect()
        }
        Menu::Clock => vec![page(tr("Date and time"), "ms-settings:dateandtime"), page(tr("Notifications"), "ms-settings:notifications")],
        Menu::Track(key) => {
            let Some(p) = st.players.iter().find(|p| p.key == *key) else { return vec![] };
            let mut v = vec![i(g::WINDOW, &format!("{} {}", tr("Open"), st.app_name(st.player_owner(p).unwrap_or(&p.app))), Act::Player(*key))];
            if let Some(t) = p.track.as_ref().filter(|t| !t.title.is_empty()) {
                let text = if t.artist.is_empty() { t.title.clone() } else { format!("{} – {}", t.title, t.artist) };
                v.push(i(g::COPY, tr("Copy the title"), Act::Copy(text)));
            }
            v
        }
        Menu::System => vec![
            i(g::SPEED, tr("Task Manager"), Act::Url(TASKS.into())),
            i(g::DISK, tr("Storage"), Act::Url("ms-settings:storagesense".into())),
            i(g::INFO, tr("About this PC"), Act::Url("ms-settings:about".into())),
        ],
        Menu::Disk(letter) => vec![i(g::FOLDER, tr("Open"), Act::Url(format!("{letter}:\\"))), i(g::DISK, tr("Storage"), Act::Url("ms-settings:storagesense".into()))],
        Menu::Program(exe) => {
            let mut v = vec![i(g::SPEED, tr("Task Manager"), Act::Url(TASKS.into()))];
            if exe.contains(":\\") {
                v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(exe.clone())));
            }
            // Only what has a window: the others may be parts of Windows.
            let app = st.wins.iter().find(|w| w.exe.eq_ignore_ascii_case(exe)).and_then(|w| st.owner.get(&w.hwnd));
            if let Some(id) = app.filter(|id| !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER)) {
                v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
            }
            v
        }
        Menu::Told(id) => {
            let Some(n) = st.notes.iter().chain(st.toasts.iter().map(|t| &t.note)).find(|n| n.id == *id) else { return vec![] };
            let mut v = vec![];
            if !n.aumid.is_empty() && st.opens(n) {
                v.push(i(g::WINDOW, tr("Open"), Act::NoteOpen(*id)));
            }
            if !v.is_empty() {
                v.push(None);
            }
            if n.from_phone() && !st.cfg.alerts.muted.contains(&n.aumid) {
                // The settings have a list of them, with a button to undo it. For programs of this computer Windows has one, see below.
                let from = n.aumid.clone();
                v.push(i(g::BELL, &tr("Do not show those of {}").replace("{}", &n.app), Act::Set(Rc::new(move |c| c.alerts.muted.push(from.clone())))));
            }
            v.push(page(tr("Notifications"), "ms-settings:notifications"));
            v
        }
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let link = smooth_core::tasks::is_link(id);
            let mut v = vec![];
            if open && !link {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !link {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone()))];
            if search::runs(path) {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(path.clone())));
            }
            v.extend([i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]);
            v
        }
        Menu::Bar => {
            vec![i(g::SPEED, tr("Task Manager"), Act::Url(TASKS.into())), i(g::SETTINGS, smooth_core::APP, Act::Open(What::Settings(Page::General)))]
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            None,
            i(g::SETTINGS, tr("Account settings"), Act::Url("ms-settings:yourinfo".into())),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = if st.cfg.bar.all_tray { vec![] } else { vec![i(glyph, label, super::quick::toggle_pin(key.clone()))] };
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let (glyph, label) = if x.pinned { (g::UNPIN, tr("Unpin")) } else { (g::PIN, tr("Pin")) };
            let mut v = vec![i(g::COPY, tr("Copy"), Act::StashCopy(*id)), i(glyph, label, Act::StashPin(*id)), None];
            match &x.kind {
                StashKind::Files(f) => {
                    if let [f] = &f[..] {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                    }
                    if let Some(f) = f.first() {
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_none()) {
                v.pop();
            }
            v
        }
        Menu::Shot(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let open = x.face().map(|p| i(g::WINDOW, tr("Open"), Act::Url(p.into())));
            [i(g::COPY, tr("Copy"), Act::StashCopy(*id))].into_iter().chain(open).collect()
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, font::BODY, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 54.0 + 2.0 * EDGE, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 2.0 * EDGE)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(EDGE, EDGE);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + space::ROW, r.cy() - 0.5, r.w - 2.0 * space::ROW, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(space::ROW, 0.0), font::BODY, 600, c.text);
            continue;
        }
        ui.spot(r.inset(0.0, space::APART / 2.0), &i.label, space::ROUND, i.act);
        let mut q = r.inset(space::ROW, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.glyph(i.glyph, q.cut_left(space::GLYPH), space::GLYPH, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, font::BODY, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn everything_on_the_bar_has_a_menu() {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook::default());
        for w in Island::ALL.iter().filter(|i| **i != Island::Timer).map(|i| What::Island(*i)).chain([What::Home, What::Quick(Quick::Wifi), What::Quick(Quick::Sound)]) {
            let m = Menu::of(&st, &w).unwrap_or_else(|| panic!("{w:?}"));
            assert!(!items(&st, 0, &m).is_empty(), "{w:?}");
        }
        // Without music there is no player to do anything with, and a menu has none of its own.
        assert_eq!(Menu::of(&st, &What::Island(Island::Music)), Some(Menu::Bar));
        assert_eq!(Menu::of(&st, &What::Menu(Menu::Bar)), None);
        assert_eq!(Menu::of(&st, &What::Settings(Page::General)), None);
        // On the bar the way to our own settings is always there.
        let last = |st: &State| items(st, 0, &Menu::OnBar(Box::new(Menu::Clock))).pop().flatten().map(|i| i.act);
        assert!(matches!(last(&st), Some(Act::Open(What::Settings(_)))));
        // So is the one to the Task Manager, once, also where the menu has it already.
        let tasks = |m: Menu| items(&st, 0, &m).iter().flatten().filter(|i| matches!(&i.act, Act::Url(u) if u == TASKS)).count();
        for m in [Menu::Bar, Menu::OnBar(Box::new(Menu::Clock)), Menu::OnBar(Box::new(Menu::System))] {
            assert_eq!(tasks(m.clone()), 1, "{m:?}");
        }
        // The panels have switches of their own for these.
        for q in [Quick::Wifi, Quick::Bluetooth, Quick::Sound, Quick::Power] {
            assert!(matches!(Menu::of(&st, &What::Quick(q)), Some(Menu::Page(..))), "{q:?}");
        }
        // The last circle lists what it stands for, as long as that goes on.
        let hour = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        st.timers = vec![Timer { id: 1, total: 60, ends: hour, paused: None, focus: false }];
        let waits = |st: &State| items(st, 0, &Menu::Waiting(vec![Island::Timer, Island::InUse])).into_iter().flatten().map(|i| i.act).collect::<Vec<_>>();
        assert!(matches!(waits(&st)[..], [Act::Toggle(What::Widget(Island::Timer))]));
        st.in_use.camera = vec!["chat".into()];
        assert!(matches!(waits(&st)[..], [Act::Toggle(What::Widget(Island::Timer)), Act::Toggle(What::Widget(Island::InUse))]));
        // What may be a part of Windows is not ended from here.
        let ends = |st: &State| items(st, 0, &Menu::Program(r"C:\a.exe".into())).iter().flatten().any(|i| matches!(i.act, Act::EndTask(_)));
        assert!(!ends(&st));
        st.wins.push(smooth_platform::wins::Win { hwnd: 1, exe: r"C:\A.exe".into(), ..Default::default() });
        st.owner.insert(1, "a".into());
        assert!(ends(&st));
    }
}
