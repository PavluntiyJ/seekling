//! Values of the user's own part of the registry.

use seekling_native::{until_zero, wide};
use std::ffi::c_void;
use windows_sys::Win32::System::Registry::*;

/// Reads a value of one kind. The number of bytes, or nothing.
fn read(key: &str, name: &str, kind: REG_ROUTINE_FLAGS, to: *mut c_void, room: usize) -> Option<usize> {
    let mut n = room as u32;
    // SAFETY: every caller gives as much room as it says, and both texts end in a zero.
    let e = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, std::ptr::null_mut(), to, &mut n) };
    (e == 0).then_some(n as usize)
}

pub fn registry_number(key: &str, name: &str) -> Option<u32> {
    let mut out = 0u32;
    read(key, name, RRF_RT_REG_DWORD, (&raw mut out).cast(), 4).map(|_| out)
}

/// A text of up to 2047 units.
pub fn registry_text(key: &str, name: &str) -> Option<String> {
    let mut b = [0u16; 2048];
    read(key, name, RRF_RT_REG_SZ, b.as_mut_ptr().cast(), size_of_val(&b)).map(|_| until_zero(&b))
}

/// Up to 4096 bytes.
pub fn registry_bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    let mut b = vec![0u8; 4096];
    let n = read(key, name, RRF_RT_REG_BINARY, b.as_mut_ptr().cast(), b.len())?;
    b.truncate(n);
    Some(b)
}

fn put(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> bool {
    // SAFETY: there are as many bytes as the call is told, and both texts end in a zero.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, data.as_ptr().cast(), data.len() as u32) == 0
    }
}

/// Writes a text, and makes the key if it isn't there.
pub fn set_registry_text(key: &str, name: &str, text: &str) -> bool {
    put(key, name, REG_SZ, &crate::names::text_bytes(text))
}

pub fn delete_registry_value(key: &str, name: &str) {
    // SAFETY: both texts end in a zero.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

#[cfg(test)]
pub fn set_registry_bytes(key: &str, name: &str, data: &[u8]) -> bool {
    put(key, name, REG_BINARY, data)
}
#[cfg(test)]
pub fn delete_registry_key(key: &str) {
    assert!(key.len() > 10);
    // SAFETY: the text ends in a zero.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
}
