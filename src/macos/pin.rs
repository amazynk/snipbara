//! A picture that stays above the other windows. Drag it anywhere, or pull
//! its corner to resize it. What it can do shows up under the pointer. It
//! leaves the keyboard to the app someone works in, and a locked one lets
//! every click through as well.
use super::{
    bar::{Part, ease, ghost, quietly},
    button,
    card::home,
    glide::{Feel, Glide},
    look::{self, Shade, glass, rect, round},
    menu::{self},
    vision,
};
use crate::bar::{Entry, Face, Inbox, Press, Spec, Tap};
use crate::{capture::Frame, icons::Icon, media::Wake};
use anyhow::{Context, Result};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::AnyObject,
    sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_quartz_core::{
    CAAutoresizingMask, CALayer, kCAFilterTrilinear, kCAGravityResizeAspectFill,
};
use snipbara_engine::errors::Fill;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::Duration,
};

/// How wide it starts, and how far it can go.
const FIRST: f64 = 380.;
const LEAST: f64 = 120.;
const MOST: f64 = 900.;
/// The corner that resizes it.
const CORNER: f64 = 26.;
/// This much always stays on the screen.
const STAY: f64 = 48.;
const APART: f64 = 8.;
const FAINT: f64 = 0.2;

define_class!(
    // SAFETY: AppKit asks for focus and places the panel on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraPin"]
    struct Slab;
    unsafe impl NSObjectProtocol for Slab {}
    impl Slab {
        // For VoiceOver and the keyboard. A click never asks for it.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self)->bool {true}
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn stay(&self,frame:CGRect,_screen:Option<&NSScreen>)->CGRect {frame}
    }
);

struct State {
    inbox: Rc<Inbox>,
    menu: Vec<Entry>,
    k: f64,
    /// Its height for a width of 1.
    shape: Cell<f64>,
    glide: OnceCell<Retained<Glide>>,
    tools: Rc<Tools>,
    grip: Retained<CALayer>,
    /// Where the pointer went down, where the pin was, and whether that was
    /// on its corner.
    held: Cell<Option<(CGPoint, CGRect, bool)>>,
}

define_class!(
    // SAFETY: AppKit sends input to this view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraPinnedView"]
    #[ivars=State]
    struct Sheet;
    unsafe impl NSObjectProtocol for Sheet {}
    impl Sheet {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(acceptsFirstResponder))]
        fn responds(&self)->bool {true}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_e:&NSEvent) {self.hover(true);}
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent) {
            if e.clickCount() == 2 {
                self.ivars().held.set(None);
                return self.send(Tap::Edit);
            }
            let (at, side) = (e.locationInWindow(), CORNER * self.ivars().k);
            let corner = at.x > self.bounds().size.width - side && at.y < side;
            self.ivars().held.set(Some((NSEvent::mouseLocation(), self.place(), corner)));
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,_e:&NSEvent) {self.pull();}
        #[unsafe(method(mouseUp:))]
        fn up(&self,_e:&NSEvent) {self.ivars().held.set(None);}
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self,_e:&NSEvent)->Option<Retained<NSMenu>> {
            let state = self.ivars();
            Some(menu::build(MainThreadMarker::from(self), &state.menu, &state.inbox))
        }
        #[unsafe(method(didCloseMenu:withEvent:))]
        fn closed(&self,_menu:&NSMenu,_e:Option<&NSEvent>) {self.ivars().inbox.send(Press::Left);}
        #[unsafe(method(scrollWheel:))]
        fn scroll(&self,e:&NSEvent) {
            let step = e.scrollingDeltaY() * if e.hasPreciseScrollingDeltas() {1.} else {10.};
            if e.modifierFlags().contains(NSEventModifierFlags::Option) {
                self.fade(self.ivars().tools.seen.get() + step * 0.005);
            } else {
                self.scale((step * 0.005).exp());
            }
        }
        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self,e:&NSEvent) {self.scale(1. + e.magnification());}
        #[unsafe(method(snipbaraFade:))]
        fn faded(&self,dial:&NSSlider) {self.fade(dial.doubleValue());}
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent) {self.typed(e);}
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self,_:Option<&AnyObject>) {self.send(Tap::Close);}
        #[unsafe(method(performKeyEquivalent:))]
        fn command(&self,e:&NSEvent)->bool {
            let held = e.modifierFlags().contains(NSEventModifierFlags::Command);
            let text = e.charactersIgnoringModifiers().map(|t| t.to_string());
            let tap = match text.as_deref().filter(|_| held) {
                Some("c") => Tap::Copy,
                Some("e") => Tap::Edit,
                Some("w") => Tap::Close,
                _ => return false.into(),
            };
            self.send(tap);
            true
        }
    }
);

