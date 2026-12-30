//! The window in which Windows shows a notification for a moment. While the pill shows them this one stays out of
//! sight. No setting is touched: Windows brings the window out anew for every notification, so as soon as nobody
//! hides it any more, everything is as before.
use crate::notify::Note;
use crate::util::{id, text};
use crate::wins::{class, cloaked, title};
use smooth_core::toast::Offer;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};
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

/// A notification Windows has on show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    words: String,
    pub offer: Offer,
}
impl Shown {
    /// Is it this one? Two from the same person have the same title.
    pub fn is(&self, n: &Note) -> bool {
        self.words.contains(&bare(&n.title)) && self.words.contains(&bare(n.body.split('\n').next().unwrap_or("")))
    }
}
/// Windows breaks lines and leaves out spaces as it likes.
fn bare(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The parts of a notification that do something.
#[derive(Default)]
struct View {
    shown: Shown,
    body: Option<IUIAutomationElement>,
    field: Option<IUIAutomationElement>,
    buttons: Vec<(String, IUIAutomationElement)>,
    close: Option<IUIAutomationElement>,
}
impl View {
    /// Off to the list with it, as if its time were up. Windows then shows the next one.
    fn send_away(&self) {
        if let Some(e) = &self.close {
            let _ = unsafe { old(e).and_then(|p| p.DoDefaultAction()) };
        }
    }
}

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
                out.push(View { body: Some(e), ..Default::default() });
                continue;
            }
            let Some(v) = out.last_mut() else { continue };
            let (kind, name) = (e.CurrentControlType()?, e.CurrentName()?.to_string().trim().to_string());
            let offer = &mut v.shown.offer;
            match e.CurrentAutomationId()?.to_string().as_str() {
                _ if kind == UIA_TextControlTypeId => v.shown.words += &bare(&name),
                _ if kind == UIA_EditControlTypeId && v.field.is_none() => (offer.field, v.field) = (Some(name), Some(e)),
                // Next to the field, or next to a list to choose from.
                "BuddyButton" if v.field.is_some() && offer.send.is_none() => {
                    offer.send = Some(name.clone());
                    v.buttons.push((name, e));
                }
                "BuddyButton" | "VerbButton" if !name.is_empty() => {
                    offer.buttons.push(name.clone());
                    v.buttons.push((name, e));
                }
                "DismissButton" => v.close = Some(e),
                _ => {}
            }
        }
    }
    Ok(out)
}
/// Unlike the newer ways to write and to press, this one leaves the keyboard with whoever has it.
fn old(e: &IUIAutomationElement) -> Result<IUIAutomationLegacyIAccessiblePattern> {
    unsafe { e.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId) }
}

/// Something happened in the window. Say what is in it now and in the next moments: a notification takes a while to go,
/// and the next one to come.
pub fn follow(tell: impl Fn(Vec<Shown>)) {
    let mut last = None;
    for ms in [0, 100, 100, 200, 400, 500] {
        sleep(Duration::from_millis(ms));
        let now: Vec<Shown> = views().unwrap_or_default().into_iter().map(|v| v.shown).collect();
        if last.as_ref() != Some(&now) {
            last = Some(now.clone());
            tell(now);
        }
    }
}

/// How long Windows does not listen to what is done with a notification, because it is still coming in.
pub const COMING: Duration = Duration::from_millis(500);

/// A notification that something is to be done with.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub note: Note,
    /// How much longer it will be coming in, if it is there already.
    pub wait: Duration,
    /// Those that are not to go for its sake.
    pub keep: Vec<Note>,
}
/// Do something with a notification once it is there. Windows shows one at a time and lets the others wait. Those
/// before this one go to the list, so that it is its turn. While they change places not everything can be read or done
/// at once, so what fails is tried again for a moment.
fn bring(w: &Wanted, act: impl Fn(&View) -> Result<()>) -> bool {
    let since = Instant::now();
    let mut wait = w.wait;
    let mut ready = None;
    while up() && since.elapsed() < Duration::from_secs(8) {
        let now = views().unwrap_or_default();
        if let Some(v) = now.iter().find(|v| v.shown.is(&w.note)) {
            if Instant::now() >= *ready.get_or_insert_with(|| Instant::now() + wait) && act(v).is_ok() {
                return true;
            }
        }
        if ready.is_some_and(|r| Instant::now() > r + Duration::from_secs(1)) {
            return false;
        }
        if ready.is_none() {
            wait = COMING;
            let (stay, go): (Vec<_>, Vec<_>) = now.iter().filter(|v| !v.shown.words.is_empty()).partition(|v| w.keep.iter().any(|k| v.shown.is(k)));
            if go.is_empty() && !stay.is_empty() {
                return false;
            }
            go.into_iter().for_each(View::send_away);
        }
        sleep(Duration::from_millis(60));
    }
    false
}
/// Press one of its buttons, after writing `text` in its field. Windows tells the program that sent it, as if it had
/// been done there.
pub fn press(w: &Wanted, button: &str, text: Option<&str>) -> bool {
    bring(w, |v| {
        let (_, b) = v.buttons.iter().find(|b| b.0 == button).ok_or_else(Error::empty)?;
        if let (Some(e), Some(t)) = (&v.field, text) {
            unsafe { old(e)?.SetValue(&HSTRING::from(t))? };
        }
        unsafe { old(b)?.DoDefaultAction() }
    })
}
/// Click the notification itself. The only way to one of a program that Windows cannot call, such as its own that asks what
/// to do with a device.
pub fn click(w: &Wanted) -> bool {
    bring(w, |v| unsafe { old(v.body.as_ref().ok_or_else(Error::empty)?)?.DoDefaultAction() })
}
/// Somebody is writing an answer. Windows keeps a notification for as long as there is something in its field.
pub fn hold(w: &Wanted) -> bool {
    bring(w, |v| unsafe { old(v.field.as_ref().ok_or_else(Error::empty)?)?.SetValue(w!(" ")) })
}
/// Others wait for their turn, and Windows makes their sound only then. One that nothing can be done with makes way as
/// soon as it has been heard.
pub fn pass(n: &Note) {
    sleep(COMING);
    views().unwrap_or_default().iter().filter(|v| v.shown.is(n) && v.shown.offer == Offer::default()).for_each(View::send_away);
}
/// Nobody is any more: it goes to the list, where it would have been long ago.
pub fn release(n: &Note) {
    views().unwrap_or_default().iter().filter(|v| v.shown.is(n)).for_each(View::send_away);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::UI::Notifications::*;

    #[test]
    #[ignore = "shows a notification"]
    fn a_click_reaches_a_program_that_windows_cannot_call() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(h!(r#"<toast><visual><binding template="ToastText02"><text id="1">Smooth</text><text id="2">click</text></binding></visual></toast>"#)).unwrap();
        let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
        let (say, heard) = std::sync::mpsc::channel();
        toast
            .Activated(&TypedEventHandler::new(move |_, _| {
                let _ = say.send(());
                Ok(())
            }))
            .unwrap();
        let from = h!(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe");
        ToastNotificationManager::CreateToastNotifierWithId(from).unwrap().Show(&toast).unwrap();
        sleep(Duration::from_millis(1500));
        let note = Note {
            id: 0,
            app: String::new(),
            aumid: String::new(),
            title: "Smooth".into(),
            body: "click".into(),
            at: 0,
            face: None,
            lasts: Default::default(),
            offer: Default::default(),
            later: Default::default(),
            said: vec![],
        };
        assert!(click(&Wanted { note, wait: COMING, keep: vec![] }));
        assert!(heard.recv_timeout(Duration::from_secs(3)).is_ok());
    }
}
