//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, reg_bytes, reg_keys, reg_set_u32, reg_text, reg_u32, reg_volatile, text};
use crate::Post;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    /// Window handles, list positions and tooltips can all change during a session.
    pub pin_key: String,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    callback: u32,
    version: u32,
}

impl Icon {
    pub fn available(&self) -> bool {
        !self.hidden && !self.of_windows() && self.image.is_some()
    }

    /// Volume, network, battery and notifications, which Windows itself puts there, and its sign for a microphone in use:
    /// the bar has its own for each of them.
    pub fn of_windows(&self) -> bool {
        matches!(self.guid as u32, 0x7820_AE73..=0x7820_AE76 | 0x7820_AE82)
    }

    /// The shield of Windows Security, which comes without a name.
    pub fn of_security(&self) -> bool {
        self.guid as u32 == 0xBA82_E2DC
    }
}

fn pin_key(r: &Request, by_guid: bool) -> String {
    if by_guid {
        return format!("guid:{:032x}", r.guid);
    }
    let h = hwnd(r.hwnd);
    if let Some(path) = crate::util::process_path(crate::wins::pid(h)) {
        return format!("app:{}:{}", crate::util::file_stem(&path).to_lowercase(), r.uid);
    }
    // A higher-integrity process may not allow a query for its executable.
    let mut name = [0u16; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    format!("class:{}:{}", String::from_utf16_lossy(&name[..len as usize]), r.uid)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// A program says something about one of its windows.
    Task(crate::band::Sign),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
    },
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Debug, Default, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

/// The icon clicked last, by its window and number, and its place on the screen.
static CLICKED: Mutex<Option<(isize, u32, RECT)>> = Mutex::new(None);

/// A program asks where its icon is (`Shell_NotifyIconGetRect`), often to put a menu there. It asks twice, for the corner
/// and for the size. Explorer would name a place on its hidden taskbar, but for others than the icon clicked last, and for
/// those that are gone or hidden, it has to do.
fn whereabouts(b: &[u8], icons: &[Icon], (window, number, place): (isize, u32, RECT)) -> Option<isize> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if u(0)? != 0x3475_3423 {
        return None;
    }
    let guid = u128::from_le_bytes(b.get(24..40)?.try_into().unwrap());
    let it = |i: &&Icon| if guid != 0 { i.guid == guid } else { (i.hwnd, Some(i.uid)) == (u(16).unwrap_or(0) as i32 as isize, u(20)) };
    icons.iter().find(it).filter(|i| !i.hidden && (i.hwnd, i.uid) == (window, number))?;
    let (x, y) = match u(4)? {
        1 => (place.left, place.top),
        2 => (place.right - place.left, place.bottom - place.top),
        _ => return None,
    };
    Some(((y as i16 as i32) << 16 | x as u16 as i32) as isize)
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>) -> Option<bool> {
    let by_guid = r.flags & NIF_GUID.0 != 0 && r.guid != 0;
    let at = list.iter().position(|i| if by_guid { i.guid == r.guid } else { i.hwnd == r.hwnd && i.uid == r.uid });
    match r.what {
        DELETE => at.map(|i| {
            list.remove(i);
            true
        }),
        // It decides what a click has to say, so whoever passes the clicks on needs to hear of it.
        SETVERSION => at.map(|i| std::mem::replace(&mut list[i].version, r.version) != r.version),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid: if by_guid { r.guid } else { 0 }, pin_key: pin_key(r, by_guid), ..Default::default() });
                list.len() - 1
            });
            let before = list[i].clone();
            let o = &mut list[i];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                o.callback = r.callback;
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.flags & NIF_ICON.0 != 0 {
                if let Some(p) = image(r.hicon) {
                    if o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                }
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

/// Does Explorer show this icon? It has no place for one that is hidden.
fn shown(h: HWND, uid: u32, guid: GUID) -> bool {
    let i = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: h, uID: uid, guidItem: guid };
    unsafe { Shell_NotifyIconGetRect(&i) }.is_ok_and(|r| r.right > r.left)
}
/// The GUID an icon is known by, as Windows writes it down and as it travels in a request.
fn named(s: &str) -> Option<(GUID, u128)> {
    let digits: String = s.chars().filter(|c| !matches!(c, '{' | '}' | '-')).collect();
    let g = GUID::from_u128(u128::from_str_radix(&digits, 16).ok()?);
    let sent = g.data1 as u128 | (g.data2 as u128) << 32 | (g.data3 as u128) << 48 | (u64::from_le_bytes(g.data4) as u128) << 64;
    Some((g, sent))
}
/// What an icon expects to be told, and in which version. Not every program says it twice, so it is written down for whoever
/// comes after us. Windows keeps this key in memory only, until the user signs out.
const HABITS: &str = r"Software\Smooth tray";
fn remember(path: &str, uid: u32, (callback, version): (u32, u32)) {
    if !path.is_empty() && reg_volatile(HKEY_CURRENT_USER, HABITS).is_ok() {
        let _ = reg_set_u32(HKEY_CURRENT_USER, HABITS, &format!("{path}:{uid}"), version << 16 | callback & 0xFFFF);
    }
}
fn habits(path: &str, uid: u32) -> Option<(u32, u32)> {
    reg_u32(HKEY_CURRENT_USER, HABITS, &format!("{path}:{uid}")).map(|v| (v & 0xFFFF, v >> 16))
}
/// The one message a program with more rights than ours takes from us. Windows lets nothing through to it but what its icon
/// expects, so what is not refused is that. The rest never gets there, and that one says the pointer has moved.
fn accepted(h: HWND, uid: u32) -> Option<u32> {
    if !crate::wins::elevated(crate::wins::pid(h)) {
        return None;
    }
    let mut fits = (WM_USER..0xC000).filter(|m| unsafe { SendNotifyMessageW(h, *m, WPARAM(uid as usize), LPARAM(WM_MOUSEMOVE as isize)) }.is_ok());
    let first = fits.next()?;
    // Two are not an answer, and a window that takes everything is not to be flooded.
    fits.next().is_none().then_some(first)
}
/// The names of all running programs. Also of those that do not tell where they are.
fn names() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut p).is_ok();
        while more {
            out.insert(p.th32ProcessID, text(&p.szExeFile).to_lowercase());
            more = Process32NextW(s, &mut p).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}
