//! The first run: what Snipbara is for, the one permission it needs and the
//! one shortcut to remember.
use super::{
    form::{self, Line, Page},
    login::{self, Login},
    look::{self, Shade},
    settings::Permission,
    text::{Label, Weight, font},
};
use crate::media::Wake;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNotification, NSNumber, NSObject, NSObjectProtocol, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CAMediaTiming, CAMediaTimingFunction,
    kCAFillModeBackwards,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

mod tour;

const SIZE: CGSize = CGSize::new(560., 500.);
const ROOM: f64 = 448.;
const ASKED: [Permission; 3] = [
    Permission::Screen,
    Permission::Microphone,
    Permission::Camera,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Hello,
    Screen,
    Keys,
}

impl Step {
    const ALL: [Self; std::mem::variant_count::<Self>()] = [Self::Hello, Self::Screen, Self::Keys];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    Allow(Permission),
    /// Open the bar.
    Try,
    /// Open Snipbara at login.
    Login(bool),
    Closed,
}

struct Desk {
    window: Retained<NSWindow>,
    ground: Retained<NSView>,
    step: Cell<Step>,
    /// The parts of the shortcut that opens the bar.
    keys: Vec<String>,
    /// Why it can't open at login.
    refused: RefCell<Option<String>>,
    presses: RefCell<VecDeque<Press>>,
    wake: Wake,
}

define_class!(
    // SAFETY: AppKit sends button actions and window events on the main
    // thread. The window owner keeps this alive.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraWelcome"]
    #[ivars=Desk]
    struct Handler;
    unsafe impl NSObjectProtocol for Handler {}
    unsafe impl NSWindowDelegate for Handler {
        #[unsafe(method(windowDidBecomeKey:))]
        fn became(&self,_:&NSNotification) {
            // Something may have been allowed in System Settings. The first
            // page doesn't show that, and starting over would cut its movement.
            if self.ivars().step.get() != Step::Hello {
                self.paint(false);
            }
        }
        #[unsafe(method(windowWillClose:))]
        fn closing(&self,_:&NSNotification) {self.send(Press::Closed);}
    }
    impl Handler {
        #[unsafe(method(snipbaraTurn:))]
        fn turn(&self,sender:&NSButton) {
            if let Some(&step) = Step::ALL.get(sender.tag() as usize) {
                self.ivars().step.set(step);
                self.paint(true);
            }
        }
        #[unsafe(method(snipbaraAllow:))]
        fn allow(&self,sender:&NSButton) {
            if let Some(&permission) = ASKED.get(sender.tag() as usize) {
                self.send(Press::Allow(permission));
            }
        }
        #[unsafe(method(snipbaraTry:))]
        fn try_it(&self,_:&NSButton) {self.send(Press::Try);}
        #[unsafe(method(snipbaraLogin:))]
        fn at_login(&self,sender:&NSSwitch) {
            self.send(Press::Login(sender.state() == NSControlStateValueOn));
        }
        #[unsafe(method(snipbaraLater:))]
        fn later(&self,_:&NSButton) {self.ivars().window.close();}
    }
);

impl Handler {
    fn send(&self, press: Press) {
        self.ivars().presses.borrow_mut().push_back(press);
        (self.ivars().wake)();
    }

    fn button(&self, title: &str, action: Sel, tag: usize, main: bool) -> Retained<NSButton> {
        let button = form::button(self.mtm(), title);
        button.setControlSize(NSControlSize::Large);
        button.sizeToFit();
        let mut size = button.frame().size;
        size.width = size.width.max(110.);
        button.setFrameSize(size);
        if main {
            button.setKeyEquivalent(&NSString::from_str("\r"));
            button.setBezelColor(Some(&Shade::Accent.living()));
        }
        // SAFETY: the handler implements every selector passed here for
        // buttons and outlives them.
        unsafe {
            button.setTarget(Some(self));
            button.setAction(Some(action));
        }
        button.setTag(tag as isize);
        button
    }

    fn text(&self, text: &str, size: f64, weight: Weight, shade: Shade) -> Retained<NSView> {
        let label = Label::new(self.mtm(), &font(size, weight), &shade.living()).centered();
        label.say(text);
        label.within(ROOM, 5);
        label.view().retain()
    }

    fn row(&self, views: &[Retained<NSButton>]) -> Retained<NSView> {
        let wide: f64 = views.iter().map(|b| b.frame().size.width + 8.).sum();
        let high = views.first().map_or(0., |b| b.frame().size.height);
        let holder = form::holder(self.mtm(), wide - 8., high);
        let mut x = 0.;
        for view in views {
            view.setFrameOrigin(CGPoint::new(x, 0.));
            holder.addSubview(view);
            x += view.frame().size.width + 8.;
        }
        holder
    }

