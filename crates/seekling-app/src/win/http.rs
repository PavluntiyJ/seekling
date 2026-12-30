//! Reads one page over HTTPS.

use seekling_native::wide;
use std::ffi::c_void;
use std::ptr::null;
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

/// Reads one page as a program of this name. Nothing if anything goes wrong or `quit` says so meanwhile.
pub fn get(agent: &str, host: &str, path: &str, quit: impl Fn() -> bool) -> Option<Vec<u8>> {
    let (agent, host, path, verb) = (wide(agent), wide(host), wide(path), wide("GET"));
    // SAFETY: every text ends in a zero, the handles are open, and the buffer is as long as it is said to be. The three handles are closed
    // from last to first.
    unsafe {
        // The proxy that Windows is set to use. The name says which program asks, but not which version or whose.
        let s = Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(s.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE);
        let c = Handle::new(WinHttpConnect(s.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        // This checks the certificate and follows no way back to plain HTTP.
        let secure = WINHTTP_FLAG_SECURE;
        let r = Handle::new(WinHttpOpenRequest(c.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), secure))?;
        if WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0 {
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
                return Some(out);
            }
            out.extend(&b[..(n as usize).min(b.len())]);
        }
        None
    }
}
