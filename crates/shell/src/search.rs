//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use crate::views::start::ROWS;
use smooth_core::catalog::Go;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
pub use smooth_core::search::runs;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, in the language of this program. Windows has a much longer list, but only in
/// its own.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, (kind, scope): (&'static str, Scope), act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, scope, score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    hit(&st.app_name(id), "", IconRef::App(id.into()), (tr("App"), Scope::Apps), Act::Launch(id.into()), score)
}
/// The menu with everything else that can be done with a result.
pub fn menu(h: &Hit) -> Option<Menu> {
    match (&h.act, &h.icon) {
        (Act::Launch(id), _) => Some(Menu::StartApp(id.clone())),
        (Act::Window(_), IconRef::App(id)) if !id.is_empty() => Some(Menu::App(id.clone())),
        (_, IconRef::File(p)) => Some(Menu::File(p.clone())),
        _ => None,
    }
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !smooth_core::tasks::is_link(id) {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    // Windows lets nobody else pin something in its Start menu.
    if st.windows_pins().is_none() {
        let start = crate::views::start::pinned(st).iter().any(|p| p == id);
        v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    }
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // The list of Windows has a button of its own.
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
pub fn file_hit(query: &str, f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let kind = if f.folder { tr("Folder") } else { tr("File") };
    hit(&f.name, &dir, IconRef::File(f.path.clone()), (kind, Scope::Files), Act::Url(f.path.clone()), search::file_score(query, &f.name))
}

/// Is it a shortcut to something that is found as an app already?
pub fn listed(st: &State, f: &smooth_platform::files::Hit) -> bool {
    if !smooth_platform::files::shortcut(&f.path) {
        return false;
    }
    let name = search::words(&smooth_platform::util::file_stem(&f.path));
    st.apps.iter().any(|a| (!f.leads.is_empty() && (a.target.eq_ignore_ascii_case(&f.leads) || a.id.eq_ignore_ascii_case(&f.leads))) || search::words(&a.name) == name)
}

/// What Windows lists as its settings.
fn settings(st: &State, q: &str) -> Vec<Hit> {
    let words: Vec<String> = search::words(q).split_whitespace().map(|w| format!(" {w}")).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut v: Vec<Hit> = st
        .settings
        .iter()
        .filter(|s| words.iter().all(|w| s.words.contains(w.as_str())))
        .map(|s| {
            let act = Act::Setting(s.go.clone());
            // Found by its name, or only by the words that go with it.
            let named = search::score(q, &s.name).filter(|s| *s >= 300).map_or(250, |s| s - 45);
            let score = named + switch(st, &act).is_some() as i32 * 250;
            hit(&s.name, "", IconRef::Glyph(s.glyph.unwrap_or(g::SETTINGS)), (tr("Settings"), Scope::Settings), act, score)
        })
        .collect();
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    // Among everything else they must leave room for the files.
    v.truncate(if st.scope == Scope::Settings { ROWS } else { 3 });
    v
}
/// The switch next to a setting that can be changed right here.
pub fn switch(st: &State, act: &Act) -> Option<(bool, Act)> {
    let Act::Setting(Go::Page(page)) = act else { return None };
    if page.contains("target=SystemSettings_Device_BluetoothRadioToggle&") {
        st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on)))
    } else if page == "page=SettingsPageNetworkWiFi" {
        st.net.wifi.map(|on| (on, Act::Wifi(!on)))
    } else {
        None
    }
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), (tr("Result"), Scope::All), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && ["timer", "minutnik", "temporizador"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), (tr("Command"), Scope::All), Act::Timer(s), 990));
        }
    }
    if let Some((what, to)) = quickadd::level(q) {
        let what = search::words(what);
        let mut levels = vec![("Volume", g::SPEAKER, Act::Volume(to))];
        if !st.screens.is_empty() {
            levels.push(("Brightness", g::SUN, Act::Brightness(to)));
        }
        for (name, glyph, act) in levels {
            // The beginning of the word is enough.
            if what.trim().len() > 2 && [name, tr(name)].iter().any(|n| search::words(n).starts_with(&what)) {
                v.push(hit(&format!("{}: {:.0}%", tr(name), to * 100.0), "", IconRef::Glyph(glyph), (tr("Command"), Scope::Settings), act, 990));
            }
        }
    }
    for d in st.net.devices.iter().filter(|d| d.sounds()) {
        if let Some(s) = search::score(q, &d.name) {
            let what = if d.connected { tr("Disconnect") } else { tr("Connect") };
            v.push(hit(&d.name, what, IconRef::Glyph(crate::views::bar::device_glyph(d)), ("Bluetooth", Scope::Settings), Act::Link(d.id, !d.connected), s));
        }
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 11] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Do not disturb", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), (tr("Command"), Scope::Settings), act, s - 30));
        }
    }
    let found = settings(st, q);
    for (name, url, glyph) in PAGES.iter().filter(|_| found.is_empty()) {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), "", IconRef::Glyph(*glyph), (tr("Settings"), Scope::Settings), Act::Url(url.to_string()), s - 45));
        }
    }
    v.extend(found);
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), (tr("Open window"), Scope::Apps), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    arrange(&mut v, st.scope);
    v
}
/// Only what is in the scope, the best answer first. Of what fits on the panel, things of a kind are together.
pub fn arrange(v: &mut Vec<Hit>, scope: Scope) {
    v.retain(|h| scope == Scope::All || h.scope == scope);
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    let shown = v.len().min(ROWS);
    if shown > 2 {
        let order: Vec<Scope> = v[1..shown].iter().map(|h| h.scope).collect();
        v[1..shown].sort_by_key(|h| order.iter().position(|s| *s == h.scope));
    }
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !query.trim().is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).map(|h| Hit { score: search::file_score(query, &h.title), ..h.clone() }));
        arrange(&mut v, st.scope);
    }
    v
}
/// The results for a query that was just typed. Until the index answers, the files that still fit stay.
pub fn typed(st: &State, query: &str) -> Vec<Hit> {
    let still: Vec<Hit> = st.results.iter().filter(|h| search::score(query, &h.title).is_some()).cloned().collect();
    refresh(st, query, &still)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook::default();
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("shut"), "Shut down");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn settings_of_windows_are_found_and_switched() {
        let mut st = state();
        let one = |name: &str, more: &str, go: &str| smooth_platform::settings::Setting { name: name.into(), words: search::words(&format!("{name} {more}")), glyph: None, go: Go::Page(go.into()) };
        st.settings = vec![
            one("Bluetooth y otros dispositivos", "", "page=SettingsPageDevices"),
            one("Activar Bluetooth", "encender", "page=SettingsPageDevices&target=SystemSettings_Device_BluetoothRadioToggle&ActivationType=Search"),
            one("Pantalla", "monitor;bluetooth", "page=SettingsPageDisplay"),
            one("Mouse", "bluetooth", "page=SettingsPageMouse"),
        ];
        st.net.bluetooth = Some(true);
        let v = results(&st, "bluetoo");
        assert_eq!((v.len(), v[0].title.as_str()), (3, "Activar Bluetooth"));
        assert!(matches!(switch(&st, &v[0].act), Some((true, Act::Bluetooth(false)))));
        assert!(switch(&st, &v[1].act).is_none());
        assert_eq!(results(&st, "encender blue").len(), 1);
        st.scope = Scope::Settings;
        assert_eq!(results(&st, "bluetoo").len(), 4);
    }
    #[test]
    fn levels_and_devices_are_set_from_here() {
        let mut st = state();
        let bt = |name: &str, kind, connected| smooth_platform::net::Bluetooth { name: name.into(), kind, connected, ..Default::default() };
        let act = |st: &State, q: &str| results(st, q).first().map(|h| h.act.clone());
        assert!(matches!(act(&st, "vol 30"), Some(Act::Volume(v)) if v == 0.3));
        assert!(act(&st, "vo 30").is_none() && act(&st, "brightness 50").is_none(), "no screen lets us");
        st.screens = vec![smooth_platform::power::Screen { monitor: 1, level: 1.0 }];
        assert!(matches!(act(&st, "brightness 50%"), Some(Act::Brightness(v)) if v == 0.5));
        use smooth_platform::net::Kind;
        st.net.devices = vec![bt("Quiet Phones", Kind::Headphones, false), bt("Loud Box", Kind::Speaker, true), bt("Quiet Mouse", Kind::Mouse, false)];
        assert!(matches!(act(&st, "quiet"), Some(Act::Link(_, true))));
        assert!(matches!(act(&st, "loud"), Some(Act::Link(_, false))));
        assert!(act(&st, "quiet mouse").is_none(), "it comes by itself");
    }
    #[test]
    fn pinning_can_be_taken_back() {
        let mut st = state();
        let can = |st: &State, on: bool| with_app(st, "notepad").concat().iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        assert!(can(&st, false) && !can(&st, true));
    }
    #[test]
    fn things_of_a_kind_are_together_below_the_best_answer() {
        let mut v: Vec<Hit> = [(90, Scope::Apps), (80, Scope::Settings), (70, Scope::Apps), (60, Scope::Files), (50, Scope::Settings), (40, Scope::Apps)]
            .into_iter()
            .map(|(score, scope)| hit("x", "", IconRef::Glyph(g::APPS), ("", scope), Act::None, score))
            .collect();
        arrange(&mut v, Scope::All);
        assert_eq!(v.iter().map(|h| h.score).collect::<Vec<_>>(), [90, 80, 50, 70, 40, 60]);
        arrange(&mut v, Scope::Apps);
        assert_eq!(v.iter().map(|h| h.score).collect::<Vec<_>>(), [90, 70, 40]);
    }
    #[test]
    fn shortcuts_to_apps_are_not_found_twice() {
        let mut st = state();
        st.apps[1].name = "Gate II: Enhanced".into();
        (st.apps[2].target, st.apps[3].id) = (r"C:\Steam\steam.exe".into(), "steam://rungameid/1".into());
        let f = |path: &str, leads: &str| smooth_platform::files::Hit { name: path.into(), path: path.into(), folder: false, leads: leads.into() };
        assert!(listed(&st, &f(r"C:\D\Gate II Enhanced.url", "")));
        assert!(listed(&st, &f(r"C:\D\Games.lnk", r"c:\steam\Steam.exe")) && listed(&st, &f(r"C:\D\Sums.url", "steam://rungameid/1")));
        assert!(!listed(&st, &f(r"C:\D\Notepad.txt", "")) && !listed(&st, &f(r"C:\D\Report.lnk", r"C:\report.pdf")));
        assert!(runs(r"C:\a.EXE") && !runs(r"C:\a.pdf") && !runs("a"));
    }
    #[test]
    fn apps_and_files_have_a_menu() {
        let st = state();
        assert!(matches!(menu(&results(&st, "notep")[0]), Some(Menu::StartApp(id)) if id == "notepad"));
        let file = file_hit("a", &smooth_platform::files::Hit { name: "a.txt".into(), path: r"C:\a.txt".into(), folder: false, ..Default::default() });
        assert!(matches!(menu(&file), Some(Menu::File(p)) if p == r"C:\a.txt"));
        assert!(menu(&results(&st, "2+2")[0]).is_none());
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn nothing_leads_to_the_web() {
        for q in ["zzzz", "yt lofi beats", "rust-lang.org", "how tall is the eiffel tower"] {
            assert!(results(&state(), q).is_empty(), "{q}");
        }
    }
    #[test]
    fn files_stay_while_they_fit() {
        let mut st = state();
        st.results = vec![file_hit("z", &smooth_platform::files::Hit { name: "zebra.txt".into(), path: r"C:\zebra.txt".into(), folder: false, ..Default::default() })];
        assert_eq!((typed(&st, "zeb").len(), typed(&st, "zebq").len(), typed(&st, " ").len()), (1, 0, 0));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit("notep", &smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false, ..Default::default() }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
