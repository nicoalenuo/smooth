//! Volume, outputs and inputs, per-app volume, and the live levels behind the music animation.
#![allow(non_snake_case)] // for `IPolicyConfig`, whose names are not ours
use crate::util::{process_path, take};
use crate::Post;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0};
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Program path, or empty for system sounds.
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sound {
    pub volume: f32,
    pub muted: bool,
    /// Id of the output in use; empty when there is none.
    pub device: String,
    pub devices: Vec<Device>,
    /// The input in use.
    pub input: String,
    pub input_muted: bool,
    /// Only while someone is looking at them.
    pub inputs: Vec<Device>,
    pub sessions: Vec<Session>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Volume(f32),
    /// Change by hundredths.
    Step(i32),
    ToggleMute,
    /// Mute every input, as a program may listen to another one than the rest, or undo that.
    MuteInputs(bool),
    /// Use this output or input from now on.
    Device(String),
    Session(String, f32),
    SessionMute(String, bool),
    /// Change by hundredths how loud a program is: what to call it in the answer, and its files, or folders with a `\` at the end.
    SessionStep(String, Vec<String>, i32),
    /// Keep the per-app list and the inputs fresh; only while someone is looking at them.
    Watch(bool),
}

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Listener(Sender<Cmd>);
impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        crate::osd::changed();
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
}
impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Cmd::Refresh);
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Hears about the input in use. Programs keep changing how loud it is during a call; only the mute counts.
#[implement(IAudioEndpointVolumeCallback)]
struct Ear(Sender<Cmd>, Mutex<Option<bool>>);
impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, d: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let muted = unsafe { d.as_ref() }.map(|d| d.bMuted.as_bool());
        if self.1.lock().is_ok_and(|mut last| std::mem::replace(&mut *last, muted) != muted) {
            let _ = self.0.send(Cmd::Refresh);
        }
        Ok(())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn devices(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<Device>> {
    unsafe {
        let c = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut out = vec![];
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?;
            let p = d.OpenPropertyStore(STGM_READ)?;
            let key = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
            out.push(Device { id: take(d.GetId()?), name: p.GetValue(&key)?.to_string() });
        }
        Ok(out)
    }
}

/// Ask a Bluetooth headset or speaker to connect or to disconnect. `container` is what Windows calls the device, whatever
/// the part of it. `false`: nobody took the request. Whether it works out shows only later.
pub fn link(container: GUID, on: bool) -> bool {
    const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
    const CONTAINER: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };
    let ask = |e: &IMMDeviceEnumerator, d: &IMMDevice| -> Result<bool> {
        unsafe {
            if PropVariantToGUID(&d.OpenPropertyStore(STGM_READ)?.GetValue(&CONTAINER)?)? != container {
                return Ok(false);
            }
            // The driver behind the output knows the way to the device.
            let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
            let driver = take(t.GetConnector(0)?.GetDeviceIdConnectedTo()?);
            let k: IKsControl = e.GetDevice(&HSTRING::from(driver))?.Activate(CLSCTX_ALL, None)?;
            // Number 0 is to connect once, 1 to disconnect. Both are asked for with "get", as odd as it is.
            let p = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: !on as u32, Flags: 1 } } };
            let mut n = 0;
            k.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)?;
            Ok(true)
        }
    };
    let all = || -> Result<bool> {
        let e = enumerator()?;
        let mut taken = false;
        unsafe {
            // Music and calls are separate parts, and a device out of reach counts as unplugged.
            let c = e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL))?;
            for i in 0..c.GetCount()? {
                taken |= ask(&e, &c.Item(i)?).unwrap_or(false);
            }
        }
        Ok(taken)
    };
    all().unwrap_or(false)
}

/// `ours` are the inputs that were muted here. Others may have been muted long before, and stay so.
fn mute_inputs(e: &IMMDeviceEnumerator, on: bool, ours: &mut Vec<String>) {
    let volume = |id: &str| unsafe { e.GetDevice(&HSTRING::from(id))?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) };
    if on {
        for d in devices(e, eCapture).unwrap_or_default() {
            let done = volume(&d.id).and_then(|v| unsafe { Ok(!v.GetMute()?.as_bool() && v.SetMute(true, std::ptr::null()).is_ok()) });
            if done.unwrap_or(false) && !ours.contains(&d.id) {
                ours.push(d.id);
            }
        }
        return;
    }
    // The one in use has to work, whoever muted it.
    let used = unsafe { e.GetDefaultAudioEndpoint(eCapture, eMultimedia).and_then(|d| d.GetId()) }.ok().map(take);
    for id in ours.drain(..).chain(used) {
        let _ = volume(&id).and_then(|v| unsafe { v.SetMute(false, std::ptr::null()) });
    }
}

