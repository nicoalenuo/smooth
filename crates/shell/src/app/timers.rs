//! Timers, and do not disturb, which one of them can keep on.
use super::*;
use crate::ui::g;

/// Nobody may be there to stop it.
const RINGS: Duration = Duration::from_secs(60);
impl App {
    pub(super) fn timer(&mut self, secs: i64, focus: bool) {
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
    pub(super) fn timers_done(&mut self) {
        let done: Vec<_> = self.st.timers.extract_if(.., |t| t.paused.is_none() && t.left().is_zero()).collect();
        if done.is_empty() {
            return;
        }
        self.dirty |= topic::TIMER | topic::PILL;
        if done.iter().any(|t| t.focus) {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
            }
            self.hint(g::MOON, tr("Do not disturb is over"), "", Act::None);
        }
        let len: Vec<_> = done.iter().filter(|t| !t.focus).map(|t| smooth_core::date::exact(t.total)).collect();
        if len.is_empty() {
            return;
        }
        let (text, more) = (tr("Time is up"), len.join(", "));
        crate::uia::announce(self, &format!("{text} {more}"));
        self.st.alarm = Some(Hint { shows: g::TIMER.into(), text: text.into(), more, act: Act::AlarmStop, until: Instant::now() + RINGS });
        // What has grown out of the pill would hide the button that stops it.
        if self.shown.panel.as_ref().and_then(|p| p.island).is_some_and(|i| i.central()) {
            self.close(!self.soft);
        }
    }
    /// There is a sound for as long as the pill says that a timer is done.
    pub(super) fn ring(&mut self) {
        let rings = self.st.alarm.is_some();
        if std::mem::replace(&mut self.rings, rings) != rings {
            audio::alarm(rings);
        }
    }
    /// Turn do not disturb of Windows on or off.
    pub fn set_quiet(&mut self, on: bool) {
        self.st.quiet = on;
        self.dirty |= topic::VIEW | topic::CLOCK;
        util::thread("quiet", move || os::quiet::set(on));
    }
    /// Do not disturb for as long as its timer runs. What was on before stays on.
    pub(super) fn hush(&mut self) {
        let runs = self.st.timers.iter().any(|t| t.focus && t.paused.is_none());
        if runs == self.hush.is_some() {
            return;
        }
        if runs {
            let ours = !self.st.quiet;
            self.hush = Some(ours);
            if ours {
                self.set_quiet(true);
            }
        } else if self.hush.take() == Some(true) {
            self.set_quiet(false);
        }
    }

    pub(super) fn pause_timer(&mut self, id: u64) {
        if let Some(t) = self.st.timers.iter_mut().find(|t| t.id == id) {
            match t.paused.take() {
                Some(left) => t.ends = Instant::now() + left,
                None => t.paused = Some(t.left()),
            }
        }
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
    }
    pub(super) fn stop_timer(&mut self, id: u64) {
        self.st.timers.retain(|t| t.id != id);
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
    }
    /// Windows turned it on or off. The sign on the bar says so, and nothing else: Windows does it each time a game comes to
    /// the front or leaves it.
    pub(super) fn quiet_heard(&mut self, on: bool) {
        self.st.quiet = on;
        if !on {
            // Turned off by hand while the timer runs: then that is how it stays.
            self.hush = self.hush.map(|_| false);
        }
        self.dirty |= topic::VIEW | topic::CLOCK;
    }
}