impl Sheet {
    fn send(&self, tap: Tap) {
        self.ivars().inbox.send(Press::Card(tap));
    }

    fn place(&self) -> CGRect {
        self.ivars().glide.get().map_or(CGRect::ZERO, |g| g.end())
    }

    fn hover(&self, on: bool) {
        let state = self.ivars();
        if state.tools.show(on) {
            state.grip.setOpacity(if on { 1. } else { 0. });
            // Someone has to notice when the pointer leaves again.
            state.inbox.send(Press::Left);
        }
    }

    fn put(&self, frame: CGRect, near: CGPoint) {
        let mtm = MainThreadMarker::from(self);
        if let (Some(glide), Some(screen)) = (self.ivars().glide.get(), home(mtm, near)) {
            glide.jump(keep(frame, screen.frame()), 1.);
        }
    }

    fn pull(&self) {
        let Some((from, start, corner)) = self.ivars().held.get() else {
            return;
        };
        let at = NSEvent::mouseLocation();
        let (dx, dy) = (at.x - from.x, at.y - from.y);
        if corner {
            // Along whichever way the pointer went further.
            let shape = self.ivars().shape.get();
            let wide = start.size.width + if dx.abs() > dy.abs() { dx } else { -dy / shape };
            let mut frame = self.sized(wide);
            frame.origin = CGPoint::new(
                start.origin.x,
                start.origin.y + start.size.height - frame.size.height,
            );
            return self.put(frame, middle(frame));
        }
        let mut frame = start;
        frame.origin.x += dx;
        frame.origin.y += dy;
        self.put(frame, at);
    }

    fn sized(&self, wide: f64) -> CGRect {
        let wide = wide.clamp(LEAST, MOST * self.ivars().k).round();
        rect(0., 0., wide, (wide * self.ivars().shape.get()).round())
    }

    /// Resize around the middle.
    fn scale(&self, factor: f64) {
        let old = self.place();
        let mut frame = self.sized(old.size.width * factor);
        let at = middle(old);
        frame.origin = CGPoint::new(at.x - frame.size.width / 2., at.y - frame.size.height / 2.);
        self.put(frame, at);
    }

    fn fade(&self, seen: f64) {
        let tools = &self.ivars().tools;
        let seen = seen.clamp(FAINT, 1.);
        tools.seen.set(seen);
        tools.dial.setDoubleValue(seen);
        if let Some(window) = self.window() {
            window.setAlphaValue(seen);
        }
    }

    /// Arrows move it, and resize it with Option held.
    fn typed(&self, e: &NSEvent) {
        let (x, y) = match e.keyCode() {
            123 => (-1., 0.),
            124 => (1., 0.),
            125 => (0., -1.),
            126 => (0., 1.),
            _ if e.isARepeat() => return,
            36 | 76 => return self.send(Tap::Edit),
            53 | 51 | 117 => return self.send(Tap::Close),
            _ => return,
        };
        let held = e.modifierFlags();
        let far = held.contains(NSEventModifierFlags::Shift);
        let step = if far { 10. } else { 1. };
        let mut frame = self.place();
        if held.contains(NSEventModifierFlags::Option) {
            return self.scale(1. + (x + y) * step * 4. / frame.size.width);
        }
        frame.origin.x += x * step;
        frame.origin.y += y * step;
        self.put(frame, middle(frame));
    }
}

fn middle(r: CGRect) -> CGPoint {
    CGPoint::new(
        r.origin.x + r.size.width / 2.,
        r.origin.y + r.size.height / 2.,
    )
}

/// Nobody can lose it over an edge or under the menu bar.
fn keep(r: CGRect, screen: CGRect) -> CGRect {
    let (left, low) = (screen.origin.x, screen.origin.y);
    let (right, high) = (left + screen.size.width, low + screen.size.height);
    let x = r.origin.x.clamp(left + STAY - r.size.width, right - STAY);
    let top = (r.origin.y + r.size.height).clamp(low + STAY, high - 32.);
    CGRect::new(CGPoint::new(x, top - r.size.height), r.size)
}

