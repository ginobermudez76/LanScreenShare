//! Minimal C-ABI entry points exported from `cdylib` / `staticlib` for `dart:ffi`.
//!
//! Only four symbols cross the C boundary:
//! - [`lss_ffi_alloc`] / [`lss_ffi_dealloc`] for UTF-8 request buffers;
//! - [`lss_ffi_call_json`] for synchronous JSON-RPC dispatch into [`crate::rpc`];
//! - [`lss_ffi_free_string`] to release the NUL-terminated UTF-8 response.

use std::ffi::{CStr, CString, c_char};
use std::ptr;

use crate::rpc::dispatch_json_command;

/// Allocates a zeroed buffer of `len` bytes owned by the caller until [`lss_ffi_dealloc`].
#[allow(unsafe_code)] // C-ABI exported symbol name
#[unsafe(no_mangle)]
pub extern "C" fn lss_ffi_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return ptr::null_mut();
    }
    let mut buffer = vec![0_u8; len].into_boxed_slice();
    let raw = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    raw
}

/// Releases a buffer previously allocated by [`lss_ffi_alloc`].
///
/// # Safety
///
/// `ptr` must have been returned by [`lss_ffi_alloc`] with the exact same `len`
/// and must not be used after this call.
#[allow(unsafe_code)] // C-ABI memory release paired with lss_ffi_alloc
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lss_ffi_dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice = ptr::slice_from_raw_parts_mut(ptr, len);
    unsafe {
        drop(Box::from_raw(slice));
    }
}

/// Dispatches a NUL-terminated UTF-8 JSON command and returns a newly allocated
/// NUL-terminated UTF-8 JSON response string.
///
/// Caller must release the returned pointer with [`lss_ffi_free_string`].
///
/// # Safety
///
/// `request_json` must be a valid, NUL-terminated UTF-8 C string pointer or null.
#[allow(unsafe_code)] // C-ABI string boundary
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lss_ffi_call_json(request_json: *const c_char) -> *mut c_char {
    if request_json.is_null() {
        return to_c_string(r#"{"ok":false,"error":"null_request"}"#);
    }
    let c_str = unsafe { CStr::from_ptr(request_json) };
    let response = match c_str.to_str() {
        Ok(input) => dispatch_json_command(input),
        Err(_) => r#"{"ok":false,"error":"invalid_utf8"}"#.to_owned(),
    };
    to_c_string(&response)
}

/// Releases a C string previously returned by [`lss_ffi_call_json`].
///
/// # Safety
///
/// `ptr` must have been returned by [`lss_ffi_call_json`] and not yet freed.
#[allow(unsafe_code)] // C-ABI CString reclamation
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lss_ffi_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        drop(CString::from_raw(ptr));
    }
}

fn to_c_string(text: &str) -> *mut c_char {
    CString::new(text)
        .or_else(|_| CString::new(r#"{"ok":false,"error":"interior_nul"}"#))
        .map_or(ptr::null_mut(), CString::into_raw)
}
