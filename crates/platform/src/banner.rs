//! The window in which Windows shows a notification for a moment. While the pill shows them this one stays out of
//! sight. No setting is touched: Windows brings the window out anew for every notification, so as soon as nobody
//! hides it any more, everything is as before.
use crate::util::{id, text};
use crate::wins::{class, cloaked, title};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::*;

static HIDE: AtomicBool = AtomicBool::new(false);
/// The next time it comes out we have asked for it.
static LET: AtomicBool = AtomicBool::new(false);
const CLASS: &str = "Windows.UI.Core.CoreWindow";

/// What Windows calls it, in its own language. Its notification centre is a window of the same kind with another name.
pub(crate) fn name() -> Option<&'static HSTRING> {
    static NAME: OnceLock<Option<HSTRING>> = OnceLock::new();
    let read = || {
        let dir = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        let source = format!(r"@{{{dir}\SystemResources\Windows.UI.PCShell\Windows.UI.PCShell.pri?ms-resource://Windows.UI.PCShell/SoftLanding/AC_ToastCenter_Title}}");
        let mut b = [0u16; 256];
        unsafe { SHLoadIndirectString(&HSTRING::from(source), &mut b, None).ok()? };
        Some(text(&b)).filter(|n| !n.is_empty()).map(HSTRING::from)
    };
    NAME.get_or_init(read).as_ref()
}

fn window() -> Option<HWND> {
    unsafe { FindWindowW(&HSTRING::from(CLASS), name()?) }.ok()
}
/// Keep it out of sight from now on, or no longer.
pub fn hide(on: bool) {
    if !HIDE.swap(on, SeqCst) && on {
        window().into_iter().for_each(shown);
    }
}

/// A window came out, or its content did or went. Between two notifications this one is only empty, so it is hidden
/// then too: it has to come out for the next one, and a moment passes before there is anything to be seen in it.
pub(crate) fn shown(h: HWND) {
    if !HIDE.load(SeqCst) || class(h) != CLASS || name().is_none_or(|n| *n != title(id(h))) || LET.swap(false, SeqCst) {
        return;
    }
    unsafe {
        let _ = ShowWindowAsync(h, SW_HIDE);
    }
}

/// Let it be seen after all, if there is something in it: a call or an alarm, which has to be answered there.
pub fn let_out() -> bool {
    let Some(h) = window() else { return false };
    if cloaked(h) {
        return false;
    }
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            LET.store(true, SeqCst);
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    true
}
