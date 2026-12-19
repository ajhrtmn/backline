//! The page's door into the core. Plain C-style exports, so the page needs
//! no generated glue (and no extra build tool):
//!
//! - strings in: the page calls `bl_alloc(len)`, writes UTF-8 there, and
//!   passes `(ptr, len)`; the callee frees it.
//! - answers out: every call leaves its answer in one buffer the page reads
//!   with `bl_out_ptr()` / `bl_out_len()` right after the call.
//! - return codes: 0 = ok, 1 = refused (the answer is the message).
//!
//! The page is single-threaded, so one session and one buffer suffice.

use crate::Session;
use std::cell::RefCell;

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

const OK: i32 = 0;
const REFUSED: i32 = 1;

fn answer(bytes: Vec<u8>) {
    OUT.with(|o| *o.borrow_mut() = bytes);
}

fn reply(r: Result<String, String>) -> i32 {
    match r {
        Ok(s) => {
            answer(s.into_bytes());
            OK
        }
        Err(e) => {
            answer(e.into_bytes());
            REFUSED
        }
    }
}

/// Take ownership of bytes the page wrote with `bl_alloc`.
///
/// # Safety
/// `ptr`/`len` must come from `bl_alloc(len)` and not be used again.
unsafe fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
    if ptr.is_null() || len == 0 {
        return Vec::new();
    }
    // SAFETY: allocated by bl_alloc as a Vec with exactly this length and capacity.
    unsafe { Vec::from_raw_parts(ptr, len, len) }
}

/// # Safety
/// As [`take`].
unsafe fn take_str(ptr: *mut u8, len: usize) -> String {
    // SAFETY: forwarded from the caller.
    String::from_utf8_lossy(&unsafe { take(ptr, len) }).into_owned()
}

fn with_session(f: impl FnOnce(&mut Session) -> Result<String, String>) -> i32 {
    reply(SESSION.with(|s| match s.borrow_mut().as_mut() {
        Some(s) => f(s),
        None => Err("no song is open".into()),
    }))
}

fn open(r: Result<Session, String>) -> i32 {
    reply(r.map(|s| {
        SESSION.with(|cell| *cell.borrow_mut() = Some(s));
        "opened".to_string()
    }))
}

#[no_mangle]
pub extern "C" fn bl_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn bl_out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn bl_out_len() -> usize {
    OUT.with(|o| o.borrow().len())
}

#[no_mangle]
pub extern "C" fn bl_open_demo() -> i32 {
    open(Session::demo())
}

#[no_mangle]
pub extern "C" fn bl_open_empty() -> i32 {
    open(Session::empty())
}

/// # Safety
/// `ptr`/`len` from `bl_alloc`.
#[no_mangle]
pub unsafe extern "C" fn bl_open_saved(ptr: *mut u8, len: usize) -> i32 {
    // SAFETY: forwarded from the caller.
    let bytes = unsafe { take(ptr, len) };
    open(Session::load(&bytes))
}

/// Saved song bytes in the answer buffer.
#[no_mangle]
pub extern "C" fn bl_save() -> i32 {
    SESSION.with(|s| match s.borrow().as_ref().map(Session::save) {
        Some(Ok(bytes)) => {
            answer(bytes);
            OK
        }
        Some(Err(e)) => reply(Err(e)),
        None => reply(Err("no song is open".into())),
    })
}

/// # Safety
/// `ptr`/`len` from `bl_alloc`.
#[no_mangle]
pub unsafe extern "C" fn bl_run(ptr: *mut u8, len: usize, now_ms: f64) -> i32 {
    // SAFETY: forwarded from the caller.
    let line = unsafe { take_str(ptr, len) };
    with_session(|s| s.run(&line, now_ms as i64))
}

#[no_mangle]
pub extern "C" fn bl_view() -> i32 {
    with_session(|s| Ok(s.view_json()))
}

#[no_mangle]
pub extern "C" fn bl_log() -> i32 {
    with_session(|s| Ok(s.log_text()))
}

/// # Safety
/// `ptr`/`len` from `bl_alloc`.
#[no_mangle]
pub unsafe extern "C" fn bl_help(ptr: *mut u8, len: usize) -> i32 {
    // SAFETY: forwarded from the caller.
    let name = unsafe { take_str(ptr, len) };
    reply(Ok(crate::help(&name)))
}

#[no_mangle]
pub extern "C" fn bl_set_stream_safe(on: i32) {
    bl_privacy::set_stream_safe(on != 0);
}

/// # Safety
/// `ptr`/`len` from `bl_alloc`.
#[no_mangle]
pub unsafe extern "C" fn bl_redact(ptr: *mut u8, len: usize) -> i32 {
    // SAFETY: forwarded from the caller.
    let text = unsafe { take_str(ptr, len) };
    reply(Ok(bl_privacy::redact(&text)))
}
