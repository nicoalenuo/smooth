//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, StashKind};
use smooth_core::tasks::{Progress, Task};
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [es] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        if let ["changes", old, new, out] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            return changes(old.as_ref(), new.as_ref(), out.as_ref());
        }
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        use smooth_core::i18n::Lang;
        smooth_core::i18n::set(if has("es") { Lang::Es } else { Lang::En });
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let made_up = || demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        if has("all") {
            return all(&gfx, made_up, args.get(1).map_or(".", |s| s.as_str()).as_ref(), scale);
        }
        let mut st = made_up();
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| !matches!(a.as_str(), "light" | "es") && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

/// Every view worth looking at after a change, besides the pages of the settings.
const VIEWS: &[&str] = &[
    "bar",
    "busy",
    "stack",
    "stack-volume",
    "stack-notes",
    "home",
    "home-empty",
    "month",
    "in-use",
    "bluetooth-off",
    "signs",
    "notes",
    "notes-open",
    "notes-answer",
    "notes-phone",
    "notes-both",
    "start",
    "search",
    "shot",
    "windows",
    "media-preview",
    "media-paused",
    "music",
    "carried",
    "quick",
    "quick-muted",
    "tray-home",
    "tray-bar",
    "tray-list",
    "wifi",
    "bluetooth",
    "bluetooth-phone",
    "sound",
    "sound-empty",
    "power",
    "timer",
    "weather",
    "menu",
    "menu-start",
    "menu-uninstall",
    "menu-clock",
    "menu-network",
    "menu-player",
    "menu-waiting",
    "tip",
    "welcome0",
    "welcome1",
    "welcome2",
    "widget-system",
    "widget-network",
    "widget-timer",
    "widget-work",
    "widget-notes",
    "widget-shared",
    "widget-stash",
    "widget-phone",
    "widget-use",
    "widget-used",
    "widget-unused",
    "widget-batteries",
    "widget-ai",
    "pill-music",
    "pill-players",
    "long-song",
    "pill-toast",
    "pill-buttons",
    "pill-reply",
    "pill-writing",
    "pill-volume",
    "pill-app",
    "pill-device",
    "pill-mic",
    "pill-alarm",
    "pill-drive",
    "pill-drives",
    "widget-drives",
    "pill-song",
    "pill-kept",
    "catch",
    "above",
    "pill-network",
    "pill-timer",
    "pill-timers",
    "pill-work",
    "pill-activity",
    "pill-asks",
    "pill-done",
    "pill-file",
    "pill-use",
    "pill-used",
    "pill-notes",
    "pill-phone",
    "pill-shared",
    "batteries",
    "crowd",
    "pill-shot",
];
fn names() -> impl Iterator<Item = String> {
    VIEWS.iter().map(|v| v.to_string()).chain(Page::ALL.iter().map(|p| format!("settings-{p:?}").to_lowercase()))
}
/// `all folder`: every view into a file of its own.
fn all(gfx: &Rc<Gfx>, demo: impl Fn() -> State, dir: &Path, scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let mut icons = std::collections::HashMap::<String, Option<Rc<Bitmap>>>::new();
    for name in names() {
        // The first pass finds out which pictures are needed. The second begins anew, so that no time has passed.
        for last in [false, true] {
            let mut st = demo();
            st.icons.borrow_mut().extend(icons.clone());
            let Some(list) = pick(&mut st, &name) else { break };
            let (w, h, bgra) = paint(gfx, &st, &list, scale)?;
            for k in st.wanted.borrow_mut().drain() {
                icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
            }
            if last {
                os::image::save_png(&dir.join(format!("{name}.png")), &Pixels { w, h, bgra })?;
            }
        }
    }
    Ok(())
}
/// `changes old new out`: which of the pictures in two folders differ. Those are put next to each other in the third.
fn changes(old: &Path, new: &Path, out: &Path) -> Result<()> {
    let load = |dir: &Path, name: &str| os::image::load(&dir.join(name).to_string_lossy(), 16384).ok();
    let mut files: Vec<String> = [old, new].iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    files.retain(|f| f.ends_with(".png"));
    files.sort();
    files.dedup();
    for f in files {
        let (a, b) = (load(old, &f), load(new, &f));
        if a == b {
            continue;
        }
        let what = match (&a, &b) {
            (None, _) => " (new)",
            (_, None) => " (gone)",
            _ => "",
        };
        println!("{}{what}", f.trim_end_matches(".png"));
        let _ = std::fs::create_dir_all(out);
        os::image::save_png(&out.join(&f), &side_by_side(a.iter().chain(&b)))?;
    }
    Ok(())
}
fn side_by_side<'a>(all: impl Iterator<Item = &'a Pixels> + Clone) -> Pixels {
    const GAP: u32 = 24;
    let (w, h) = all.clone().fold((0, 0), |(w, h), p| (w + p.w + GAP, h.max(p.h)));
    let mut out = Pixels { w, h, bgra: vec![255; (w * h * 4) as usize] };
    let mut x = 0;
    for p in all {
        for (y, line) in p.bgra.chunks_exact(p.w as usize * 4).enumerate() {
            let at = (y * w as usize + x as usize) * 4;
            out.bgra[at..at + line.len()].copy_from_slice(line);
        }
        x += p.w + GAP;
    }
    out
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "batteries" => {
            batteries(st);
            (st.track, st.notes) = (None, vec![]);
            return Some(vec![]);
        }
        "crowd" => {
            batteries(st);
            drives(st);
            st.in_use.microphone = vec![r"C:\Chat\Chat.exe".into()];
            st.timers = vec![Timer { id: 1, total: 600, ends: Instant::now() + Duration::from_secs(95), paused: None, focus: false }];
            return Some(vec![]);
        }
        "signs" => {
            (st.sound.input_muted, st.quiet) = (true, true);
            return Some(vec![]);
        }
        "busy" => {
            works(st);
            let dot = |x: i32, y: i32| if (x - 16).pow(2) + (y - 16).pow(2) < 240 { [70, 60, 235, 255] } else { [0; 4] };
            let red = (0..1024).flat_map(|i| dot(i % 32, i / 32)).collect();
            st.signs = vec![(41, Bitmap::new(32, 32, red))];
            return Some(vec![]);
        }
        "stack" | "stack-volume" => {
            note(st, 0, Some("Reply to Olek"), &["Mark as read"]);
            note(st, 1, None, &["Snooze", "Dismiss"]);
            note(st, 0, None, &[]);
            st.volume_until = (name == "stack-volume").then(|| Instant::now() + Duration::from_secs(60));
            return Some(vec![]);
        }
        "stack-notes" => {
            // One digit, and two of them.
            let of = |from: u32, n: u32| (0..n).map(|k| os::notify::Note { id: from + k, ..st.notes[0].clone() }).collect::<Vec<_>>();
            st.notes = [of(1, 20), of(smooth_core::phone::FIRST, 4)].concat();
            st.progress.clear();
            st.activities.clear();
            return Some(vec![]);
        }
        "home" => {
            st.tab = Tab::Stash;
            What::Home
        }
        "home-empty" => {
            (st.notes, st.stash.items) = (vec![], vec![]);
            What::Home
        }
        "catch" | "above" => {
            let c = match name {
                "catch" => Catch { open: 0.25, takes: false, count: 1 },
                _ => Catch { open: 1.0, takes: true, count: 3 },
            };
            st.catching = Some(c);
            What::Island(Island::Pill)
        }
        "long-song" => {
            players(st)?;
            let t = st.track.as_mut()?;
            (t.title, t.artist) = ("Northern Lights over a harbour that never sleeps (live)".into(), "The Quiet Hours and the Harbour Choir".into());
            What::Island(Island::Music)
        }
        "bluetooth-off" => {
            st.net.bluetooth = Some(false);
            What::Quick(Quick::Bluetooth)
        }
        "month" => {
            st.month = true;
            What::Home
        }
        "in-use" => {
            st.tab = Tab::Notes;
            st.in_use.microphone = vec![r"C:\Chat\Chat.exe".into()];
            st.in_use.camera = vec![r"C:\Chat\Chat.exe".into(), r"C:\Meet\Meeting.exe".into()];
            What::Home
        }
        "notes-answer" => {
            use smooth_core::toast::Offer;
            st.tab = Tab::Notes;
            st.notes[0].later = Offer { field: Some("Reply to Olek".into()), send: Some("Send".into()), buttons: vec!["Mark as read".into()] };
            st.notes[1].later = Offer { buttons: vec!["Snooze".into(), "Join the meeting".into()], ..Default::default() };
            let f = Field::Answer(st.notes[0].id);
            st.field = Some(f);
            st.drafts.insert(f, TextBox::new("Yes, at eight"));
            What::Home
        }
        "notes-phone" => {
            st.notes[0].id = smooth_core::phone::FIRST;
            (st.phone, st.tab) = (Some(("Galaxy".into(), (64, true))), Tab::Phone);
            What::Home
        }
        "widget-stash" => {
            st.notes_tab = Tab::Stash;
            What::Widget(Island::Notes)
        }
        "widget-shared" => {
            st.notes[0].id = smooth_core::phone::FIRST;
            What::Widget(Island::Notes)
        }
        "widget-phone" => {
            st.notes[0].id = smooth_core::phone::FIRST;
            (st.phone, st.notes_tab) = (Some(("Galaxy".into(), (64, true))), Tab::Phone);
            What::Widget(Island::Notes)
        }
        "widget-use" | "widget-used" | "widget-unused" => {
            if name != "widget-unused" {
                st.in_use.microphone = vec![r"C:\Chat\Chat.exe".into()];
            }
            if name == "widget-used" {
                st.in_use.camera = st.in_use.microphone.clone();
                st.sound.input_muted = true;
            }
            What::Widget(Island::InUse)
        }
        "notes-both" => {
            st.notes[0].id = smooth_core::phone::FIRST;
            st.notes[0].said = ["Is anyone at the harbour already?", "Hello?", "There is a place left next to me", "I am by the big crane"].map(String::from).into();
            st.phone = Some(("Galaxy".into(), (64, true)));
            What::Home
        }
        "notes" | "notes-open" => {
            st.tab = Tab::Notes;
            for (n, body) in ["Is anyone at the harbour already?", "I am, by the big crane. There is a place left next to me and the view is great", "Good", "See you there"].into_iter().enumerate() {
                st.notes.push(os::notify::Note { id: 3 + n as u32, body: body.into(), at: st.notes[0].at - 60, ..st.notes[0].clone() });
            }
            if name == "notes-open" {
                st.unfolded.insert(chat(&st.notes[0]));
            }
            What::Home
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "shot" | "pill-shot" => {
            snap(st);
            if name == "shot" {
                What::Shot
            } else {
                st.track = None;
                What::Island(Island::Pill)
            }
        }
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), of: None, playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true, track: None });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "music" => {
            players(st)?;
            What::Music
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "quick-muted" => {
            st.sound.input_muted = true;
            What::Quick(Quick::Main)
        }
        "tray-home" | "tray-bar" | "tray-list" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| *i != Island::Ai);
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    return Some(vec![]);
                }
                "tray-home" => What::Home,
                _ => What::Settings(Page::Bar),
            }
        }
        "wifi" => What::Quick(Quick::Wifi),
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "bluetooth-phone" => {
            batteries(st);
            let d = &mut st.net.devices[0];
            (d.name, d.kind, d.charging) = ("Galaxy".into(), os::net::Kind::Phone, true);
            st.phone = Some(("Galaxy".into(), (64, true)));
            What::Quick(Quick::Bluetooth)
        }
        "sound-empty" => {
            st.sound.sessions.clear();
            What::Quick(Quick::Sound)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "timer" => {
            st.timers = vec![Timer { id: 1, total: 600, ends: Instant::now() + Duration::from_secs(95), paused: None, focus: false }];
            What::Quick(Quick::Timer)
        }
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "menu-clock" => What::Menu(Menu::OnBar(Box::new(Menu::Clock))),
        "menu-network" => What::Menu(Menu::network(st)),
        "menu-waiting" => {
            st.timers = vec![Timer { id: 1, total: 600, ends: Instant::now() + Duration::from_secs(95), paused: None, focus: false }];
            What::Menu(Menu::Waiting(vec![Island::Timer, Island::Music]))
        }
        "menu-player" => {
            players(st)?;
            What::Menu(Menu::Track(st.players.first()?.key))
        }
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => {
                let i = island(i)?;
                if i == Island::Timer {
                    st.timers = [(1, 1500, 1112, true), (2, 600, 95, false), (3, 5400, 4000, false)]
                        .map(|(id, total, left, focus)| Timer { id, total, ends: Instant::now() + Duration::from_secs(left), paused: None, focus })
                        .into();
                }
                if i == Island::Drives {
                    drives(st);
                }
                if i == Island::Work {
                    works(st);
                    activities(st, &["Claude", "asks", "smooth"]);
                    activities(st, &["Backup"]);
                }
                What::Widget(i)
            }
            Some(("pill", mode)) => {
                match mode {
                    "music" => {}
                    "players" => players(st)?,
                    _ => st.track = None,
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" | "buttons" | "reply" | "writing" => {
                        let (n, field, buttons): (_, _, &[&str]) = match mode {
                            "toast" => (0, None, &[]),
                            "buttons" => (1, None, &["Snooze", "Join the meeting", "Dismiss"]),
                            "reply" => (0, Some("Reply to Olek"), &["Like", "Mark as read"]),
                            _ => (0, Some("Reply to Olek"), &[]),
                        };
                        note(st, n, field, buttons);
                        if mode == "writing" {
                            let f = Field::Reply(st.toasts[0].key);
                            st.field = Some(f);
                            st.drafts.insert(f, TextBox::new("Yes, at eight. Bring them all, and the big frame too if it still fits"));
                        }
                    }
                    "volume" => st.volume_until = Some(soon),
                    "app" => (st.volume_until, st.volume_of) = (Some(soon), Some(("Microsoft.Windows.Explorer".into(), 0.4))),
                    "device" | "mic" | "drive" | "song" | "network" | "kept" => {
                        let kept = st.stash.items.first()?;
                        let (kept, name) = (kept.id, crate::views::clips::title(kept));
                        let (shows, text, more, act) = match mode {
                            "device" => (g::HEADPHONES.into(), "WH-1000XM5", "80%", Act::None),
                            "mic" => (g::MIC_OFF.into(), tr("Microphone muted"), "", Act::None),
                            "network" => (g::WIFI[4].into(), "Lighthouse", tr("Connected"), Act::None),
                            "drive" => (g::USB.into(), "Backup (E:)", tr("Connected"), Act::None),
                            "kept" => (Shows::Kept(kept), tr("Kept"), name.as_str(), Act::Toggle(What::Widget(Island::Notes))),
                            _ => (Shows::Cover, "Morning radio", "The Harbour Lights", Act::Toggle(What::Music)),
                        };
                        st.hint = Some(Hint { shows, text: text.into(), more: more.into(), act, until: soon });
                    }
                    "alarm" => st.alarm = Some(Hint { shows: g::TIMER.into(), text: tr("Time is up").into(), more: "10 min".into(), act: Act::AlarmStop, until: soon }),
                    "work" => works(st),
                    "drives" => drives(st),
                    "activity" => activities(st, &["Claude"]),
                    "asks" => activities(st, &["Claude", "asks"]),
                    "done" => st.hint = Some(Hint { shows: Shows::App("Notes".into()), text: tr("{} is done").replace("{}", "Claude"), more: "smooth".into(), act: Act::None, until: soon }),
                    "file" => {
                        let path = std::env::current_exe().ok()?.to_string_lossy().into_owned();
                        st.hint = Some(Hint { shows: Shows::File(path), text: "Lighthouse guide.pdf".into(), more: tr("Downloaded").into(), act: Act::None, until: soon });
                    }
                    "timer" => st.timers = vec![Timer { id: 1, total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }],
                    "timers" => {
                        st.timers = [(1, 600, 95), (2, 5400, 4000)].map(|(id, total, left)| Timer { id, total, ends: Instant::now() + Duration::from_secs(left), paused: None, focus: false }).into()
                    }
                    _ => {}
                }
                if mode == "shared" {
                    st.notes[0].id = smooth_core::phone::FIRST;
                }
                if mode == "phone" {
                    st.notes.truncate(1);
                    st.notes[0].id = smooth_core::phone::FIRST;
                }

                if matches!(mode, "use" | "used") {
                    st.in_use.microphone = vec![r"C:\Chat\Chat.exe".into()];
                    st.sound.input_muted = mode == "used";
                }
                if mode == "used" {
                    st.in_use.camera = st.in_use.microphone.clone();
                }
                What::Island(match mode {
                    "timer" | "timers" => Island::Timer,
                    "work" | "activity" | "asks" => Island::Work,
                    "use" | "used" => Island::InUse,
                    "drives" => Island::Drives,
                    "music" | "players" => Island::Music,
                    "notes" | "phone" | "shared" => Island::Notes,
                    _ => Island::Pill,
                })
            }
            _ => return None,
        },
    }])
}

