//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{self, face, lasts, later, lines, offer, Answer, Face, Lasts, Offer};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    pub lasts: Lasts,
    /// What can be done with it while Windows shows it, and afterwards.
    pub offer: Offer,
    pub later: Offer,
    /// All that was said in a chat and not read yet, the newest at the end, if it is more than what the body says.
    pub said: Vec<String>,
}
impl Note {
    pub fn from_phone(&self) -> bool {
        self.id >= smooth_core::phone::FIRST
    }
    /// Is it in the list of Windows? Our own messages are not, nor are those of the phone.
    pub fn in_windows(&self) -> bool {
        self.id != 0 && !self.from_phone()
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
    /// The answer to one with this title was not sent.
    Unsent(String),
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Look,
    /// All of these before the next look, or those still to go would come back for a moment.
    Remove(Vec<u32>),
    Clear,
}

/// How many there are in the list of Windows. It is announced whenever one comes or goes, shown or not.
const COUNT: u64 = 0x0D83_063E_A3BC_1035;
/// When something is still missing, or there is no other way to hear of news.
const SOON: Duration = Duration::from_millis(1500);

fn list() -> Option<Db> {
    Db::open(&folder()?.join("wpndatabase.db"))
}
/// Its original text, who sent it, when, and the name it has there.
fn one(db: &Db, id: u32) -> Option<Option<[String; 4]>> {
    const ONE: &CStr =
        c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime, n.Tag FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    Some(db.rows(ONE, id as i64)?.pop().and_then(|r| r.try_into().ok()))
}
/// What it comes down to when somebody does something with a notification in the list. See `toast::answer`.
pub fn answer(id: u32, button: Option<&str>, text: &str) -> Option<Answer> {
    let [xml, sender, _, name] = one(&list()?, id)??;
    Some(match toast::answer(&xml, button, text)? {
        Answer::Tell(to, with) if button.is_none() && to.is_empty() && crate::apps::activator(&sender).is_some_and(|c| by_name(&c)) => Answer::Tell(toast::click_on(&name).unwrap_or_default(), with),
        a => a,
    })
}
/// Does this program go by the names of its notifications? Electron writes this about each that it registers.
fn by_name(whom: &GUID) -> bool {
    crate::util::reg_text(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{{{whom:?}}}"), "").is_some_and(|name| name == "Electron Notification Activator")
}
/// Tell the program that sent a notification what was done with it, the way Windows does. It is started if need be, so
/// this may take a while. `false`: there is nobody to tell.
pub fn tell(sender: &str, to: &str, with: &[(String, String)]) -> bool {
    crate::apps::activator(sender).is_some_and(|c| tell_to(&c, sender, to, with).is_ok())
}
fn tell_to(whom: &GUID, sender: &str, to: &str, with: &[(String, String)]) -> Result<()> {
    let with: Vec<_> = with.iter().map(|(k, v)| (HSTRING::from(k), HSTRING::from(v))).collect();
    let with: Vec<_> = with.iter().map(|(k, v)| NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(k.as_ptr()), Value: PCWSTR(v.as_ptr()) }).collect();
    unsafe {
        let program: INotificationActivationCallback = CoCreateInstance(whom, None, CLSCTX_LOCAL_SERVER)?;
        // It may want to come forward.
        let _ = CoAllowSetForegroundWindow(&program, None);
        program.Activate(&HSTRING::from(sender), &HSTRING::from(to), &with)
    }
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    let db = list()?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at, _]) = one(&db, *id)? else { continue };
        let (mut lines, offer) = (lines(&xml), offer(&xml));
        let later = if offer == Offer::default() { Offer::default() } else { later(&xml, crate::apps::activator(&sender).is_some()) };
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            lasts: lasts(&xml),
            later,
            said: vec![],
            offer,
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        lasts: Lasts::default(),
        offer: Offer::default(),
        later: Offer::default(),
        said: vec![],
    })
}

fn folder() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications"))
}
pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        // Now, so that the first notification does not have to wait for it.
        crate::apps::activator("");
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // Those the user got rid of. Windows may go on listing them for a while, or for good.
        let mut gone: HashSet<u32> = HashSet::new();
        // The change event only works for packaged apps. Without the count all there is left is to look all the time.
        let counted = crate::wnf::watch(COUNT, move |_| drop(own.send(Cmd::Look)));
        let calm = if counted { Duration::from_secs(60) } else { SOON };
        let mut soon = true;
        loop {
            match rx.recv_timeout(if std::mem::take(&mut soon) { SOON } else { calm }) {
                Ok(Cmd::Remove(ids)) => {
                    for id in &ids {
                        let _ = l.RemoveNotification(*id);
                    }
                    gone.extend(ids);
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    // Only what was there to be seen: one that came just now is news.
                    gone.extend(last.iter().map(|n| n.id));
                }
                Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            if !allowed(l.GetAccessStatus()) {
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            // Forgotten along with Windows, which may use the number again.
            gone.retain(|id| ids.contains(id));
            if seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    soon = true;
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            soon = late > 0;
            looked = if late == 0 { ids } else { vec![] };
            now.retain(|n| !(gone.contains(&n.id) || n.title.is_empty() && n.body.is_empty()));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Notifications::INotificationActivationCallback_Impl;
    static HEARD: Mutex<Vec<String>> = Mutex::new(vec![]);
    #[implement(INotificationActivationCallback)]
    struct Program;
    impl INotificationActivationCallback_Impl for Program_Impl {
        fn Activate(&self, sender: &PCWSTR, to: &PCWSTR, with: *const NOTIFICATION_USER_INPUT_DATA, n: u32) -> Result<()> {
            let mut heard = HEARD.lock().unwrap();
            unsafe {
                heard.extend([sender.to_string()?, to.to_string()?]);
                for i in 0..n as usize {
                    heard.extend([(*with.add(i)).Key.to_string()?, (*with.add(i)).Value.to_string()?]);
                }
            }
            Ok(())
        }
    }
    #[implement(IClassFactory)]
    struct Maker;
    impl IClassFactory_Impl for Maker_Impl {
        fn CreateInstance(&self, _: Ref<IUnknown>, id: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
            unsafe { INotificationActivationCallback::from(Program).query(id, out).ok() }
        }
        fn LockServer(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
    }
    #[test]
    fn a_program_hears_what_was_done() {
        let me = GUID::from_u128(0x6f1d0a52_7c3e_4b77_9d0c_52b1f0a7c9e4);
        let with = [("r".to_string(), "Sí, a las 8".to_string())];
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            assert!(tell_to(&me, "a.b", "x", &with).is_err(), "nobody is there yet");
            let c = CoRegisterClassObject(&me, &IClassFactory::from(Maker), CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE).unwrap();
            tell_to(&me, "a.b", "send=7&x", &with).unwrap();
            tell_to(&me, "a.b", "", &[]).unwrap();
            CoRevokeClassObject(c).unwrap();
        }
        assert_eq!(*HEARD.lock().unwrap(), ["a.b", "send=7&x", "r", "Sí, a las 8", "a.b", ""]);
    }
    #[test]
    #[ignore = "reads what is on this PC"]
    fn who_can_be_told() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let all = crate::apps::all();
        let t = std::time::Instant::now();
        let told: Vec<_> = all.iter().take(20).map(|a| crate::apps::activator(&a.id)).collect();
        println!("{} us each", t.elapsed().as_micros() / told.len().max(1) as u128);
        for a in all.iter().filter(|a| crate::apps::activator(&a.id).is_some()) {
            println!("{} ({})", a.name, a.id);
        }
    }
}
