//! States that Windows announces to its own parts. There is no documented way to them.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

type Tell = Box<dyn Fn(u32) + Send + Sync>;
type Told = unsafe extern "system" fn(u64, u32, *const c_void, *const c_void, *const u32, u32) -> i32;
type Subscribe = unsafe extern "system" fn(*mut *mut c_void, u64, u32, Told, *const c_void, *const c_void, u32, u32) -> i32;

unsafe extern "system" fn told(_: u64, _: u32, _: *const c_void, tell: *const c_void, value: *const u32, size: u32) -> i32 {
    unsafe {
        let value = if size >= 4 && !value.is_null() { value.read_unaligned() } else { 0 };
        (*(tell as *const Tell))(value);
    }
    0
}

/// Say what the state is, now and each time that changes, for as long as the program runs. Windows calls; nothing asks
/// again and again. It waits for `tell`, which has to be quick. Says whether that works.
pub fn watch(state: u64, tell: impl Fn(u32) + Send + Sync + 'static) -> bool {
    unsafe {
        let Some(f) = GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|m| GetProcAddress(m, s!("RtlSubscribeWnfStateChangeNotification"))) else { return false };
        let subscribe: Subscribe = std::mem::transmute(f);
        let tell: Box<Tell> = Box::new(Box::new(tell));
        let mut of = std::ptr::null_mut();
        subscribe(&mut of, state, 0, told, Box::into_raw(tell) as _, std::ptr::null(), 0, 0) >= 0
    }
}
