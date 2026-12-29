//! Fetching documents.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url).map(|b| String::from_utf8_lossy(&b).into_owned())
}
fn fetch(url: &str) -> Result<Vec<u8>> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let path = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0) as usize));
        ask(&host, u.nPort, &path, None)
    }
}
/// Ask a program on this computer, which is the only place where a request may go unencrypted. `key`: what it knows us by, if
/// it wants that.
pub fn local(port: u16, path: &str, key: &str) -> Result<String> {
    let key = if key.is_empty() { String::new() } else { format!("Authorization: Bearer {key}") };
    ask(h!("127.0.0.1"), port, &HSTRING::from(path), Some(&key)).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// `local`: the headers for a program on this computer.
fn ask(host: &HSTRING, port: u16, path: &HSTRING, local: Option<&str>) -> Result<Vec<u8>> {
    unsafe {
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, if local.is_some() { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY }, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        // Some hosts have an IPv6 address that never answers. Without this the other one is tried only when the time is up.
        let _ = WinHttpSetOption(Some(s.0), WINHTTP_OPTION_IPV6_FAST_FALLBACK, Some(&1u32.to_ne_bytes()));
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, host, port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), path, None, None, std::ptr::null(), if local.is_some() { WINHTTP_OPEN_REQUEST_FLAGS(0) } else { WINHTTP_FLAG_SECURE }))?;
        let headers: Vec<u16> = local.unwrap_or_default().encode_utf16().collect();
        WinHttpSendRequest(r.0, Some(&headers).filter(|h| !h.is_empty()).map(|h| h.as_slice()), None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(HRESULT(0x8019_0000u32 as i32 | code as i32), format!("HTTP {code}")));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > LIMIT {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "needs the network"]
    fn a_host_with_a_dead_address_answers_all_the_same() {
        let t = std::time::Instant::now();
        let r = get("https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&name=Madrid");
        println!("{:?} {:?}", t.elapsed(), r.as_ref().map(|x| x.len()));
        assert!(r.is_ok_and(|x| x.contains("Madrid")) && t.elapsed().as_secs() < 5);
    }
}
