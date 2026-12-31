//! Listen for shortcuts while a recording shows them. Everything that types
//! text is dropped right here. macOS keeps password fields away from us too.
use super::keys;
use crate::media::Wake;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use objc2_app_kit::NSEvent;
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType, CGPreflightListenEventAccess, CGRequestListenEventAccess,
};
use std::{cell::RefCell, ffi::c_void, ptr::NonNull, time::Instant};

/// Whether macOS lets us see keys that go to other apps.
pub fn allowed() -> bool {
    CGPreflightListenEventAccess()
}

/// Put Snipbara on the list in System Settings.
pub fn ask() {
    CGRequestListenEventAccess();
}

/// Shortcuts and keys that do something. Never a key that types.
fn acts(key: HotKey) -> bool {
    use Code::*;
    key.mods.intersects(Modifiers::META | Modifiers::CONTROL)
        || matches!(
            key.key,
            Enter
                | NumpadEnter
                | Tab
                | Escape
                | ArrowLeft
                | ArrowRight
                | ArrowUp
                | ArrowDown
                | Home
                | End
                | PageUp
                | PageDown
        )
        || matches!(
            key.key,
            F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12
        )
}

struct Heard {
    keys: RefCell<Vec<(Instant, HotKey)>>,
    port: RefCell<Option<CFRetained<CFMachPort>>>,
    wake: Wake,
}

pub struct Listener {
    source: CFRetained<CFRunLoopSource>,
    port: CFRetained<CFMachPort>,
    heard: Box<Heard>,
}

unsafe extern "C-unwind" fn heard(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: the listener owns this box and removes the tap before it goes.
    // The tap runs on the main run loop, so nothing else uses it now.
    let (heard, cg) = unsafe { (&*info.cast::<Heard>(), event.as_ref()) };
    if kind != CGEventType::KeyDown {
        // macOS turns off a tap that was slow once.
        if let Some(port) = &*heard.port.borrow() {
            CGEvent::tap_enable(port, true);
        }
        return event.as_ptr();
    }
    let again = CGEvent::integer_value_field(Some(cg), CGEventField::KeyboardEventAutorepeat);
    // Keys for our own window are not part of the recording.
    if again == 0
        && !super::active()
        && let Some(key) = NSEvent::eventWithCGEvent(cg).and_then(|e| keys::pressed(&e))
        && acts(key)
    {
        heard.keys.borrow_mut().push((Instant::now(), key));
        (heard.wake)();
    }
    event.as_ptr()
}

impl Listener {
    /// Call on the main thread. None without permission.
    pub fn start(wake: Wake) -> Option<Self> {
        let heard_keys = Box::new(Heard {
            keys: RefCell::default(),
            port: RefCell::default(),
            wake,
        });
        let info: *const Heard = &*heard_keys;
        // SAFETY: a listening tap can't change events. `info` lives in a box
        // that outlives the tap.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::ListenOnly,
                1 << CGEventType::KeyDown.0,
                Some(heard),
                info.cast_mut().cast(),
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        // SAFETY: an immutable Core Foundation constant.
        CFRunLoop::main()?.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        CGEvent::tap_enable(&port, true);
        *heard_keys.port.borrow_mut() = Some(port.clone());
        Some(Self {
            source,
            port,
            heard: heard_keys,
        })
    }

    pub fn drain(&self) -> Vec<(Instant, HotKey)> {
        self.heard.keys.take()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        if let Some(main) = CFRunLoop::main() {
            // SAFETY: as above.
            main.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        }
        self.port.invalidate();
        *self.heard.port.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What people type must never reach a recording.
    #[test]
    fn typing_is_dropped() {
        for mods in [Modifiers::empty(), Modifiers::SHIFT, Modifiers::ALT] {
            for key in [Code::KeyA, Code::Digit1, Code::Space, Code::Backspace] {
                assert!(!acts(HotKey::new(Some(mods), key)), "{mods:?} {key:?}");
            }
        }
        assert!(acts(HotKey::new(Some(Modifiers::META), Code::KeyS)));
        assert!(acts(HotKey::new(None, Code::Escape)));
    }
}
