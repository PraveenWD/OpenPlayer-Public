//! Small C ABI for native clients. Callers own each returned JSON string.
use std::ffi::{CStr, CString, c_char};

/// # Safety
/// A non-null request must point to a NUL-terminated string valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn op_catalog_request(input: *const c_char) -> *mut c_char {
    if input.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the input is borrowed only until this call returns.
    let text = unsafe { CStr::from_ptr(input) };
    let Ok(text) = text.to_str() else {
        return std::ptr::null_mut();
    };
    CString::new(crate::bridge::execute(text))
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Pass a result pointer from op_catalog_request once, or pass NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn op_catalog_free(reply: *mut c_char) {
    if !reply.is_null() {
        // SAFETY: ownership transfers back to Rust exactly once.
        unsafe { drop(CString::from_raw(reply)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn call(input: Value) -> Value {
        let body = CString::new(input.to_string()).unwrap();
        // SAFETY: body remains alive and the reply is freed after decoding.
        unsafe {
            let reply = op_catalog_request(body.as_ptr());
            assert!(!reply.is_null());
            let bytes = CStr::from_ptr(reply).to_bytes();
            let value: Value = serde_json::from_slice(bytes).unwrap();
            op_catalog_free(reply);
            value
        }
    }

    #[test]
    fn ffi_preserves_unicode_tracks_and_watch_history() {
        // SAFETY: the byte literal is a NUL-terminated string with invalid UTF-8.
        unsafe {
            assert!(op_catalog_request(std::ptr::null()).is_null());
            assert!(op_catalog_request(c"\xff".as_ptr()).is_null());
            op_catalog_free(std::ptr::null_mut());
        }
        assert!(call(json!({"cmd":"list"}))["error"].is_string());
        assert_eq!(call(json!({"cmd":"open","path":":memory:"})), json!({}));
        assert!(call(json!({"cmd":"open","path":"other"}))["error"].is_string());
        let ids = call(json!({"cmd":"import","sources":[
            {"location":"file:///two.mp4","name":"கடல்.S01E02.mp4"},
            {"location":"file:///one.mp4","name":"கடல்.S01E01.mp4"}
        ]}));
        let id = ids["ids"][1].as_i64().unwrap();
        assert!(call(json!({"cmd":"save","id":id,"saved":true}))["error"].is_string());
        call(json!({"cmd":"progress","id":id,"position":3267000,"duration":7920000,"ended":false}));
        let snapshot = call(json!({"cmd":"list"}));
        assert_eq!(snapshot["items"][0]["title"], "கடல்");
        assert_eq!(snapshot["items"][0]["position"], 3267000);
        assert!(snapshot["items"][0].get("saved").is_none());
        assert_eq!(snapshot["rows"][0]["entries"], json!([0, 1]));
        call(json!({"cmd":"attach","id":id,"subtitles":[{"location":"s","name":"கடல்.si.vtt"}]}));
        assert_eq!(
            call(json!({"cmd":"captions","id":id}))["tracks"][0]["language"],
            "si"
        );
        call(json!({"cmd":"progress","id":id,"position":0,"duration":7920000,"ended":true}));
        assert_eq!(call(json!({"cmd":"list"}))["rows"][0]["current"], 1);
        call(json!({"cmd":"forget","id":id}));
        assert_eq!(call(json!({"cmd":"captions","id":id}))["tracks"], json!([]));
        assert!(call(json!({"cmd":"invalid"}))["error"].is_string());
    }
}
