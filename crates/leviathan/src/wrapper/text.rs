//! String helpers for the fixed-size C strings VST3 uses.

use std::ffi::c_char;
use vst3::Steinberg::Vst::TChar;

/// Copies `src` into a NUL-terminated 8-bit string, cutting it to fit.
pub fn copy_cstr(src: &str, dst: &mut [c_char]) {
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    for (d, s) in dst.iter_mut().zip(&bytes[..n]) {
        *d = *s as c_char;
    }
    if let Some(end) = dst.get_mut(n) {
        *end = 0;
    }
}

/// Copies `src` into a NUL-terminated UTF-16 string, cutting it to fit.
pub fn copy_wstr(src: &str, dst: &mut [TChar]) {
    let room = dst.len().saturating_sub(1);
    let mut n = 0;
    for (d, s) in dst.iter_mut().take(room).zip(src.encode_utf16()) {
        *d = s as TChar;
        n += 1;
    }
    if let Some(end) = dst.get_mut(n) {
        *end = 0;
    }
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
/// `ptr` must point to a NUL-terminated UTF-16 string.
pub unsafe fn read_wstr(ptr: *const TChar) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *ptr.add(len) != 0 && len < 4096 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len))
}
