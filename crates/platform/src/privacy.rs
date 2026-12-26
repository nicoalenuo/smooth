//! Which programs are using the microphone or the camera right now.
use crate::util::process_path;
use crate::Post;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback, IMFSensorActivitiesReportCallback_Impl, IMFSensorActivityMonitor, IMFSensorActivityReport, MFSTARTUP_LITE, MF_VERSION,
};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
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
    out.retain(|p| !of_windows(&p.0));
    out
}
/// Windows' own parts are not worth an alert.
fn of_windows(path: &str) -> bool {
    path.to_lowercase().contains("\\windows\\system32\\")
}

/// Wakes the thread that looks after all this.
#[derive(Clone)]
struct Bell {
    event: isize,
    /// There are other devices or sessions than before.
    stale: Arc<AtomicBool>,
}
impl Bell {
    fn ring(&self, stale: bool) -> Result<()> {
        if stale {
            self.stale.store(true, Relaxed);
        }
        unsafe { SetEvent(HANDLE(self.event as _)) }
    }
}
#[implement(IAudioSessionNotification, IAudioSessionEvents, IMMNotificationClient)]
struct Listener(Bell);
impl IAudioSessionNotification_Impl for Listener_Impl {
    fn OnSessionCreated(&self, _: Ref<'_, IAudioSessionControl>) -> Result<()> {
        self.0.ring(true)
    }
}
impl IAudioSessionEvents_Impl for Listener_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.0.ring(false)
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0.ring(true)
    }
}
impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0.ring(true)
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.0.ring(true)
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.0.ring(true)
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Who records, straight from the sound system. Newer versions of Windows no longer write it down in the registry.
struct Recorders {
    flow: EDataFlow,
    bell: Bell,
    devices: IMMDeviceEnumerator,
    on_device: IMMNotificationClient,
    on_session: IAudioSessionNotification,
    on_state: IAudioSessionEvents,
    managers: Vec<IAudioSessionManager2>,
    sessions: Vec<IAudioSessionControl2>,
}
impl Recorders {
    fn new(flow: EDataFlow, event: HANDLE) -> Result<Self> {
        let bell = Bell { event: event.0 as isize, stale: Arc::new(AtomicBool::new(true)) };
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let on_device: IMMNotificationClient = Listener(bell.clone()).into();
            devices.RegisterEndpointNotificationCallback(&on_device)?;
            let (on_session, on_state) = (Listener(bell.clone()).into(), Listener(bell.clone()).into());
            Ok(Recorders { flow, bell, devices, on_device, on_session, on_state, managers: vec![], sessions: vec![] })
        }
    }
    fn leave(&mut self) {
        unsafe {
            for s in self.sessions.drain(..) {
                let _ = s.UnregisterAudioSessionNotification(&self.on_state);
            }
            for m in self.managers.drain(..) {
                let _ = m.UnregisterSessionNotification(&self.on_session);
            }
        }
    }
    fn join(&mut self) -> Result<()> {
        self.leave();
        unsafe {
            let all = self.devices.EnumAudioEndpoints(self.flow, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                // One that is just being unplugged must not hide the others.
                let Ok(m) = all.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let _ = m.RegisterSessionNotification(&self.on_session);
                // Nothing is told about new sessions until the old ones were asked for.
                if let Ok(l) = m.GetSessionEnumerator() {
                    for k in 0..l.GetCount().unwrap_or(0) {
                        let Ok(s) = l.GetSession(k).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                        let _ = s.RegisterAudioSessionNotification(&self.on_state);
                        self.sessions.push(s);
                    }
                }
                self.managers.push(m);
            }
        }
        Ok(())
    }
    /// Paths of programs, or ids of apps from the store.
    fn now(&mut self) -> Vec<String> {
        if self.bell.stale.swap(false, Relaxed) {
            let _ = self.join();
        }
        let active = self.sessions.iter().filter(|s| unsafe { s.GetState() }.is_ok_and(|s| s == AudioSessionStateActive));
        let who = active.filter_map(|s| who(unsafe { s.GetProcessId() }.ok()?));
        who.filter(|w| !of_windows(w)).collect()
    }
}
impl Drop for Recorders {
    fn drop(&mut self) {
        self.leave();
        let _ = unsafe { self.devices.UnregisterEndpointNotificationCallback(&self.on_device) };
    }
}
/// The path of a program, or the id of an app from the store. `None`: it is gone.
fn who(pid: u32) -> Option<String> {
    let path = Some(pid).filter(|p| *p != 0).and_then(process_path)?;
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return Some(path) };
    let f = family(h);
    let _ = unsafe { CloseHandle(h) };
    Some(if f.is_empty() { path } else { f })
}

