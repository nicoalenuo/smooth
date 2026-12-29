//! What other programs tell of something that takes them a while, so that the bar shows it next to copies and downloads: any
//! script with `smooth --activity`, and Claude Code through its hooks.
use crate::tasks::Progress;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What has become of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// It goes on, and nobody knows for how long.
    Busy,
    Going(f32),
    /// It waits for the user.
    Asks,
    /// If it has waited for the user, it no longer does.
    Resumes,
    Done,
    Failed,
    /// It is over, and that is not worth a word.
    Gone,
}

/// What a program says about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// The same for everything that is said about one thing.
    pub id: String,
    pub name: String,
    /// Said more quietly, often nothing.
    pub more: String,
    pub step: Step,
    /// The process that says so.
    pub by: u32,
    /// It is over when that process is.
    pub tied: bool,
    /// What a click on it opens. Nothing: the window it was told from.
    pub opens: String,
}

/// Something that goes on.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub id: String,
    pub name: String,
    pub more: String,
    pub step: Step,
    pub by: u32,
    pub tied: bool,
    /// When something was last said about it, in Unix seconds.
    pub heard: i64,
    /// The window it belongs to, or 0, and the app whose picture it has.
    pub window: isize,
    pub app: String,
    pub opens: String,
}
impl Activity {
    pub fn progress(&self) -> Progress {
        match self.step {
            Step::Going(v) => Progress::Going(v),
            Step::Asks => Progress::Paused(1.0),
            _ => Progress::Busy,
        }
    }
}

/// Take in what is said. Is that something to tell the user?
pub fn hear(all: &mut Vec<Activity>, n: &News, now: i64) -> bool {
    let at = all.iter().position(|a| a.id == n.id);
    let asked = at.is_some_and(|i| all[i].step == Step::Asks);
    match n.step {
        Step::Resumes => {
            if let Some(a) = at.map(|i| &mut all[i]) {
                a.heard = now;
                if asked {
                    a.step = Step::Busy;
                }
            }
            false
        }
        Step::Done | Step::Failed | Step::Gone => {
            if let Some(i) = at {
                all.remove(i);
            }
            n.step != Step::Gone
        }
        Step::Busy | Step::Going(_) | Step::Asks => {
            let i = at.unwrap_or_else(|| {
                all.push(Activity { id: n.id.clone(), name: String::new(), more: String::new(), step: n.step, by: 0, tied: false, heard: 0, window: 0, app: String::new(), opens: n.opens.clone() });
                all.len() - 1
            });
            let a = &mut all[i];
            (a.name, a.step, a.by, a.tied, a.heard) = (n.name.clone(), n.step, n.by, n.tied, now);
            if !n.more.is_empty() {
                a.more = n.more.clone();
            }
            n.step == Step::Asks && !asked
        }
    }
}

/// What follows `--activity`: a name, then how far it is or what has become of it, then a few words more.
pub fn typed(args: &[String], by: u32) -> Option<News> {
    let (name, rest) = args.split_first().filter(|a| !a.0.trim().is_empty() && a.1.len() <= 2)?;
    let step = match rest.first().map_or("", |s| s.as_str()) {
        "" => Step::Busy,
        "asks" => Step::Asks,
        "done" => Step::Done,
        "failed" => Step::Failed,
        "end" => Step::Gone,
        n => Step::Going(n.trim_end_matches('%').parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v))? / 100.0),
    };
    Some(News { id: name.clone(), name: name.clone(), more: rest.get(1).cloned().unwrap_or_default(), step, by, tied: false, opens: String::new() })
}

