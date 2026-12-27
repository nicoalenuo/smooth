//! Doing what was asked for.
use super::{App, Tick};
use crate::overlay::{grows_from, panel_owner, Panel, Slot};
use crate::state::*;
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::{quickadd, Rect};
use smooth_platform::{clipboard, net, power, taskbar, tray, util, wins};
use std::time::Duration;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    /// Something was asked for. Each kind has its place in one of the files next to this one.
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(w) => self.open_at(w, at),
            Act::Toggle(w) if self.is_open(&w, at.monitor) && !self.soft => self.close(true),
            Act::Toggle(w) => {
                let floats = self.st.cfg.bar.floating_panels || panel_owner(&w).is_none();
                self.open(w, Some(at.monitor), floats.then_some(at.from));
                // It comes out of what was clicked, whichever island has the button.
                if let (Some(p), Slot::Bar(i)) = (&mut self.shown.panel, at.slot) {
                    p.island = p.island.map(|_| i);
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.pick_app(id, at),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) | Act::NewWindow(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::Pin(id) => self.pin(id, true),
            Act::Unpin(id) => self.pin(id, false),
            Act::StartPin(id, on) => self.pin_to_start(id, on),
            Act::Uninstall(id) => self.uninstall(&id),
            Act::CloseApp(id) => self.windows_of(&id, at.monitor).into_iter().for_each(wins::close),
            Act::EndTask(id) => self.end_app(&id),
            Act::EndProcess(pid) => self.end_process(pid),
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }

            Act::ShowDesktop => self.show_desktop(),

            Act::Media(c) => self.media(c),
            Act::Player(key) => self.go_to_player(key),
            Act::Output(id) => self.use_output(id),
            Act::Input(id) => self.use_input(id),
            Act::Mute => self.mute(),
            Act::MuteMicrophone(on) => self.mute_microphone(on),
            Act::Volume(v) => {
                self.slide_to(&Slide::Volume, v);
                self.volume_shown(None);
            }
            Act::Brightness(v) => {
                let all: Vec<isize> = self.st.screens.iter().map(|s| s.monitor).collect();
                all.into_iter().for_each(|m| self.slide_to(&Slide::Brightness(m), v));
            }
            Act::MuteApp(exe, on) => self.mute_app(exe, on),

            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(FOCUS * 60, true),
            Act::Timing => {
                self.st.timing ^= true;
                self.set_field(self.st.timing.then_some(Field::Timer));
                self.dirty |= topic::VIEW;
            }
            Act::TimerPause(id) => self.pause_timer(id),
            Act::TimerStop(id) => self.stop_timer(id),
            Act::Quiet(on) => self.set_quiet(on),

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::StashCopy(id) => self.copy_item(id),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }

            Act::NoteOpen(id) => self.answer_note(id, None, at),
            Act::NoteAnswer(id, name) => self.answer_note(id, Some(&name), at),
            Act::NoteButton(key, name) => self.press_note(key, name),
            Act::NoteDismiss(id) => self.dismiss(vec![id]),
            Act::NotesDismiss(from) => self.dismiss_from(&from),
            Act::NotesFold(from) => self.fold_notes(from),
            Act::NotesClear => self.clear_notes(),

            Act::Day(d) => (self.st.day, self.dirty) = (d, self.dirty | topic::VIEW),
            Act::Month => (self.st.month, self.dirty) = (!self.st.month, self.dirty | topic::VIEW),
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    // Done at once, and seen on the bar.
                    if matches!(h.act, Act::Volume(_) | Act::Brightness(_) | Act::Link(..)) {
                        self.close(true);
                    }
                    self.act(h.act, at);
                }
            }
            Act::Scope(s) => {
                self.st.scope = s;
                self.edited(Field::Search);
            }
            Act::TopBy(memory) => {
                self.st.top_memory = memory;
                self.later(Tick::Stats, 0);
                self.dirty |= topic::STATS;
            }

            Act::Wifi(on) => self.switch_wifi(on),
            Act::Bluetooth(on) => self.switch_bluetooth(on),
            Act::Airplane(on) => self.airplane(on),
            Act::Link(id, on) => self.link_device(id, on),
            Act::Connect(ssid, ask) => self.connect(ssid, ask),
            Act::Disconnect => self.disconnect(),
            Act::Forget(profile) => self.forget_network(profile),

            Act::Session(s) => self.session(s),
            Act::Mode(m) => {
                power::set_mode(m);
                self.power_changed();
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.power_changed();
            }

            Act::Tray(i) => self.tray_clicked(i, at),
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            // Our own panel should not be in the picture.
            Act::Url(u) => self.away(Duration::from_millis(if u.starts_with("ms-screenclip:") { 350 } else { 0 }), move || util::open(&u)),
            Act::Setting(go) => self.away(Duration::ZERO, move || smooth_platform::settings::open(&go)),
            Act::Reveal(p) => self.away(Duration::ZERO, move || util::reveal(&p)),
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::Quit => self.quit(),
        }
    }
    fn open_at(&mut self, w: What, at: At) {
        match w {
            What::Menu(m) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            What::Shot => self.open_soft(What::Shot, at.monitor, at.from),
            w => {
                // A page of the panel that is open stays where that is, and with the button that opened it.
                let page = |p: &&Panel| p.monitor == at.monitor && matches!((&p.what, &w), (What::Quick(_), What::Quick(_)));
                let old = self.shown.panel.as_ref().filter(page).map(|p| (p.by.clone(), p.from, p.island));
                let from = matches!(w, What::Windows(_)).then_some(at.from).or(old.as_ref().map(|o| o.1));
                self.open(w, Some(at.monitor), from);
                if let (Some(p), Some((by, _, island))) = (&mut self.shown.panel, old) {
                    (p.by, p.island) = (by, island);
                }
            }
        }
    }
    pub fn show_desktop(&mut self) {
        self.close(false);
        if !taskbar::toggle_desktop() {
            self.say(tr("Show desktop"), tr("That did not work"));
        }
    }
    /// Open something outside, once our own panel is gone.
    pub(crate) fn away<T>(&mut self, wait: Duration, open: impl FnOnce() -> T + Send + 'static) {
        self.expect();
        self.close(false);
        util::thread("open", move || {
            std::thread::sleep(wait);
            open();
        });
    }
    fn session(&mut self, s: Session) {
        self.close(false);
        self.save();
        match s {
            Session::Lock => util::session::lock(),
            Session::Sleep => util::session::sleep(),
            Session::SignOut => util::session::sign_out(),
            Session::Restart => util::session::restart(),
            Session::ShutDown => util::session::shut_down(),
        }
    }
    fn power_changed(&mut self) {
        (self.st.mode, self.st.plans) = (power::mode(), power::plans());
        self.dirty |= topic::POWER;
    }

    pub fn copy(&self, t: &str) -> bool {
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search => {}
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Reply(key) => {
                let Some(o) = self.st.told_by(key).map(|t| &t.note.offer).filter(|_| !text.is_empty()) else { return };
                if let Some(b) = sends(o) {
                    self.press_note(key, b);
                }
            }
            Field::Answer(id) => {
                let Some(o) = self.st.notes.iter().find(|n| n.id == id).map(|n| &n.later).filter(|_| !text.is_empty()) else { return };
                if let Some(b) = sends(o) {
                    self.answer_note(id, Some(&b), self.keyboard());
                }
            }
            Field::Name | Field::Font => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            _ => {}
        }
    }
}
/// The button that goes with the field. With only one it is clear what it is for.
fn sends(o: &smooth_core::toast::Offer) -> Option<String> {
    o.send.clone().or_else(|| Some(&o.buttons).filter(|b| b.len() == 1).map(|b| b[0].clone()))
}
