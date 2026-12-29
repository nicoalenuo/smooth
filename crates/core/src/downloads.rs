//! How far the downloads of Steam and qBittorrent are, from what these programs write down or answer.
use crate::activity::Step;
use crate::date::Date;
use crate::i18n::tr;
use serde_json::Value;

/// What an estimate stops at: only the program knows when it is done.
const NEARLY: f32 = 0.99;

/// The values with this name in a file of Steam, whose lines are `"name"  "value"`.
pub fn values<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |l| {
        let mut parts = l.split('"').skip(1).step_by(2);
        parts.next().filter(|n| n.eq_ignore_ascii_case(name))?;
        parts.next().map(|v| v.replace(r"\\", r"\"))
    })
}

/// What Steam is downloading. It is one game at a time.
#[derive(Clone, Debug)]
struct Game {
    id: u32,
    /// In bytes.
    had: f64,
    total: f64,
    /// In bytes for each second, and when that was written.
    rate: f64,
    at: i64,
}
/// Reads the log Steam keeps of its downloads. It says how much there is to download, and about once a minute how fast it
/// has been. How far it is follows from that, and is exact again whenever a download goes on after a pause.
#[derive(Default)]
pub struct Steam {
    on: Option<Game>,
    /// The game whose own files are at work. Shaders and what comes from the Workshop look the same otherwise, but nobody has
    /// asked for them.
    own: Option<u32>,
}
/// What several games share. It is updated along with them.
const SHARED: u32 = 228980;
impl Steam {
    /// The next line. Returns which game is done, or was put off.
    pub fn read(&mut self, line: &str) -> Option<(u32, Step)> {
        let (at, says) = line.strip_prefix('[')?.split_once("] ")?;
        if says.starts_with("Client version") {
            // Steam has just started, and whatever it was doing has ended.
            self.own = None;
            return self.on.take().map(|g| (g.id, Step::Gone));
        }
        if let Some(rate) = says.strip_prefix("Current download rate: ").and_then(|r| r.split(' ').next()?.parse::<f64>().ok()) {
            let (g, at) = (self.on.as_mut()?, moment(at)?);
            let rate = rate * 1e6 / 8.0;
            g.had += rate * (at - g.at).max(0) as f64;
            (g.rate, g.at) = (rate, at);
            return None;
        }
        let (id, says) = says.strip_prefix("AppID ")?.split_once(' ')?;
        let id = id.parse().ok().filter(|id| *id != SHARED)?;
        if let Some(sizes) = says.strip_prefix("update started : download ") {
            let (had, total) = sizes.split(',').next()?.split_once('/')?;
            let (had, total) = (had.parse::<f64>().ok()?, total.parse::<f64>().ok()?);
            if total > had && self.own == Some(id) {
                self.on = Some(Game { id, had, total, rate: 0.0, at: moment(at)? });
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
        self.on.take_if(|g| g.id == id).map(|g| (g.id, step))
    }
    /// The game that is being downloaded, and how far it is at this local time.
    pub fn now(&self, now: i64) -> Option<(u32, f32)> {
        let g = self.on.as_ref()?;
        let had = g.had + g.rate * (now - g.at).max(0) as f64;
        Some((g.id, ((had / g.total) as f32).clamp(0.0, NEARLY)))
    }
}
/// `2026-12-25 19:06:51` as local time in seconds.
fn moment(s: &str) -> Option<i64> {
    let (day, time) = s.split_once(' ')?;
    let mut t = time.split(':').map(|n| n.parse::<i64>().ok());
    let (h, m, s) = (t.next()??, t.next()??, t.next()??);
    Some(Date::parse(day)?.at(h * 60 + m) + s)
}

/// How to ask qBittorrent, from its settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Door {
    pub port: u16,
    /// Nothing if it does not want one.
    pub key: String,
}
/// `None`: it does not answer other programs, or not without a certificate nobody can check.
pub fn door(ini: &str) -> Option<Door> {
    let of = |name: &str| ini.lines().find_map(|l| l.strip_prefix(r"WebUI\")?.strip_prefix(name)?.strip_prefix('=')).map(str::trim);
    if of("Enabled") != Some("true") || of(r"HTTPS\Enabled") == Some("true") {
        return None;
    }
    Some(Door { port: of("Port").map_or(Some(8080), |p| p.parse().ok())?, key: of("APIKey").unwrap_or_default().into() })
}

/// A download of qBittorrent.
#[derive(Clone, Debug, PartialEq)]
pub struct Torrent {
    pub hash: String,
    name: String,
    /// In bytes. Nothing is known of a new one until others have told.
    size: f64,
    left: f64,
    state: String,
}
/// What qBittorrent answers when asked for its downloads.
pub fn torrents(json: &str) -> Option<Vec<Torrent>> {
    let all: Vec<Value> = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let bytes = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    Some(all.iter().map(|v| Torrent { hash: text(v, "hash"), name: text(v, "name"), size: bytes(v, "size"), left: bytes(v, "amount_left"), state: text(v, "state") }).collect())
}

/// All downloads of qBittorrent as one, from the first until nothing is left.
#[derive(Default)]
pub struct Torrents {
    on: Vec<Torrent>,
    done: Vec<Torrent>,
}
impl Torrents {
    /// Those that go on. The rest was stopped, or waits for its turn.
    pub fn going(all: Vec<Torrent>) -> Vec<Torrent> {
        all.into_iter().filter(|t| ["downloading", "forcedDL", "stalledDL", "metaDL", "forcedMetaDL"].contains(&t.state.as_str())).collect()
    }
    /// Those that went on before and no longer do: they are done, stopped or gone, and it has to be asked which.
    pub fn missing(&self, on: &[Torrent]) -> Vec<&str> {
        self.on.iter().filter(|t| !on.iter().any(|n| n.hash == t.hash)).map(|t| t.hash.as_str()).collect()
    }
    /// Those that go on now, and what has become of the missing ones. `None`: there was nothing before either.
    pub fn look(&mut self, on: Vec<Torrent>, missing: Vec<Torrent>) -> Option<(String, Step)> {
        let had = !self.on.is_empty();
        self.done.retain(|d| !on.iter().any(|t| t.hash == d.hash));
        self.done.extend(missing.into_iter().filter(|t| t.size > 0.0 && t.left == 0.0));
        self.on = on;
        if self.on.is_empty() {
            let done = std::mem::take(&mut self.done);
            return had.then(|| (label(&done), if done.is_empty() { Step::Gone } else { Step::Done }));
        }
        let sum = |of: fn(&Torrent) -> f64| self.on.iter().chain(&self.done).map(of).sum::<f64>();
        let (size, left) = (sum(|t| t.size), sum(|t| t.left));
        let step = if self.on.iter().all(|t| t.size == 0.0) { Step::Busy } else { Step::Going(((1.0 - left / size) as f32).clamp(0.0, NEARLY)) };
        Some((label(&self.on), step))
    }
}
/// The name of the only one, or how many there are.
fn label(all: &[Torrent]) -> String {
    match all {
        [] => String::new(),
        [t] => t.name.clone(),
        _ => tr("{} downloads").replace("{}", &all.len().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn read(s: &mut Steam, log: &str) -> Vec<(u32, Step)> {
        log.lines().filter_map(|l| s.read(l)).collect()
    }
    #[test]
    fn follows_a_download_of_steam() {
        let mut s = Steam::default();
        assert_eq!(read(&mut s, LOG), []);
        let at = moment("2026-12-25 19:07:51").unwrap();
        let far = |s: &Steam, at| s.now(at).map(|(id, v)| (id, (v * 100.0).round()));
        assert_eq!([far(&s, at), far(&s, at + 60), far(&s, at + 9000)], [Some((257350, 23.0)), Some((257350, 46.0)), Some((257350, 99.0))]);
        assert_eq!(read(&mut s, "[2026-12-25 19:11:31] AppID 228980 finished update, 14 mounted depots (BuildID 27272748)"), [], "that is no game");
        let end = "[2026-12-25 19:11:31] AppID 257350 finished update, 2 mounted depots (BuildID 26309478)\n[2026-12-25 19:11:31] AppID 257350 App update changed : None";
        assert_eq!(read(&mut s, end), [(257350, Step::Done)]);
        assert_eq!(s.now(at), None);
    }
    #[test]
    fn a_download_of_steam_that_stops_is_not_done() {
        let mut s = Steam::default();
        read(&mut s, LOG);
        assert_eq!(read(&mut s, "[2026-12-25 19:08:00] AppID 257350 App update changed : None"), [(257350, Step::Gone)]);
        read(&mut s, "[2026-12-25 19:30:00] AppID 257350 App update changed : Running Update,\n[2026-12-25 19:30:00] AppID 257350 update started : download 1645021616/3290043232, store 0/0");
        assert_eq!(s.now(0), Some((257350, 0.5)), "it goes on where it was");
        assert_eq!(read(&mut s, "[2026-12-25 20:00:00] Client version: 1797911173"), [(257350, Step::Gone)]);
        read(&mut s, "[2026-12-25 20:00:00] AppID 7 App update changed : Running Update,\n[2026-12-25 20:00:00] AppID 7 update started : download 0/0, store 0/0\n\nnonsense\n[x] AppID");
        assert_eq!(s.now(0), None, "there is nothing to download");
        read(&mut s, "[2026-12-25 20:00:00] AppID 7 Shader update changed : Running Update,\n[2026-12-25 20:00:00] AppID 7 update started : download 0/9, store 0/0");
        assert_eq!(s.now(0), None, "these are shaders");
    }
    #[test]
    fn finds_the_door_of_qbittorrent() {
        let on = |more: &str| door(&format!("[Preferences]\nGeneral\\Locale=es\nWebUI\\Enabled=true\n{more}"));
        assert_eq!(on(""), Some(Door { port: 8080, key: String::new() }));
        assert_eq!(on("WebUI\\Port=9000\r\nWebUI\\APIKey=qbt_x\r\n"), Some(Door { port: 9000, key: "qbt_x".into() }));
        assert_eq!((on("WebUI\\HTTPS\\Enabled=true"), door("[Preferences]\nWebUI\\Port=9000")), (None, None));
    }
    fn some(list: &[(&str, u32, u32, &str)]) -> Vec<Torrent> {
        let rows = list.iter().map(|(n, size, left, state)| format!(r#"{{"hash":"{n}","name":"{n}","size":{size},"amount_left":{left},"state":"{state}"}}"#));
        torrents(&format!("[{}]", rows.collect::<Vec<_>>().join(","))).unwrap()
    }
    #[test]
    fn all_torrents_are_one_download() {
        let mut t = Torrents::default();
        assert_eq!(t.look(vec![], vec![]), None);
        let on = Torrents::going(some(&[("a", 100, 100, "downloading"), ("b", 300, 100, "stalledDL"), ("c", 9, 9, "stoppedDL"), ("d", 9, 9, "queuedDL")]));
        assert_eq!(t.look(on, vec![]), Some(("2 downloads".into(), Step::Going(0.5))));
        let on = some(&[("a", 100, 100, "downloading")]);
        assert_eq!(t.missing(&on), ["b"]);
        assert_eq!(t.look(on, some(&[("b", 300, 0, "uploading")])), Some(("a".into(), Step::Going(0.75))), "what is done still counts");
        assert_eq!(t.look(vec![], some(&[("a", 100, 0, "stalledUP")])), Some(("2 downloads".into(), Step::Done)));
        assert_eq!(t.look(vec![], vec![]), None, "told once");
    }
    #[test]
    fn a_torrent_that_is_stopped_is_not_done() {
        let mut t = Torrents::default();
        assert_eq!(t.look(some(&[("a", 0, 0, "metaDL")]), vec![]), Some(("a".into(), Step::Busy)));
        assert_eq!(t.look(vec![], some(&[("a", 100, 40, "stoppedDL")])).map(|x| x.1), Some(Step::Gone));
        assert!(torrents("Forbidden").is_none());
    }
}
