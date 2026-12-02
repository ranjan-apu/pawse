//! Natural-break support: how long since the user last touched keyboard or
//! mouse. Pure C call into CoreGraphics, no permission needed.

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: i32) -> f64;
}

/// `kCGEventSourceStateCombinedSessionState`: combined hardware + session state.
const COMBINED_SESSION: i32 = 1;
/// `kCGAnyInputEventType`: any keyboard, mouse, or other HID event.
const ANY_EVENT: i32 = -1;

/// Seconds since the last user input of any kind. Screens with no events
/// since login report a very large value; negative results are clamped.
pub fn idle_secs() -> f64 {
    unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_EVENT).max(0.0) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn idle_is_finite_and_non_negative() {
        let idle = super::idle_secs();
        assert!(idle.is_finite());
        assert!(idle >= 0.0);
        // Called from a test process the value should at least be sane.
        assert!(idle < 60.0 * 60.0 * 24.0 * 365.0);
    }
}
