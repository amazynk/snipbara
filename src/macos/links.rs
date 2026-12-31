//! Files and links that other apps open with Snipbara. A link can come from a
//! web page, so it may only open a selection. Capturing takes a person.
use crate::{analysis::Command, ui::Action};
use objc2::{
    MainThreadMarker, ffi,
    runtime::{AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};
use std::{cell::RefCell, collections::VecDeque, path::PathBuf};
use winit::event_loop::EventLoopProxy;

pub enum Request {
    File(PathBuf),
    Do(Action),
}

#[derive(Default)]
struct Mail {
    waiting: VecDeque<Request>,
    proxy: Option<EventLoopProxy<Action>>,
}

thread_local! {
    /// AppKit delivers them on the main thread, possibly before the app is up.
    static MAIL: RefCell<Mail> = RefCell::default();
}

fn read(url: &NSURL) -> Option<Request> {
    if url.isFileURL() {
        return Some(Request::File(url.path()?.to_string().into()));
    }
    // "snipbara://capture" has a host and "snipbara:capture" only a path.
    let link = url.absoluteString()?.to_string();
    let command = link.split_once(':')?.1.trim_matches('/');
    Some(Request::Do(match command {
        "" => Action::Show,
        "capture" => Action::Select,
        "window" => Action::ChooseWindow,
        "text" => Action::Inspect(Command::Quick),
        _ => return None,
    }))
}

extern "C-unwind" fn open(_: &AnyObject, _: Sel, _: &NSApplication, urls: &NSArray<NSURL>) {
    MAIL.with_borrow_mut(|mail| {
        mail.waiting.extend(urls.iter().filter_map(|u| read(&u)));
        if let Some(proxy) = &mail.proxy {
            crate::ui::send(proxy, Action::Wake);
        }
    });
}

pub fn next() -> Option<Request> {
    MAIL.with_borrow_mut(|mail| mail.waiting.pop_front())
}

/// winit 0.30 needs its own application delegate and leaves this method out.
/// Call after creating the event loop and before running it, so that a file
/// which starts the app arrives too.
pub fn listen(proxy: EventLoopProxy<Action>) {
    MAIL.with_borrow_mut(|mail| mail.proxy = Some(proxy));
    let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    let Some(delegate) = app.delegate() else {
        return;
    };
    // SAFETY: the function has the signature that the type string describes,
    // of `application:openURLs:`. AppKit calls it on the main thread. Setting
    // the same delegate again makes AppKit notice the method.
    unsafe {
        let object: &AnyObject = &*std::ptr::from_ref(&*delegate).cast();
        let imp: Imp = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>),
            Imp,
        >(open);
        ffi::class_addMethod(
            std::ptr::from_ref(object.class()).cast_mut(),
            sel!(application:openURLs:),
            imp,
            c"v@:@@".as_ptr(),
        );
        app.setDelegate(None);
        app.setDelegate(Some(&delegate));
    }
}
