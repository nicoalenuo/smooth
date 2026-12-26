//! Do not disturb, the one of Windows itself. Windows has no documented way to it: this is what its own switch uses.
use crate::util::{take, thread};
use crate::Post;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuietHoursSettings: IUnknown {
    fn profile(&self, id: *mut PWSTR) -> HRESULT;
    fn set_profile(&self, id: PCWSTR) -> HRESULT;
}
const SETTINGS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const OFF: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
const ON: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");

/// The state Windows announces to whoever asked, and its value while only what matters gets through. While something
/// covers the screen it is 2 by itself; that is no choice of the user, and the shell looks for such windows on its own.
const STATE: u64 = 0x0D83_063E_A3BF_1C75;
const PRIORITY: u32 = 1;

/// So that the last answer is also the newest.
static ASKING: Mutex<()> = Mutex::new(());

fn chosen(s: &IQuietHoursSettings) -> Option<bool> {
    let mut id = PWSTR::null();
    unsafe { s.profile(&mut id) }.ok().ok()?;
    let id = take(id);
    (!id.is_empty()).then(|| id != unsafe { OFF.to_string() }.unwrap_or_default())
}
fn settings() -> Result<IQuietHoursSettings> {
    unsafe { CoCreateInstance(&SETTINGS, None, CLSCTX_ALL) }
}

/// Say whether it is on, now and each time that changes.
pub fn watch(post: Post<bool>) {
    crate::wnf::watch(STATE, move |value| {
        let post = post.clone();
        thread("quiet", move || {
            let _one = ASKING.lock();
            post(value == PRIORITY || settings().ok().and_then(|s| chosen(&s)).unwrap_or(false));
        });
    });
}
pub fn set(on: bool) {
    let _ = settings().map(|s| unsafe {
        // A schedule of Windows may have turned it on without a choice of the user. Making one ends that.
        if !on && chosen(&s) == Some(false) {
            let _ = s.set_profile(ON);
        }
        let _ = s.set_profile(if on { ON } else { OFF });
    });
}
