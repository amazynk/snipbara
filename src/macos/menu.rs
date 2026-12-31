//! Menus of a button and of whatever is under the pointer. AppKit opens them
//! within the click. One that opens a moment later can end up under the
//! pointer, and then letting go of the mouse picks something or closes it.
use crate::bar::{Entry, Inbox, Press};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSEventType, NSMenu,
    NSMenuItem, NSView,
};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::rc::Rc;

struct List {
    inbox: Rc<Inbox>,
    presses: Vec<Press>,
}

define_class!(
    // SAFETY: AppKit sends menu selections on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraMenuList"]
    #[ivars=List]
    struct Chooser;
    unsafe impl NSObjectProtocol for Chooser {}
    impl Chooser {
        #[unsafe(method(snipbaraChoose:))]
        fn choose(&self,item:&NSMenuItem) {
            let list = self.ivars();
            if let Some(&press) = list.presses.get(item.tag() as usize) {list.inbox.send(press);}
        }
    }
);

/// "⌘C" as AppKit wants it.
fn keys(text: &str) -> Option<(String, NSEventModifierFlags)> {
    let mut held = NSEventModifierFlags::empty();
    let mut key = text;
    for (sign, flag) in [
        ("⌥", NSEventModifierFlags::Option),
        ("⇧", NSEventModifierFlags::Shift),
        ("⌘", NSEventModifierFlags::Command),
    ] {
        if let Some(rest) = key.strip_prefix(sign) {
            (key, held) = (rest, held | flag);
        }
    }
    let key = match key {
        // In an open menu these two choose what is highlighted. As the keys
        // of an entry they would always choose that one.
        "" | "Space" | "⏎" => return None,
        "⌫" => "\u{8}".into(),
        letter => letter.to_lowercase(),
    };
    Some((key, held))
}

pub fn build(mtm: MainThreadMarker, entries: &[Entry], inbox: &Rc<Inbox>) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let presses = entries.iter().map(|e| match e {
        Entry::Do(_, press, _) | Entry::One(_, press, _) => *press,
        Entry::Head(_) | Entry::Line => Press::Closed,
    });
    let list = List {
        inbox: inbox.clone(),
        presses: presses.collect(),
    };
    // SAFETY: NSObject's designated initializer, on the main thread.
    let chooser: Retained<Chooser> =
        unsafe { msg_send![super(Chooser::alloc(mtm).set_ivars(list)), init] };
    for (index, entry) in entries.iter().enumerate() {
        let (title, held, on) = match *entry {
            Entry::Line => {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            Entry::Head(title) => {
                menu.addItem(&super::header(mtm, title));
                continue;
            }
            Entry::Do(title, _, held) => (title, held, false),
            Entry::One(title, _, on) => (title, "", on),
        };
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(title));
        item.setTag(index as isize);
        if let Some((key, held)) = keys(held) {
            item.setKeyEquivalent(&NSString::from_str(&key));
            item.setKeyEquivalentModifierMask(held);
        }
        if on {
            item.setState(NSControlStateValueOn);
        }
        // SAFETY: the target has the selector. An item doesn't keep its
        // target, but it keeps what it represents.
        unsafe {
            item.setRepresentedObject(Some(&chooser));
            item.setTarget(Some(&chooser));
            item.setAction(Some(sel!(snipbaraChoose:)));
        }
        menu.addItem(&item);
    }
    menu
}

/// Open one above its button. Returns once it is closed.
pub fn open(button: &NSView, entries: &[Entry], inbox: &Rc<Inbox>) {
    let menu = build(MainThreadMarker::from(button), entries, inbox);
    let Some(window) = button.window() else {
        return;
    };
    let frame = button.convertRect_toView(button.bounds(), None);
    let frame = window.convertRectToScreen(frame);
    let above = frame.origin.y + frame.size.height + 20. + menu.size().height;
    let at = CGPoint::new(frame.origin.x, above);
    let chosen = menu.popUpMenuPositioningItem_atLocation_inView(None, at, None);
    // The second half of a double click closes it before anybody read it.
    let app = NSApplication::sharedApplication(MainThreadMarker::from(button));
    let twice = app.currentEvent().is_some_and(|e| {
        let (at, size) = (NSEvent::mouseLocation(), frame.size);
        let (x, y) = (at.x - frame.origin.x, at.y - frame.origin.y);
        e.r#type() == NSEventType::LeftMouseDown
            && e.clickCount() > 1
            && (0. ..size.width).contains(&x)
            && (0. ..size.height).contains(&y)
    });
    if !chosen && twice {
        menu.popUpMenuPositioningItem_atLocation_inView(None, at, None);
    }
    // It had the pointer and the keys for itself.
    inbox.send(Press::Closed);
}

/// Whoever went down to Delete or Save with the arrow keys and pressed Return
/// got the editor, because that was the key of the first entry.
#[test]
fn return_chooses_what_is_highlighted_in_a_menu() {
    use crate::bar::{RETURN, deeds};
    assert_eq!(keys(RETURN), None);
    let copy = keys("⌘C").unwrap();
    assert_eq!(copy, ("c".to_owned(), NSEventModifierFlags::Command));
    for entry in deeds(true, true, Press::Card) {
        if let Entry::Do(_, _, held) = entry {
            assert!(keys(held).is_none_or(|(key, _)| !["\r", " "].contains(&&*key)));
        }
    }
}
