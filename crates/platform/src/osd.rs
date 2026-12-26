//! What Windows shows for a moment when the volume changes, whatever changed it: keys, or the buttons of headphones.
//! The pill does that instead.
use crate::wins::class;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::*;

/// When the volume changed last.
static CHANGED: AtomicU64 = AtomicU64::new(0);
/// It comes out right after the change.
const SOON: u64 = 1000;

pub(crate) fn changed() {
    CHANGED.store(unsafe { GetTickCount64() }, Relaxed);
}
/// A window came out. If it is this one it goes again, and the pill has something to say. For as long as it is hidden,
/// Windows brings it out anew with every change. The same window tells of other things too, like brightness: those stay.
pub(crate) fn shown(h: HWND) -> bool {
    unsafe {
        let ours = crate::keys::VOLUME.load(Relaxed)
            && GetTickCount64() - CHANGED.load(Relaxed) < SOON
            && class(h) == "XamlExplorerHostIslandWindow"
            // The windows of Alt+Tab and the like do without it.
            && WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32).contains(WS_EX_NOACTIVATE);
        if ours {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
        ours
    }
}