type Control = (IAudioSessionControl2, ISimpleAudioVolume, String);
fn controls(d: &IMMDevice) -> Result<Vec<Control>> {
    unsafe {
        let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
        let l = m.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..l.GetCount()? {
            // One that ends just now must not hide the others.
            let Ok(c) = l.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
            if c.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            // We only listen, see `capture`: there is nothing to make louder.
            if c.GetProcessId().is_ok_and(|p| p == std::process::id()) {
                continue;
            }
            let exe = if c.IsSystemSoundsSession().0 == 0 { String::new() } else { c.GetProcessId().ok().and_then(process_path).unwrap_or_default() };
            if exe.is_empty() && c.IsSystemSoundsSession().0 != 0 {
                continue;
            }
            let v = c.cast()?;
            out.push((c, v, exe));
        }
        Ok(out)
    }
}
/// Those of every output, as a program may use another one than the rest. The output in use comes first, and only its
/// system sounds count.
fn everywhere(e: &IMMDeviceEnumerator, used: &IMMDevice, id: &str) -> Vec<Control> {
    let mut out = controls(used).unwrap_or_default();
    for d in devices(e, eRender).unwrap_or_default().iter().filter(|d| d.id != id) {
        let more = unsafe { e.GetDevice(&HSTRING::from(&d.id)) }.and_then(|d| controls(&d));
        out.extend(more.unwrap_or_default().into_iter().filter(|c| !c.2.is_empty()));
    }
    out
}
fn sessions(all: Vec<Control>) -> Vec<Session> {
    let mut out: Vec<Session> = vec![];
    for (c, v, exe) in all {
        unsafe {
            let s = Session { exe, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().is_ok_and(|m| m.as_bool()), playing: c.GetState().is_ok_and(|s| s == AudioSessionStateActive) };
            match out.iter_mut().find(|o| o.exe == s.exe) {
                Some(o) => o.playing |= s.playing,
                None => out.push(s),
            }
        }
    }
    out.sort_by_key(|s| (s.exe.is_empty(), !s.playing, s.exe.to_lowercase()));
    out
}

fn belongs(exe: &str, places: &[String]) -> bool {
    let exe = exe.to_lowercase();
    places.iter().map(|p| p.to_lowercase()).any(|p| if p.ends_with('\\') { exe.starts_with(&p) } else { exe == p })
}
fn stepped(now: f32, steps: i32) -> f32 {
    (((now * 100.0).round() + steps as f32) / 100.0).clamp(0.0, 1.0)
}

