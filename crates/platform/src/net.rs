//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    Headphones,
    Speaker,
    Gamepad,
    Mouse,
    Keyboard,
    Phone,
    #[default]
    Other,
}
impl Kind {
    /// From what Windows calls it, such as `Input.Gaming.Gamepad`.
    fn of(category: &str) -> Kind {
        let all = [
            ("Headphone", Kind::Headphones),
            ("Headset", Kind::Headphones),
            ("Gam", Kind::Gamepad),
            ("Mouse", Kind::Mouse),
            ("Keyboard", Kind::Keyboard),
            ("Phone", Kind::Phone),
            ("Audio", Kind::Speaker),
        ];
        all.into_iter().find(|k| category.contains(k.0)).map_or(Kind::Other, |k| k.1)
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    /// Shared by all that Windows knows as parts of the device.
    pub id: GUID,
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
}
impl Bluetooth {
    /// Headphones can be called from here. A mouse, a keyboard or a gamepad comes by itself.
    pub fn sounds(&self) -> bool {
        matches!(self.kind, Kind::Headphones | Kind::Speaker)
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Windows has given up on the Bluetooth adapter. What is paired with it still is.
    pub broken: bool,
    pub networks: Vec<Wifi>,
    /// Windows wants the location permission before it lists networks. Until then `networks` are the saved ones,
    /// near or not.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// The devices have been looked at, or Bluetooth is off and there are none. Who turns up after that has just come.
    pub listed: bool,
    /// The device that is being connected or disconnected.
    pub linking: Option<GUID>,
    /// The one that did not answer last time.
    pub unreached: Option<GUID>,
}
impl Net {
    /// Whether all radios are off. `None`: there are none.
    pub fn airplane(&self) -> Option<bool> {
        (self.wifi.is_some() || self.bluetooth.is_some()).then(|| self.wifi != Some(true) && self.bluetooth != Some(true))
    }
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    /// Only the devices that are paired.
    Devices,
    WifiPower(bool),
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked; so many looks are left. The flag: with a new password.
    Check(String, u8, bool),
    Disconnect,
    /// Remove what Windows has saved about a network, by the name of its profile.
    Forget(String),
    /// Connect or disconnect a Bluetooth device that plays sound.
    Link(GUID, bool),
    /// See whether that has worked; so many looks are left.
    Linked(GUID, bool, u8),
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let found = (*l).dwNumberOfItems > 0;
            if found {
                w.interface = (*l).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(l as _);
            found.then_some(w)
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.secure |= w.secure;
                        if o.profile.is_empty() {
                            o.profile = w.profile;
                        }
                        o.connected |= w.connected;
                    }
                    None => out.push(w),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
            Ok(out)
        }
    }
    /// The networks this computer has joined before. Windows tells those without the location permission.
    fn saved(&self, current: &str) -> Vec<Wifi> {
        unsafe {
            let mut l = std::ptr::null_mut();
            if WlanGetProfileList(self.handle, &self.interface, None, &mut l) != 0 || l.is_null() {
                return vec![];
            }
            let all = std::slice::from_raw_parts((*l).ProfileInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let mut out: Vec<Wifi> = all
                .iter()
                .map(|p| {
                    let name = crate::util::text(&p.strProfileName);
                    Wifi { ssid: name.clone(), known: true, connected: name == current, profile: name, ..Default::default() }
                })
                .collect();
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| !w.connected);
            out
        }
    }
    /// `true` when a new password is being tried.
    fn connect(&self, ssid: &str, password: Option<&str>) -> bool {
        let list = self.list().unwrap_or_else(|_| self.saved(""));
        // Gone since the list was shown.
        let Some(w) = list.iter().find(|w| w.ssid == ssid) else { return false };
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why);
        };
        let name = match password {
            Some(p) => {
                save(profile(ssid, p), true);
                ssid
            }
            None if w.known => &w.profile,
            None if !w.secure => {
                save(profile(ssid, ""), false);
                ssid
            }
            None => return false,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) };
        password.is_some()
    }
    fn forget(&self, profile: &str) {
        unsafe {
            WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None);
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}
fn profile(ssid: &str, password: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password))
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
}

