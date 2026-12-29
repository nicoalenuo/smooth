//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    /// Win+N: the notifications.
    Notes,
    Tray,
    Search,
    /// Win+Ctrl+V: the volume of each app, and where the sound goes.
    Sound,
    VolumeUp,
    VolumeDown,
    Mute,
    /// Caps Lock was let go. Windows has seen it too, and knows how it is now.
    Caps,
    /// A shortcut that belongs to Windows, but Windows did not get to see it. With Shift?
    Native(u16, bool),
}

pub static WIN: AtomicBool = AtomicBool::new(false);
/// There are notifications to show with Win+N.
pub static NOTES: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// How long Win may be held without Windows knowing of it, in milliseconds. A program that keeps it back for a while
/// gives it to Windows by then.
const LATE: u32 = 2000;
/// The same while it is us who keep it from Windows, since the last key.
const LOST: u32 = 5000;

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// Windows itself has seen Win held during this press.
    seen: bool,
    /// When Win was pressed, or last used if it is hidden.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Ctrl, Alt or Shift was held too, as at the beginning of a shortcut. Then letting go of Win does not mean Start.
    with: bool,
    /// Windows does not know that Win is down, see `On::deaf`.
    hidden: bool,
    alt: bool,
    shift: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self { win: false, by_hand: false, seen: false, win_at: 0, used: false, kept: false, with: false, hidden: false, alt: false, shift: false, down: [false; 256], eaten: [false; 256] }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win: bool,
    volume: bool,
    notes: bool,
    /// Windows refuses the keys we would slip in. Some games see to that, even while they are minimised. Then the only way
    /// to keep its Start menu closed is not to tell it about Win at all.
    deaf: bool,
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}
impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        let win = matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN);
        if matches!(VIRTUAL_KEY(vk), VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        if self.win && !win {
            let held = now.wrapping_sub(self.win_at);
            self.seen |= h.win;
            // Another program may keep Win back for a moment, so that Windows does not know of it yet.
            let gone = if self.hidden { held >= LOST } else { !h.win && (self.seen || self.used || held >= LATE) };
            if gone {
                (self.win, self.hidden) = (false, false);
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
    }
    fn ctrl(&self) -> bool {
        self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program. `sent`: by a program, not by the keyboard.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, sent: bool) -> Verdict {
        let i = vk as usize & 255;
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if sent && (self.win && self.by_hand || !down && !self.down[i]) {
                return Verdict::default();
            }
            if down && !self.win {
                self.by_hand = !sent;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, now);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        self.with = self.alt || self.shift || self.ctrl();
                        self.hidden = on.deaf && on.win;
                        (self.win, self.seen, self.used, self.kept, self.win_at) = (true, false, false, false, now);
                    }
                    if self.hidden {
                        self.win_at = now;
                        out.swallow = true;
                    }
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    let active = std::mem::replace(&mut self.win, false);
                    if active && !self.used && (on.win || self.kept) {
                        // Also after a key that was kept, for those who give Win to Windows only then.
                        out.mask = true;
                        if !self.kept && !self.with {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                self.with |= self.win && down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        // The other way to open Start. Ctrl+Shift+Esc is the Task Manager, and Alt+Esc goes through the windows.
        if on.win && v == VK_ESCAPE && self.ctrl() && !self.win && !self.alt && !self.shift {
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Win) };
        }
        if self.win {
            let k = match (vk, self.ctrl(), self.shift) {
                _ if !on.win || self.alt => None,
                (0x56, true, false) => Some(Key::Sound),
                (_, true, _) => None,
                (0x31..=0x39, _, shift) => Some(Key::App(vk as usize - 0x31, shift)),
                // Win+Shift+S is a screenshot and stays with Windows.
                (_, _, true) => None,
                (0x41, ..) => Some(Key::Quick),
                (0x42, ..) => Some(Key::Tray),
                (0x4E, ..) if on.notes => Some(Key::Notes),
                (0x53 | 0x51, ..) => Some(Key::Search),
                _ => None,
            };
            if let Some(k) = k {
                self.kept = true;
                let first = down && !was;
                // At once: under load the release of Win may get to Windows without us.
                return Verdict { swallow: true, mask: first, key: first.then_some(k) };
            }
            if down {
                self.used = true;
            }
            if self.hidden {
                self.win_at = now;
                if !self.alt && !self.ctrl() && native(v, self.shift) {
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Native(vk, self.shift)) };
                }
            }
        }
        out
    }
}