/// Runs until the sender is dropped. `post_app` hears how loud a program is after `SessionStep`, unless it has no sound at all.
pub fn start(post: Post<Sound>, post_app: Post<(String, f32)>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("sound", move || unsafe {
        let Ok(e) = enumerator() else { return };
        let on_volume: IAudioEndpointVolumeCallback = Listener(own.clone()).into();
        let on_device: IMMNotificationClient = Listener(own.clone()).into();
        let _ = e.RegisterEndpointNotificationCallback(&on_device);
        let mut open: Option<(IMMDevice, IAudioEndpointVolume, String)> = None;
        let on_mute: IAudioEndpointVolumeCallback = Ear(own.clone(), Mutex::new(None)).into();
        let mut mic: Option<(IAudioEndpointVolume, String)> = None;
        let mut silenced = vec![];
        let mut last = Sound::default();
        let mut watch = false;
        let mut next = Cmd::Refresh;
        // Taken from the queue, but not yet its turn.
        let mut kept = None;
        loop {
            let current = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
            let id = current.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if open.as_ref().map_or("", |o| o.2.as_str()) != id {
                if let Some(o) = open.take() {
                    let _ = o.1.UnregisterControlChangeNotify(&on_volume);
                }
                if let Some(d) = current {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_volume);
                        open = Some((d, v, id.clone()));
                    }
                }
            }
            let current = e.GetDefaultAudioEndpoint(eCapture, eMultimedia).ok();
            let input = current.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if mic.as_ref().map_or("", |m| m.1.as_str()) != input {
                if let Some(m) = mic.take() {
                    let _ = m.0.UnregisterControlChangeNotify(&on_mute);
                }
                if let Some(v) = current.and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()) {
                    let _ = v.RegisterControlChangeNotify(&on_mute);
                    mic = Some((v, input.clone()));
                }
            }
            if let Some((d, v, used)) = &open {
                match &next {
                    Cmd::Volume(x) => {
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null());
                        let _ = v.SetMute(*x <= 0.001, std::ptr::null());
                    }
                    Cmd::Step(n) => {
                        let x = stepped(v.GetMasterVolumeLevelScalar().unwrap_or(0.0), *n);
                        let _ = v.SetMasterVolumeLevelScalar(x, std::ptr::null());
                        let _ = v.SetMute(x <= 0.001, std::ptr::null());
                    }
                    Cmd::ToggleMute => {
                        let m = v.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = v.SetMute(!m, std::ptr::null());
                    }
                    Cmd::Session(exe, x) => {
                        for (_, s, _) in everywhere(&e, d, used).iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                            let _ = s.SetMute(false, std::ptr::null());
                        }
                    }
                    Cmd::SessionStep(id, places, n) => {
                        let all = everywhere(&e, d, used);
                        let mine: Vec<_> = all.iter().filter(|c| belongs(&c.2, places)).collect();
                        if let Some(first) = mine.first() {
                            let x = stepped(first.1.GetMasterVolume().unwrap_or(1.0), *n);
                            for (_, s, _) in &mine {
                                let _ = s.SetMasterVolume(x, std::ptr::null());
                                if *n > 0 {
                                    let _ = s.SetMute(false, std::ptr::null());
                                }
                            }
                            post_app((id.clone(), x));
                        }
                    }
                    Cmd::SessionMute(exe, m) => {
                        for (_, s, _) in everywhere(&e, d, used).iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMute(*m, std::ptr::null());
                        }
                    }
                    _ => {}
                }
            }
            match &next {
                Cmd::Device(id) => {
                    if let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) {
                        let id = HSTRING::from(id);
                        for role in [eConsole, eMultimedia, eCommunications] {
                            let _ = p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok();
                        }
                    }
                }
                Cmd::MuteInputs(on) => {
                    mute_inputs(&e, *on, &mut silenced);
                }
                Cmd::Watch(w) => watch = *w,
                _ => {}
            }
            let mut now = Sound { device: id, devices: devices(&e, eRender).unwrap_or_default(), input, ..Default::default() };
            now.input_muted = mic.as_ref().is_some_and(|m| m.0.GetMute().is_ok_and(|m| m.as_bool()));
            if watch {
                now.inputs = devices(&e, eCapture).unwrap_or_default();
            }
            if let Some((d, v, used)) = &open {
                now.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                now.muted = v.GetMute().is_ok_and(|m| m.as_bool());
                if watch {
                    now.sessions = sessions(everywhere(&e, d, used));
                }
            }
            if now != last {
                last = now.clone();
                post(now);
            }
            next = match kept.take() {
                Some(c) => c,
                None => match if watch { rx.recv_timeout(Duration::from_secs(1)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => Cmd::Refresh,
                    Err(_) => break,
                },
            };
            // A dragged slider sends many values; only the latest matters.
            while let Ok(c) = rx.try_recv() {
                match (&next, &c) {
                    (_, Cmd::Refresh) => {}
                    (Cmd::Refresh, _) | (Cmd::Volume(_), Cmd::Volume(_)) => next = c,
                    (Cmd::Session(a, _), Cmd::Session(b, _)) if a == b => next = c,
                    (Cmd::Step(a), Cmd::Step(b)) => next = Cmd::Step(a + b),
                    (Cmd::SessionStep(a, places, n), Cmd::SessionStep(b, _, m)) if a == b => next = Cmd::SessionStep(a.clone(), places.clone(), n + m),
                    _ => {
                        kept = Some(c);
                        break;
                    }
                }
            }
        }
        let _ = e.UnregisterEndpointNotificationCallback(&on_device);
    });
    tx
}
pub const BANDS: usize = 5;
static LISTENING: AtomicU32 = AtomicU32::new(0);