    fn permissions(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let made = ASKED.map(|p| {
            if p.given() {
                let word = form::label(mtm, "✓ On", 13.);
                word.ink(&Shade::Sub.living());
                return word.view().retain();
            }
            let screen = p == Permission::Screen;
            let button = form::button(mtm, if screen { "Turn On…" } else { "Allow" });
            let index = ASKED.iter().position(|a| *a == p).unwrap();
            // SAFETY: as above.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(snipbaraAllow:)));
            }
            button.setTag(index as isize);
            if screen {
                button.setKeyEquivalent(&NSString::from_str("\r"));
                button.setBezelColor(Some(&Shade::Accent.living()));
            }
            Retained::<NSView>::from(&*button)
        });
        let words = [
            ("Screen recording", "Needed for every capture"),
            ("Microphone", "Only if you want your voice"),
            ("Camera", "Only if you want your face"),
        ];
        let lines: Vec<_> = words
            .iter()
            .zip(&made)
            .map(|((title, hint), control)| Line {
                title,
                hint: Some(hint),
                control,
                ..
            })
            .collect();
        for ((title, _), control) in words.iter().zip(&made) {
            control.setAccessibilityLabel(Some(&NSString::from_str(title)));
        }
        let page = Page::new(mtm, ROOM + 48.);
        page.group(&lines);
        page.settle();
        Retained::into_super(page)
    }

    /// Whoever turns this on never has to look for Snipbara again.
    fn login(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let switch = form::switch(mtm);
        if login::state() == Login::On {
            switch.setState(NSControlStateValueOn);
        }
        // SAFETY: the handler has the selector and outlives the switch.
        unsafe {
            switch.setTarget(Some(self));
            switch.setAction(Some(sel!(snipbaraLogin:)));
        }
        let title = "Open Snipbara at login";
        switch.setAccessibilityLabel(Some(&NSString::from_str(title)));
        let page = Page::new(mtm, ROOM + 48.);
        let rows = page.group(&[Line {
            title,
            hint: Some(
                "Then it’s always at your fingertips. It takes no noticeable power while it waits.",
            ),
            control: &switch,
            ..
        }]);
        if let Some(problem) = &*self.ivars().refused.borrow() {
            rows[0].say(problem, true);
        }
        page.settle();
        Retained::into_super(page)
    }

    fn caps(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let holder = form::holder(mtm, 0., 62.);
        let mut x = 0.;
        for key in &self.ivars().keys {
            let word = Label::new(mtm, &font(26., Weight::Regular), &Shade::Ink.living());
            let own = word.say(key);
            let wide = (own.width + 28.).max(62.);
            let cap = NSBox::initWithFrame(NSBox::alloc(mtm), look::rect(x, 0., wide, 62.));
            cap.setBoxType(NSBoxType::Custom);
            cap.setTitlePosition(NSTitlePosition::NoTitle);
            cap.setCornerRadius(14.);
            cap.setBorderWidth(1.);
            cap.setBorderColor(&Shade::Line.living());
            cap.setFillColor(&Shade::Group.living());
            word.put(x + (wide - own.width) / 2., (62. - own.height) / 2.);
            holder.addSubview(&cap);
            holder.addSubview(word.view());
            x += wide + 9.;
        }
        holder.setFrameSize(CGSize::new((x - 9.).max(0.), 62.));
        holder
    }

    /// Turn to the page of this step.
    fn paint(&self, slide: bool) {
        self.lay(slide, false);
    }

    /// `first` is the moment the window opens.
    fn lay(&self, slide: bool, first: bool) {
        let desk = self.ivars();
        let step = desk.step.get();
        let at = Step::ALL.iter().position(|s| *s == step).unwrap();
        let title = |s| (0., self.text(s, 26., Weight::Bold, Shade::Ink));
        let line = |s| (8., self.text(s, 15., Weight::Regular, Shade::Sub));
        let back = || self.button("Back", sel!(snipbaraTurn:), at.saturating_sub(1), false);
        let parts = match step {
            Step::Hello => vec![
                (0., tour::view(self.mtm(), first)),
                (22., title("Show it, don’t explain it").1),
                line(
                    "Take a picture or record your screen, trim it, and paste it where people talk. Nothing leaves this Mac unless you send it.",
                ),
                (22., {
                    let start = self.button("Get Started", sel!(snipbaraTurn:), 1, true);
                    if first {
                        // Its ring doesn't wait for it to come in.
                        start.setFocusRingType(NSFocusRingType::None);
                    }
                    self.row(&[start])
                }),
            ],
            Step::Screen => {
                let ready = Permission::Screen.given();
                let next = self.button("Continue", sel!(snipbaraTurn:), 2, ready);
                next.setEnabled(ready);
                vec![
                    title("Let Snipbara see your screen"),
                    line(
                        "macOS asks this of every screen recorder. The rest can wait until you need it.",
                    ),
                    (22., self.permissions()),
                    (26., self.row(&[back(), next])),
                ]
            }
            Step::Keys => {
                let mut parts = vec![title("One shortcut to remember")];
                if desk.keys.is_empty() {
                    parts.push(line(
                        "You turned it off. Choose another one in Settings, or use the icon in the menu bar.",
                    ));
                } else {
                    parts.push(line(
                        "It opens the bar over whatever you are doing. Try it now.",
                    ));
                    parts.push((24., self.caps()));
                }
                parts.push((24., self.login()));
                let go = self.button("Try It", sel!(snipbaraTry:), 0, true);
                let later = self.button("Later", sel!(snipbaraLater:), 0, false);
                parts.push((26., self.row(&[back(), go, later])));
                parts
            }
        };
        let ground = &desk.ground;
        for old in ground.subviews() {
            old.removeFromSuperview();
        }
        let all = CGRect::new(CGPoint::default(), SIZE);
        let page = look::leaf(self.mtm(), all);
        let tall: f64 = parts
            .iter()
            .map(|(gap, v)| gap + v.frame().size.height)
            .sum();
        let mut y = ((SIZE.height - 27. - tall) / 2. + 6.).round();
        for (i, (gap, part)) in parts.into_iter().enumerate() {
            y += gap;
            let size = part.frame().size;
            part.setFrameOrigin(CGPoint::new(((SIZE.width - size.width) / 2.).round(), y));
            page.addSubview(&part);
            y += size.height;
            if first && i > 0 && !look::calm() {
                enter(
                    &part,
                    "transform.translation.y",
                    10.,
                    0.75 + 0.12 * i as f64,
                );
            }
        }
        ground.addSubview(&page);
        for i in 0..Step::ALL.len() {
            let x = SIZE.width / 2. - 17.5 + 14. * i as f64;
            let dot = NSBox::initWithFrame(
                NSBox::alloc(self.mtm()),
                look::rect(x, SIZE.height - 27., 7., 7.),
            );
            dot.setBoxType(NSBoxType::Custom);
            dot.setBorderWidth(0.);
            dot.setCornerRadius(3.5);
            let shade = if i == at { Shade::Sub } else { Shade::Press };
            dot.setFillColor(&shade.living());
            ground.addSubview(&dot);
        }
        if slide && !look::calm() {
            enter(&page, "transform.translation.x", 18., 0.);
        }
    }
}

