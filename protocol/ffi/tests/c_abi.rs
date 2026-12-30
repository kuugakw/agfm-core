use std::ffi::{c_char, CStr, CString};
use std::ptr;

use agfm_core::{AccessRight, GrantRequest, MemoryHub};
use agfm_core_ffi::{
    agfm_engine_execute_json, agfm_engine_free, agfm_engine_open, agfm_protocol_version,
    agfm_scoped_engine_open, agfm_string_free,
};
use serde_json::{json, Value};

unsafe fn take_string(ptr: *mut c_char, len: usize) -> String {
    assert!(!ptr.is_null(), "FFI returned a null JSON response");
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
    let text = std::str::from_utf8(bytes).unwrap().to_string();
    assert_eq!(unsafe { *ptr.add(len) }, 0);
    unsafe { agfm_string_free(ptr) };
    text
}

unsafe fn take_error(ptr: *mut c_char) -> String {
    assert!(!ptr.is_null(), "expected an allocated FFI error string");
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { agfm_string_free(ptr) };
    text
}

unsafe fn execute(engine: *mut agfm_core_ffi::AgfmEngine, request: &str) -> Value {
    let request = CString::new(request).unwrap();
    let mut len = 0usize;
    let output = unsafe { agfm_engine_execute_json(engine, request.as_ptr(), &mut len) };
    let text = unsafe { take_string(output, len) };
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("bad JSON: {err}\n{text}"))
}

#[test]
fn c_abi_full_handle_executes_json_and_releases_resources() {
    let dir = tempfile::tempdir().unwrap();
    let path = CString::new(dir.path().to_str().unwrap()).unwrap();
    assert_eq!(agfm_protocol_version(), 10);

    let mut error = ptr::null_mut();
    let engine = unsafe { agfm_engine_open(path.as_ptr(), &mut error) };
    assert!(!engine.is_null(), "open error={:?}", error);
    assert!(error.is_null());

    // 同一 workspace 的第二个句柄必须失败，并通过 C 字符串返回错误。
    let mut second_error = ptr::null_mut();
    let second = unsafe { agfm_engine_open(path.as_ptr(), &mut second_error) };
    assert!(second.is_null());
    let message = unsafe { take_error(second_error) };
    assert!(!message.is_empty());

    let status = unsafe {
        execute(
            engine,
            &json!({"protocol_version": 10, "op": "status"}).to_string(),
        )
    };
    assert_eq!(status["ok"], true, "status={status}");
    assert!(status["result"].is_object(), "status={status}");

    let invalid = unsafe { execute(engine, "{not-json") };
    assert_eq!(invalid["ok"], false);
    assert!(invalid["error"].is_object(), "invalid={invalid}");

    // FFI 误用返回可解析的 JSON 错误，而不是让宿主收到 NULL。
    let request = CString::new("{}").unwrap();
    let mut len = 0usize;
    let output = unsafe { agfm_engine_execute_json(ptr::null_mut(), request.as_ptr(), &mut len) };
    let misuse: Value = serde_json::from_str(&unsafe { take_string(output, len) }).unwrap();
    assert_eq!(misuse["ok"], false);
    assert!(misuse["error"].as_str().unwrap().contains("null"));

    unsafe { agfm_engine_free(engine) };
    unsafe { agfm_engine_free(ptr::null_mut()) };
    unsafe { agfm_string_free(ptr::null_mut()) };

    let mut null_path_error = ptr::null_mut();
    let missing = unsafe { agfm_engine_open(ptr::null(), &mut null_path_error) };
    assert!(missing.is_null());
    let message = unsafe { take_error(null_path_error) };
    assert!(message.contains("null"), "message={message}");
}

#[test]
fn c_abi_scoped_handle_checks_token_and_rejects_host_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = CString::new(dir.path().to_str().unwrap()).unwrap();
    let token = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.grant_capability(
            GrantRequest::new("ffi-scoped")
                .right(AccessRight::Read)
                .namespace("default"),
        )
        .unwrap()
        .token
    };
    let token = CString::new(token).unwrap();
    let mut error = ptr::null_mut();
    let engine = unsafe { agfm_scoped_engine_open(path.as_ptr(), token.as_ptr(), &mut error) };
    assert!(!engine.is_null(), "open error={:?}", error);
    assert!(error.is_null());

    let listed = unsafe {
        execute(
            engine,
            &json!({"protocol_version": 10, "op": "list_knowledge"}).to_string(),
        )
    };
    assert_eq!(listed["ok"], true, "listed={listed}");
    let denied = unsafe {
        execute(
            engine,
            &json!({"protocol_version": 10, "op": "status"}).to_string(),
        )
    };
    assert_eq!(denied["ok"], false, "denied={denied}");
    assert_eq!(denied["error"]["code"], "permission_denied");

    unsafe { agfm_engine_free(engine) };

    let bad_token = CString::new("not-a-real-token").unwrap();
    let mut bad_error = ptr::null_mut();
    let rejected =
        unsafe { agfm_scoped_engine_open(path.as_ptr(), bad_token.as_ptr(), &mut bad_error) };
    assert!(rejected.is_null());
    let message = unsafe { take_error(bad_error) };
    assert!(!message.is_empty());
}

