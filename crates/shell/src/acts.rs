//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::toast::Lasts;
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, banner, clipboard, media, net, notify, power, tray, util, wins};
use std::time::{Duration, Instant};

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
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&w).is_some() || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => {
                if self.windows_of(&id, at.monitor).len() < 2 {
                    return self.app(&id, at.monitor);
                }
                // Which of them is for the user to say. Pictures that came by pointing stay.
                let w = What::Windows(id);
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    self.open(w, Some(at.monitor), Some(at.from))
                }
            }
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Player(key) => {
                let Some(p) = self.st.players.iter().find(|p| p.key == key) else { return };
                if let Some(h) = self.st.player_window(p) {
                    return self.act(Act::Window(h), at);
                }
                // Playing without a window, down in the tray: starting it again brings it up.
                let is = |a: &apps::App| a.id.eq_ignore_ascii_case(&p.app) || a.target.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(&p.app));
                if let Some(id) = self.st.apps.iter().find(|a| is(a)).map(|a| a.id.clone()) {
                    self.launch(id, false);
                }
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause(id) => {
                if let Some(t) = self.st.timers.iter_mut().find(|t| t.id == id) {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop(id) => {
                self.st.timers.retain(|t| t.id != id);
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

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
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toasts.iter().map(|t| &t.note).find(|n| n.id == id)).cloned();
                self.end_reply();
                self.dismiss(vec![id]);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteButton(key, name) => self.press_note(key, name),
            Act::NoteDismiss(id) => self.dismiss(vec![id]),
            Act::NotesDismiss(from) => self.dismiss(self.st.notes.iter().filter(|n| sent_by(n) == from).map(|n| n.id).collect()),
            Act::NotesFold(from) => {
                if !self.st.unfolded.remove(&from) {
                    self.st.unfolded.insert(from);
                }
                self.dirty |= topic::NOTES;
            }
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toasts.clear();
                self.dirty |= topic::NOTES;
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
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

            Act::Session(s) => {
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

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Airplane(on) => {
                let n = &mut self.st.net;
                // Afterwards only what was on before comes back.
                let (wifi, bluetooth) = if on {
                    self.st.grounded = (n.wifi, n.bluetooth);
                    (false, false)
                } else {
                    let (w, b) = std::mem::take(&mut self.st.grounded);
                    (w.unwrap_or(true), b.unwrap_or(true))
                };
                if n.wifi.is_some() {
                    n.wifi = Some(wifi);
                    let _ = self.to.net.send(net::Cmd::WifiPower(wifi));
                }
                if n.bluetooth.is_some() {
                    n.bluetooth = Some(bluetooth);
                    let _ = self.to.net.send(net::Cmd::BluetoothPower(bluetooth));
                }
                self.dirty |= topic::NET;
            }
            Act::Link(id, on) => {
                let _ = self.to.net.send(net::Cmd::Link(id, on));
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Input(id) => {
                self.st.sound.input.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteMicrophone(on) => {
                self.st.sound.input_muted = on;
                let _ = self.to.audio.send(audio::Cmd::MuteInputs(on));
                self.dirty |= topic::SOUND;
            }
            Act::Quiet(on) => self.set_quiet(on),
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                power::set_mode(m);
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.st.plans = power::plans();
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Setting(go) => {
                self.expect();
                self.close(false);
                util::thread("open", move || {
                    smooth_platform::settings::open(&go);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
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

    pub fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// An app without a choice of windows: start it, bring it forward, put it away, or go to its next window.
    pub fn app(&mut self, id: &str, monitor: isize) {
        let w = self.windows_of(id, monitor);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        let all = &mut self.st.timers;
        // One can only focus once at a time.
        all.retain(|t| !(focus && t.focus));
        let id = all.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        all.push(Timer { id, total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    /// A notification to do something with, and what Windows needs to know for that.
    fn wanted(&self, key: u32) -> Option<banner::Wanted> {
        let t = self.st.told_by(key)?;
        let keep = self.st.toasts.iter().filter(|o| o.key != key && o.note.lasts == Lasts::Stays).map(|o| o.note.clone()).collect();
        Some(banner::Wanted { note: t.note.clone(), wait: banner::COMING.saturating_sub(t.up.map_or(Duration::ZERO, |u| u.elapsed())), keep })
    }
    /// Press a button of a notification, with what was written there.
    fn press_note(&mut self, key: u32, name: String) {
        let Some(w) = self.wanted(key) else { return };
        let text = w.note.offer.field.is_some().then(|| self.st.draft(Field::Reply(key)).to_string());
        self.end_reply();
        self.st.keep_toasts(|t| t.key != key);
        self.dirty |= topic::NOTES;
        // The program may want to come forward.
        self.expect();
        let failed = self.link.post(crate::jobs::Msg::Unpressed);
        util::thread("press", move || {
            if !banner::press(&w, &name, text.as_deref()) {
                failed(w.note.id);
            }
        });
    }
    /// The field of a notification gets the keyboard. `false`: there is none.
    pub fn begin_reply(&mut self, key: u32) -> bool {
        let Some(w) = self.wanted(key).filter(|w| w.note.offer.field.is_some()) else { return false };
        let Some(h) = self.hover.map(|h| h.0).or(self.screens.first().map(|s| s.input)) else { return false };
        let front = wins::foreground();
        let before = if self.screens.iter().any(|s| s.input == front) { self.before } else { front };
        self.close(false);
        self.before = before;
        if !self.run.hands_off {
            crate::win::focus(h);
        }
        self.st.drafts.insert(Field::Reply(key), TextBox::default());
        if let Some((old, _)) = self.replying.replace((key, w.note.clone())) {
            self.st.drafts.remove(&Field::Reply(old));
        }
        self.dirty |= topic::NOTES;
        let failed = self.link.post(crate::jobs::Msg::Unheld);
        util::thread("reply", move || {
            if !banner::hold(&w) {
                failed(key);
            }
        });
        true
    }
    /// The answer is on its way, or there will be none: the keyboard goes back to whoever had it.
    fn end_reply(&mut self) -> Option<notify::Note> {
        let (key, note) = self.replying.take()?;
        if self.st.field == Some(Field::Reply(key)) {
            self.set_field(None);
        }
        self.st.drafts.remove(&Field::Reply(key));
        self.dirty |= topic::NOTES;
        if self.shown.panel.is_none() && self.shown.menu.is_none() {
            let (mine, before) = (wins::foreground(), std::mem::take(&mut self.before));
            if before != 0 && self.screens.iter().any(|s| s.input == mine) && wins::exists(before) {
                wins::activate(before);
            }
        }
        Some(note)
    }
    /// See whether the answer was given up: something else was clicked, or the notification is gone.
    pub fn check_reply(&mut self) {
        let Some(key) = self.replying.as_ref().map(|r| r.0) else { return };
        let there = self.st.told_by(key).is_some_and(|t| t.note.offer.field.is_some());
        if there && self.st.field == Some(Field::Reply(key)) {
            return;
        }
        if let Some(note) = self.end_reply() {
            util::thread("reply", move || banner::release(&note));
        }
    }
    fn dismiss(&mut self, mut ids: Vec<u32>) {
        self.st.keep_toasts(|t| !ids.contains(&t.note.id));
        // Our own messages are not in the list of Windows.
        ids.retain(|id| *id != 0);
        if !ids.is_empty() {
            self.st.notes.retain(|n| !ids.contains(&n.id));
            let _ = self.to.notes.send(notify::Cmd::Remove(ids));
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            let input = screen.input;
            if !self.run.hands_off {
                self.tray_used = Some((Instant::now(), tray::owner_pid(&t)));
            }
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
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
                // With one button it is clear what it is for.
                let only = Some(&o.buttons).filter(|b| b.len() == 1).map(|b| b[0].clone());
                if let Some(b) = o.send.clone().or(only) {
                    self.press_note(key, b);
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
