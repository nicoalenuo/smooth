//! Which programs are using the microphone or the camera right now.
use crate::Post;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct InUse {
    /// Program paths or app ids.
    pub microphone: Vec<String>,
    pub camera: Vec<String>,
}
const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

fn children(path: &str) -> Vec<String> {
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut k).is_err() {
            return vec![];
        }
        let mut out = vec![];
        for i in 0.. {
            let (mut b, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(k, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(k);
        out
    }
}
/// Who began and never wrote down an end, and when that was.
fn using(what: &str) -> Vec<(String, u64)> {
    let base = format!("{STORE}\\{what}");
    let since = |p: &str| {
        let q = |n: &str| crate::util::reg_bytes(HKEY_CURRENT_USER, p, n).filter(|b| b.len() == 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
        q("LastUsedTimeStart").filter(|v| *v > 0 && q("LastUsedTimeStop") == Some(0))
    };
    let mut out: Vec<_> = children(&base).into_iter().filter(|c| c != "NonPackaged").filter_map(|c| since(&format!("{base}\\{c}")).map(|t| (c, t))).collect();
    let desktop = format!("{base}\\NonPackaged");
    out.extend(children(&desktop).into_iter().filter_map(|c| since(&format!("{desktop}\\{c}")).map(|t| (c.replace('#', "\\"), t))));
    // Windows' own parts are not worth an alert.
    out.retain(|p| !p.0.to_lowercase().contains("\\windows\\system32\\"));
    out
}

/// A program that is running. What Windows does not tell about it is empty.
#[derive(Default)]
struct Process {
    file: String,
    path: String,
    family: String,
    /// In the same units as the notes in the registry.
    born: u64,
}
impl Process {
    /// Can it be the one that has been using something since then? A program that crashed never writes down
    /// that it stopped, and the note stays there for months; not even starting it again changes that.
    fn uses(&self, who: &str, since: u64) -> bool {
        let same = if self.path.is_empty() {
            who.rsplit_once('\\').is_some_and(|w| w.1.eq_ignore_ascii_case(&self.file))
        } else {
            who.eq_ignore_ascii_case(&self.path) || who.eq_ignore_ascii_case(&self.family)
        };
        same && self.born <= since
    }
}
fn processes() -> Vec<Process> {
    let mut out = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let mut p = Process { file: String::from_utf16_lossy(&e.szExeFile[..end]), ..Default::default() };
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                p.path = crate::util::process_path(e.th32ProcessID).unwrap_or_default();
                let (mut born, mut a, mut b, mut c) = Default::default();
                if GetProcessTimes(h, &mut born, &mut a, &mut b, &mut c).is_ok() {
                    p.born = (born.dwHighDateTime as u64) << 32 | born.dwLowDateTime as u64;
                }
                let (mut name, mut n) = ([0u16; 128], 128u32);
                if GetPackageFamilyName(h, &mut n, Some(PWSTR(name.as_mut_ptr()))) == ERROR_SUCCESS {
                    p.family = String::from_utf16_lossy(&name[..(n as usize).saturating_sub(1)]);
                }
                let _ = CloseHandle(h);
            }
            out.push(p);
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}
fn look() -> InUse {
    let (microphone, camera) = (using("microphone"), using("webcam"));
    if microphone.is_empty() && camera.is_empty() {
        return InUse::default();
    }
    let running = processes();
    let real = |v: Vec<(String, u64)>| v.into_iter().filter(|(who, since)| running.iter().any(|p| p.uses(who, *since))).map(|w| w.0).collect();
    InUse { microphone: real(microphone), camera: real(camera) }
}

/// Reports now and on every change; sleeps in between.
pub fn watch(post: Post<InUse>) {
    crate::util::thread("privacy", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(STORE), None, KEY_NOTIFY | KEY_READ, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else { return };
        let mut last = InUse::default();
        loop {
            if RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_err() {
                return;
            }
            loop {
                let now = look();
                if now != last {
                    last = now.clone();
                    post(now);
                }
                // Nobody tells when a program that was using something crashes.
                match WaitForSingleObject(e, if last == InUse::default() { INFINITE } else { 10_000 }) {
                    WAIT_OBJECT_0 => break,
                    WAIT_TIMEOUT => {}
                    _ => return,
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_note_without_a_program_does_not_count() {
        let chat = Process { file: "Chat.exe".into(), path: r"C:\Chat\Chat.exe".into(), family: String::new(), born: 100 };
        assert!(chat.uses(r"c:\chat\chat.exe", 150));
        // Left behind by a copy that is gone, or by another version.
        assert!(!chat.uses(r"C:\Chat\Chat.exe", 50));
        assert!(!chat.uses(r"C:\Chat\old\Chat.exe", 150));
        let phone = Process { family: "Phone_8wek".into(), path: r"C:\Apps\Phone.exe".into(), ..Default::default() };
        assert!(phone.uses("Phone_8wek", 1) && !phone.uses("", 1));
        // One that Windows says little about is known by its name.
        let closed = Process { file: "Game.exe".into(), ..Default::default() };
        assert!(closed.uses(r"D:\Game.exe", 1) && !closed.uses("Phone_8wek", 1));
    }
    #[test]
    fn this_program_is_found() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let all = processes();
        assert!(all.iter().any(|p| p.uses(&me, u64::MAX) && p.born > 0));
        assert!(!all.iter().any(|p| p.uses(&me, 1)));
    }
}