#[test]
fn c_abi_misuse_branches_are_structured_and_optional_outputs_are_nullable() {
    let dir = tempfile::tempdir().unwrap();
    let path = CString::new(dir.path().to_str().unwrap()).unwrap();
    let engine = unsafe { agfm_engine_open(path.as_ptr(), ptr::null_mut()) };
    assert!(
        !engine.is_null(),
        "open must work without an error output slot"
    );

    // NULL request: FFI misuse returns simple JSON, fills out_len, and leaves the handle usable.
    let mut len = usize::MAX;
    let reply = unsafe { agfm_engine_execute_json(engine, ptr::null(), &mut len) };
    let null_request: Value = serde_json::from_str(&unsafe { take_string(reply, len) }).unwrap();
    assert_eq!(null_request["ok"], false, "{null_request}");
    assert!(null_request["error"].as_str().unwrap().contains("request"));

    // Invalid UTF-8 request: same misuse contract, without relying on CStr::from_ptr's UTF-8 view.
    let invalid_request = [0xff_u8, 0];
    let mut len = 0usize;
    let reply = unsafe {
        agfm_engine_execute_json(engine, invalid_request.as_ptr().cast::<c_char>(), &mut len)
    };
    let invalid_utf8: Value = serde_json::from_str(&unsafe { take_string(reply, len) }).unwrap();
    assert_eq!(invalid_utf8["ok"], false, "{invalid_utf8}");
    assert!(invalid_utf8["error"].as_str().unwrap().contains("UTF-8"));

    // out_len is optional. Read the NUL-terminated response directly, then release it normally.
    let status = CString::new(r#"{"protocol_version":10,"op":"status"}"#).unwrap();
    let reply = unsafe { agfm_engine_execute_json(engine, status.as_ptr(), ptr::null_mut()) };
    assert!(!reply.is_null());
    let status_reply: Value =
        serde_json::from_str(unsafe { CStr::from_ptr(reply) }.to_str().unwrap()).unwrap();
    assert_eq!(status_reply["ok"], true, "{status_reply}");
    unsafe { agfm_string_free(reply) };

    // A null handle with both optional outputs absent still produces an allocated JSON error.
    let reply = unsafe { agfm_engine_execute_json(ptr::null_mut(), ptr::null(), ptr::null_mut()) };
    assert!(!reply.is_null());
    let null_handle: Value =
        serde_json::from_str(unsafe { CStr::from_ptr(reply) }.to_str().unwrap()).unwrap();
    assert_eq!(null_handle["ok"], false, "{null_handle}");
    assert!(null_handle["error"].as_str().unwrap().contains("handle"));
    unsafe { agfm_string_free(reply) };

    // Scoped-open failures: absent token, non-UTF-8 token, and non-UTF-8 path.
    let mut error = ptr::null_mut();
    let missing_token = unsafe { agfm_scoped_engine_open(path.as_ptr(), ptr::null(), &mut error) };
    assert!(missing_token.is_null());
    assert!(unsafe { take_error(error) }.contains("token"));

    let bad_token = [0xff_u8, 0];
    let mut error = ptr::null_mut();
    let invalid_token = unsafe {
        agfm_scoped_engine_open(
            path.as_ptr(),
            bad_token.as_ptr().cast::<c_char>(),
            &mut error,
        )
    };
    assert!(invalid_token.is_null());
    assert!(unsafe { take_error(error) }.contains("UTF-8"));

    let bad_path = [0xff_u8, 0];
    let mut error = ptr::null_mut();
    let invalid_path = unsafe { agfm_engine_open(bad_path.as_ptr().cast::<c_char>(), &mut error) };
    assert!(invalid_path.is_null());
    assert!(unsafe { take_error(error) }.contains("UTF-8"));

    // Error text is optional even on failure; no writable out_error slot is required.
    let invalid_path_without_error =
        unsafe { agfm_engine_open(bad_path.as_ptr().cast::<c_char>(), ptr::null_mut()) };
    assert!(invalid_path_without_error.is_null());

    unsafe { agfm_engine_free(engine) };
}