/// Is the program at `path`, or of that name if there is no more to go by, the one that `end` is the end of?
fn same(path: &str, end: &str) -> bool {
    !path.is_empty() && if path.contains('\\') { path.ends_with(end) } else { end.rsplit('\\').next() == Some(path) }
}
/// The end of a path in small letters. Windows writes some folders as a number in braces.
fn tail(path: &str) -> String {
    let path = path.to_lowercase();
    match path.split_once('}') {
        Some((a, b)) if a.starts_with('{') => b.into(),
        _ => path,
    }
}
/// Icons that Explorer shows and nobody sent here: not every program answers when it is asked again. Windows
/// remembers what they look like. One named by a GUID has a program that does answer, but Explorer may have got that alone while
/// it was in front, the shield of Windows Security for one. So that is asked once more.
fn forgotten(known: &[Icon]) -> Vec<(Request, u32, Pixels)> {
    const LIST: &str = r"Control Panel\NotifyIconSettings";
    let (mut paths, names) = (HashMap::new(), names());
    let mut path = |h: HWND| {
        let find = |pid: &u32| crate::util::process_path(*pid).map(|p| p.to_lowercase()).or_else(|| names.get(pid).cloned()).unwrap_or_default();
        paths.entry(crate::wins::pid(h)).or_insert_with_key(find).clone()
    };
    let have: Vec<(String, u32)> = known.iter().map(|i| (path(hwnd(i.hwnd)), i.uid)).collect();
    let mut windows = vec![];
    for parent in [None, Some(HWND_MESSAGE)] {
        let mut last = None;
        // The order may change meanwhile; do not go in circles.
        for _ in 0..5000 {
            let Ok(h) = (unsafe { FindWindowExW(parent, last, None, None) }) else { break };
            windows.push((h, path(h)));
            last = Some(h);
        }
    }
    let mut out = vec![];
    for k in reg_keys(HKEY_CURRENT_USER, LIST).into_iter().map(|k| format!("{LIST}\\{k}")) {
        let Some(exe) = reg_text(HKEY_CURRENT_USER, &k, "ExecutablePath") else { continue };
        let exe = tail(&exe);
        if let Some((guid, sent)) = reg_text(HKEY_CURRENT_USER, &k, "IconGuid").and_then(|g| named(&g)) {
            if !known.iter().any(|i| i.guid == sent) && shown(HWND::default(), 0, guid) {
                windows.iter().filter(|w| same(&w.1, &exe)).for_each(|w| ask(w.0));
            }
            continue;
        }
        let Some(uid) = reg_u32(HKEY_CURRENT_USER, &k, "UID") else { continue };
        if exe.is_empty() || have.iter().any(|(p, u)| *u == uid && same(p, &exe)) {
            continue;
        }
        let Some((h, path)) = windows.iter().find(|(h, p)| same(p, &exe) && shown(*h, uid, GUID::zeroed())) else { continue };
        let Some(image) = reg_bytes(HKEY_CURRENT_USER, &k, "IconSnapshot").and_then(|b| image::decode(&b, 64).ok()) else { continue };
        let tip = reg_text(HKEY_CURRENT_USER, &k, "InitialTooltip").unwrap_or_default();
        let (callback, version) = habits(path, uid).or_else(|| Some((accepted(*h, uid)?, 0))).unwrap_or_default();
        out.push((Request { what: ADD, hwnd: id(*h), uid, flags: NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0, callback, tip, ..Default::default() }, version, image));
    }
    out
}

