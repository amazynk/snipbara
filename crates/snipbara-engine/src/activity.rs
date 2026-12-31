//! macOS relaxes the timers of an app with no visible window and eventually
//! naps it. A napped recorder can wake almost 200 ms after its deadline. An
//! active video encoder holds off the nap but only once it is running.

/// Keep the process awake for as long as a capture needs it. This also
/// prevents idle system sleep. The display can still turn off.
#[must_use]
pub(crate) struct Activity {
    #[cfg(target_os = "macos")]
    token:
        objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>,
}

#[cfg(target_os = "macos")]
impl Activity {
    pub fn begin(reason: &str) -> Self {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
            &NSString::from_str(reason),
        );
        Self { token }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Activity {
    fn drop(&mut self) {
        // SAFETY: the token came from beginActivity and ends exactly once.
        unsafe { objc2_foundation::NSProcessInfo::processInfo().endActivity(&self.token) }
    }
}

#[cfg(not(target_os = "macos"))]
impl Activity {
    pub fn begin(_: &str) -> Self {
        Self {}
    }
}

/// Tighten the timers of the calling thread. An offscreen app otherwise
/// gives up as much as half of each 60 Hz interval to timer coalescing.
pub(crate) fn keep_time() {
    #[cfg(target_os = "macos")]
    {
        const USER_INTERACTIVE: u32 = 0x21;
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative: i32) -> i32;
        }
        // SAFETY: this only changes the scheduling class of this thread. A
        // refusal leaves the default class, which still records.
        unsafe {
            pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
        }
    }
}
