//! What comes from outside and is only shown: the weather, the limits of AI plans, the load of the computer.
use super::*;
impl App {
    /// When to read the limits the next time. Claude Code comes by itself, the others have to be looked up.
    pub(super) fn limits_again(&mut self) {
        let (ai, shown) = (&self.st.cfg.ai, self.st.cfg.bar.order.contains(&Island::Ai));
        let others = ai.codex || !ai.sources.is_empty() || ai.t3 && self.st.found.t3.is_some();
        let warn = ai.warn;
        if shown {
            self.after(Tick::Limits, 60_000);
        } else if warn && others {
            self.after(Tick::Limits, 600_000);
        }
        // Nobody tells when one is back.
        let now = util::now();
        let back = self.st.accounts.iter().flat_map(|p| &p.windows).map(|w| w.resets_at - now).filter(|s| *s > 0).min();
        if let Some(s) = back.filter(|_| warn) {
            self.after(Tick::Limits, (s as u64 + 1) * 1000);
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    pub(super) fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.st.quiet {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }

    pub(super) fn limits_heard(&mut self, accounts: Vec<usage::Plan>, found: jobs::Found) {
        if self.st.accounts != accounts || self.st.found != found {
            (self.st.accounts, self.st.found) = (accounts, found);
            self.dirty |= topic::LIMITS;
        }
        self.limits();
        self.limits_again();
    }
    pub(super) fn weather_heard(&mut self, w: Option<smooth_core::feeds::Weather>) {
        match w {
            Some(w) => {
                self.st.weather = Some(w);
                self.dirty |= topic::WEATHER;
            }
            // Perhaps there is no network yet.
            None => self.later(Tick::Weather, 60_000),
        }
    }
    pub(super) fn towns_heard(&mut self, name: &str, found: Option<Vec<smooth_core::feeds::Town>>) {
        // Something else may have been typed in the meantime.
        if self.st.draft(Field::Town).trim() == name {
            self.st.town_search = match &found {
                None => TownSearch::Failed,
                Some(v) if v.is_empty() => TownSearch::Nothing,
                Some(_) => TownSearch::Done,
            };
            self.st.towns = found.unwrap_or_default();
            self.dirty |= topic::VIEW;
        }
    }
    pub(super) fn stats_heard(&mut self, s: os::stats::Stats, top: Option<Vec<os::stats::Process>>) {
        let st = &mut self.st;
        st.cpu.push_back(s.cpu);
        st.traffic.push_back((s.down as f32, s.up as f32));
        while st.cpu.len() > 60 {
            st.cpu.pop_front();
        }
        while st.traffic.len() > 60 {
            st.traffic.pop_front();
        }
        st.stats = s;
        if let Some(t) = top {
            st.top = t;
        }
        self.dirty |= topic::STATS;
    }
}
