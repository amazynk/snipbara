//! What a marked moment is about. The moment is already kept when this
//! appears, so nobody has to answer. It takes the keyboard without
//! activating Snipbara and gives it back when it closes.
use crate::{
    icons::Icon,
    macos::{
        look::{self, Shade, glass},
        text::{Label, Weight, field, font},
    },
    media::Wake,
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSString};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

const TALL: f64 = 48.;
const FIELD: f64 = 268.;
/// It goes away after this if nobody types.
const PATIENCE: Duration = Duration::from_secs(5);

define_class!(
    // SAFETY: AppKit asks for focus on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraNotePanel"]
    struct Pane;
    unsafe impl NSObjectProtocol for Pane {}
    impl Pane {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self)->bool {true}
    }
);

struct Typing {
    begun: Cell<bool>,
    /// Whether to keep the text.
    done: Cell<Option<bool>>,
    wake: Wake,
}

define_class!(
    // SAFETY: the methods have the signatures of the protocol, and AppKit
    // calls them on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "SnipbaraNoteKeys"]
    #[ivars=Typing]
    struct Typist;
    unsafe impl NSObjectProtocol for Typist {}
    unsafe impl NSControlTextEditingDelegate for Typist {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            self.ivars().begun.set(true);
        }
        // Also comes when the field only gets the keyboard again.
        #[unsafe(method(controlTextDidEndEditing:))]
        fn ended(&self, _note: &NSNotification) {
            if self.ivars().begun.get() {
                self.finish(true);
            }
        }
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _c: &NSControl, _t: &NSView, command: Sel) -> bool {
            let keep = command == sel!(insertNewline:);
            let ours = keep || command == sel!(cancelOperation:);
            if ours {
                self.finish(keep);
            }
            ours
        }
    }
    unsafe impl NSTextFieldDelegate for Typist {}
);

impl Typist {
    fn finish(&self, keep: bool) {
        let typing = self.ivars();
        if typing.done.get().is_none() {
            typing.done.set(Some(keep));
            (typing.wake)();
        }
    }
}

pub struct Note {
    panel: Retained<Pane>,
    field: Retained<NSTextField>,
    typist: Retained<Typist>,
    since: Instant,
}

impl Note {
    /// Above the bar, or below it at the top of the screen.
    pub fn ask(time: &str, size: f64, bar: CGRect, wake: Wake) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let k = size;
        let label = |text: &str, weight, shade: Shade| {
            let label = Label::new(mtm, &font(13. * k, weight), &shade.living());
            label.say(text);
            label
        };
        let title = label(&format!("Marked {time}"), Weight::Medium, Shade::Ink);
        let keys = label("⏎", Weight::Regular, Shade::Sub);
        let field = field(mtm, "What should people see here?", FIELD, k);
        field.setToolTip(Some(&NSString::from_str("Note for this moment")));
        let typing = Typing {
            begun: Cell::new(false),
            done: Cell::new(None),
            wake,
        };
        // SAFETY: NSObject's initializer, on the main thread.
        let typist: Retained<Typist> =
            unsafe { msg_send![super(Typist::alloc(mtm).set_ivars(typing)), init] };
        // SAFETY: the note keeps the delegate as long as the field.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*typist))) };

        let tall = TALL * k;
        let flag = NSImageView::new(mtm);
        let shade = Shade::AccentInk;
        let mut x = 18. * k;
        flag.setFrameSize(CGSize::new(16. * k, 16. * k));
        let mut place = |view: &NSView, gap: f64| {
            let size = view.frame().size;
            let y = ((tall - size.height) / 2.).round();
            view.setFrameOrigin(CGPoint::new(x, y));
            x += size.width + gap * k;
        };
        place(&flag, 8.);
        place(title.view(), 14.);
        place(&field, 12.);
        place(keys.view(), 18.);
        let all = CGSize::new(x.ceil(), tall);

        let middle = bar.origin.x + bar.size.width / 2.;
        let screen = super::screen_at(mtm, CGPoint::new(middle, bar.origin.y))?.frame();
        let (left, right) = (
            screen.origin.x + 8.,
            screen.origin.x + screen.size.width - 8.,
        );
        let above = bar.origin.y + bar.size.height + 62. * k;
        let y = if above + tall > screen.origin.y + screen.size.height - 38. {
            bar.origin.y - tall - 14.
        } else {
            above
        };
        let at = (middle - all.width / 2.).clamp(left, (right - all.width).max(left));
        let end = CGRect::new(CGPoint::new(at.round(), y.round()), all);
        let mut start = end;
        start.origin.y -= 16.;
        // SAFETY: NSPanel's designated initializer, on the main thread.
        let panel: Retained<Pane> = unsafe {
            msg_send![super(Pane::alloc(mtm).set_ivars(())),
            initWithContentRect:start,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
        };
        panel.setTitle(&NSString::from_str("Marked moment"));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setOpaque(false);
        panel.setHasShadow(true);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let (outer, floor) = glass(mtm, all, tall / 2.);
        let icon = look::icon(Icon::Flag, 16. * k, shade.now(&floor));
        flag.setImage(icon.as_deref());
        for view in [&**flag, title.view(), &**field, keys.view()] {
            floor.addSubview(view);
        }
        panel.setContentView(Some(&outer));
        panel.setAlphaValue(0.);
        panel.orderFrontRegardless();
        panel.setInitialFirstResponder(Some(&field));
        panel.makeKeyWindow();
        super::arrive(mtm, &panel, end);
        Some(Self {
            panel,
            field,
            typist,
            since: Instant::now(),
        })
    }

    /// What was typed so far.
    pub fn text(&self) -> String {
        let text = self.field.stringValue().to_string();
        text.trim().chars().take(1000).collect()
    }

    /// The final text, once someone is done. Empty after Esc or if nobody
    /// typed anything.
    pub fn poll(&self) -> Option<String> {
        match self.typist.ivars().done.get() {
            Some(true) => Some(self.text()),
            Some(false) => Some(String::new()),
            None if self.left() == Some(Duration::ZERO) => Some(String::new()),
            None => None,
        }
    }

    /// How much longer it waits, unless someone types.
    pub fn left(&self) -> Option<Duration> {
        let typing = self.typist.ivars().begun.get();
        (!typing).then(|| PATIENCE.saturating_sub(self.since.elapsed()))
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        // SAFETY: nobody may call the delegate any more.
        unsafe { self.field.setDelegate(None) };
        // Without a window the keyboard belongs to the app in front again.
        self.panel.orderOut(None);
    }
}