/// Fade in from a little further away, after a while.
fn enter(view: &NSView, path: &str, from: f64, wait: f64) {
    view.setWantsLayer(true);
    let Some(layer) = view.layer() else { return };
    for (path, from, to) in [(path, from, 0.), ("opacity", 0., 1.)] {
        let path = NSString::from_str(path);
        let part = CABasicAnimation::animationWithKeyPath(Some(&path));
        // SAFETY: numbers fit both paths, and the constant never changes.
        unsafe {
            part.setFromValue(Some(&NSNumber::new_f64(from)));
            part.setToValue(Some(&NSNumber::new_f64(to)));
            part.setFillMode(kCAFillModeBackwards);
        }
        part.setBeginTime(CACurrentMediaTime() + wait);
        part.setDuration(0.26);
        let ease = CAMediaTimingFunction::functionWithControlPoints(0.2, 0., 0., 1.);
        part.setTimingFunction(Some(&ease));
        layer.addAnimation_forKey(&part, Some(&path));
    }
}

pub struct Welcome {
    window: Retained<NSWindow>,
    handler: Retained<Handler>,
}

impl Welcome {
    pub fn open(step: Step, keys: Vec<String>, wake: Wake) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        // SAFETY: the designated initializer. Welcome owns the window, so
        // closing must not release it as well.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                look::rect(0., 0., SIZE.width, SIZE.height),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str("Welcome to Snipbara"));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        let ground = look::leaf(mtm, CGRect::new(CGPoint::default(), SIZE));
        window.setContentView(Some(&ground));
        let desk = Desk {
            window: window.clone(),
            ground,
            step: Cell::new(step),
            keys,
            refused: RefCell::default(),
            presses: RefCell::default(),
            wake,
        };
        // SAFETY: NSObject's initializer.
        let handler: Retained<Handler> =
            unsafe { msg_send![super(Handler::alloc(mtm).set_ivars(desk)), init] };
        handler.lay(false, true);
        window.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
        window.center();
        let this = Self { window, handler };
        this.front();
        this
    }

    pub fn front(&self) {
        super::step_forward();
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn focused(&self) -> bool {
        self.window.isKeyWindow()
    }

    pub fn close(&self) {
        self.window.close();
    }

    /// Something was allowed.
    pub fn refresh(&self) {
        self.handler.paint(false);
    }

    /// The switch for opening at login, and why it didn't work.
    pub fn login(&self, problem: Option<String>) {
        self.handler.ivars().refused.replace(problem);
        self.handler.paint(false);
    }

    pub fn next(&self) -> Option<Press> {
        self.handler.ivars().presses.borrow_mut().pop_front()
    }
}

impl Drop for Welcome {
    fn drop(&mut self) {
        self.window.setDelegate(None);
        self.window.orderOut(None);
    }
}
