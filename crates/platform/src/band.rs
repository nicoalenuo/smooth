//! What programs tell the taskbar about their windows: how far something is, and the small picture on their icon.
//! They send it to a window that the first taskbar names. Ours stands in for Explorer's and passes everything on, so
//! the real taskbar knows it as well.
use crate::image::{self, Pixels};
use crate::tray::{explorer, Event};
use crate::util::reg_u32;
use crate::Post;
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The window it is about, and what is new.
#[derive(Clone, Debug, PartialEq)]
pub enum Sign {
    /// From 0 to 1.
    Value(isize, f32),
    /// A `TBPFLAG`.
    State(isize, i32),
    Picture(isize, Option<Arc<Pixels>>),
}

/// The name under which a taskbar keeps the window.
const NAME: PCWSTR = w!("TaskbandHWND");
/// What `ITaskbarList3` sends for `SetProgressValue`, `SetProgressState` and `SetOverlayIcon`.
const VALUE: u32 = WM_USER + 64;
const STATE: u32 = WM_USER + 65;
const PICTURE: u32 = WM_USER + 79;
/// What it makes of a value that is complete.
const WHOLE: f32 = 65534.0;

thread_local!(static POST: RefCell<Option<Post<Event>>> = const { RefCell::new(None) });

fn read(m: u32, w: WPARAM, l: LPARAM, picture: impl FnOnce(HICON) -> Option<Pixels>) -> Option<Sign> {
    // Handles have 32 bits that count, and those that Windows lists carry their sign on.
    let h = w.0 as u32 as i32 as isize;
    match m {
        VALUE => Some(Sign::Value(h, (l.0 as u32 as f32 / WHOLE).min(1.0))),
        STATE => Some(Sign::State(h, l.0 as i32)),
        PICTURE => Some(Sign::Picture(h, if l.0 == 0 { None } else { picture(HICON(l.0 as _)).map(Arc::new) })),
        _ => None,
    }
}
/// The user can turn these pictures off in the settings of the taskbar.
fn wanted() -> bool {
    reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarBadges") != Some(0)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m < WM_USER {
            return DefWindowProcW(h, m, w, l);
        }
        // Before it is passed on: whoever sent the picture may throw it away right after.
        if let Some(s) = read(m, w, l, |i| wanted().then(|| image::from_hicon(i)).flatten()) {
            if let Some(post) = POST.with_borrow(|p| p.clone()) {
                post(Event::Task(s));
            }
        }
        // Explorer gets a new one whenever it starts again.
        let Some(real) = explorer().map(|e| GetPropW(e, NAME)).filter(|p| !p.is_invalid()) else { return LRESULT(0) };
        let mut out = 0usize;
        SendMessageTimeoutW(HWND(real.0), m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
        LRESULT(out as isize)
    }
}

/// Have `tray` name a window of ours. Without any, `ITaskbarList` refuses to work at all, which some programs do not
/// survive. When it is gone, programs look for the one of the next taskbar by themselves.
pub(crate) unsafe fn lend(tray: HWND, hi: HINSTANCE, post: Post<Event>) {
    unsafe {
        POST.set(Some(post));
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: w!("SmoothTasks"), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(Default::default(), w!("SmoothTasks"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi), None) else { return };
        let _ = SetPropW(tray, NAME, Some(HANDLE(h.0)));
    }
}
pub(crate) unsafe fn take_back(tray: HWND) {
    unsafe {
        if let Ok(h) = RemovePropW(tray, NAME) {
            let _ = DestroyWindow(HWND(h.0));
        }
        POST.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_programs_send_is_understood() {
        let at = |m, l| read(m, WPARAM(0xFFFF_FF00), LPARAM(l), |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
        assert_eq!(at(VALUE, 0xFFFE), Some(Sign::Value(-256, 1.0)));
        assert!(matches!(at(VALUE, 0x4CCC), Some(Sign::Value(_, v)) if (v - 0.3).abs() < 0.001));
        assert_eq!(at(STATE, 8), Some(Sign::State(-256, 8)));
        assert_eq!(at(PICTURE, 0), Some(Sign::Picture(-256, None)), "it is taken away");
        assert!(matches!(at(PICTURE, 77), Some(Sign::Picture(_, Some(_)))));
        assert_eq!(at(WM_USER + 50, 1), None, "only passed on");
    }
}
