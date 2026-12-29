//! What Steam and qBittorrent are downloading. Neither says so by itself, so what they write to disk wakes us up, and while
//! they are closed nothing here runs.
use crate::util::{local_now, process_path, reg_text, reg_u32, running, thread};
use crate::watch::{wait, Source, Woken};
use crate::{web, Post};
use smooth_core::activity::{News, Step};
use smooth_core::downloads::{door, torrents, values, Steam, Torrents};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::INFINITE;

/// When to look again if nothing wakes us up.
enum Pace {
    /// Something is being downloaded.
    Often,
    /// The program is open.
    Seldom,
    Never,
}
/// Look now, and whenever something changes in these folders.
fn keep_looking(dirs: &[PathBuf], mut look: impl FnMut() -> Pace) {
    let mut sources: Vec<_> = dirs.iter().filter_map(|d| Source::dir(d, false, true)).collect();
    while !sources.is_empty() {
        let ms = match look() {
            Pace::Often => 3000,
            Pace::Seldom => 30_000,
            Pace::Never => INFINITE,
        };
        if wait(&mut sources, None, ms) == Woken::Changed {
            // One change seldom comes alone.
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Passes on what is new, in whole per cent.
struct Teller {
    /// Both what it is called and its id.
    name: &'static str,
    opens: String,
    last: Option<(String, Step)>,
    post: Post<News>,
}
impl Teller {
    fn new(name: &'static str, opens: &str, post: Post<News>) -> Teller {
        Teller { name, opens: opens.into(), last: None, post }
    }
    fn say(&mut self, more: String, step: Step, by: u32) {
        let step = if let Step::Going(v) = step { Step::Going((v * 100.0).floor() / 100.0) } else { step };
        let new = Some((more.clone(), step));
        if self.last != new {
            self.last = new;
            (self.post)(News { id: self.name.into(), name: self.name.into(), more, step, by, tied: true, opens: self.opens.clone() });
        }
    }
    /// The program has been closed, or tells nothing any more.
    fn end(&mut self) {
        if self.last.as_ref().is_some_and(|l| matches!(l.1, Step::Going(_) | Step::Busy)) {
            self.say(String::new(), Step::Gone, 0);
        }
    }
}

/// Tell of these downloads: when they begin, how far they are, and when they are done.
pub fn watch(post: Post<News>) {
    let steam_post = post.clone();
    thread("steam", move || steam(steam_post));
    thread("qbittorrent", move || qbittorrent(post));
}

/// How much of the log is read at first. A download that goes on has begun in there.
const TAIL: u64 = 1 << 20;
/// A file that is only ever added to.
struct Log {
    path: PathBuf,
    /// Up to where it was read, always the end of a line.
    read: Option<u64>,
}
impl Log {
    /// What is new, whole lines only.
    fn more(&mut self) -> Option<String> {
        let mut f = std::fs::File::open(&self.path).ok()?;
        let len = f.metadata().ok()?.len();
        // A shorter one is a new one.
        let from = self.read.map_or(len.saturating_sub(TAIL), |r| if r > len { 0 } else { r });
        let mut new = vec![];
        if len > from {
            f.seek(SeekFrom::Start(from)).ok()?;
            f.take(len - from).read_to_end(&mut new).ok()?;
        }
        new.truncate(new.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
        self.read = Some(from + new.len() as u64);
        Some(String::from_utf8_lossy(&new).into_owned())
    }
}
fn steam(post: Post<News>) {
    let Some(home) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(PathBuf::from) else { return };
    let list = std::fs::read_to_string(home.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let libraries: Vec<_> = values(&list, "path").map(|p| Path::new(&p).join("steamapps")).collect();
    let name = |id: u32| libraries.iter().find_map(|l| values(&std::fs::read_to_string(l.join(format!("appmanifest_{id}.acf"))).ok()?, "name").next()).unwrap_or_default();
    // It makes a folder for each game it downloads, and writes down what has become of it one above.
    let dirs: Vec<_> = libraries.iter().flat_map(|l| [l.clone(), l.join("downloading")]).collect();
    let mut log = Log { path: home.join(r"logs\content_log.txt"), read: None };
    let (mut state, mut tell) = (Steam::default(), Teller::new("Steam", "steam://open/downloads", post));
    keep_looking(&dirs, || {
        let old = log.read.is_none();
        let ends: Vec<_> = log.more().unwrap_or_default().lines().filter_map(|l| state.read(l)).collect();
        let pid = reg_u32(HKEY_CURRENT_USER, r"Software\Valve\Steam\ActiveProcess", "pid").unwrap_or(0);
        if !process_path(pid).is_some_and(|p| p.to_lowercase().ends_with(r"\steam.exe")) {
            tell.end();
            return Pace::Never;
        }
        // What was over before we came is no news.
        for (id, step) in ends.into_iter().filter(|_| !old) {
            tell.say(name(id), step, pid);
        }
        match state.now(local_now()) {
            Some((id, far)) => {
                tell.say(name(id), Step::Going(far), pid);
                Pace::Often
            }
            None => Pace::Seldom,
        }
    });
}

/// qBittorrent answers on this computer once its web interface is on. Nothing is asked of anybody else.
fn qbittorrent(post: Post<News>) {
    let dir = |of: &str, below: &str| std::env::var(of).map(|d| Path::new(&d).join(below)).unwrap_or_default();
    // The first has its settings, and a file as long as it is open. The second has one file for each torrent.
    let dirs = [dir("APPDATA", "qBittorrent"), dir("LOCALAPPDATA", r"qBittorrent\BT_backup")];
    let mut tell = None::<(u32, Teller)>;
    let mut state = Torrents::default();
    keep_looking(&dirs, || {
        let Some(pid) = running("qbittorrent.exe").first().map(|p| p.0) else {
            state = Torrents::default();
            if let Some((_, mut t)) = tell.take() {
                t.end();
            }
            return Pace::Never;
        };
        if tell.as_ref().is_none_or(|t| t.0 != pid) {
            tell = Some((pid, Teller::new("qBittorrent", &process_path(pid).unwrap_or_default(), post.clone())));
        }
        let Some((_, tell)) = &mut tell else { return Pace::Never };
        let Some(door) = std::fs::read_to_string(dirs[0].join("qBittorrent.ini")).ok().and_then(|ini| door(&ini)) else {
            tell.end();
            return Pace::Seldom;
        };
        let ask = |what: &str| torrents(&web::local(door.port, &format!("/api/v2/torrents/info?{what}"), &door.key).ok()?);
        let Some(on) = ask("filter=downloading").map(Torrents::going) else { return Pace::Seldom };
        let missing = state.missing(&on).join("|");
        let missing = if missing.is_empty() { vec![] } else { ask(&format!("hashes={missing}")).unwrap_or_default() };
        let goes = !on.is_empty();
        if let Some((more, step)) = state.look(on, missing) {
            tell.say(more, step, pid);
        }
        if goes {
            Pace::Often
        } else {
            Pace::Seldom
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn a_log_is_read_line_by_line() {
        let path = std::env::temp_dir().join(format!("smooth-log-{}", std::process::id()));
        let mut f = std::fs::File::create(&path).unwrap();
        let mut log = Log { path: path.clone(), read: None };
        f.write_all(b"one\ntw").unwrap();
        assert_eq!(log.more().unwrap(), "one\n");
        f.write_all(b"o\n").unwrap();
        assert_eq!([log.more().unwrap(), log.more().unwrap()], ["two\n", ""]);
        std::fs::write(&path, "x\n").unwrap();
        assert_eq!(log.more().unwrap(), "x\n", "it has started over");
        std::fs::remove_file(&path).unwrap();
        assert!(log.more().is_none());
    }
    /// Shows what is told within some seconds: `cargo test -- --ignored --nocapture downloads`.
    #[test]
    #[ignore = "needs Steam or qBittorrent"]
    fn tells_what_goes_on() {
        let (tx, rx) = std::sync::mpsc::channel();
        watch(std::sync::Arc::new(move |n| drop(tx.send(n))));
        while let Ok(n) = rx.recv_timeout(Duration::from_secs(40)) {
            println!("{n:?}");
        }
    }
}
