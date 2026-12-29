//! Sound and music: what was asked for, and what the system says about it.
use super::*;
use crate::input::Grab;
fn cover(p: &Arc<os::image::Pixels>) -> Cover {
    (p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), smooth_core::color::accent(&p.rgba()))
}
impl App {
    /// The one on the bar has to be a whole app too.
    pub(super) fn join_players(&mut self) {
        for (helper, whole) in self.st.join_players() {
            let _ = self.to.media.send(media::Cmd::Joined(helper, whole));
            self.dirty |= topic::PLAYERS;
        }
    }

    /// Tell the sound what to do. What is shown is changed by whoever asks, without waiting for an answer.
    pub fn sound(&mut self, c: audio::Cmd) {
        let _ = self.to.audio.send(c);
        self.dirty |= topic::SOUND;
    }
    pub(super) fn use_output(&mut self, id: String) {
        self.st.sound.device.clone_from(&id);
        self.sound(audio::Cmd::Device(id));
    }
    pub(super) fn use_input(&mut self, id: String) {
        self.st.sound.input.clone_from(&id);
        self.sound(audio::Cmd::Device(id));
    }
    pub(super) fn mute(&mut self) {
        self.st.sound.muted ^= true;
        self.sound(audio::Cmd::ToggleMute);
    }
    pub(super) fn mute_microphone(&mut self, on: bool) {
        self.st.sound.input_muted = on;
        self.sound(audio::Cmd::MuteInputs(on));
    }
    pub(super) fn mute_app(&mut self, exe: String, on: bool) {
        for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
            s.muted = on;
        }
        self.sound(audio::Cmd::SessionMute(exe, on));
    }
    pub(super) fn sound_heard(&mut self, s: audio::Sound) {
        self.sound_changes(&s);
        let st = &mut self.st;
        if st.sound.devices != s.devices {
            // Headphones came or went.
            self.batteries_at = None;
        }
        // While a slider is being dragged it knows better.
        if !matches!(&self.grab, Grab::Slide(Slide::Volume | Slide::App(_), ..)) && st.sound != s {
            st.sound = s;
            self.dirty |= topic::SOUND;
        }
    }
    pub(super) fn app_volume(&mut self, of: (String, f32)) {
        // While its slider is being dragged that knows better.
        if !matches!(&self.grab, Grab::Slide(Slide::Shown(_), ..)) {
            self.volume_shown(Some(of));
        }
    }

    pub(super) fn media(&mut self, c: media::Cmd) {
        if c == media::Cmd::Toggle {
            // Do not wait for the player to answer.
            if let Some(t) = &mut self.st.track {
                (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                self.dirty |= topic::MEDIA;
            }
        }
        let _ = self.to.media.send(c);
    }
    /// Go to where something is played.
    pub(super) fn go_to_player(&mut self, key: u64) {
        let Some(p) = self.st.players.iter().find(|p| p.key == key) else { return };
        if let Some(h) = self.st.player_window(p) {
            self.close(false);
            return wins::activate(h);
        }
        // Playing without a window, down in the tray: starting it again brings it up.
        let is = |a: &os::apps::App| a.id.eq_ignore_ascii_case(&p.app) || a.target.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(&p.app));
        if let Some(id) = self.st.apps.iter().find(|a| is(a)).map(|a| a.id.clone()) {
            self.launch(id, false);
        }
    }
    pub(super) fn players_heard(&mut self, mut players: Vec<media::Player>) {
        let st = &mut self.st;
        // While its slider is being dragged it knows better.
        if let Grab::Slide(Slide::Player(key), ..) = &self.grab {
            let mine = st.players.iter().find(|p| p.key == *key).and_then(|p| p.track.as_ref()).map(|t| (t.position, t.at));
            let new = players.iter_mut().find(|p| p.key == *key).and_then(|p| p.track.as_mut());
            if let (Some(t), Some(mine)) = (new, mine) {
                (t.position, t.at) = mine;
            }
        }
        st.covers.retain(|k, c| players.iter().any(|p| p.key == *k && p.cover().is_some_and(|n| Arc::ptr_eq(n, &c.0))));
        for p in &players {
            if let Some(c) = p.cover() {
                let shown = st.cover.as_ref().filter(|s| Arc::ptr_eq(&s.0, c));
                st.covers.entry(p.key).or_insert_with(|| shown.cloned().unwrap_or_else(|| cover(c)));
            }
        }
        st.players = players;
        self.dirty |= topic::PLAYERS;
        self.join_players();
    }
    /// Between two players there is often nothing for a moment, which nobody has to see.
    pub(super) fn track_heard(&mut self, t: Option<media::Track>) {
        self.cancel(Tick::Silent);
        if t.is_none() && self.st.track.is_some() {
            self.after(Tick::Silent, 800);
        } else {
            self.track_now(t);
        }
    }
    pub(super) fn track_now(&mut self, t: Option<media::Track>) {
        self.song_changes(t.as_ref());
        let st = &mut self.st;
        match t.as_ref().and_then(|t| t.cover.clone()) {
            Some(p) => {
                if !st.cover.as_ref().is_some_and(|c| Arc::ptr_eq(&c.0, &p)) {
                    st.cover = Some(st.covers.values().find(|c| Arc::ptr_eq(&c.0, &p)).cloned().unwrap_or_else(|| cover(&p)));
                }
            }
            None => st.cover = None,
        }
        st.track = t;
        // The cover of a song that is being told may come after it.
        self.dirty |= topic::MEDIA | if st.hint.is_some() { topic::PILL } else { 0 };
    }
    pub(super) fn levels_heard(&mut self, v: [f32; audio::BANDS]) {
        // One that was on its way when the music stopped would freeze the bars half way.
        if self.listening.is_none() {
            return;
        }
        self.st.levels = v;
        for s in self.screens.iter().filter(|s| s.has_wave()) {
            s.levels(&v, Duration::from_millis(60));
        }
    }
}
