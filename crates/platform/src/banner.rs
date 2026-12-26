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

/// What can be done with a notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// A field to write in, by what it says while it is empty.
    pub field: Option<String>,
    /// The button next to the field.
    pub send: Option<String>,
    pub buttons: Vec<String>,
}
/// A notification in the window: its words and what goes with them.
#[derive(Default)]
struct View {
    words: Vec<String>,
    field: Option<Part>,
    send: Option<Part>,
    buttons: Vec<Part>,
    close: Option<IUIAutomationElement>,
}
type Part = (String, IUIAutomationElement);

/// What is in the window, read the way a screen reader does. That works while it is out of sight, and whatever program
/// sent it.
fn views() -> Result<Vec<View>> {
    let mut out: Vec<View> = vec![];
    let Some(h) = window().filter(|h| !cloaked(*h)) else { return Ok(out) };
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let all = ui.ElementFromHandle(h)?.FindAll(TreeScope_Subtree, &ui.CreateTrueCondition()?)?;
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            // They come in the order of the tree: what follows a notification belongs to it.
            if e.CurrentClassName()? == "FlexibleToastView" {
                out.push(View::default());
                continue;
            }
            let Some(v) = out.last_mut() else { continue };
            let (kind, name) = (e.CurrentControlType()?, e.CurrentName()?.to_string().trim().to_string());
            match e.CurrentAutomationId()?.to_string().as_str() {
                _ if kind == UIA_TextControlTypeId => v.words.push(name),
                _ if kind == UIA_EditControlTypeId && v.field.is_none() => v.field = Some((name, e)),
                "BuddyButton" if v.send.is_none() => v.send = Some((name, e)),
                "VerbButton" if !name.is_empty() => v.buttons.push((name, e)),
                "DismissButton" => v.close = Some(e),
                _ => {}
            }
        }
    }
    Ok(out)
}
fn find(title: &str) -> Option<View> {
    views().ok()?.into_iter().find(|v| v.words.iter().any(|w| w == title.trim()))
}
/// Unlike the newer ways to write and to press, this one leaves the keyboard with whoever has it.
fn old(e: &IUIAutomationElement) -> Result<IUIAutomationLegacyIAccessiblePattern> {
    unsafe { e.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId) }
}
/// What can be done with the notification with this title. `None`: Windows does not show it, or no longer.
pub fn offer(title: &str) -> Option<Offer> {
    let v = find(title)?;
    Some(Offer { field: v.field.map(|p| p.0), send: v.send.map(|p| p.0), buttons: v.buttons.into_iter().map(|p| p.0).collect() })
}
/// Press one of its buttons, after writing `text` in its field. Windows tells the program that sent it, as if it had
/// been done there.
pub fn press(title: &str, button: &str, text: Option<&str>) -> bool {
    let Some(v) = find(title) else { return false };
    if let (Some((_, e)), Some(t)) = (&v.field, text) {
        if unsafe { old(e).and_then(|p| p.SetValue(&HSTRING::from(t))) }.is_err() {
            return false;
        }
    }
    let Some((_, b)) = v.send.into_iter().chain(v.buttons).find(|b| b.0 == button) else { return false };
    unsafe { old(&b).and_then(|p| p.DoDefaultAction()) }.is_ok()
}
/// Somebody is writing an answer. Windows keeps a notification for as long as there is something in its field.
pub fn hold(title: &str) {
    if let Some((_, e)) = find(title).and_then(|v| v.field) {
        let _ = unsafe { old(&e).and_then(|p| p.SetValue(w!(" "))) };
    }
}
/// Nobody is any more: it goes to the list, where it would have been long ago.
pub fn release(title: &str) {
    if let Some(e) = find(title).and_then(|v| v.close) {
        let _ = unsafe { old(&e).and_then(|p| p.DoDefaultAction()) };
    }
}