/// How full the battery of a Bluetooth device is.
const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
/// What of a Bluetooth device tells its battery, if anything does.
const DRIVERS: &HSTRING = h!("System.Devices.DeviceInstanceId:~<\"BTH\"");

/// Let Windows say when a paired device comes, goes, or tells how full its battery is. This does not search for devices.
/// `due`: somebody has already been told to look. The watchers work as long as they are kept.
fn watch(tx: &Sender<Cmd>, due: &Arc<AtomicBool>) -> Vec<DeviceWatcher> {
    let start = |w: Result<DeviceWatcher>| -> Result<DeviceWatcher> {
        let w = w?;
        // At first it goes through all there are, one by one.
        let settled = Arc::new(AtomicBool::new(false));
        let look = {
            let (tx, due, settled) = (tx.clone(), due.clone(), settled.clone());
            move || {
                if settled.load(Relaxed) && !due.swap(true, Relaxed) {
                    let _ = tx.send(Cmd::Devices);
                }
                Ok(())
            }
        };
        let (a, b, c) = (look.clone(), look.clone(), look.clone());
        w.Added(&windows::Foundation::TypedEventHandler::new(move |_, _| a()))?;
        w.Updated(&windows::Foundation::TypedEventHandler::new(move |_, _| b()))?;
        w.Removed(&windows::Foundation::TypedEventHandler::new(move |_, _| c()))?;
        w.EnumerationCompleted(&windows::Foundation::TypedEventHandler::new(move |_, _| {
            settled.store(true, Relaxed);
            look()
        }))?;
        w.Start()?;
        Ok(w)
    };
    let props = |p: &HSTRING| -> windows_collections::IIterable<HSTRING> { vec![p.clone()].into() };
    let paired = |s: Result<HSTRING>| DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&s?, &props(CONNECTED));
    [
        start(paired(BluetoothDevice::GetDeviceSelectorFromPairingState(true))),
        start(paired(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true))),
        start(DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(DRIVERS, &props(BATTERY), DeviceInformationKind::Device)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Has Windows stopped a Bluetooth adapter because of a problem? One that somebody has switched off has none.
fn broken() -> bool {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    unsafe {
        let Ok(all) = SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_BLUETOOTH), None, None, DIGCF_PRESENT) else { return false };
        let nth = |n: u32| {
            let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            SetupDiEnumDeviceInfo(all, n, &mut d).is_ok().then_some(d)
        };
        let found = (0..).map_while(nth).any(|d| {
            let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
            let asked = CM_Get_DevNode_Status(&mut status, &mut problem, d.DevInst, 0) == CR_SUCCESS;
            asked && status.contains(DN_HAS_PROBLEM) && problem != CM_PROB_DISABLED
        });
        let _ = SetupDiDestroyDeviceInfoList(all);
        found
    }
}

