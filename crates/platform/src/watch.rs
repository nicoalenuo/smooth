//! Sleeping until a folder or a part of the registry changes.
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_NAME};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};

/// Something Windows tells the changes of.
pub enum Source {
    Dir(HANDLE),
    Reg(HKEY, HANDLE),
}
impl Source {
    /// What comes to a folder and goes from it, and with `written` also what is written to its files.
    pub fn dir(path: &Path, subtree: bool, written: bool) -> Option<Source> {
        let names = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let what = if written { names | FILE_NOTIFY_CHANGE_LAST_WRITE } else { names };
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), subtree, what) }.ok()?;
        (!h.is_invalid()).then_some(Source::Dir(h))
    }
    /// The keys below this one.
    pub fn reg(root: HKEY, path: &str) -> Option<Source> {
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY | KEY_READ, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let s = Source::Reg(key, event);
            s.arm().then_some(s)
        }
    }
    fn handle(&self) -> HANDLE {
        match *self {
            Source::Dir(h) | Source::Reg(_, h) => h,
        }
    }
    fn arm(&self) -> bool {
        unsafe {
            match *self {
                Source::Dir(h) => FindNextChangeNotification(h).is_ok(),
                Source::Reg(key, event) => RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_NAME, Some(event), true).is_ok(),
            }
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            match *self {
                Source::Dir(h) => {
                    let _ = FindCloseChangeNotification(h);
                }
                Source::Reg(key, event) => {
                    // Cancel any pending notification on the key before closing its event handle.
                    let _ = RegCloseKey(key);
                    let _ = CloseHandle(event);
                }
            }
        }
    }
}

/// Why the sleep is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woken {
    Changed,
    /// Nothing has changed for that long.
    Time,
    /// Somebody wants it to end, or there is nothing left to wait for.
    Stop,
}
/// Sleep until one of them changes, but no longer than `ms`. What cannot be watched any more is taken out.
pub fn wait(sources: &mut Vec<Source>, stop: Option<HANDLE>, ms: u32) -> Woken {
    if sources.is_empty() {
        return Woken::Stop;
    }
    let handles: Vec<HANDLE> = sources.iter().map(Source::handle).chain(stop).collect();
    let r = unsafe { WaitForMultipleObjects(&handles, false, ms) };
    if r == WAIT_TIMEOUT {
        return Woken::Time;
    }
    let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    if i >= sources.len() {
        return Woken::Stop;
    }
    if !sources[i].arm() {
        sources.remove(i);
    }
    Woken::Changed
}
