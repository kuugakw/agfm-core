//! Optional C ABI preview over the JSON protocol of `agfm-core-protocol`.
//!
//! The ABI is deliberately small: open a full or token-scoped engine, submit one JSON
//! request string, free the returned JSON string and the engine. It is not a sandbox;
//! see `include/agfm_core_ffi.h` and `README.md` for ownership and thread rules.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;

use agfm_core_protocol::{EngineMemory, ScopedEngineMemory, PROTOCOL_VERSION};

/// Opaque C handle. A host must only create it via an `agfm_*_open` function and
/// release it with `agfm_engine_free`.
pub struct AgfmEngine {
    mode: EngineMode,
}

enum EngineMode {
    Full(EngineMemory),
    Scoped(ScopedEngineMemory),
}

const FFI_ENCODING_ERROR: &str =
    "{\"ok\":false,\"error\":\"FFI response could not be encoded as a C string\"}";
const FFI_PANIC_ERROR: &str = "{\"ok\":false,\"error\":\"FFI call panicked\"}";

fn error_json(message: impl AsRef<str>) -> String {
    serde_json::json!({"ok": false, "error": message.as_ref()}).to_string()
}

fn into_c_string(text: String) -> *mut c_char {
    match CString::new(text) {
        Ok(value) => value.into_raw(),
        Err(_) => CString::new(FFI_ENCODING_ERROR)
            .expect("constant error JSON has no NUL")
            .into_raw(),
    }
}

unsafe fn write_out_error(out_error: *mut *mut c_char, message: String) {
    if !out_error.is_null() {
        // SAFETY: the caller supplied a writable `char**` for this call.
        unsafe { out_error.write(into_c_string(message)) };
    }
}

unsafe fn path_from_ptr(path: *const c_char) -> Result<PathBuf, String> {
    if path.is_null() {
        return Err("workspace path pointer is null".to_string());
    }
    // SAFETY: the caller promises a NUL-terminated C string for the duration of the call.
    let text = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|err| format!("workspace path is not valid UTF-8: {err}"))?;
    Ok(PathBuf::from(text))
}

/// Return the protocol version understood by this build.
#[no_mangle]
pub extern "C" fn agfm_protocol_version() -> u32 {
    PROTOCOL_VERSION
}

/// Open a full-privilege engine for an existing or new workspace.
///
/// On success returns a non-null handle and leaves `*out_error` untouched at NULL.
/// On failure returns NULL and, when `out_error` is non-null, writes a newly allocated
/// NUL-terminated UTF-8 error string that must be released with `agfm_string_free`.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string for this call, and
/// `out_error` must be null or a valid writable `char *` slot.
#[no_mangle]
pub unsafe extern "C" fn agfm_engine_open(
    path: *const c_char,
    out_error: *mut *mut c_char,
) -> *mut AgfmEngine {
    if !out_error.is_null() {
        // SAFETY: `out_error` is caller-provided output storage.
        unsafe { out_error.write(ptr::null_mut()) };
    }
    let created = catch_unwind(AssertUnwindSafe(|| -> Result<*mut AgfmEngine, String> {
        let path = unsafe { path_from_ptr(path) }?;
        let engine = EngineMemory::open(path).map_err(|err| err.to_string())?;
        Ok(Box::into_raw(Box::new(AgfmEngine {
            mode: EngineMode::Full(engine),
        })))
    }));
    match created {
        Ok(Ok(engine)) => engine,
        Ok(Err(message)) => {
            unsafe { write_out_error(out_error, message) };
            ptr::null_mut()
        }
        Err(_) => {
            unsafe { write_out_error(out_error, FFI_PANIC_ERROR.to_string()) };
            ptr::null_mut()
        }
    }
}