struct Host {
    icons: Vec<Icon>,
    /// What is written down already: whose icon, and its habits.
    noted: HashSet<(isize, u32, u32, u32)>,
    post: Post<Event>,
    since: Instant,
    /// How often it has been looked after.
    turns: u32,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
/// Explorer sends this to whichever window is called `Shell_TrayWnd` while it starts its taskbar.
const START_TASKBAR: u32 = 0x574;
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    if m == START_TASKBAR {
        // Waiting for the answer would have Explorer start within its own question, and it does not survive that.
        let _ = unsafe { PostMessageW(Some(h), m, w, l) };
        return LRESULT(0);
    }
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
    }
    LRESULT(out as isize)
}

/// What the timer message is for: the timer itself, or a look right now.
const RAISE: usize = 1;
const WAKE: usize = 2;
const RESTARTED: usize = 3;
static SEEN: AtomicBool = AtomicBool::new(true);

fn poke(why: usize) {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_TIMER, WPARAM(why), LPARAM(0)) };
    }
}
/// Whether anyone sees the icons. If not, there is no need to look after them all the time.
pub fn watch(seen: bool) {
    if SEEN.swap(seen, Relaxed) != seen && seen {
        poke(WAKE);
    }
}
/// Explorer started again; its new windows take a moment.
pub fn restarted() {
    poke(RESTARTED);
}
/// A program sends its icons again; with HWND_BROADCAST all of them do.
fn ask(h: HWND) {
    let _ = unsafe { SendNotifyMessageW(h, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0)) };
}
/// How long to look for an icon from before our time. A program that starts later sends its icon to us.
const LOOK_BACK: Duration = Duration::from_secs(60);

