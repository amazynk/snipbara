//! The system's share menu for one finished file.
use crate::media::Wake;
use anyhow::{Context, Result};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSSharingService, NSSharingServicePicker, NSSharingServicePickerDelegate, NSView,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSRectEdge, NSString, NSURL};
use std::{cell::Cell, path::Path};

struct Answer {
    given: Cell<bool>,
    wake: Wake,
}

define_class!(
    // SAFETY: the method has the signature of the protocol, and AppKit calls
    // it on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "SnipbaraShareAnswer"]
    #[ivars=Answer]
    struct Listener;
    unsafe impl NSObjectProtocol for Listener {}
    unsafe impl NSSharingServicePickerDelegate for Listener {
        // Also comes without a service, when someone closes the menu.
        #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
        fn chosen(&self, _p: &NSSharingServicePicker, _s: Option<&NSSharingService>) {
            self.ivars().given.set(true);
            (self.ivars().wake)();
        }
    }
);

/// AppKit doesn't keep the menu alive itself.
pub struct Picker {
    menu: Retained<NSSharingServicePicker>,
    listener: Retained<Listener>,
}

impl Picker {
    pub fn show(file: &Path, view: &NSView, beside: CGRect, wake: Wake) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("Sharing requires the main thread")?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
        // SAFETY: file URLs are among the documented items.
        let menu = unsafe {
            NSSharingServicePicker::initWithItems(
                NSSharingServicePicker::alloc(),
                NSArray::from_retained_slice(&[url]).cast_unchecked(),
            )
        };
        let answer = Answer {
            given: Cell::new(false),
            wake,
        };
        // SAFETY: NSObject's initializer, on the main thread.
        let listener: Retained<Listener> =
            unsafe { msg_send![super(Listener::alloc(mtm).set_ivars(answer)), init] };
        menu.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        // Below the button. A flipped view counts from the top.
        let edge = if view.isFlipped() {
            NSRectEdge::NSMaxYEdge
        } else {
            NSRectEdge::NSMinYEdge
        };
        menu.showRelativeToRect_ofView_preferredEdge(beside, view, edge);
        Ok(Self { menu, listener })
    }

    /// Someone chose where to send it, or nothing.
    pub fn closed(&self) -> bool {
        self.listener.ivars().given.get()
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.menu.setDelegate(None);
        if !self.closed() {
            self.menu.close();
        }
    }
}
