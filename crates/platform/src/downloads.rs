//! What browsers have downloaded, and what Steam is downloading. Neither tells anybody, but Windows wakes us up when they write
//! to their folders, and nothing here runs before that.
use crate::util::{process_path, reg_text, reg_u32, take, thread};
use crate::watch::{wait, Source, Woken};
use crate::Post;
use smooth_core::activity::{News, Step};
use smooth_core::downloads::{arrived, values, Steam};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Tell the path of each file a browser has finished downloading to the folder of the user for that.
pub fn files(post: Post<String>) {
    thread("downloads", move || {
        let Ok(dir) = (unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }).map(take) else { return };
        let dir = PathBuf::from(dir);
        renames(&dir, |old, new| {
            if arrived(old, new) {
                post(dir.join(new).to_string_lossy().into_owned());
            }
        });
    });
}
/// Call `told` with the old and the new name of each file in there that gets another, for as long as the folder is there.
fn renames(dir: &Path, mut told: impl FnMut(&str, &str)) {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let Ok(h) = (unsafe { CreateFileW(&HSTRING::from(dir.as_os_str()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }) else { return };
    // Windows wants it aligned.
    let mut buf = [0u32; 4096];
    let (mut len, mut old) = (0u32, String::new());
    while unsafe { ReadDirectoryChangesW(h, buf.as_mut_ptr() as _, size_of_val(&buf) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut len), None, None) }.is_ok() {
        // Nothing in there: too much has changed at once.
        for (action, name) in changes(&buf, len as usize / 4) {
            match action {
                FILE_ACTION_RENAMED_OLD_NAME => old = name,
                FILE_ACTION_RENAMED_NEW_NAME => told(&std::mem::take(&mut old), &name),
                _ => {}
            }
        }
    }
    unsafe {
        let _ = CloseHandle(h);
    }
}
/// What Windows has written there, `len` numbers: for each change how far it is to the next one, what it is, the length of the
/// name in bytes, and the name.
fn changes(buf: &[u32], len: usize) -> Vec<(FILE_ACTION, String)> {
    let mut rest = &buf[..len.min(buf.len())];
    let mut out = vec![];
    while let [next, action, bytes, name @ ..] = rest {
        let name: Vec<u16> = name.iter().flat_map(|n| [*n as u16, (n >> 16) as u16]).take(*bytes as usize / 2).collect();
        out.push((FILE_ACTION(*action), String::from_utf16_lossy(&name)));
        rest = if *next == 0 { &[] } else { rest.get(*next as usize / 4..).unwrap_or_default() };
    }
    out
}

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
    fn hears_of_new_names() {
        let dir = std::env::temp_dir().join(format!("smooth-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let there = dir.clone();
        std::thread::spawn(move || renames(&there, |old, new| drop(tx.send((old.to_string(), new.to_string())))));
        // Nobody says when it has begun to listen.
        let heard = (0..50).find_map(|n| {
            let (old, new) = (format!("Descarga ñ {n}.crdownload"), format!("Informe {n}.pdf"));
            std::fs::write(dir.join(&old), "x").unwrap();
            std::fs::rename(dir.join(&old), dir.join(&new)).unwrap();
            rx.recv_timeout(Duration::from_millis(100)).ok()
        });
        let (old, new) = heard.unwrap();
        assert!(old.starts_with("Descarga ñ ") && new.starts_with("Informe ") && arrived(&old, &new), "{old} {new}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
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