/// The shortcuts of Windows that the shell can carry out by itself.
fn native(v: VIRTUAL_KEY, shift: bool) -> bool {
    if shift {
        v == VK_S
    } else {
        matches!(v, VK_D | VK_E | VK_G | VK_I | VK_L | VK_M | VK_P | VK_R | VK_UP | VK_DOWN)
    }
}
thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

/// False if Windows did not take it.
fn mask_key() -> bool {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe { SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32) == 2 }
}

/// Press Escape for whatever has the keyboard.
pub fn escape() {
    unsafe { SendInput(&[press(VK_ESCAPE, false), press(VK_ESCAPE, true)], size_of::<INPUT>() as i32) };
}
fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let win = WIN.load(Relaxed);
                // Tried out before it matters: once Windows has seen Win it is too late.
                let first = win && down && matches!(VIRTUAL_KEY(k.vkCode as u16), VK_LWIN | VK_RWIN) && STATE.with_borrow(|s| !s.0.win);
                let on = On { win, volume: VOLUME.load(Relaxed), notes: NOTES.load(Relaxed), deaf: first && !mask_key() };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    if let (VK_CAPITAL, false, Some(p)) = (v, down, post.as_ref()) {
                        p(Key::Caps);
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) }, k.time);
                    let v = m.step(k.vkCode as u16, down, &on, k.time, k.flags.contains(LLKHF_INJECTED));
                    if v.key == Some(Key::Native(VK_S.0, true)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        p(key);
                    }
                    v
                });
                if v.mask {
                    mask_key();
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win: true, volume: true, notes: true, deaf: false };
    const NONE: Held = Held { win: false, alt: false, shift: false, ctrl: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;
    const CTRL: u16 = VK_LCONTROL.0;
    const SHIFT: u16 = VK_LSHIFT.0;
    const ESC: u16 = VK_ESCAPE.0;

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn releases_follow_their_presses() {
        let mut m = Machine::default();
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, NONE, 100);
        assert_eq!(m.step(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, volume: false, notes: false, ..ALL };
        let v =
            run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (CTRL, true), (ESC, true), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn what_windows_opens_with_other_keys() {
        const V: u16 = 0x56;
        const N: u16 = 0x4E;
        // The sound, whichever of the two is pressed first.
        for first in [[CTRL, LWIN], [LWIN, CTRL]] {
            let v = run(&mut Machine::default(), &ALL, &[(first[0], true), (first[1], true), (V, true), (V, true), (V, false), (LWIN, false), (CTRL, false)]);
            assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
            assert_eq!(v[3], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
            assert!(v[4].swallow && v[5].key.is_none(), "start must not open afterwards");
        }
        let notes = [(LWIN, true), (N, true), (N, false), (LWIN, false)];
        assert_eq!(run(&mut Machine::default(), &ALL, &notes)[1], Verdict { swallow: true, mask: true, key: Some(Key::Notes) });
        let start = [(CTRL, true), (ESC, true), (ESC, true), (ESC, false), (CTRL, false)];
        let v = run(&mut Machine::default(), &ALL, &start);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Win) });
        assert!(v[2].key.is_none() && v[3].swallow && !v[4].swallow);
        // The list of what was copied, the Task Manager and everything that is not ours stay with Windows.
        let off = On { win: false, ..ALL };
        for (on, keys) in [
            (&ALL, &[(LWIN, true), (V, true), (V, false), (LWIN, false)][..]),
            (&ALL, &[(CTRL, true), (LWIN, true), (SHIFT, true), (V, true), (V, false), (SHIFT, false), (LWIN, false), (CTRL, false)]),
            (&ALL, &[(CTRL, true), (SHIFT, true), (ESC, true), (ESC, false)]),
            (&On { notes: false, ..ALL }, &notes),
            (&off, &start),
        ] {
            assert!(run(&mut Machine::default(), on, keys).iter().all(|v| *v == Verdict::default()), "{keys:?}");
        }
    }
    #[test]
    fn start_is_for_win_alone() {
        for keys in [
            &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)][..],
            &[(ALT, true), (LWIN, true), (LWIN, false), (ALT, false)],
            &[(SHIFT, true), (LWIN, true), (LWIN, false), (SHIFT, false)],
            &[(LWIN, true), (SHIFT, true), (SHIFT, false), (LWIN, false)],
            &[(LWIN, false)],
        ] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| v.key.is_none()), "{keys:?}");
        }
        // Alt was let go where we could not see it, over a program running as administrator.
        let mut m = Machine::default();
        m.step(ALT, true, &ALL, 0, false);
        m.agree(LWIN, NONE, 0);
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
        // Both of them: the last one let go ends it.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[2].key, Some(Key::App(2, false)));
        assert_eq!((&v[3], &v[4]), (&Verdict::default(), &Verdict { swallow: false, mask: true, key: None }));
    }
    #[test]
    fn a_program_that_keeps_win_back() {
        // PowerToys gives Win to Windows only with the second key, and sends it itself.
        for (key, ours) in [(VK_SPACE.0, None), (0x33, Some(Key::App(2, false)))] {
            let mut m = Machine::default();
            m.step(LWIN, true, &ALL, 0, false);
            m.agree(key, NONE, 110);
            assert_eq!(m.step(key, true, &ALL, 110, false).key, ours);
            assert_eq!(m.step(LWIN, true, &ALL, 110, true), Verdict::default());
            assert_eq!(m.step(LWIN, false, &ALL, 220, false).key, None);
        }
        // After so long nobody holds it any more.
        let mut m = Machine::default();
        m.step(LWIN, true, &ALL, 0, false);
        m.agree(0x33, NONE, LATE);
        assert_eq!(m.step(0x33, true, &ALL, LATE, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, LATE, false), Verdict::default());
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, true).key, Some(Key::Win));
        // The next one is by hand again, and only the finger ends it.
        m.step(LWIN, true, &ALL, 0, false);
        assert_eq!(m.step(LWIN, false, &ALL, 0, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn when_windows_takes_no_keys_from_us() {
        let on = On { deaf: true, ..ALL };
        // On its own: Windows hears nothing of it, so it cannot open its Start either.
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert!(v.iter().all(|v| v.swallow));
        assert_eq!((v[0].key, v[1].key, v[2].key), (None, None, Some(Key::Win)));
        // What Windows would do with it is left to the shell, and what nobody can do goes to the game.
        let (e, w) = (VK_E.0, VK_W.0);
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (e, true), (e, false), (w, true), (w, false), (LWIN, false), (e, true)]);
        assert_eq!((v[1].key, v[1].swallow, v[2].swallow), (Some(Key::Native(e, false)), true, true));
        assert!(v[3..5].iter().all(|v| *v == Verdict::default()));
        assert_eq!((v[5].swallow, v[5].key), (true, None), "start must not open afterwards");
        assert_eq!(v[6], Verdict::default());
        // Win left to Windows stays with Windows, whatever becomes of our keys.
        let v = run(&mut Machine::default(), &On { win: false, ..on }, &[(LWIN, true), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
        // Several while it is held, although Windows says that it is not.
        let mut m = Machine::default();
        let mut at = |vk: u16, down: bool, now: u32| {
            m.agree(vk, NONE, now);
            m.step(vk, down, &on, now, false)
        };
        at(LWIN, true, 0);
        for t in [1000, 3000, 6000] {
            assert_eq!(at(VK_UP.0, true, t).key, Some(Key::Native(VK_UP.0, false)));
            at(VK_UP.0, false, t + 50);
        }
        assert_eq!(at(e, true, 20_000), Verdict::default(), "nobody holds it for that long");
    }
}