/// Whoever is in front gets the icons, and Explorer puts its own window there now and then. Was it there?
fn come_forward(h: HWND) -> bool {
    unsafe {
        let behind = FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|f| f != h);
        if behind {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        behind
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 3 && !c.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                    let clicked = *CLICKED.lock().unwrap();
                    if let Some(at) = clicked.and_then(|c| HOST.with_borrow(|host| whereabouts(bytes, &host.as_ref()?.icons, c))) {
                        return LRESULT(at);
                    }
                }
                let through = forward(m, w, l);
                if c.dwData != 1 || c.lpData.is_null() {
                    return through;
                }
                // Asked for its icon again, a program takes the old one away first. Explorer comes to the front at that, and
                // would get the new one alone. The program waits for our answer before it sends that.
                come_forward(h);
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return through };
                let mut ok = through;
                let mut events = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    match apply(&mut host.icons, &r, |i| image::from_hicon(HICON(i as _))) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            if changed {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        None => ok = LRESULT(0),
                    }
                    let noted = &mut host.noted;
                    if let Some(i) = host.icons.iter().find(|i| i.guid == 0 && i.callback != 0 && (i.hwnd, i.uid) == (r.hwnd, r.uid)).filter(|i| noted.insert((i.hwnd, i.uid, i.callback, i.version))) {
                        let path = crate::util::process_path(crate::wins::pid(hwnd(i.hwnd))).unwrap_or_default();
                        remember(&path.to_lowercase(), i.uid, (i.callback, i.version));
                    }
                    if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                        events.push((host.post.clone(), Event::Balloon { hwnd: r.hwnd, title: r.title.clone(), body: r.info.clone() }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                ok
            }
            WM_TIMER => {
                if w.0 != RAISE {
                    SetTimer(Some(h), RAISE, 2000, None);
                }
                let fresh = HOST.with_borrow_mut(|host| {
                    host.as_mut().is_some_and(|host| {
                        if w.0 == RESTARTED {
                            host.since = Instant::now();
                        }
                        host.since.elapsed() < LOOK_BACK
                    })
                });
                // Nobody sees the icons. `watch` makes up for it.
                if !SEEN.load(Relaxed) && !fresh {
                    let _ = KillTimer(Some(h), RAISE);
                    return LRESULT(0);
                }
                if come_forward(h) && w.0 == WAKE {
                    // Who knows for how long; some may have gone there meanwhile.
                    ask(HWND_BROADCAST);
                }
                // Asks the taskbar, which is this very window, so the list must not be borrowed meanwhile.
                let known = HOST.with_borrow(|host| host.as_ref().filter(|h| h.since.elapsed() < LOOK_BACK).map(|h| h.icons.clone()));
                // Some come back hidden, which Explorer does not mind when it has them already.
                let out: Vec<_> = known.iter().flatten().filter(|i| i.hidden && i.guid == 0 && shown(hwnd(i.hwnd), i.uid, GUID::zeroed())).map(|i| (i.hwnd, i.uid)).collect();
                // The programs had their time to answer by the second turn; this takes a little longer, so not every time.
                let turn = HOST.with_borrow_mut(|host| host.as_mut().map_or(0, |h| (h.turns, h.turns += 1).0));
                let lost = known.as_ref().filter(|_| turn % 5 == 2).map(|k| forgotten(k)).unwrap_or_default();
                let changed = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    let gone = n != host.icons.len();
                    let mut new = false;
                    for (r, version, image) in lost {
                        new |= apply(&mut host.icons, &r, |_| Some(image.clone())) == Some(true);
                        if let Some(i) = host.icons.iter_mut().find(|i| (i.hwnd, i.uid) == (r.hwnd, r.uid)) {
                            i.version = version;
                        }
                    }
                    for i in host.icons.iter_mut().filter(|i| out.contains(&(i.hwnd, i.uid))) {
                        i.hidden = false;
                        new = true;
                    }
                    (gone || new).then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = changed {
                    p(Event::Icons(i));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                crate::band::take_back(h);
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one.
            _ if m >= WM_USER => forward(m, w, l),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread("tray", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        HOST.set(Some(Host { icons: vec![], noted: HashSet::new(), post: post.clone(), since: Instant::now(), turns: 0 }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        // Programs running as administrator are allowed to talk to us, and so are the ones below.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        crate::band::lend(h, hi.into(), post);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        SetTimer(Some(h), RAISE, 2000, None);
        ask(HWND_BROADCAST);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        WINDOW.store(0, Relaxed);
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
    });
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

/// Tell the icon's owner it was clicked at a point on screen. `place`: where the icon itself is.
pub fn click(i: &Icon, c: Click, x: i32, y: i32, place: RECT) {
    unsafe {
        if !IsWindow(Some(hwnd(i.hwnd))).as_bool() {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid));
        if i.callback == 0 {
            // It never told us what it wants to hear. Its window is better than nothing.
            let mut last = None;
            for _ in 0..5000 {
                let Ok(h) = FindWindowExW(None, last, None, None) else { return };
                if crate::wins::pid(h) == pid && IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
                    return crate::wins::activate(id(h));
                }
                last = Some(h);
            }
            return;
        }
        *CLICKED.lock().unwrap() = Some((i.hwnd, i.uid, place));
        let _ = AllowSetForegroundWindow(pid);
        let modern = i.version >= 4;
        let send = |msg: u32| {
            let (w, l) = if modern { (((y as u16 as usize) << 16) | x as u16 as usize, ((i.uid << 16) | msg) as isize) } else { (i.uid as usize, msg as isize) };
            let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, WPARAM(w), LPARAM(l));
        };
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
pub fn owner_pid(i: &Icon) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid)) };
    pid
}
pub fn double_click_time() -> Duration {
    Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_learns_where_its_icon_was_clicked() {
        let ask = |what: u32, window: u32, uid: u32, guid: u128| {
            let mut b: Vec<u8> = [0x3475_3423, what, 40, 0, window, uid].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
            b.extend(guid.to_le_bytes());
            b
        };
        // On a screen to the left of the main one.
        let clicked = (-256, 7, RECT { left: -300, top: 1030, right: -268, bottom: 1062 });
        let icon = Icon { hwnd: -256, uid: 7, ..Default::default() };
        let pair = |b: &[u8], i: &Icon| whereabouts(b, std::slice::from_ref(i), clicked).map(|v| (v as i16, (v >> 16) as i16));
        let (corner, size) = (ask(1, 0xFFFF_FF00, 7, 0), ask(2, 0xFFFF_FF00, 7, 0));
        assert_eq!((pair(&corner, &icon), pair(&size, &icon)), (Some((-300, 1030)), Some((32, 32))));
        assert_eq!(pair(&ask(1, 0, 0, 5), &Icon { guid: 5, ..icon.clone() }), Some((-300, 1030)));
        for (b, i) in [
            (&ask(1, 0xFFFF_FF00, 8, 0)[..], icon.clone()),
            (&ask(1, 0, 0, 5), icon.clone()),
            (&corner, Icon { uid: 8, ..icon.clone() }),
            (&corner, Icon { hidden: true, ..icon.clone() }),
            (&corner[..30], icon.clone()),
            (&[], icon.clone()),
        ] {
            assert_eq!(pair(b, &i), None, "another icon, one that is not there, or rubbish");
        }
    }
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        let mut version = wire(SETVERSION, 7, 0, "");
        version[8 + 800] = 4;
        assert_eq!(go(&mut l, version.clone()), Some(true), "without it no click would ask for the menu");
        assert_eq!((l[0].version, go(&mut l, version)), (4, Some(false)));
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        let key = l[0].pin_key.clone();
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
        go(&mut l, named(DELETE, 67296, 0));
        go(&mut l, named(ADD, 72951, 0));
        assert_eq!(l[0].pin_key, key);
    }
    #[test]
    fn what_the_bar_shows_itself_is_left_out() {
        let icon = |guid| Icon { guid, image: Some(std::sync::Arc::new(Pixels { w: 1, h: 1, bgra: vec![255; 4] })), ..Default::default() };
        assert!(!icon(0x7820_AE73).available() && !icon(0x7820_AE82).available(), "the volume and the microphone");
        assert!(icon(0x7820_AE78).available() && icon(0).available(), "a drive to remove, and any program");
    }
    #[test]
    fn programs_are_known_by_the_end_of_their_path() {
        assert_eq!(tail(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Steam\Steam.exe"), r"\steam\steam.exe");
        assert_eq!(tail(r"C:\Users\A}b\App.exe"), r"c:\users\a}b\app.exe");
        assert!(same(r"c:\apps\a.exe", r"\apps\a.exe") && !same(r"c:\apps\a.exe", r"\other\a.exe"));
        assert!(same("a.exe", r"\apps\a.exe") && !same("a.exe", r"\apps\aa.exe") && !same("", r"\apps\a.exe"), "a name is all there is of some");
    }
    #[test]
    fn a_guid_is_the_same_in_both_places() {
        let (guid, sent) = named("{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}").unwrap();
        assert_eq!(guid.data1, 0xBA82_E2DC);
        assert!(Icon { guid: sent, ..Default::default() }.of_security());
        assert_eq!(sent, 0x3339_0eaa_0fcf_32b0_47ad_f405_ba82_e2dc, "as it was heard");
        assert!(named("").is_none());
    }
    #[test]
    fn habits_are_remembered() {
        let path = format!(r"c:\nowhere\{}.exe", std::process::id());
        assert_eq!(habits(&path, 7), None);
        remember(&path, 7, (0xE000, 3));
        assert_eq!((habits(&path, 7), habits(&path, 8)), (Some((0xE000, 3)), None));
        crate::util::reg_delete(HKEY_CURRENT_USER, HABITS, &format!("{path}:7"));
    }
    #[test]
    fn our_own_windows_are_not_searched_for_messages() {
        let _ = names().get(&std::process::id()).expect("this very program");
        assert_eq!(accepted(HWND::default(), 1), None);
    }
    #[test]
    #[ignore = "shows what is on this very PC"]
    fn icons_explorer_has() {
        // Reading pictures needs what every thread of ours starts with.
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let t = Instant::now();
        let all = forgotten(&[]);
        println!("{} ms", t.elapsed().as_millis());
        for (r, version, p) in &all {
            println!("{} uid {} callback {:x} v{version} picture {}x{}", r.tip, r.uid, r.callback, p.w, p.h);
        }
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
    }
}