define_class!(
    // SAFETY: AppKit draws and moves it on the main thread.
    #[unsafe(super=NSSlider)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraDial"]
    struct Dial;
    unsafe impl NSObjectProtocol for Dial {}
    impl Dial {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        // The system's is gray while another app is active.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self,_dirty:CGRect) {
            let all = self.bounds();
            // The frame has the size of the interface, 20 points high at 1.
            let (k, mid) = (all.size.height / 20., all.size.height / 2.);
            let (side, thick) = (14. * k, 4. * k);
            let rail = |wide: f64| round(rect(0., mid - thick / 2., wide, thick), thick / 2.);
            let part = (self.doubleValue() - self.minValue()) / (self.maxValue() - self.minValue());
            let x = (all.size.width - side) * part;
            Shade::Press.on(self).setFill();
            rail(all.size.width).fill();
            Shade::Accent.on(self).setFill();
            rail(x + side / 2.).fill();
            let knob = round(rect(x + 0.5, mid - side / 2. + 0.5, side - 1., side - 1.), side / 2.);
            Shade::White.on(self).setFill();
            knob.fill();
            button::color(0, 0.3).setStroke();
            knob.setLineWidth(0.5);
            knob.stroke();
        }
    }
);

/// What a pin can do, in a row of its own above it.
struct Tools {
    panel: Retained<NSPanel>,
    dial: Retained<Dial>,
    size: CGSize,
    shown: Cell<bool>,
    /// How much of the pin is visible.
    seen: Cell<f64>,
}

impl Tools {
    fn new(mtm: MainThreadMarker, k: f64, editable: bool, inbox: &Rc<Inbox>) -> Self {
        let tall = 36. * k;
        let dial: Retained<Dial> = unsafe {
            // SAFETY: NSSlider's designated initializer, on the main thread.
            msg_send![super(Dial::alloc(mtm).set_ivars(())),
                initWithFrame: rect(36. * k, 8. * k, 84. * k, 20. * k)]
        };
        dial.setMinValue(FAINT);
        dial.setMaxValue(1.);
        dial.setDoubleValue(1.);
        dial.setContinuous(true);
        dial.setToolTip(Some(&NSString::from_str("Opacity")));
        dial.setAccessibilityLabel(Some(&NSString::from_str("Opacity")));
        let sun = NSImageView::new(mtm);
        sun.setFrame(rect(13. * k, 11. * k, 14. * k, 14. * k));
        sun.setAccessibilityElement(false);
        let part = |tap, icon, about: &str| {
            let spec = Spec::new(Press::Card(tap), Face::Tool, Some(icon), "", about);
            Part::new(mtm, spec, k, inbox.clone())
        };
        let lock = "Lock in Place. Clicks go through until you unlock it.";
        let parts = [
            Some(part(Tap::Lock, Icon::Lock, lock)),
            Some(part(Tap::Copy, Icon::Copy, "Copy")),
            editable.then(|| part(Tap::Edit, Icon::Pencil, "Edit")),
            Some(part(Tap::Close, Icon::Close, "Unpin")),
        ];
        let mut x = 128. * k;
        for part in parts.iter().flatten() {
            let size = part.space();
            part.setFrame(rect(x, (tall - size.height) / 2., size.width, size.height));
            x += size.width;
        }
        let size = CGSize::new(x + 4. * k, tall);
        let (panel, _) = ghost(mtm, CGRect::new(CGPoint::default(), size));
        let (outer, floor) = glass(mtm, size, tall / 2.);
        let icon = look::icon(Icon::Sun, 14. * k, Shade::Sub.now(&floor));
        sun.setImage(icon.as_deref());
        floor.addSubview(&sun);
        floor.addSubview(&dial);
        for part in parts.iter().flatten() {
            floor.addSubview(part);
        }
        panel.setContentView(Some(&outer));
        panel.setTitle(&NSString::from_str("Pinned picture"));
        panel.setHasShadow(true);
        panel.setLevel(NSFloatingWindowLevel);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setAllowsToolTipsWhenApplicationIsInactive(true);
        panel.setAlphaValue(0.);
        Self {
            panel,
            dial,
            size,
            shown: Cell::new(false),
            seen: Cell::new(1.),
        }
    }

