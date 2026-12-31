//! Moves a panel or a view on a spring. The display's own clock drives it, so
//! it keeps up with 120 Hz.
use super::look::calm;
pub use crate::spring::Feel;
use crate::spring::{Spring, State};
use objc2::{
    DefinedClass, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::NSView;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSObject, NSRunLoop, NSRunLoopCommonModes, NSTimer};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink};
use std::cell::{Cell, RefCell};

fn state(f: CGRect, seen: f64) -> State {
    [f.origin.x, f.origin.y, f.size.width, f.size.height, seen]
}

fn frame([x, y, w, h, _]: State) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

type Put = Box<dyn Fn(CGRect, f64)>;

pub struct Motion {
    put: Put,
    spring: Cell<Spring>,
    /// When the last picture was due.
    due: Cell<Option<f64>>,
    clock: RefCell<Option<Clock>>,
    then: RefCell<Option<Box<dyn FnOnce()>>>,
}

enum Clock {
    Display(Retained<CADisplayLink>),
    /// Before macOS 14.
    Timer(Retained<NSTimer>),
}

define_class!(
    // SAFETY: the display link calls back on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraGlide"]
    #[ivars=Motion]
    pub struct Glide;
    unsafe impl NSObjectProtocol for Glide {}
    impl Glide {
        #[unsafe(method(snipbaraStep:))]
        fn step(&self,_clock:Option<&AnyObject>) {self.advance();}
    }
);

impl Glide {
    /// `put` places it, given a frame and how much of it is visible.
    pub fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        seen: f64,
        put: impl Fn(CGRect, f64) + 'static,
    ) -> Retained<Self> {
        put(frame, seen);
        let motion = Motion {
            put: Box::new(put),
            spring: Cell::new(Spring::still(state(frame, seen))),
            due: Cell::new(None),
            clock: RefCell::new(None),
            then: RefCell::new(None),
        };
        // SAFETY: NSObject's init has no further requirements.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(motion)), init] }
    }

    /// Where it is now, and where it will be.
    pub fn now(&self) -> CGRect {
        frame(self.ivars().spring.get().now())
    }

    pub fn end(&self) -> CGRect {
        frame(self.ivars().spring.get().end())
    }

    pub fn moving(&self) -> bool {
        self.ivars().clock.borrow().is_some()
    }

    /// Go there at once.
    pub fn jump(&self, frame: CGRect, seen: f64) {
        self.rest();
        let there = state(frame, seen);
        self.ivars().spring.set(Spring::still(there));
        self.place(there);
    }

    /// Go there from wherever it is. The view tells which display's clock to
    /// follow. `then` only runs if nothing else moves it in the meantime.
    pub fn to(
        &self,
        view: &NSView,
        frame: CGRect,
        seen: f64,
        feel: Feel,
        then: Option<Box<dyn FnOnce()>>,
    ) {
        let motion = self.ivars();
        let to = state(frame, seen);
        let mut spring = motion.spring.get();
        if spring.end() == to && then.is_none() {
            return;
        }
        if !self.moving() {
            motion.due.set(None);
        }
        spring.aim(to, feel);
        motion.spring.set(spring);
        motion.then.replace(then);
        if calm() {
            self.finish();
        } else if !self.moving() {
            motion.clock.replace(Some(self.wind(view)));
        }
    }

    fn wind(&self, view: &NSView) -> Clock {
        let run = NSRunLoop::mainRunLoop();
        // SAFETY: the selector is a public one since macOS 14. This implements
        // the step with the clock as argument, and the clock holds on to it
        // until the last one. Everything stays on the main thread.
        unsafe {
            if view.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
                let link = view.displayLinkWithTarget_selector(self, sel!(snipbaraStep:));
                link.addToRunLoop_forMode(&run, NSRunLoopCommonModes);
                return Clock::Display(link);
            }
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                1. / 60.,
                self,
                sel!(snipbaraStep:),
                None,
                true,
            );
            run.addTimer_forMode(&timer, NSRunLoopCommonModes);
            Clock::Timer(timer)
        }
    }

    fn place(&self, state: State) {
        (self.ivars().put)(frame(state), state[4].clamp(0., 1.));
    }

    fn rest(&self) {
        match self.ivars().clock.take() {
            Some(Clock::Display(link)) => link.invalidate(),
            Some(Clock::Timer(timer)) => timer.invalidate(),
            None => {}
        }
        self.ivars().then.take();
    }

    fn finish(&self) {
        // The clock may hold the last reference.
        let own = self.retain();
        let motion = own.ivars();
        let then = motion.then.take();
        own.rest();
        let end = motion.spring.get().end();
        motion.spring.set(Spring::still(end));
        own.place(end);
        if let Some(then) = then {
            then();
        }
    }

    fn advance(&self) {
        let motion = self.ivars();
        // When this picture will be on the screen, not when there was time to
        // prepare it. That keeps the steps even.
        let (due, one) = match &*motion.clock.borrow() {
            Some(Clock::Display(link)) => (
                link.targetTimestamp(),
                link.targetTimestamp() - link.timestamp(),
            ),
            Some(Clock::Timer(_)) => (CACurrentMediaTime(), 1. / 60.),
            None => return,
        };
        let step = motion.due.replace(Some(due)).map_or(one, |last| due - last);
        let mut spring = motion.spring.get();
        let moving = spring.advance(step);
        motion.spring.set(spring);
        if moving {
            self.place(spring.now());
        } else {
            self.finish();
        }
    }
}
