//! What other programs say they are busy with, see `smooth_core::activity`.
use super::*;
use smooth_core::activity::{hear, News, Step};

/// How long the pill says that something is done or needs the user, who may be looking elsewhere.
const TOLD: Duration = Duration::from_secs(6);
/// How often to see whether those who told of something are still there, in milliseconds. Only while there is something.
const LOOKS: u64 = 60_000;
/// After how many seconds without a word a script is thought to have ended.
const SILENT: i64 = 3 * 3600;

impl App {
    pub(super) fn activity(&mut self, json: &str) {
        let Ok(n) = serde_json::from_str::<News>(json) else { return };
        let known = self.st.activities.iter().find(|a| a.id == n.id).map(|a| (a.window, a.app.clone(), a.more.clone()));
        if known.is_none() && matches!(n.step, Step::Resumes | Step::Gone) {
            return;
        }
        let (window, app, more) = known.unwrap_or_else(|| {
            let window = self.window_of(n.by);
            // Claude Code has a picture of its own, but it is the window of its terminal.
            let own = if n.tied { util::process_path(n.by) } else { None };
            (window, own.or_else(|| self.st.owner.get(&window).cloned()).unwrap_or_default(), n.more.clone())
        });
        let old = self.st.activities.clone();
        let tells = hear(&mut self.st.activities, &n, util::now());
        if let Some(a) = self.st.activities.iter_mut().find(|a| a.id == n.id) {
            (a.window, a.app) = (window, app.clone());
        }
        if !self.st.activities.iter().map(|a| (&a.id, a.step, &a.more)).eq(old.iter().map(|a| (&a.id, a.step, &a.more))) {
            self.dirty |= topic::APPS;
        }
        if !self.st.activities.is_empty() {
            self.after(Tick::Activities, LOOKS);
        }
        // Who is looking at it knows.
        if tells && (window == 0 || wins::foreground() != window) {
            let text = match n.step {
                Step::Asks => tr("{} needs you"),
                Step::Failed => tr("{} has failed"),
                _ => tr("{} is done"),
            };
            let shows = if app.is_empty() { Shows::Glyph(crate::ui::g::SPEED) } else { Shows::App(app) };
            let more = if n.more.is_empty() { &more } else { &n.more };
            self.hint_for(TOLD, shows, &text.replace("{}", &n.name), more, if window == 0 { Act::None } else { Act::Window(window) });
        }
    }
    /// The window this process is in, such as that of its terminal: the one in front if it is one of them. 0: none.
    fn window_of(&self, pid: u32) -> isize {
        let mut from = util::ancestors(pid);
        from.push(pid);
        let front = wins::foreground();
        let own = self.st.wins.iter().filter(|w| from.contains(&w.pid) && self.st.owner.get(&w.hwnd).is_none_or(|id| id != smooth_core::tasks::EXPLORER));
        own.map(|w| w.hwnd).min_by_key(|h| *h != front).unwrap_or(0)
    }
    /// Forget what nobody will say the end of any more.
    pub(super) fn activities_look(&mut self) {
        let (now, before) = (util::now(), self.st.activities.len());
        self.st.activities.retain(|a| if a.tied { util::process_path(a.by).is_some_and(|p| p == a.app) } else { now - a.heard < SILENT });
        if self.st.activities.len() != before {
            self.dirty |= topic::APPS;
        }
        if !self.st.activities.is_empty() {
            self.after(Tick::Activities, LOOKS);
        }
    }
}
