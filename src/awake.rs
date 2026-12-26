//! Keep the Mac awake using IOKit power assertions, the same mechanism the
//! Caffeine app uses. Preventing idle display sleep also keeps the system
//! from idle sleeping, and the OS drops every assertion when the process
//! exits, so a crash can never leave the Mac permanently awake.

use std::ffi::{CString, c_char, c_void};

const ASSERTION_LEVEL_ON: u32 = 255;
/// `kIOPMAssertionTypePreventUserIdleDisplaySleep`.
const TYPE_DISPLAY_SLEEP: &str = "PreventUserIdleDisplaySleep";
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        string: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        assertion_type: *const c_void,
        assertion_level: u32,
        assertion_name: *const c_void,
        assertion_id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(assertion_id: u32) -> i32;
}

fn cfstring(text: &str) -> Option<*const c_void> {
    let c = CString::new(text).ok()?;
    let cf = unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8) };
    (!cf.is_null()).then_some(cf)
}

/// Take a power assertion that keeps the display (and with it the system)
/// from sleeping due to idle time. Returns the assertion id to pass to
/// [`release`], or `None` if IOKit refused the request.
pub fn acquire(reason: &str) -> Option<u32> {
    let kind = cfstring(TYPE_DISPLAY_SLEEP)?;
    let Some(name) = cfstring(reason) else {
        unsafe { CFRelease(kind) };
        return None;
    };
    let mut id = 0u32;
    let status = unsafe { IOPMAssertionCreateWithName(kind, ASSERTION_LEVEL_ON, name, &mut id) };
    unsafe {
        CFRelease(kind);
        CFRelease(name);
    }
    (status == 0).then_some(id)
}

/// Drop an assertion previously returned by [`acquire`].
pub fn release(id: u32) {
    let _ = unsafe { IOPMAssertionRelease(id) };
}