fn paired() -> Vec<Bluetooth> {
    const CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
    const CATEGORY: &HSTRING = h!("System.Devices.Aep.Category");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), CATEGORY.clone(), CONTAINER.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                let mut names = Array::<HSTRING>::new();
                if let Some(v) = d.Properties().ok()?.Lookup(CATEGORY).ok().and_then(|v| v.cast::<windows::Foundation::IPropertyValue>().ok()) {
                    let _ = v.GetStringArray(&mut names);
                }
                let kind = names.iter().map(|n| Kind::of(&n.to_string())).find(|k| *k != Kind::Other).unwrap_or_default();
                let id = d.Properties().ok()?.Lookup(CONTAINER).ok().and_then(|v| v.cast::<windows::Foundation::IReference<GUID>>().ok()?.Value().ok()).unwrap_or_default();
                Some(Bluetooth { id, name: d.Name().ok()?.to_string(), kind, connected: on, battery: None, charging: false })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => o.connected |= d.connected,
            None => out.push(d),
        }
    }
    // Battery levels hang on a driver-level device with a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(DRIVERS, &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let v = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some((d.Name().ok()?.to_string(), v))
                })
                .collect())
        };
        for (name, v) in levels().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && name.starts_with(&d.name)) {
                d.battery = Some(v.min(100));
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Refresh);
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let due = Arc::new(AtomicBool::new(false));
        let _watchers = watch(&own, &due);
        let mut net = Net::default();
        let mut last = None;
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            let devices = scan || matches!(cmd, Cmd::Devices);
            if devices {
                // What changes from here on needs another look.
                due.store(false, Relaxed);
            }
            match cmd {
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    let new = Wlan::open().is_some_and(|w| w.connect(&ssid, pw.as_deref()));
                    // A saved network may be far away, and nothing else would tell.
                    if new || net.blocked {
                        later(&own, 1500, Cmd::Check(ssid, 10, new));
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Check(ssid, left, new) => {
                    if let Some(w) = Wlan::open() {
                        status(&mut net);
                        let on = match w.list() {
                            Ok(l) => l.iter().any(|w| w.ssid == ssid && w.connected),
                            Err(_) => net.wireless && net.name == ssid,
                        };
                        if on {
                            later(&own, 0, Cmd::Scan);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1, new));
                        } else {
                            if new {
                                // A wrong password must not stay, or nobody would be asked for the right one.
                                w.forget(&ssid);
                            }
                            net.failed = Some(ssid);
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                Cmd::Forget(profile) => {
                    if let Some(w) = Wlan::open() {
                        w.forget(&profile);
                    }
                    later(&own, 0, Cmd::Scan);
                }
                Cmd::Link(id, on) => {
                    if net.linking != Some(id) {
                        (net.linking, net.unreached) = (Some(id), None);
                        let tx = own.clone();
                        crate::util::thread("bluetooth", move || {
                            let asked = crate::audio::link(id, on);
                            let _ = tx.send(Cmd::Linked(id, on, if asked { 12 } else { 0 }));
                        });
                    }
                }
                Cmd::Linked(id, on, left) if net.linking == Some(id) => {
                    net.devices = paired();
                    if net.devices.iter().any(|d| d.id == id && d.connected == on) {
                        net.linking = None;
                    } else if left > 0 {
                        later(&own, 1000, Cmd::Linked(id, on, left - 1));
                    } else {
                        net.linking = None;
                        net.unreached = on.then_some(id);
                    }
                }
                _ => {}
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            let was = net.bluetooth;
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            let back = was != Some(true) && net.bluetooth == Some(true);
            if scan {
                if let Some(w) = Wlan::open() {
                    unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => {
                            net.blocked = e == ERROR_ACCESS_DENIED.0;
                            if net.blocked {
                                net.networks = w.saved(if net.wireless { &net.name } else { "" });
                            }
                        }
                    }
                }
            }
            if back || devices && net.bluetooth == Some(true) {
                (net.devices, net.listed) = (paired(), true);
            } else if devices || net.bluetooth == Some(false) {
                (net.devices, net.listed) = (vec![], true);
            }
            net.broken = net.devices.is_empty() && broken();
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn airplane_mode_is_all_radios_off() {
        let net = |wifi, bluetooth| super::Net { wifi, bluetooth, ..Default::default() }.airplane();
        assert_eq!((net(None, None), net(Some(false), None), net(Some(false), Some(true)), net(Some(false), Some(false))), (None, Some(true), Some(false), Some(true)));
    }
    #[test]
    fn devices_are_told_apart() {
        use super::Kind;
        let all = ["Communication.Headset.Bluetooth", "Audio.Headphone", "Input.Gaming.Gamepad", "Input.Mouse", "Communication.Phone", "Audio.Speaker", "Computer"];
        let kinds = [Kind::Headphones, Kind::Headphones, Kind::Gamepad, Kind::Mouse, Kind::Phone, Kind::Speaker, Kind::Other];
        assert_eq!(all.map(Kind::of), kinds);
    }
    #[test]
    fn names_cannot_break_the_profile() {
        let p = super::profile("a<b>&\"c", "p&<w");
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "");
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }
}
