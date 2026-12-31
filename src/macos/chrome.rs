//! The window's own buttons inside our toolbar, and the system's contrast
//! setting.
use objc2::{MainThreadMarker, msg_send, rc::Retained};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSEvent, NSView, NSWindow, NSWindowButton,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGDisplayBounds, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds, kCGWindowName,
};
use winit::window::Window;

const BUTTONS: [NSWindowButton; 3] = [
    NSWindowButton::CloseButton,
    NSWindowButton::MiniaturizeButton,
    NSWindowButton::ZoomButton,
];
/// Between the edge of the window and its first button.
const EDGE: f64 = 19.;

fn native(window: &Window) -> Option<Retained<NSWindow>> {
    super::drag::view(window).ok()?.window()
}

/// Center the buttons in a toolbar of this height. AppKit puts them back
/// whenever it lays out the window, so call this for every frame.
pub fn settle(window: &Window, tall: f64) {
    let Some(native) = native(window) else {
        return;
    };
    let buttons = BUTTONS.map(|b| native.standardWindowButton(b));
    let [Some(first), Some(second), Some(_)] = &buttons else {
        return;
    };
    // SAFETY: both are plain views of this window on the main thread.
    let container: Option<Retained<NSView>> =
        unsafe { first.superview().and_then(|bar| bar.superview()) };
    let Some(container) = container else {
        return;
    };
    let frame = container.frame();
    let wanted = CGRect::new(
        CGPoint::new(frame.origin.x, native.frame().size.height - tall),
        CGSize::new(frame.size.width, tall),
    );
    if frame != wanted {
        container.setFrame(wanted);
    }
    let step = second.frame().origin.x - first.frame().origin.x;
    for (i, button) in buttons.iter().flatten().enumerate() {
        let size = button.frame().size;
        let place = CGPoint::new(EDGE + step * i as f64, ((tall - size.height) / 2.).round());
        if button.frame().origin != place {
            button.setFrameOrigin(place);
        }
    }
}

/// Whether the event being handled lies in the window.
pub fn pressed_inside(window: &Window) -> bool {
    let (Some(native), Some(event)) = (native(window), super::app().currentEvent()) else {
        return true;
    };
    let (at, size) = (event.locationInWindow(), native.frame().size);
    (0. ..=size.width).contains(&at.x) && (0. ..=size.height).contains(&at.y)
}

/// What a double click on a title bar does.
pub fn zoom(window: &Window) {
    if let Some(native) = native(window) {
        native.performZoom(None);
    }
}

pub fn contrast() -> bool {
    // SAFETY: a plain getter that every supported macOS has.
    unsafe {
        msg_send![
            &*NSWorkspace::sharedWorkspace(),
            accessibilityDisplayShouldIncreaseContrast
        ]
    }
}

/// Show the window on the current Space, also next to a full-screen app.
/// Otherwise macOS switches to the Space where the window was last.
pub fn come_along(window: &Window, show: impl FnOnce()) {
    let Some(w) = native(window) else {
        return show();
    };
    if w.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return show();
    }
    let full = beside_full_screen(&w);
    let app = super::app();
    // Only apps without a Dock icon may join the Space of a full-screen app.
    let policy = if full {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    if app.activationPolicy() != policy {
        app.setActivationPolicy(policy);
    }
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace
            | if full {
                NSWindowCollectionBehavior::FullScreenAuxiliary
            } else {
                NSWindowCollectionBehavior::FullScreenPrimary
            },
    );
    show();
}

/// Take the window out of sight without moving it behind any other one.
pub fn vanish(window: &Window, gone: bool) {
    if let Some(native) = native(window) {
        native.setAlphaValue(if gone { 0. } else { 1. });
        native.setIgnoresMouseEvents(gone);
    }
}

/// A hidden window opens where someone just clicked, not on the display it
/// was on before.
pub fn come_here(window: &Window) {
    let (Some(mtm), Some(native)) = (MainThreadMarker::new(), native(window)) else {
        return;
    };
    let Some(screen) = super::bar::screen_at(mtm, NSEvent::mouseLocation()) else {
        return;
    };
    let (now, all) = (native.frame(), screen.frame());
    let middle = |r: CGRect| {
        let CGRect { origin, size } = r;
        CGPoint::new(origin.x + size.width / 2., origin.y + size.height / 2.)
    };
    if !super::look::inside(all, middle(now)) {
        native.setFrame_display(centered(now.size, screen.visibleFrame()), false);
    }
}

/// In the middle of this part of a display, and not larger than it.
fn centered(size: CGSize, room: CGRect) -> CGRect {
    let wide = size.width.min(room.size.width);
    let tall = size.height.min(room.size.height);
    super::look::rect(
        (room.origin.x + (room.size.width - wide) / 2.).round(),
        (room.origin.y + (room.size.height - tall) / 2.).round(),
        wide,
        tall,
    )
}

/// Whether the window is on the Space people look at now.
pub fn on_this_space(window: &Window) -> bool {
    native(window).is_some_and(|w| w.isOnActiveSpace())
}

/// Hide the window. The Dock icon returns if a full-screen app cost it.
pub fn go_away(window: &Window) {
    window.set_visible(false);
    let app = super::app();
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
}

/// Whether the display under the window shows a full-screen app. Without a
/// public way to ask, look for the backdrop macOS puts behind one.
fn beside_full_screen(w: &NSWindow) -> bool {
    let Some(screen) = w.screen() else {
        return false;
    };
    let ceiling = CGDisplayBounds(CGMainDisplayID()).size.height;
    let frame = screen.frame();
    let middle = CGPoint::new(
        frame.origin.x + frame.size.width / 2.,
        ceiling - frame.origin.y - frame.size.height / 2.,
    );
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0);
    list.is_some_and(|list| {
        // SAFETY: WindowServer returns an array of immutable dictionaries
        // with these documented value types.
        unsafe {
            let list = list.cast_unchecked::<CFDictionary<CFString, CFType>>();
            (0..list.len()).any(|i| {
                let Some(info) = list.get(i) else {
                    return false;
                };
                let name = info.get_unchecked(kCGWindowName.as_ref());
                let name = name.and_then(|n| n.downcast_ref::<CFString>());
                if name.is_none_or(|n| n.to_string() != "Fullscreen Backdrop") {
                    return false;
                }
                let bounds = info.get_unchecked(kCGWindowBounds.as_ref());
                let mut r = CGRect::default();
                bounds.is_some_and(|b| {
                    CGRectMakeWithDictionaryRepresentation(b.downcast_ref(), &mut r)
                }) && (r.origin.x..r.origin.x + r.size.width).contains(&middle.x)
                    && (r.origin.y..r.origin.y + r.size.height).contains(&middle.y)
            })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::look::rect;

    /// The editor opened on another display than the one with the click.
    #[test]
    fn a_window_from_a_large_display_fits_a_small_one() {
        let small = rect(-1440., 40., 1440., 830.);
        let left = centered(CGSize::new(1080., 740.), small);
        assert_eq!(left, rect(-1260., 85., 1080., 740.));
        assert_eq!(centered(CGSize::new(2000., 1300.), small), small);
    }
}