/// The events of Claude Code that `claude` understands.
pub const HOOKS: [&str; 8] = ["UserPromptSubmit", "PostToolUse", "PostToolUseFailure", "Notification", "Stop", "StopFailure", "Interrupt", "SessionEnd"];
/// What Claude Code passes to a hook on stdin. Of all that is in there, only the name of the folder is shown.
pub fn claude(json: &str, by: u32) -> Option<News> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let step = match text("hook_event_name") {
        "UserPromptSubmit" => Step::Busy,
        // Nothing says that a question was answered, but then the tool it was about has run.
        "PostToolUse" | "PostToolUseFailure" => Step::Resumes,
        "Notification" if ["permission_prompt", "elicitation_dialog", "elicitation_url_dialog", "agent_needs_input"].contains(&text("notification_type")) => Step::Asks,
        "Stop" => Step::Done,
        "StopFailure" => Step::Failed,
        "Interrupt" | "SessionEnd" => Step::Gone,
        _ => return None,
    };
    let id = Some(text("session_id")).filter(|s| !s.is_empty())?;
    let folder = text("cwd").trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    Some(News { id: format!("claude:{id}"), name: "Claude".into(), more: folder.into(), step, by, tied: true, opens: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(args: &[&str]) -> Option<News> {
        typed(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), 7)
    }
    fn hook(event: &str, more: &str) -> Option<News> {
        claude(&format!(r#"{{"session_id":"a","cwd":"C:\\Code\\smooth","hook_event_name":"{event}"{more}}}"#), 7)
    }

    #[test]
    fn reads_what_a_script_says() {
        let step = |args: &[&str]| say(args).map(|n| n.step);
        assert_eq!(step(&["Build"]), Some(Step::Busy));
        assert_eq!((step(&["Build", "40"]), step(&["Build", "40%"])), (Some(Step::Going(0.4)), Some(Step::Going(0.4))));
        assert_eq!((step(&["Build", "asks"]), step(&["Build", "failed"]), step(&["Build", "end"])), (Some(Step::Asks), Some(Step::Failed), Some(Step::Gone)));
        assert_eq!(say(&["Build", "done", "no errors"]).map(|n| (n.step, n.more)), Some((Step::Done, "no errors".into())));
        for wrong in [&[][..], &[" "], &["Build", "140"], &["Build", "NaN"], &["Build", "nearly"], &["Build", "4", "a", "b"]] {
            assert_eq!(say(wrong), None, "{wrong:?}");
        }
    }
    #[test]
    fn reads_what_claude_code_says() {
        let n = hook("UserPromptSubmit", r#","prompt":"a secret""#).unwrap();
        assert_eq!((n.id.as_str(), n.name.as_str(), n.more.as_str(), n.step, n.tied), ("claude:a", "Claude", "smooth", Step::Busy, true));
        assert!(!serde_json::to_string(&n).unwrap().contains("secret"));
        let told = |kind: &str| hook("Notification", &format!(r#","notification_type":"{kind}""#)).map(|n| n.step);
        assert_eq!((told("permission_prompt"), told("idle_prompt")), (Some(Step::Asks), None));
        for event in HOOKS.into_iter().filter(|e| *e != "Notification") {
            assert!(hook(event, "").is_some(), "{event}");
        }
        assert!(claude("{}", 7).is_none() && claude("not json", 7).is_none() && hook("PreCompact", "").is_none());
    }
    #[test]
    fn tells_only_what_the_user_should_know() {
        let mut all = vec![];
        let mut hear = |event: &str, more: &str| {
            let tells = hear(&mut all, &hook(event, more).unwrap(), 0);
            (tells, all.first().map(|a| a.step))
        };
        let asks = r#","notification_type":"permission_prompt""#;
        assert_eq!(hear("PostToolUse", ""), (false, None), "what is over does not begin again");
        assert_eq!(hear("UserPromptSubmit", ""), (false, Some(Step::Busy)));
        assert_eq!(hear("Notification", asks), (true, Some(Step::Asks)));
        assert_eq!(hear("Notification", asks), (false, Some(Step::Asks)), "once is enough");
        assert_eq!(hear("PostToolUse", ""), (false, Some(Step::Busy)));
        assert_eq!(hear("Stop", ""), (true, None));
        hear("UserPromptSubmit", "");
        assert_eq!(hear("Interrupt", ""), (false, None), "the user knows");
    }
    #[test]
    fn each_has_a_row_of_its_own() {
        let mut all = vec![];
        for args in [&["Build", "10", "smooth"][..], &["Upload"], &["Build", "20"]] {
            hear(&mut all, &say(args).unwrap(), 5);
        }
        assert_eq!(all.iter().map(|a| (a.name.as_str(), a.more.as_str(), a.step)).collect::<Vec<_>>(), [("Build", "smooth", Step::Going(0.2)), ("Upload", "", Step::Busy)]);
        assert!(hear(&mut all, &say(&["Build", "done"]).unwrap(), 5) && all.len() == 1);
    }
}