/// Two drives on a USB port.
fn drives(st: &mut State) {
    let disk = |letter, label: &str, free: u64, total: u64| os::stats::Disk { letter, label: label.into(), free: free << 30, total: total << 30, busy: 0.0 };
    st.drives = vec![disk('F', "Backup", 412, 931), disk('G', "", 9, 29)];
}
/// Three devices that say how full they are.
fn batteries(st: &mut State) {
    use os::net::{Bluetooth, Kind};
    st.net.devices = [("Keyboard", Kind::Keyboard, 64), ("Mouse", Kind::Mouse, 22), ("WH-1000XM5", Kind::Headphones, 80)]
        .map(|(name, kind, b)| Bluetooth { name: name.into(), kind, connected: true, battery: Some(b), ..Default::default() })
        .into();
}
/// Four windows that are busy with something.
fn works(st: &mut State) {
    st.progress = [(1, Progress::Going(0.6)), (21, Progress::Paused(0.3)), (41, Progress::Failed(1.0)), (61, Progress::Busy)].into();
}
/// A program has told of something, with these words.
fn activities(st: &mut State, words: &[&str]) {
    let words: Vec<_> = words.iter().map(|w| w.to_string()).collect();
    if let Some(n) = smooth_core::activity::typed(&words, 0) {
        smooth_core::activity::hear(&mut st.activities, &n, 0);
    }
}
/// The song on the bar, and what waits in two other apps.
fn players(st: &mut State) -> Option<()> {
    let song = st.track.clone()?;
    let video = os::media::Track { app: "Notes".into(), title: "A walk along the harbour".into(), artist: String::new(), cover: None, playing: false, ..song.clone() };
    let radio = os::media::Track { app: "Microsoft.Windows.Explorer".into(), title: "Morning radio".into(), ..video.clone() };
    st.covers.extend(st.cover.clone().map(|c| (1, c)));
    if let Ok(p) = os::image::load(r"C:\Windows\Web\Screen\img101.jpg", 96) {
        st.covers.insert(2, (Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), None));
    }
    for (key, t) in [(1, song), (2, video), (3, radio)] {
        st.players.push(os::media::Player { key, app: t.app.clone(), of: None, playing: t.playing, can_play_pause: true, can_prev: true, can_next: true, track: Some(t) });
    }
    Some(())
}

