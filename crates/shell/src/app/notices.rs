//! Notifications: those of Windows, our own, and the answers to them.
use super::*;
use smooth_core::toast::Lasts;
use smooth_platform::banner;
impl App {
    pub(super) fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                // Answered elsewhere, or taken back by whoever sent it.
                let left = &self.st.notes.iter().map(|n| n.id).collect::<Vec<_>>();
                self.st.keep_toasts(|t| t.note.id == 0 || left.contains(&t.note.id));
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    /// Show a notification.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        let secs = Duration::from_secs(self.st.look.seconds as u64);
        if self.st.cfg.alerts.in_pill && !self.st.quiet && !self.full() {
            let windows = n.id != 0;
            self.st.toast(n, secs);
            self.dirty |= topic::NOTES;
            if windows {
                self.follow_banner();
            }
        }
    }
    /// Windows shows a notification, which its list knows of only a little later, or it is done with one.
    pub(super) fn banner(&mut self) {
        if os::banner::up() {
            let _ = self.to.notes.send(notify::Cmd::Look);
        }
        self.follow_banner();
    }
    pub(super) fn follow_banner(&self) {
        if !self.st.toasts.is_empty() {
            let post = self.link.post(Msg::Shown);
            util::thread("banner", move || os::banner::follow(|v| post(v)));
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note {
            id: 0,
            app: smooth_core::APP.into(),
            aumid: String::new(),
            title: title.into(),
            body: body.into(),
            at: util::now(),
            face: None,
            link: None,
            lasts: Default::default(),
            offer: Default::default(),
        };
        // Said again, it is not there twice.
        self.st.keep_toasts(|t| !t.ours() || (&t.note.title, &t.note.body) != (&n.title, &n.body));
        self.st.toast(n, Duration::from_secs(self.st.look.seconds as u64));
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// A notification to do something with, and what Windows needs to know for that.
    pub(super) fn wanted(&self, key: u32) -> Option<banner::Wanted> {
        let t = self.st.told_by(key)?;
        let keep = self.st.toasts.iter().filter(|o| o.key != key && o.note.lasts == Lasts::Stays).map(|o| o.note.clone()).collect();
        Some(banner::Wanted { note: t.note.clone(), wait: banner::COMING.saturating_sub(t.up.map_or(Duration::ZERO, |u| u.elapsed())), keep })
    }
    /// Press a button of a notification, with what was written there.
    pub(super) fn press_note(&mut self, key: u32, name: String) {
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
    pub(super) fn end_reply(&mut self) -> Option<notify::Note> {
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
    pub(super) fn dismiss(&mut self, mut ids: Vec<u32>) {
        self.st.keep_toasts(|t| !ids.contains(&t.note.id));
        // Our own messages are not in the list of Windows.
        ids.retain(|id| *id != 0);
        if !ids.is_empty() {
            self.st.notes.retain(|n| !ids.contains(&n.id));
            let _ = self.to.notes.send(notify::Cmd::Remove(ids));
        }
        self.dirty |= topic::NOTES;
    }

    pub(super) fn open_note(&mut self, id: u32, at: At) {
        let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toasts.iter().map(|t| &t.note).find(|n| n.id == id)).cloned();
        self.end_reply();
        self.dismiss(vec![id]);
        match note {
            Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
            Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
            _ => {}
        }
    }
    pub(super) fn dismiss_from(&mut self, from: &str) {
        self.dismiss(self.st.notes.iter().filter(|n| sent_by(n) == from).map(|n| n.id).collect());
    }
    pub(super) fn fold_notes(&mut self, from: String) {
        if !self.st.unfolded.remove(&from) {
            self.st.unfolded.insert(from);
        }
        self.dirty |= topic::NOTES;
    }
    pub(super) fn clear_notes(&mut self) {
        let _ = self.to.notes.send(notify::Cmd::Clear);
        self.st.notes.clear();
        self.st.toasts.clear();
        self.dirty |= topic::NOTES;
    }
    /// What Windows has on show at the moment.
    pub(super) fn banners_seen(&mut self, v: &[banner::Shown]) {
        let st = &mut self.st;
        for t in st.toasts.iter_mut().filter(|t| t.note.id != 0) {
            let offer = match v.iter().find(|s| s.is(&t.note)) {
                Some(s) => {
                    t.up.get_or_insert_with(Instant::now);
                    // Windows has names for buttons that come without one. At first it may not have any.
                    Some(&s.offer).filter(|o| **o != Default::default()).cloned()
                }
                // It has had its turn: nobody would hear what is done with it now.
                None => t.up.map(|_| Default::default()),
            };
            if let Some(o) = offer.filter(|o| *o != t.note.offer) {
                t.note.offer = o;
                self.dirty |= topic::NOTES;
            }
        }
        let waits = st.toasts.iter().any(|t| t.note.id != 0 && t.up.is_none());
        let first = st.toasts.iter().find(|t| waits && t.note.offer == Default::default() && v.iter().any(|s| s.is(&t.note)));
        if let Some(note) = first.map(|t| t.note.clone()) {
            util::thread("pass", move || banner::pass(&note));
        }
    }
    /// This one cannot be answered any more.
    pub(super) fn unheld(&mut self, key: u32) {
        if let Some(t) = self.st.toasts.iter_mut().find(|t| t.key == key) {
            t.note.offer = Default::default();
            self.dirty |= topic::NOTES;
        }
    }
    /// It was gone already. The program itself is the next best thing.
    pub(super) fn unpressed(&mut self, id: u32) {
        if let Some(n) = self.st.notes.iter().find(|n| n.id == id && !n.aumid.is_empty()).cloned() {
            self.show(&self.st.sender(&n));
        }
    }
}