/// Listen to what is being played and report how loud each band is, about 30 times a second.
/// Only the loudness leaves this function; the sound itself is thrown away.
pub fn listen(post: Post<[f32; BANDS]>) {
    let me = LISTENING.fetch_add(1, Relaxed) + 1;
    crate::util::thread("levels", move || {
        while LISTENING.load(Relaxed) == me {
            // The output may change or vanish; start over with whatever is there.
            let _ = capture(me, &post);
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
pub fn stop_listening() {
    LISTENING.fetch_add(1, Relaxed);
}

const N: usize = 1024;
fn capture(me: u32, post: &Post<[f32; BANDS]>) -> Result<()> {
    unsafe {
        let d = enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (channels, rate, bits) = ((*f).nChannels as usize, (*f).nSamplesPerSec as f32, (*f).wBitsPerSample);
        // Windows takes whoever listens for a program with sound, and would have a slider for it.
        let how = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_SESSIONFLAGS_DISPLAY_HIDE | AUDCLNT_SESSIONFLAGS_EXPIREWHENUNOWNED;
        let r = c.Initialize(AUDCLNT_SHAREMODE_SHARED, how, 2_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        r?;
        // The shared mix is always 32-bit float.
        if bits != 32 || channels == 0 {
            return Ok(());
        }
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let mut ring = vec![0f32; N];
        let mut at = 0;
        let mut out = [0f32; BANDS];
        let mut quiet = 0;
        while LISTENING.load(Relaxed) == me {
            std::thread::sleep(Duration::from_millis(33));
            let mut any = false;
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null();
                for i in 0..n as usize {
                    let s = if silent { 0.0 } else { (0..channels).map(|k| *(p as *const f32).add(i * channels + k)).sum::<f32>() / channels as f32 };
                    ring[at] = s;
                    at = (at + 1) % N;
                }
                any |= n > 0 && !silent;
                cap.ReleaseBuffer(n)?;
            }
            let now = if any { bands(&ring, at, rate) } else { [0.0; BANDS] };
            for (o, n) in out.iter_mut().zip(now) {
                // Up at once, down gently.
                *o = if n > *o { *o + (n - *o) * 0.65 } else { *o * 0.80 + n * 0.20 };
            }
            quiet = if out.iter().all(|v| *v < 0.01) { quiet + 1 } else { 0 };
            if quiet < 4 {
                post(out);
            }
        }
        c.Stop()
    }
}

/// Loudness of five bands, 0–1, from the last `N` samples.
fn bands(ring: &[f32], at: usize, rate: f32) -> [f32; BANDS] {
    let mut re: Vec<f32> = (0..N).map(|i| ring[(at + i) % N] * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())).collect();
    let mut im = vec![0f32; N];
    fft(&mut re, &mut im);
    const EDGES: [f32; BANDS + 1] = [50.0, 160.0, 400.0, 1000.0, 3000.0, 10000.0];
    std::array::from_fn(|b| {
        let i = |hz: f32| ((hz * N as f32 / rate) as usize).clamp(1, N / 2 - 1);
        let (lo, hi) = (i(EDGES[b]), i(EDGES[b + 1]).max(i(EDGES[b]) + 1));
        let peak = (lo..hi).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) / (N as f32 / 4.0);
        // Music gets quieter towards the treble; lift it so that all bars dance.
        let db = 20.0 * (peak * (1.0 + b as f32 * 0.9)).max(1e-6).log10();
        ((db + 52.0) / 46.0).clamp(0.0, 1.0)
    })
}
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in s..s + len / 2 {
                let m = k + len / 2;
                let (tr, ti) = (re[m] * cr - im[m] * ci, re[m] * ci + im[m] * cr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                re[k] += tr;
                im[k] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_are_known_by_file_or_folder() {
        let of = |exe: &str, place: &str| belongs(exe, &[r"C:\Other.exe".into(), place.into()]);
        assert!(of(r"C:\Music\Music.exe", r"c:\music\music.exe") && of(r"D:\Games\Far\bin\far.exe", r"D:\games\Far\"));
        assert!(!of(r"D:\Games\Far 2\far.exe", r"D:\Games\Far\") && !of("", r"C:\Music\"));
    }
    #[test]
    fn steps_stay_on_the_scale() {
        assert_eq!([stepped(0.5, 2), stepped(0.99, 4), stepped(0.01, -4)], [0.52, 1.0, 0.0]);
    }
    #[test]
    fn a_tone_lights_up_its_band() {
        for (hz, band) in [(90.0, 0), (250.0, 1), (700.0, 2), (2000.0, 3), (6000.0, 4)] {
            let ring: Vec<f32> = (0..N).map(|i| (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 0.5).collect();
            let b = bands(&ring, 0, 48000.0);
            let top = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
            assert_eq!(top, band, "{hz} Hz: {b:?}");
        }
        assert_eq!(bands(&vec![0.0; N], 0, 48000.0), [0.0; BANDS]);
    }
}
