//! What Explorer copies, moves or deletes. Other programs tell the taskbar how far they are, see `band`, but Explorer tells
//! only its own. The window it shows meanwhile has a common progress bar for each of these, which anyone can ask.
use crate::util::{hwnd, id};
use crate::wins::class;
use smooth_core::tasks::Progress;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Explorer keeps it for the next time and only hides it.
const CLASS: PCWSTR = w!("OperationStatusWindow");

thread_local!(static WATCHED: RefCell<Vec<(isize, HWINEVENTHOOK)>> = const { RefCell::new(vec![]) });

pub(crate) fn is(h: HWND) -> bool {
    class(h) == unsafe { CLASS.to_string() }.unwrap_or_default()
}
/// The one that is there already.
pub(crate) fn open() -> Option<HWND> {
    unsafe { FindWindowW(CLASS, None).ok().filter(|h| IsWindowVisible(*h).as_bool()) }
}
/// Have `hook` hear of everything in this window until `leave`. It has a thread of its own, so that is quiet otherwise.
pub(crate) fn follow(h: HWND, hook: WINEVENTPROC) {
    leave(h);
    unsafe {
        let thread = GetWindowThreadProcessId(h, None);
        if thread != 0 {
            let on = SetWinEventHook(EVENT_OBJECT_HIDE, EVENT_OBJECT_VALUECHANGE, None, hook, 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            WATCHED.with_borrow_mut(|w| w.push((id(h), on)));
        }
    }
}
pub(crate) fn leave(h: HWND) {
    // One that is gone, as Explorer has ended, does not say so.
    WATCHED.with_borrow_mut(|w| {
        w.retain(|(old, hook)| {
            let stays = *old != id(h) && unsafe { IsWindow(Some(hwnd(*old))) }.as_bool();
            if !stays {
                let _ = unsafe { UnhookWinEvent(*hook) };
            }
            stays
        })
    });
}

/// How far all of it is that this window shows.
pub(crate) fn far(h: HWND) -> Option<Progress> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        if class(h) == "msctls_progress32" {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        }
        true.into()
    }
    let mut bars: Vec<HWND> = vec![];
    let _ = unsafe { EnumChildWindows(Some(h), Some(add), LPARAM(&mut bars as *mut _ as isize)) };
    Progress::of(bars.into_iter().filter_map(|b| Some(one(ask(b, PBM_GETPOS)?, ask(b, PBM_GETRANGE)?, ask(b, PBM_GETSTATE)? as u32))))
}
fn ask(h: HWND, m: u32) -> Option<usize> {
    let mut out = 0usize;
    let answered = unsafe { SendMessageTimeoutW(h, m, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 200, Some(&mut out)) };
    (answered.0 != 0).then_some(out)
}
fn one(at: usize, whole: usize, state: u32) -> Progress {
    let was = match state {
        PBST_ERROR => Some(Progress::Failed(0.0)),
        PBST_PAUSED => Some(Progress::Paused(0.0)),
        _ => None,
    };
    Progress::at(was, at as f32 / whole.max(1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_progress_bar_says_how_far_it_is() {
        assert_eq!([one(471, 1000, PBST_NORMAL), one(500, 1000, PBST_PAUSED), one(10, 1000, PBST_ERROR)], [Progress::Going(0.47), Progress::Paused(0.5), Progress::Failed(0.01)]);
        assert_eq!(one(0, 0, PBST_NORMAL), Progress::Going(0.0), "it has not been told yet");
    }
}
