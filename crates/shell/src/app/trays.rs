//! The icons other programs keep, their menus, and what programs tell the taskbar.
use super::*;
use windows::Win32::Foundation::RECT;
impl App {
    pub(super) fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let point = |x: f32, y: f32| (screen.m.x + (x * screen.scale).round() as i32, screen.m.y + (y * screen.scale).round() as i32);
            let (x, y) = point(at.x, at.y);
            let ((left, top), (right, bottom)) = (point(at.from.x, at.from.y), point(at.from.right(), at.from.bottom()));
            let input = screen.input;
            self.tray_used = Some((Instant::now(), tray::owner_pid(&t)));
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(input, t.hwnd, tray::owner_pid(&t));
            }
            if c == tray::Click::Right {
                self.keep_tray(i);
            }
            tray::click(&t, c, x, y, RECT { left, top, right, bottom });
        }
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    pub(super) fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Home)
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }
    pub fn resume_tray_input(&mut self, input: isize) {
        if self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }
    pub(super) fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }
    pub(super) fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::belongs(front, menu.pid) {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }
    /// A program tells the taskbar about one of its windows.
    pub(super) fn sign(&mut self, s: band::Sign) {
        let was = |h| self.st.progress.get(&h).copied();
        match s {
            band::Sign::Value(h, v) => self.progress(h, Some(Progress::at(was(h), v))),
            band::Sign::State(h, flag) => self.progress(h, Progress::turned(was(h), flag)),
            band::Sign::Picture(h, p) => {
                self.st.signs.retain(|s| s.0 != h);
                self.st.signs.extend(p.map(|p| (h, Bitmap::new(p.w, p.h, p.bgra.clone()))));
                self.dirty |= topic::APPS;
            }
        }
    }
    /// A window is this far now, or no longer says so.
    pub(super) fn progress(&mut self, h: isize, new: Option<Progress>) {
        let old = self.st.progress.get(&h).copied();
        if old == new {
            return;
        }
        let failed = |p| matches!(p, Some(Progress::Failed(_)));
        if new.is_none() && old.is_some_and(Progress::done) || failed(new) && !failed(old) {
            // It is known by what it says while it is there.
            self.work_ends(h, failed(new));
        }
        match new {
            Some(p) => drop(self.st.progress.insert(h, p)),
            None => drop(self.st.progress.remove(&h)),
        }
        self.dirty |= topic::APPS;
    }
    pub(super) fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Task(s) => self.sign(s),
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                // Most of the time only the words of one of them are new.
                let was: Vec<_> = self.st.tray.iter().enumerate().filter_map(|(i, t)| Some((t.image.clone()?, icons.remove(&format!("tray:{i}"))??))).collect();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let kept = |p| was.iter().find(|w| Arc::ptr_eq(&w.0, p)).map(|w| w.1.clone());
                    let b = t.image.as_ref().map(|p| kept(p).unwrap_or_else(|| Bitmap::new(p.w, p.h, p.bgra.clone())));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note {
                        id: 0,
                        app,
                        aumid: id,
                        title,
                        body,
                        at: util::now(),
                        face: None,
                        lasts: Default::default(),
                        offer: Default::default(),
                        later: Default::default(),
                        said: vec![],
                    });
                }
            }
        }
    }

    pub(super) fn tray_clicked(&mut self, i: usize, at: At) {
        let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
        if !again {
            self.tray_click = Some((i, Instant::now()));
            self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
        }
        self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
    }
}
