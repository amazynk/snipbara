//! The colors of the system, for the ones that aren't in the toolbar.
use super::button;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{NSApplication, NSColorPanel, NSColorSpace};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSObject, NSObjectProtocol};
use snipbara_engine::media::Wake;
use std::cell::Cell;

const APART: f64 = 8.;
/// The toolbar and the options of a tool stay free.
const BELOW: f64 = 110.;

struct State {
    chosen: Cell<Option<u32>>,
    wake: Wake,
}

define_class!(
    // SAFETY: AppKit sends the action on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraColors"]
    #[ivars=State]
    struct Chooser;
    unsafe impl NSObjectProtocol for Chooser {}
    impl Chooser {
        #[unsafe(method(snipbaraColor:))]
        fn chosen(&self,panel:&NSColorPanel) {
            // Some come from other spaces, like the grays.
            let Some(color) = panel.color().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            else { return };
            let part = |v: f64| (v.clamp(0., 1.) * 255.).round() as u32;
            let rgb = part(color.redComponent()) << 24
                | part(color.greenComponent()) << 16
                | part(color.blueComponent()) << 8;
            self.ivars().chosen.set(Some(rgb | 0xff));
            (self.ivars().wake)();
        }
    }
);

pub struct Colors {
    chooser: Retained<Chooser>,
}

impl Colors {
    pub fn new(wake: Wake) -> Self {
        let mtm = MainThreadMarker::new().expect("the event loop runs on the main thread");
        let state = State {
            chosen: Cell::new(None),
            wake,
        };
        // SAFETY: NSObject's designated initializer, on the main thread.
        let chooser = unsafe { msg_send![super(Chooser::alloc(mtm).set_ivars(state)), init] };
        Self { chooser }
    }

    /// Show them beside the main window, or in its corner without room there.
    pub fn open(&self, color: u32) {
        let mtm = MainThreadMarker::from(&*self.chooser);
        let panel = NSColorPanel::sharedColorPanel(MainThreadMarker::from(&*self.chooser));
        // Showing the current one isn't a choice.
        // SAFETY: the target has the selector and `drop` takes it back.
        unsafe { panel.setTarget(None) };
        panel.setContinuous(true);
        panel.setShowsAlpha(false);
        panel.setColor(&button::color(color >> 8, 1.));
        // SAFETY: as above.
        unsafe {
            panel.setTarget(Some(&self.chooser));
            panel.setAction(Some(sel!(snipbaraColor:)));
        }
        let beside = NSApplication::sharedApplication(mtm).mainWindow();
        if !panel.isVisible()
            && let Some(window) = beside
            && let Some(screen) = window.screen()
        {
            let (main, own, all) = (window.frame(), panel.frame(), screen.visibleFrame());
            let right = main.origin.x + main.size.width;
            let x = if right + APART + own.size.width <= all.origin.x + all.size.width {
                right + APART
            } else if main.origin.x - APART - own.size.width >= all.origin.x {
                main.origin.x - APART - own.size.width
            } else {
                right.min(all.origin.x + all.size.width) - 2. * APART - own.size.width
            };
            let top = main.origin.y + main.size.height - BELOW;
            let y = (top - own.size.height).max(all.origin.y);
            panel.setFrameOrigin(CGPoint::new(x, y));
        }
        panel.makeKeyAndOrderFront(None);
    }

    /// The color that somebody chose since the last time, like 0xrrggbbff.
    pub fn next(&self) -> Option<u32> {
        self.chooser.ivars().chosen.take()
    }

    /// Whether it had the keyboard, and is closed now.
    pub fn close_if_key(&self) -> bool {
        let panel = NSColorPanel::sharedColorPanel(MainThreadMarker::from(&*self.chooser));
        let key = panel.isVisible() && panel.isKeyWindow();
        if key {
            panel.orderOut(None);
        }
        key
    }
}

impl Drop for Colors {
    fn drop(&mut self) {
        let panel = NSColorPanel::sharedColorPanel(MainThreadMarker::from(&*self.chooser));
        // SAFETY: nobody may call it any more.
        unsafe { panel.setTarget(None) };
        panel.orderOut(None);
    }
}
