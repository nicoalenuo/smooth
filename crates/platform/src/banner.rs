//! The window in which Windows shows a notification for a moment. While the pill shows them this one stays out of
//! sight. No setting is touched: Windows brings the window out anew for every notification, so as soon as nobody
//! hides it any more, everything is as before.
use crate::util::{id, text};
use crate::wins::{class, cloaked, title};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::*;

static HIDE: AtomicBool = AtomicBool::new(false);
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
    if HIDE.load(SeqCst) {
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}
pub(crate) fn is(h: HWND) -> bool {
    class(h) == CLASS && name().is_some_and(|n| *n == title(id(h)))
}
/// Is there a notification in it, seen or not?
pub fn up() -> bool {
    window().is_some_and(|h| !cloaked(h))
}

/// A notification in the window: its words, and the buttons that go with it.
struct View {
    words: Vec<String>,
    buttons: Vec<(String, IUIAutomationElement)>,
}
/// What is in the window, read the way a screen reader does. That works while it is out of sight, and whatever program
/// sent it. A button beside a field needs what is typed there, so it is left out.
fn views() -> Result<Vec<View>> {
    let mut out: Vec<View> = vec![];
    let Some(h) = window().filter(|h| !cloaked(*h)) else { return Ok(out) };
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let all = ui.ElementFromHandle(h)?.FindAll(TreeScope_Subtree, &ui.CreateTrueCondition()?)?;
        let mut fields = vec![];
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            // They come in the order of the tree: what follows a notification belongs to it.
            if e.CurrentClassName()? == "FlexibleToastView" {
                out.push(View { words: vec![], buttons: vec![] });
                continue;
            }
            let Some(v) = out.last_mut() else { continue };
            let (kind, name) = (e.CurrentControlType()?, e.CurrentName()?.to_string().trim().to_string());
            if kind == UIA_EditControlTypeId {
                fields.push(e.CurrentBoundingRectangle()?);
            } else if kind == UIA_TextControlTypeId {
                v.words.push(name);
            } else if e.CurrentAutomationId()? == "VerbButton" && !name.is_empty() {
                v.buttons.push((name, e));
            }
        }
        for v in &mut out {
            v.buttons.retain(|(_, e)| e.CurrentBoundingRectangle().is_ok_and(|b| !fields.iter().any(|f| f.top < b.bottom && b.top < f.bottom)));
        }
    }
    Ok(out)
}
fn find(title: &str) -> Option<View> {
    views().ok()?.into_iter().find(|v| v.words.iter().any(|w| w == title.trim()))
}
/// The buttons of the notification with this title. `None`: Windows does not show it, or no longer.
pub fn buttons(title: &str) -> Option<Vec<String>> {
    find(title).map(|v| v.buttons.into_iter().map(|b| b.0).collect())
}
/// Press one of them. Windows tells the program that sent it, as if it had been pressed there.
pub fn press(title: &str, button: &str) -> bool {
    let Some(b) = find(title).and_then(|v| v.buttons.into_iter().find(|b| b.0 == button)) else { return false };
    unsafe { b.1.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()) }.is_ok()
}