/// Who films, straight from the part of Windows that hands out the pictures: the processes, by camera.
#[derive(Clone, Default)]
struct Cameras(Arc<Mutex<HashMap<String, Vec<u32>>>>);
#[implement(IMFSensorActivitiesReportCallback)]
struct Watcher(Bell, Cameras);
impl IMFSensorActivitiesReportCallback_Impl for Watcher_Impl {
    fn OnActivitiesReport(&self, all: Ref<'_, IMFSensorActivitiesReport>) -> Result<()> {
        let all = all.ok()?;
        for i in 0..unsafe { all.GetCount()? } {
            // Nothing says that every report has all cameras in it, so each stands for itself.
            if let Ok((camera, pids)) = unsafe { all.GetActivityReport(i) }.and_then(|r| filming(&r)) {
                if let Ok(mut m) = self.1 .0.lock() {
                    m.insert(camera, pids);
                }
            }
        }
        self.0.ring(false)
    }
}
fn filming(r: &IMFSensorActivityReport) -> Result<(String, Vec<u32>)> {
    unsafe {
        let (mut name, mut n) = ([0u16; 512], 0);
        r.GetSymbolicLink(&mut name, &mut n)?;
        let mut pids = vec![];
        for i in 0..r.GetProcessCount()? {
            let p = r.GetProcessActivity(i)?;
            if p.GetStreamingState()?.as_bool() {
                pids.push(p.GetProcessId()?);
            }
        }
        Ok((crate::util::text(&name), pids))
    }
}
impl Cameras {
    /// It tells as long as the monitor is kept.
    fn watch(&self, bell: Bell) -> Result<IMFSensorActivityMonitor> {
        type Any = unsafe extern "system" fn() -> isize;
        type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
        type Create = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        // Editions of Windows without media have no such files, and there we must start too.
        let find = |file: PCWSTR, name: PCSTR| unsafe { GetProcAddress(LoadLibraryExW(file, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?, name).ok_or_else(Error::from_thread) };
        unsafe {
            // Without this the monitor says it has been shut down. The documentation does not mention it.
            let startup = std::mem::transmute::<Any, Startup>(find(w!("mfplat.dll"), s!("MFStartup"))?);
            startup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let create = std::mem::transmute::<Any, Create>(find(w!("mfsensorgroup.dll"), s!("MFCreateSensorActivityMonitor"))?);
            let me: IMFSensorActivitiesReportCallback = Watcher(bell, self.clone()).into();
            let mut out = std::ptr::null_mut();
            create(me.as_raw(), &mut out).ok()?;
            let m = IMFSensorActivityMonitor::from_raw(out);
            m.Start()?;
            Ok(m)
        }
    }
    fn now(&self) -> Vec<String> {
        let all: Vec<u32> = self.0.lock().map(|m| m.values().flatten().copied().collect()).unwrap_or_default();
        all.into_iter().filter_map(who).filter(|w| !of_windows(w)).collect()
    }
}
/// Those that are not in the list yet. The order is always the same, whatever came first.
fn add(list: &mut Vec<String>, more: Vec<String>) {
    for who in more {
        if !list.iter().any(|m| m.eq_ignore_ascii_case(&who)) {
            list.push(who);
        }
    }
    list.sort();
}

/// What the store calls the app of a process; empty for all others.
fn family(h: HANDLE) -> String {
    let (mut name, mut n) = ([0u16; 128], 128u32);
    if unsafe { GetPackageFamilyName(h, &mut n, Some(PWSTR(name.as_mut_ptr()))) } == ERROR_SUCCESS {
        String::from_utf16_lossy(&name[..(n as usize).saturating_sub(1)])
    } else {
        String::new()
    }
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
                p.path = process_path(e.th32ProcessID).unwrap_or_default();
                let (mut born, mut a, mut b, mut c) = Default::default();
                if GetProcessTimes(h, &mut born, &mut a, &mut b, &mut c).is_ok() {
                    p.born = (born.dwHighDateTime as u64) << 32 | born.dwLowDateTime as u64;
                }
                p.family = family(h);
                let _ = CloseHandle(h);
            }
            out.push(p);
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}
/// What the registry says.
fn noted() -> InUse {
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
        let mut recorders = Recorders::new(eCapture, e).ok();
        let cameras = Cameras::default();
        let _monitor = cameras.watch(Bell { event: e.0 as isize, stale: Default::default() });
        loop {
            if RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_err() {
                return;
            }
            loop {
                let mut now = noted();
                add(&mut now.camera, cameras.now());
                // Nobody tells when a program from the registry crashes, or one that films. The sound system does.
                let wait = if now == InUse::default() { INFINITE } else { 10_000 };
                add(&mut now.microphone, recorders.as_mut().map(|r| r.now()).unwrap_or_default());
                if now != last {
                    last = now.clone();
                    post(now);
                }
                match WaitForSingleObject(e, wait) {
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
    fn nobody_is_listed_twice() {
        let mut v = vec!["b".to_string()];
        add(&mut v, vec!["B".into(), "a".into()]);
        assert_eq!(v, ["a", "b"]);
    }
    #[test]
    fn only_running_programs_film() {
        let c = Cameras::default();
        c.0.lock().unwrap().insert("one".into(), vec![0, std::process::id()]);
        assert_eq!(c.now(), [std::env::current_exe().unwrap().to_string_lossy()]);
        c.0.lock().unwrap().insert("one".into(), vec![]);
        assert!(c.now().is_empty());
    }
    /// Does not turn a camera on, it only asks who has.
    #[test]
    #[ignore = "needs the media parts of Windows"]
    fn windows_tells_who_films() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let e = CreateEventW(None, false, false, None).unwrap();
            let c = Cameras::default();
            let m = c.watch(Bell { event: e.0 as isize, stale: Default::default() }).unwrap();
            let told = WaitForSingleObject(e, 2000);
            let filming = c.now();
            println!("told: {told:?}, cameras: {:?}, filming: {filming:?}", c.0.lock().unwrap());
            m.Stop().unwrap();
        }
    }
    /// With sound that is played, not recorded: it works the same and leaves the microphone alone.
    #[test]
    #[ignore = "needs a sound card"]
    fn the_sound_system_tells_who_begins_and_ends() {
        use windows::Win32::System::Com::*;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let e = CreateEventW(None, false, false, None).unwrap();
            println!("recording now: {:?}", Recorders::new(eCapture, e).unwrap().now());
            let mut r = Recorders::new(eRender, e).unwrap();
            let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
            assert!(!r.now().contains(&me));
            let mut until = |on: bool| {
                let t = std::time::Instant::now();
                while r.now().contains(&me) != on {
                    assert!(t.elapsed().as_secs() < 5, "nobody told");
                    WaitForSingleObject(e, 5000);
                }
                println!("{on} after {} ms", t.elapsed().as_millis());
            };
            let c: IAudioClient = r_device().Activate(CLSCTX_ALL, None).unwrap();
            let f = c.GetMixFormat().unwrap();
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, f, None).unwrap();
            CoTaskMemFree(Some(f as _));
            c.Start().unwrap();
            until(true);
            c.Stop().unwrap();
            until(false);
        }
    }
    unsafe fn r_device() -> IMMDevice {
        let d: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        d.GetDefaultAudioEndpoint(eRender, eMultimedia).unwrap()
    }
    #[test]
    fn this_program_is_found() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let all = processes();
        assert!(all.iter().any(|p| p.uses(&me, u64::MAX) && p.born > 0));
        assert!(!all.iter().any(|p| p.uses(&me, 1)));
    }
}
