//! Downloads of browsers and of Steam, from the files they keep.
use crate::activity::Step;

/// The values with this name in a file of Steam, whose lines are `"name"  "value"`.
pub fn values<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |l| {
        let mut parts = l.split('"').skip(1).step_by(2);
        parts.next().filter(|n| n.eq_ignore_ascii_case(name))?;
        parts.next().map(|v| v.replace(r"\\", r"\"))
    })
}

/// Reads the log Steam keeps of its downloads. It says when one begins and ends, but not how far it is.
#[derive(Default)]
pub struct Steam {
    /// The game that is being downloaded. It is one at a time.
    pub on: Option<u32>,
    /// The game whose own files are at work. Shaders and what comes from the Workshop look the same otherwise, but nobody has
    /// asked for them.
    own: Option<u32>,
}
/// What several games share. It is updated along with them.
const SHARED: u32 = 228980;
impl Steam {
    /// The next line. Returns which game is done, or was put off.
    pub fn read(&mut self, line: &str) -> Option<(u32, Step)> {
        let (_, says) = line.strip_prefix('[')?.split_once("] ")?;
        if says.starts_with("Client version") {
            // Steam has just started, and whatever it was doing has ended.
            return std::mem::take(self).on.map(|id| (id, Step::Gone));
        }
        let (id, says) = says.strip_prefix("AppID ")?.split_once(' ')?;
        let id = id.parse().ok().filter(|id| *id != SHARED)?;
        if let Some(sizes) = says.strip_prefix("update started : download ") {
            let (had, total) = sizes.split(',').next()?.split_once('/')?;
            if total.parse::<u64>().ok()? > had.parse().ok()? && self.own == Some(id) {
                self.on = Some(id);
            }
            return None;
        }
        if let Some((what, _)) = says.split_once(" update changed : Running Update") {
            self.own = (what == "App").then_some(id);
            return None;
        }
        let step = match says.trim_end() {
            s if s.starts_with("finished update") => Step::Done,
            "App update changed : None" => Step::Gone,
            _ => return None,
        };
        self.on.take_if(|on| *on == id).map(|id| (id, step))
    }
}

/// Is a download done when this file gets that name? Until then browsers keep it under a name of its own.
pub fn arrived(old: &str, new: &str) -> bool {
    let unfinished = |name: &str| name.rsplit_once('.').is_some_and(|(_, end)| ["crdownload", "part", "partial", "opdownload", "download"].contains(&end.to_ascii_lowercase().as_str()));
    unfinished(old) && !unfinished(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_done_when_it_gets_its_name() {
        assert!(arrived("Unconfirmed 4821.crdownload", "Report.pdf") && arrived("kXb3.zip.PART", "Photos.zip"));
        assert!(!arrived("Report.pdf", "Report 2.pdf") && !arrived("a.crdownload", "b.crdownload") && !arrived("part", "x"));
    }
    #[test]
    fn reads_the_files_of_steam() {
        let text = "\"AppState\"\n{\n\t\"appid\"\t\t\"257350\"\n\t\"name\"\t\t\"Baldur's Gate II\"\n\t\"path\"\t\t\"D:\\\\Games\\\\Steam\"\n}";
        assert_eq!(values(text, "name").collect::<Vec<_>>(), ["Baldur's Gate II"]);
        assert_eq!(values(text, "path").collect::<Vec<_>>(), [r"D:\Games\Steam"]);
        assert_eq!(values(text, "AppState").count(), 0);
    }
    /// What Steam has written while it updated a game.
    const LOG: &str = "\
[2026-12-25 19:06:51] AppID 257350 state changed : Update Required,Update Queued,Update Running,Update Started,
[2026-12-25 19:06:51] AppID 257350 App update changed : Running Update,Preallocating,
[2026-12-25 19:06:51] AppID 228980 update started : download 0/591984, store 0/0, reuse 0/0, delta 0/0, stage 810085/810085 
[2026-12-25 19:06:51] AppID 257350 update started : download 0/3290043232, store 0/0, reuse 0/0, delta 0/0, stage 0/3888110465 
[2026-12-25 19:06:51] AppID 257350 App update changed : Running Update,Downloading,Staging,
[2026-12-25 19:06:57] AppID 4704690 state changed : Update Required,Fully Installed,Prefetching Info, (Update delayed for 1148467 secs)
[2026-12-25 19:07:51] Current download rate: 100.000 Mbps";
    /// The ends in there, and what goes on after it.
    fn read(s: &mut Steam, log: &str) -> (Vec<(u32, Step)>, Option<u32>) {
        (log.lines().filter_map(|l| s.read(l)).collect(), s.on)
    }
    #[test]
    fn follows_a_download_of_steam() {
        let mut s = Steam::default();
        assert_eq!(read(&mut s, LOG), (vec![], Some(257350)));
        assert_eq!(read(&mut s, "[2026-12-25 19:11:31] AppID 228980 finished update, 14 mounted depots (BuildID 27272748)"), (vec![], Some(257350)), "that is no game");
        let end = "[2026-12-25 19:11:31] AppID 257350 finished update, 2 mounted depots (BuildID 26309478)\n[2026-12-25 19:11:31] AppID 257350 App update changed : None";
        assert_eq!(read(&mut s, end), (vec![(257350, Step::Done)], None));
    }
    #[test]
    fn a_download_of_steam_that_stops_is_not_done() {
        let gone = (vec![(257350, Step::Gone)], None);
        let mut s = Steam::default();
        read(&mut s, LOG);
        assert_eq!(read(&mut s, "[2026-12-25 19:08:00] AppID 257350 App update changed : None"), gone);
        read(&mut s, LOG);
        assert_eq!(read(&mut s, "[2026-12-25 20:00:00] Client version: 1797911173"), gone);
    }
    #[test]
    fn what_nobody_waits_for_is_left_out() {
        let update = |kind: &str, sizes: &str| {
            read(&mut Steam::default(), &format!("[x] AppID 7 {kind} update changed : Running Update,\n[x] AppID 7 update started : download {sizes}, store 0/0\n\nnonsense\n[x] AppID")).1
        };
        assert_eq!([update("App", "0/9"), update("App", "0/0"), update("Shader", "0/9"), update("Workshop", "0/9")], [Some(7), None, None, None]);
    }
}