/// Somebody has just taken a screenshot; the picture is one that Windows comes with.
fn snap(st: &mut State) {
    let path = r"C:\Windows\Web\Screen\img101.jpg";
    let Ok(Pixels { w, h, .. }) = os::image::load(path, 4096) else { return };
    let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
    st.stash.push(StashKind::Image(path.into()), os::util::now(), Some(Picture { w, h, bytes, shot: true }));
    st.shot = st.stash.items.first().map(|i| Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timers = vec![Timer { id: 1, total: 600, ends: Instant::now() + Duration::from_secs_f32(v), paused: None, focus: false }],
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, main: None, alone: false, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "glass": hex(p.tint) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill(r, radius, st.pal.tint);
    p.stroke(r, radius, 1.0, st.pal.rim);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.fill(r, q, st.pal.track);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, crate::ui::space::ROUND, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.fill(r, q, st.pal.track);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, main: None, alone: false, monitor: 1, w: 1920.0, h: 1080.0 };
    let (w, h) = match list.first() {
        None => (1920.0, if st.toasts.is_empty() { 130.0 } else { 480.0 }),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                let main = layout::main(ctx, &all).map_or(0.0, |r| r.h);
                let below = layout::stack(st, sh, ctx, ctx.w / 2.0, layout::inset(st).max(layout::MARGIN + main + layout::GAP), None);
                for (what, r) in all.into_iter().map(|(i, r)| (What::Island(i), r)).chain(below.into_iter().map(|(k, r)| (What::Note(k), r))) {
                    let r = r.offset(0.0, h - ctx.h);
                    glass(p, st, r, views::radius(&what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::System, Island::Drives, Island::Notes, Island::Batteries, Island::Status, Island::Pill, Island::Apps, Island::Ai];
    cfg.bar.show_desktop = true;
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    let mut st = State::new(cfg, os::util::SystemLook { dark, ..Default::default() });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        album: String::new(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_seek: true,
    });
    let dev = |id: &str, name: &str| os::audio::Device { id: id.into(), name: name.into() };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones"), dev("b", "Desk speakers")],
        input: "c".into(),
        input_name: String::new(),
        input_muted: false,
        inputs: vec![dev("c", "Headset microphone"), dev("d", "Webcam")],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, kind, connected, battery| os::net::Bluetooth { id: Default::default(), name: n.into(), kind, connected, battery, charging: false };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        listed: true,
        linking: None,
        unreached: None,
        devices: vec![bt("Headphones", os::net::Kind::Headphones, true, Some(80)), bt("Keyboard", os::net::Kind::Keyboard, false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: os::power::BALANCED, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        lasts: Default::default(),
        offer: Default::default(),
        later: Default::default(),
        said: vec![],
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left + 30, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2) };
    st.towns = vec![];
    st
}

/// One of the notifications of the made-up day comes in.
fn note(st: &mut State, n: usize, field: Option<&str>, buttons: &[&str]) {
    let Some(mut note) = st.notes.get(n).cloned() else { return };
    note.offer = smooth_core::toast::Offer { field: field.map(String::from), send: field.map(|_| "Send".into()), buttons: buttons.iter().map(|b| b.to_string()).collect() };
    st.toast(note, Duration::from_secs(60));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_put_next_to_each_other() {
        let p = |w: u32, h: u32, v: u8| Pixels { w, h, bgra: vec![v; (w * h * 4) as usize] };
        let (a, b) = (p(2, 1, 1), p(1, 2, 2));
        let both = side_by_side([&a, &b].into_iter());
        assert_eq!((both.w, both.h), (2 + 24 + 1 + 24, 2));
        let at = |x: u32, y: u32| both.bgra[((y * both.w + x) * 4) as usize];
        assert_eq!([at(1, 0), at(2, 0), at(26, 0), at(1, 1), at(26, 1)], [1, 255, 2, 255, 2]);
    }
}
