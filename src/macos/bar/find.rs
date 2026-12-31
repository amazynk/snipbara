//! The field that looks for a capture by its name or by the words in it.
use super::{Mark, Plate};
use crate::bar::{Inbox, Press, Tap, Turn};
use crate::{
    icons::Icon,
    macos::{
        look::{Shade, rect},
        text::field,
    },
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSString};
use std::rc::Rc;

const WIDE: f64 = 268.;
const TALL: f64 = 36.;

define_class!(
    // SAFETY: the methods have the signatures of the protocol, and AppKit
    // calls them on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "SnipbaraFindKeys"]
    #[ivars=Rc<Inbox>]
    struct Typist;
    unsafe impl NSObjectProtocol for Typist {}
    unsafe impl NSControlTextEditingDelegate for Typist {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            self.ivars().send(Press::Typed);
        }
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, control: &NSControl, _t: &NSView, command: Sel) -> bool {
            let press = key(command, control.stringValue().length() == 0);
            if let Some(press) = press {
                self.ivars().send(press);
            }
            press.is_some()
        }
    }
    unsafe impl NSTextFieldDelegate for Typist {}
);

/// What a key does besides typing. The arrows belong to the text once there
/// is some.
fn key(command: Sel, empty: bool) -> Option<Press> {
    let is = |this| command == this;
    Some(if is(sel!(cancelOperation:)) {
        Press::Step
    } else if is(sel!(insertNewline:)) {
        Press::Card(Tap::Edit)
    } else if is(sel!(moveDown:)) || empty && is(sel!(moveRight:)) {
        Press::Turn(Turn::On)
    } else if is(sel!(moveUp:)) || empty && is(sel!(moveLeft:)) {
        Press::Turn(Turn::Back)
    } else {
        return None;
    })
}

pub struct Find {
    pub view: Retained<Plate>,
    field: Retained<NSTextField>,
    k: f64,
    _typist: Retained<Typist>,
}

impl Find {
    pub fn new(mtm: MainThreadMarker, k: f64, inbox: Rc<Inbox>) -> Self {
        let view = Plate::new(mtm, Mark::Well, k);
        view.setFrameSize(CGSize::new(WIDE * k, TALL * k));
        let icon = Plate::new(mtm, Mark::Icon(Icon::Search, Shade::Sub), k);
        icon.setFrame(rect(12. * k, 10. * k, 16. * k, 16. * k));
        let field = field(mtm, "Names, or words inside", WIDE - 48., k);
        field.setFrameOrigin(CGPoint::new(34. * k, 9. * k));
        field.setAccessibilityLabel(Some(&NSString::from_str("Search")));
        // SAFETY: NSObject's initializer, on the main thread.
        let typist: Retained<Typist> =
            unsafe { msg_send![super(Typist::alloc(mtm).set_ivars(inbox)), init] };
        // SAFETY: this keeps the delegate as long as the field.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*typist))) };
        view.addSubview(&icon);
        view.addSubview(&field);
        Self {
            view,
            field,
            k,
            _typist: typist,
        }
    }

    /// Shorter if there is less room. Returns how large it is then.
    pub fn within(&self, wide: f64) -> CGSize {
        let k = self.k;
        let size = CGSize::new(wide.clamp(120. * k, WIDE * k), TALL * k);
        self.view.setFrameSize(size);
        let high = self.field.frame().size.height;
        let room = CGSize::new(size.width - 48. * k, high);
        self.field.setFrameSize(room);
        size
    }

    pub fn text(&self) -> String {
        self.field.stringValue().to_string()
    }

    /// Take the keyboard, with everything selected.
    pub fn listen(&self) {
        // SAFETY: the sender may be nil.
        unsafe { self.field.selectText(None) };
    }
}

impl Drop for Find {
    fn drop(&mut self) {
        // SAFETY: nobody may call the delegate any more.
        unsafe { self.field.setDelegate(None) };
    }
}
