//! Apps and their windows: starting them, bringing them forward, pinning them, and what is installed.
use super::*;
use smooth_core::removal::Remove;
use smooth_platform::apps;
/// A list of pins with one more at its end, or without it.
fn pinned(mut v: Vec<String>, id: String, on: bool) -> Vec<String> {
    if !on {
        v.retain(|p| *p != id);
    } else if !v.contains(&id) {
        v.push(id);
    }
    v
}

/// How long Windows takes to have a minimised window at its icon.
const ARRIVES: u64 = 220;
/// How long a hidden bar shows the apps for that.
const LANDS: u64 = 1100;

impl App {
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
    pub(super) fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    pub(super) fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side.shows(Island::Apps)) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    pub(super) fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    pub(super) fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    pub(super) fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
    }
    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    pub(super) fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    pub(super) fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }
    /// Exchange pins that cannot be started for the apps they stand for.
    pub(super) fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        // From the start each time, as the apps may have changed since.
        let there: Vec<String> = st.start_shortcuts.iter().map(|p| p.id.clone()).collect();
        st.start_pins = st.start_pins.is_some().then(|| smooth_core::tasks::mend(&there, &st.start_shortcuts, &apps));
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }
    /// Read the list of windows and match them with apps. That takes a look at every app, so whose a window is stays as
    /// it was found, until `owner` is cleared because the apps have changed.
    pub fn windows(&mut self) {
        let gone: Vec<_> = self.st.progress.keys().copied().filter(|h| !wins::exists(*h)).collect();
        for h in gone {
            self.progress(h, None);
        }
        self.list_due = false;
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let same = |o: &&wins::Win| (o.hwnd, &o.aumid, &o.exe) == (w.hwnd, &w.aumid, &w.exe);
            if let Some(id) = st.wins.iter().find(same).and_then(|o| st.owner.get(&o.hwnd)) {
                owner.insert(w.hwnd, id.clone());
                continue;
            }
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        for t in smooth_core::tasks::opened(&st.tasks, &tasks).filter(|t| t.id.contains(":\\") && st.icons.borrow().contains_key(&t.id)) {
            // Its picture was looked for while there was no window to ask.
            self.to.loader.load(t.id.clone(), t.windows.first().copied());
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        // These may come before the window is in the list.
        st.signs.retain(|s| wins::exists(s.0));
        let away = list.iter().filter(|w| w.minimized && st.wins.iter().any(|o| o.hwnd == w.hwnd && !o.minimized));
        for w in away {
            self.arriving.push(owner[&w.hwnd].clone());
            self.landing = Some(w.monitor);
        }
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        if !self.arriving.is_empty() {
            self.after(Tick::Arrive, ARRIVES);
            self.later(Tick::Landed, LANDS);
        }
        self.join_players();
        self.activated();
        // The last of the windows that are being looked at is gone, so there is nothing to look at.
        if matches!(&self.shown.panel, Some(Panel { what: What::Windows(id), monitor, .. }) if self.st.windows_on(id, *monitor).is_empty()) {
            self.close(!self.soft);
        }
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// A click on an app: which of several windows is for the user to say. Pictures that came by pointing stay.
    pub(super) fn pick_app(&mut self, id: String, at: At) {
        if self.windows_of(&id, at.monitor).len() < 2 {
            return self.app(&id, at.monitor);
        }
        let w = What::Windows(id);
        if self.is_open(&w, at.monitor) && !self.soft {
            self.close(true)
        } else {
            self.open(w, Some(at.monitor), Some(at.from))
        }
    }
    pub(super) fn pin(&mut self, id: String, on: bool) {
        let v = pinned(self.st.pins().to_vec(), id, on);
        self.set(|c| c.bar.pins = Some(v));
    }
    pub(super) fn pin_to_start(&mut self, id: String, on: bool) {
        let v = pinned(crate::views::start::pinned(&self.st), id, on);
        self.set(|c| c.bar.start_pins = Some(v));
    }
    pub(super) fn uninstall(&mut self, id: &str) {
        self.expect();
        self.close(false);
        if let Some(a) = self.st.app(id).cloned() {
            if matches!(a.remove, Remove::Package(_)) {
                self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
            }
            jobs::uninstall(&self.link, a);
        }
    }
    pub(super) fn end_app(&mut self, id: &str) {
        let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
        if failed > 0 {
            self.say(tr("Windows did not allow it"), &self.st.app_name(id));
        }
    }
    pub(super) fn end_process(&mut self, pid: u32) {
        if !wins::end_task(pid) {
            self.say(tr("Windows did not allow it"), "");
        }
    }

    pub(super) fn installed(&mut self, v: Vec<apps::App>) {
        self.apps_change(&v);
        let st = &mut self.st;
        if st.apps == v {
            return;
        }
        let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
        if !gone.is_empty() {
            let mut icons = st.icons.borrow_mut();
            for id in &gone {
                icons.remove(id);
            }
            self.dirty |= topic::ICONS;
        }
        st.apps = v;
        st.owner.clear();
        self.mend_pins();
        self.windows();
        self.refresh_search();
        self.load_ahead();
        self.dirty |= topic::APPS | topic::SEARCH;
    }
    pub(super) fn uninstalled(&mut self, id: &str, name: &str) {
        self.app_gone(id, name);
        let st = &mut self.st;
        st.apps.retain(|a| a.id != id);
        st.owner.clear();
        st.icons.borrow_mut().remove(id);
        let start = st.cfg.bar.start_pins.clone().filter(|v| v.iter().any(|p| p == id));
        let bar = Some(st.pins().to_vec()).filter(|v| v.iter().any(|p| p == id));
        if start.is_some() || bar.is_some() {
            let without = |v: Vec<String>| pinned(v, id.into(), false);
            let (start, bar) = (start.map(without), bar.map(without));
            self.set(|c| {
                c.bar.start_pins = start.or(c.bar.start_pins.take());
                c.bar.pins = bar.or(c.bar.pins.take());
            });
        }
        self.windows();
        self.refresh_search();
        self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
        // Its shortcut may go a moment later, so rescan once it has settled.
        self.apps_changed(2000);
        self.say(&tr("{} is uninstalled").replace("{}", name), "");
    }
    pub(super) fn taskbar_pins(&mut self, v: Vec<smooth_core::tasks::Shortcut>) {
        self.st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
        self.st.shortcuts = v;
        self.st.owner.clear();
        self.mend_pins();
        self.windows();
    }
    pub(super) fn windows_start_pins(&mut self, v: Vec<smooth_core::tasks::Shortcut>) {
        self.st.start_pins = Some(v.iter().map(|p| p.id.clone()).collect());
        self.st.start_shortcuts = v;
        self.mend_pins();
        self.dirty |= topic::APPS;
    }
    /// The index of Windows has answered.
    pub(super) fn files_found(&mut self, q: &str, v: &[os::files::Hit]) {
        let st = &mut self.st;
        if st.draft(Field::Search).trim() != q {
            return;
        }
        // What was chosen with the arrows stays chosen, wherever it goes.
        let chosen = st.results.get(st.selected).filter(|_| st.selected > 0).map(|h| (h.title.clone(), h.sub.clone(), h.kind));
        st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
        let new: Vec<_> = v.iter().filter(|f| !crate::search::listed(st, f)).map(|f| crate::search::file_hit(q, f)).collect();
        st.results.extend(new);
        crate::search::arrange(&mut st.results, st.scope);
        st.selected = chosen.and_then(|(title, sub, kind)| st.results.iter().take(crate::views::start::ROWS).position(|h| h.title == title && h.sub == sub && h.kind == kind)).unwrap_or(0);
        self.dirty |= topic::SEARCH;
    }
}
