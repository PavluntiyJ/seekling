//! Reads one page over HTTPS.

use seekling_native::{until_zero, wide};
use std::ffi::c_void;
use std::ptr::null;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

/// More than any answer has.
const MAX_ANSWER: usize = 4_194_304;
/// Quitting waits for a request that is under way, so none may take long. In milliseconds.
const PATIENCE: i32 = 3000;

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Option<Handle> {
        (!h.is_null()).then_some(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and nobody else has it.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// What came of asking for a page.
#[derive(Debug, PartialEq, Eq)]
pub enum Got {
    Page(Vec<u8>),
    /// The server answered with this status instead.
    Refused(u32),
    /// The server's address could not be found, as without a network, so it was not asked.
    Unreached,
    /// Something went wrong after that, or `quit` said so.
    Failed,
}

/// The path on this server that a page has moved to. No other server is asked, whatever the answer says.
pub fn moved_to<'a>(place: &'a str, host: &str) -> Option<&'a str> {
    let path = match place.get(..8 + host.len()) {
        Some(start) if start.eq_ignore_ascii_case(&format!("https://{host}")) => &place[start.len()..],
        _ => place,
    };
    (path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')).then_some(path)
}

/// Reads one page as a program of this name, unless `quit` says so meanwhile. If it has moved on the same server, it is read there.
pub fn get(agent: &str, host: &str, path: &str, quit: impl Fn() -> bool) -> Got {
    let (mut out, mut place) = (Got::Failed, String::new());
    read(agent, host, path, &quit, &mut out, &mut place);
    if let Got::Refused(301 | 302 | 307 | 308) = out
        && let Some(path) = moved_to(&place, host)
        && !quit()
    {
        out = Got::Failed;
        read(agent, host, path, &quit, &mut out, &mut String::new());
    }
    out
}

/// Does the work of `get` once. Nothing means that `got` says why, and `place` where the page is now, if it has moved.
fn read(agent: &str, host: &str, path: &str, quit: impl Fn() -> bool, got: &mut Got, place: &mut String) -> Option<()> {
    let (agent, host, path, verb) = (wide(agent), wide(host), wide(path), wide("GET"));
    // SAFETY: every text ends in a zero, the handles are open, and the buffer is as long as it is said to be. The three handles are closed
    // from last to first.
    unsafe {
        // The proxy that Windows is set to use. The name says which program asks, but not which version or whose.
        let s = Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(s.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE);
        let c = Handle::new(WinHttpConnect(s.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        // This checks the certificate.
        let secure = WINHTTP_FLAG_SECURE;
        let r = Handle::new(WinHttpOpenRequest(c.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), secure))?;
        // Nothing that a server could know the program by the next time.
        let off = WINHTTP_DISABLE_COOKIES;
        if WinHttpSetOption(r.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const off).cast(), size_of::<u32>() as u32) == 0 {
            return None;
        }
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        if WinHttpSetOption(r.0, WINHTTP_OPTION_REDIRECT_POLICY, (&raw const never).cast(), size_of::<u32>() as u32) == 0 {
            return None;
        }
        if WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0 {
            if GetLastError() == ERROR_WINHTTP_NAME_NOT_RESOLVED {
                *got = Got::Unreached;
            }
            return None;
        }
        if WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0 {
            return None;
        }
        // The page of an error says nothing about versions.
        let (mut status, mut len) = (0u32, size_of::<u32>() as u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        if WinHttpQueryHeaders(r.0, what, null(), (&raw mut status).cast(), &mut len, std::ptr::null_mut()) == 0 {
            return None;
        }
        if status != 200 {
            *got = Got::Refused(status);
            let mut b = [0u16; 1024];
            let mut len = size_of_val(&b) as u32;
            if WinHttpQueryHeaders(r.0, WINHTTP_QUERY_LOCATION, null(), b.as_mut_ptr().cast(), &mut len, std::ptr::null_mut()) != 0 {
                *place = until_zero(&b);
            }
            return None;
        }
        let mut out = Vec::new();
        let mut b = [0u8; 16384];
        while out.len() < MAX_ANSWER {
            let mut n = 0;
            if quit() || WinHttpReadData(r.0, b.as_mut_ptr().cast(), b.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                *got = Got::Page(out);
                return Some(());
            }
            out.extend(&b[..(n as usize).min(b.len())]);
        }
        None
    }
}
