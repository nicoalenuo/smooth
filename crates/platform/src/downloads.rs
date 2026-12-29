//! What Steam is downloading. It tells nobody, so what it writes to disk wakes us up, and while it is closed nothing here runs.
use crate::util::{process_path, reg_text, reg_u32, thread};
use crate::watch::{wait, Source, Woken};
use crate::Post;
use smooth_core::activity::{News, Step};
use smooth_core::downloads::{values, Steam};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::INFINITE;

/// How soon to look again if nothing wakes us up, in milliseconds: while something is downloaded, and while Steam is open.
const OFTEN: u32 = 3000;
const SELDOM: u32 = 30_000;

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
/// Tell when Steam begins to download a game, and when that is done.
pub fn watch(post: Post<News>) {
    thread("steam", move || steam(post));
}
fn steam(post: Post<News>) {
    let Some(home) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(PathBuf::from) else { return };
    let list = std::fs::read_to_string(home.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let libraries: Vec<_> = values(&list, "path").map(|p| Path::new(&p).join("steamapps")).collect();
    let name = |id: u32| libraries.iter().find_map(|l| values(&std::fs::read_to_string(l.join(format!("appmanifest_{id}.acf"))).ok()?, "name").next()).unwrap_or_default();
    let say = |id: u32, step: Step, by: u32| post(News { id: "Steam".into(), name: "Steam".into(), more: name(id), step, by, tied: true, opens: "steam://open/downloads".into() });
    // It makes a folder for each game it downloads, and writes down what has become of it one above.
    let mut sources: Vec<_> = libraries.iter().flat_map(|l| [l.clone(), l.join("downloading")]).filter_map(|d| Source::dir(&d, false, true)).collect();
    let mut log = Log { path: home.join(r"logs\content_log.txt"), read: None };
    let (mut state, mut told) = (Steam::default(), None);
    while !sources.is_empty() {
        let old = log.read.is_none();
        let ends: Vec<_> = log.more().unwrap_or_default().lines().filter_map(|l| state.read(l)).collect();
        let pid = reg_u32(HKEY_CURRENT_USER, r"Software\Valve\Steam\ActiveProcess", "pid").unwrap_or(0);
        let open = process_path(pid).is_some_and(|p| p.to_lowercase().ends_with(r"\steam.exe"));
        if open {
            // What was over before we came is no news.
            for (id, step) in ends.into_iter().filter(|_| !old) {
                told = None;
                say(id, step, pid);
            }
        } else {
            state = Steam::default();
            if let Some(id) = told.take() {
                say(id, Step::Gone, pid);
            }
        }
        if let Some(id) = state.on.filter(|id| told != Some(*id)) {
            told = Some(id);
            say(id, Step::Busy, pid);
        }
        let ms = match open {
            true if told.is_some() => OFTEN,
            true => SELDOM,
            false => INFINITE,
        };
        if wait(&mut sources, None, ms) == Woken::Changed {
            // One change seldom comes alone.
            std::thread::sleep(Duration::from_secs(1));
        }
    }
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
}