    /// Above the pin, or below it, or on it where neither has room.
    fn follow(&self, pin: CGRect, screen: CGRect) {
        let CGSize { width, height } = self.size;
        let (low, high) = (screen.origin.y, screen.origin.y + screen.size.height);
        let (above, below) = (
            pin.origin.y + pin.size.height + APART,
            pin.origin.y - APART - height,
        );
        let y = if above + height <= high - 32. {
            above
        } else if below >= low + APART {
            below
        } else {
            pin.origin.y + pin.size.height - APART - height
        };
        let left = screen.origin.x + APART;
        let right = screen.origin.x + screen.size.width - APART - width;
        let x = (middle(pin).x - width / 2.).clamp(left, right.max(left));
        let at = CGPoint::new(x.round(), y.round());
        if self.panel.frame().origin != at {
            self.panel.setFrameOrigin(at);
        }
    }

    /// Whether that changed anything.
    fn show(&self, on: bool) -> bool {
        if self.shown.replace(on) == on {
            return false;
        }
        self.panel.setIgnoresMouseEvents(!on);
        if on {
            self.panel.orderFrontRegardless();
        }
        let panel = self.panel.clone();
        ease(
            Duration::from_millis(140),
            move || panel.animator().setAlphaValue(if on { 1. } else { 0. }),
            None,
        );
        true
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

pub struct Pin {
    panel: Retained<Slab>,
    view: Retained<Sheet>,
    inbox: Rc<Inbox>,
}

impl Pin {
    /// Comes from where the picture was on the screen. `nth` keeps several
    /// from covering each other.
    pub fn show(
        picture: &Frame,
        title: &str,
        editable: bool,
        from: Option<CGRect>,
        nth: usize,
        k: f64,
        wake: Wake,
    ) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("Pinning requires the main thread")?;
        let near = from.map_or_else(NSEvent::mouseLocation, middle);
        let screen = home(mtm, near).context("No display available")?;
        let (all, sharp) = (screen.frame(), screen.backingScaleFactor());
        let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
        let shape = h / w;
        let wide = (w / sharp)
            .min(FIRST * k)
            .min(all.size.height * 0.6 / shape)
            .max(LEAST)
            .round();
        let tall = (wide * shape).round();
        let off = 24. * (nth % 6) as f64;
        let place = rect(
            (all.origin.x + (all.size.width - wide) / 2. + off).round(),
            (all.origin.y + all.size.height - 96. - off - tall).round(),
            wide,
            tall,
        );
        // SAFETY: NSPanel's designated initializer, on the main thread.
        let panel: Retained<Slab> = unsafe {
            msg_send![super(Slab::alloc(mtm).set_ivars(())),
            initWithContentRect:place,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
        };
        panel.setTitle(&NSString::from_str(&format!("Pinned, {title}")));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setLevel(NSFloatingWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let inbox = Inbox::new(wake);
        let tools = Rc::new(Tools::new(mtm, k, editable, &inbox));
        let grip = CALayer::layer();
        let edit = Entry::Do("Edit", Press::Card(Tap::Edit), "");
        let mut menu = vec![Entry::Do("Copy", Press::Card(Tap::Copy), "")];
        menu.extend(editable.then_some(edit));
        menu.extend([
            Entry::Do("Lock in Place", Press::Card(Tap::Lock), ""),
            Entry::Line,
            Entry::Do("Unpin", Press::Card(Tap::Close), ""),
        ]);
        let state = State {
            inbox: inbox.clone(),
            menu,
            k,
            shape: Cell::new(shape),
            glide: OnceCell::new(),
            tools: tools.clone(),
            grip: grip.clone(),
            held: Cell::new(None),
        };
        let local = CGRect::new(CGPoint::default(), place.size);
        // SAFETY: NSView's designated initializer, on the main thread.
        let view: Retained<Sheet> =
            unsafe { msg_send![super(Sheet::alloc(mtm).set_ivars(state)), initWithFrame: local] };
        let layer = CALayer::layer();
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        quietly(|| {
            layer.setCornerRadius(12. * k);
            layer.setMasksToBounds(true);
            layer.setBorderWidth(0.5);
            layer.setBorderColor(Some(&button::color(0, 0.3).CGColor()));
            // SAFETY: immutable Core Animation constants.
            unsafe {
                layer.setContentsGravity(kCAGravityResizeAspectFill);
                layer.setMinificationFilter(kCAFilterTrilinear);
            }
            let side = 11. * k;
            grip.setFrame(rect(wide - side - 5. * k, 5. * k, side, side));
            grip.setCornerRadius(side / 2.);
            grip.setBackgroundColor(Some(&button::color(0xffffff, 1.).CGColor()));
            grip.setBorderColor(Some(&button::color(0, 0.45).CGColor()));
            grip.setBorderWidth(1.);
            grip.setOpacity(0.);
            grip.setAutoresizingMask(CAAutoresizingMask::LayerMinXMargin);
            layer.addSublayer(&grip);
        });
        // SAFETY: the view owns the area. InVisibleRect tracks its size.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                local,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&tracking);
        view.setAccessibilityElement(true);
        // SAFETY: an immutable AppKit constant.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        view.setAccessibilityLabel(Some(&NSString::from_str(&format!("Pinned, {title}"))));
        // SAFETY: the view implements the selector and outlives the slider.
        unsafe {
            tools.dial.setTarget(Some(&view));
            tools.dial.setAction(Some(sel!(snipbaraFade:)));
        }
        panel.setContentView(Some(&view));
        panel.makeFirstResponder(Some(&view));

        let start = from.unwrap_or(place);
        // The panel leads to this spring, so it can't hold on to the panel.
        let own = Weak::from_retained(&panel);
        let glide = Glide::new(mtm, start, 0., move |frame, seen| {
            let Some(own) = own.load() else { return };
            if own.frame() != frame {
                own.setFrame_display(frame, true);
            }
            let seen = seen * tools.seen.get();
            if own.alphaValue() != seen {
                own.setAlphaValue(seen);
            }
            if let Some(screen) = home(mtm, middle(frame)) {
                tools.follow(frame, screen.frame());
            }
        });
        view.ivars().glide.fill(glide.clone());
        let pin = Self { panel, view, inbox };
        pin.update(picture)?;
        pin.panel.orderFrontRegardless();
        // It was there already, so only its place changes.
        glide.jump(start, if from.is_some() { 1. } else { 0. });
        let settled = pin.panel.clone();
        let end: Box<dyn FnOnce()> = Box::new(move || settled.invalidateShadow());
        glide.to(&pin.view, place, 1., Feel::SOFT, Some(end));
        Ok(pin)
    }

    /// The same capture after an edit.
    pub fn update(&self, picture: &Frame) -> Result<()> {
        let state = self.view.ivars();
        let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
        // As sharp as its largest size on a Retina display.
        let most = (2. * MOST * state.k / w).min(1.) * w.max(h);
        let image = vision::image(picture.shrink(most.ceil() as u32))?;
        if let Some(layer) = self.view.layer() {
            quietly(|| {
                // SAFETY: a layer accepts and retains a CGImage.
                unsafe {
                    layer.setContents(Some(&*std::ptr::from_ref(&*image).cast::<AnyObject>()));
                }
            });
        }
        if state.shape.replace(h / w) != h / w {
            self.view.scale(1.);
        }
        Ok(())
    }

    pub fn next(&self) -> Option<Tap> {
        loop {
            match self.inbox.next()? {
                Press::Card(tap) => return Some(tap),
                _ => continue,
            }
        }
    }

    /// Take the tools away once the pointer left. Returns when to look again.
    pub fn tick(&self) -> Option<Duration> {
        let state = self.view.ivars();
        if !state.tools.shown.get() {
            return None;
        }
        let at = NSEvent::mouseLocation();
        let (pin, tools) = (self.panel.frame(), state.tools.panel.frame());
        let inside = |r: CGRect| {
            // Including the gap between the two.
            (r.origin.x..r.origin.x + r.size.width).contains(&at.x)
                && (r.origin.y - APART..r.origin.y + r.size.height + APART).contains(&at.y)
        };
        if state.held.get().is_none() && !inside(pin) && !inside(tools) {
            self.view.hover(false);
            return None;
        }
        Some(Duration::from_millis(120))
    }

    /// Clicks go through to what is below from here on.
    pub fn lock(&self) {
        self.view.hover(false);
        self.panel.setIgnoresMouseEvents(true);
    }

    pub fn locked(&self) -> bool {
        self.panel.ignoresMouseEvents()
    }

    pub fn unlock(&self) {
        self.panel.setIgnoresMouseEvents(false);
    }

    /// Fade away for good.
    pub fn leave(self) {
        let state = self.view.ivars();
        state.tools.show(false);
        self.panel.setIgnoresMouseEvents(true);
        let panel = self.panel.clone();
        let end: Box<dyn FnOnce()> = Box::new(move || panel.orderOut(None));
        if let Some(glide) = state.glide.get() {
            glide.to(&self.view, glide.now(), 0., Feel::QUICK, Some(end));
        }
    }
}