/// Open a token-scoped engine. The token is checked on open and again for every request.
///
/// Ownership and error behavior match [`agfm_engine_open`].
///
/// # Safety
/// `path` and `token` must be null or point to valid NUL-terminated C strings for this
/// call, and `out_error` must be null or a valid writable `char *` slot.
#[no_mangle]
pub unsafe extern "C" fn agfm_scoped_engine_open(
    path: *const c_char,
    token: *const c_char,
    out_error: *mut *mut c_char,
) -> *mut AgfmEngine {
    if !out_error.is_null() {
        // SAFETY: `out_error` is caller-provided output storage.
        unsafe { out_error.write(ptr::null_mut()) };
    }
    let created = catch_unwind(AssertUnwindSafe(|| -> Result<*mut AgfmEngine, String> {
        let path = unsafe { path_from_ptr(path) }?;
        if token.is_null() {
            return Err("capability token pointer is null".to_string());
        }
        // SAFETY: the caller promises a NUL-terminated C string for the call.
        let token = unsafe { CStr::from_ptr(token) }
            .to_str()
            .map_err(|err| format!("capability token is not valid UTF-8: {err}"))?;
        let engine = ScopedEngineMemory::open(path, token).map_err(|err| err.to_string())?;
        Ok(Box::into_raw(Box::new(AgfmEngine {
            mode: EngineMode::Scoped(engine),
        })))
    }));
    match created {
        Ok(Ok(engine)) => engine,
        Ok(Err(message)) => {
            unsafe { write_out_error(out_error, message) };
            ptr::null_mut()
        }
        Err(_) => {
            unsafe { write_out_error(out_error, FFI_PANIC_ERROR.to_string()) };
            ptr::null_mut()
        }
    }
}

/// Execute one JSON protocol request and return a newly allocated NUL-terminated JSON response.
///
/// `out_len`, when non-null, receives the response length in bytes excluding the final NUL.
/// The returned pointer must be released with `agfm_string_free`, including error responses.
/// FFI misuse (NULL handle / request or invalid UTF-8 request) returns a simple
/// `{"ok":false,"error":"..."}` JSON string rather than a protocol envelope. This function
/// returns NULL only if an unexpected allocator failure aborts the process (never for a
/// normal protocol error).
///
/// # Safety
/// `engine` must be null or a live handle from an open function that is not used
/// concurrently or after being freed. `request` must be null or point to a valid
/// NUL-terminated C string for this call, and `out_len` must be null or a valid writable
/// `size_t` slot.
#[no_mangle]
pub unsafe extern "C" fn agfm_engine_execute_json(
    engine: *mut AgfmEngine,
    request: *const c_char,
    out_len: *mut usize,
) -> *mut c_char {
    if !out_len.is_null() {
        // SAFETY: `out_len` is caller-provided output storage.
        unsafe { out_len.write(0) };
    }
    let response = catch_unwind(AssertUnwindSafe(|| -> String {
        if engine.is_null() {
            return error_json("engine handle is null");
        }
        if request.is_null() {
            return error_json("request pointer is null");
        }
        // SAFETY: the caller promises a NUL-terminated request for the duration of the call.
        let request = match unsafe { CStr::from_ptr(request) }.to_str() {
            Ok(request) => request,
            Err(err) => return error_json(format!("request is not valid UTF-8: {err}")),
        };
        // SAFETY: non-null handle comes from Box::into_raw in an open function and the host
        // must not call concurrently on the same handle (documented in README).
        let engine = unsafe { &mut *engine };
        match &mut engine.mode {
            EngineMode::Full(engine) => engine.execute_json(request),
            EngineMode::Scoped(engine) => engine.execute_json(request),
        }
    }))
    .unwrap_or_else(|_| FFI_PANIC_ERROR.to_string());
    if !out_len.is_null() {
        // SAFETY: `out_len` is caller-provided output storage.
        unsafe { out_len.write(response.len()) };
    }
    into_c_string(response)
}

/// Release an engine handle. Passing NULL is a no-op.
///
/// # Safety
/// `engine` must be null or a handle returned by an open function that has not already
/// been freed.
#[no_mangle]
pub unsafe extern "C" fn agfm_engine_free(engine: *mut AgfmEngine) {
    if engine.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: non-null handle must have come from one of the open functions.
        unsafe { drop(Box::from_raw(engine)) };
    }));
}

/// Release a string returned by this library. Passing NULL is a no-op.
///
/// # Safety
/// `text` must be null or a pointer returned by this library that has not already been
/// freed.
#[no_mangle]
pub unsafe extern "C" fn agfm_string_free(text: *mut c_char) {
    if text.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: non-null string must have come from this library.
        unsafe { drop(CString::from_raw(text)) };
    }));
}
