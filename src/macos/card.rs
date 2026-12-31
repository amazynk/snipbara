//! Where captures land: a corner at the bottom. You see each picture fly
//! there from where it was taken. It waits a moment, then leans into the edge
//! with a corner still showing. A card never takes the keyboard, so typing
//! continues in the app underneath.
use super::{
    bar::{Part, ease, ghost, quietly},
    button,
    drag::Drag,
    glide::{Feel, Glide},
    look::{Shade, calm, glass, inside, leaf, rect},
    menu::{self},
    share::Picker,
    text::{Label, Weight, font, tag},
    vision,
};
use crate::bar::{Entry, Face, Inbox, Press, Spec, Tap, deeds};
use crate::{
    capture::Frame,
    media::Wake,
    parcel::{Outcome, Parcel},
    pile::{self, EDGE, FANNED, FOOT, Foot, OUT, Pictures, Pose, Side, fit},
    way::{FLIGHT, MEETS, OVER, Way},
};
use anyhow::{Context, Result};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::AnyObject,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSNumber, NSObjectProtocol, NSString};
use objc2_quartz_core::{
    CAKeyframeAnimation, CALayer, CAMediaTiming, kCAFillModeForwards, kCAGravityResize,
};
use snipbara_engine::errors::Fill;
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// The corner of the free part of a display that all cards count from.
fn corner(screen: &NSScreen, side: Side) -> (f64, f64) {
    let clear = screen.visibleFrame();
    let wide = match side {
        Side::Right => clear.size.width,
        Side::Left => 0.,
    };
    (clear.origin.x + wide, clear.origin.y)
}

/// A place in that corner on the screen.
fn on(screen: &NSScreen, side: Side, [x, y, w, h]: [f64; 4]) -> CGRect {
    let (end, low) = corner(screen, side);
    rect(end + side.mirror(x, w), low + y, w, h)
}

struct Body {
    wake: Wake,
    over: Cell<bool>,
    shut: OnceCell<Retained<Part>>,
}

define_class!(
    // SAFETY: AppKit tracks the pointer on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraCard"]
    #[ivars=Body]
    struct Whole;
    unsafe impl NSObjectProtocol for Whole {}
    impl Whole {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_e:&NSEvent) {self.hover(true);}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_e:&NSEvent) {self.hover(false);}
    }
);

impl Whole {
    fn hover(&self, on: bool) {
        let body = self.ivars();
        if body.over.replace(on) != on {
            if let Some(shut) = body.shut.get() {
                shut.setAlphaValue(if on { 1. } else { 0. });
            }
            (body.wake)();
        }
    }
}

struct Hand {
    wake: Wake,
    inbox: Rc<Inbox>,
    menu: Vec<Entry>,
    parcel: RefCell<Option<Arc<Parcel>>>,
    drag: RefCell<Option<Drag>>,
    /// Where the press began, and where the card was then.
    pressed: Cell<Option<(CGPoint, CGRect)>>,
    /// It moves out of the screen with the pointer.
    pushing: Cell<bool>,
    side: Cell<Side>,
    /// Leaning. The first press only brings it back.
    asleep: Cell<bool>,
    glide: OnceCell<Retained<Glide>>,
}

define_class!(
    // SAFETY: AppKit sends the mouse to the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraCardPicture"]
    #[ivars=Hand]
    struct Picture;
    unsafe impl NSObjectProtocol for Picture {}
    impl Picture {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseDown:))]
        fn down(&self,_e:&NSEvent) {
            let hand = self.ivars();
            hand.pushing.set(false);
            hand.pressed.set(hand.glide.get().filter(|_| !hand.asleep.get())
                .map(|g| (NSEvent::mouseLocation(), g.end())));
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,_e:&NSEvent) {self.pull();}
        #[unsafe(method(mouseUp:))]
        fn up(&self,_e:&NSEvent) {self.release();}
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self,_e:&NSEvent)->Option<Retained<NSMenu>> {
            let hand = self.ivars();
            Some(menu::build(MainThreadMarker::from(self), &hand.menu, &hand.inbox))
        }
        #[unsafe(method(didCloseMenu:withEvent:))]
        fn closed(&self,_menu:&NSMenu,_e:Option<&NSEvent>) {self.ivars().inbox.send(Press::Closed);}
        #[unsafe(method(accessibilityPerformPress))]
        fn pressed(&self)->bool {self.send(Tap::Edit);true}
    }
);

impl Picture {
    fn send(&self, tap: Tap) {
        self.ivars().inbox.send(Press::Card(tap));
    }

    /// Out of the screen puts it away. Any other way takes the file along.
    fn pull(&self) {
        let hand = self.ivars();
        let (Some((from, start)), Some(glide)) = (hand.pressed.get(), hand.glide.get()) else {
            return;
        };
        let at = NSEvent::mouseLocation();
        let (dx, dy) = (hand.side.get().out(at.x - from.x), at.y - from.y);
        if hand.pushing.get() {
            let mut frame = start;
            frame.origin.x += hand.side.get().out(dx.max(-8.));
            glide.jump(frame, 1.);
            return;
        }
        if dx.hypot(dy) < 4. || hand.drag.borrow().is_some() {
            return;
        }
        if dx > dy.abs() * 1.5 {
            hand.pushing.set(true);
            return;
        }
        let Some(parcel) = hand.parcel.borrow().clone() else {
            return;
        };
        hand.pressed.set(None);
        match Drag::begin(self, &parcel, hand.wake.clone()) {
            Ok(drag) => {
                *hand.drag.borrow_mut() = Some(drag);
                (hand.wake)();
            }
            Err(e) => snipbara_engine::note!("Could not start the drag: {e:#}"),
        }
    }

    fn release(&self) {
        let hand = self.ivars();
        let (Some((from, start)), Some(glide)) = (hand.pressed.take(), hand.glide.get()) else {
            return;
        };
        if !hand.pushing.take() {
            self.send(Tap::Edit);
        } else if hand.side.get().out(NSEvent::mouseLocation().x - from.x) > 40. {
            self.send(Tap::Close);
        } else {
            glide.to(self, start, 1., Feel::SETTLE, None);
        }
    }
}

/// The picture on its way, in a panel over the whole display that nobody can
/// touch.
struct Flight {
    panel: Retained<NSPanel>,
    began: Instant,
}

/// One part of the way, with a value for each picture. Core Animation shows
/// them, whatever the app is busy with.
fn key(path: &str, values: impl Iterator<Item = f32>) -> Retained<CAKeyframeAnimation> {
    let numbers: Vec<_> = values.map(|n| NSNumber::new_f64(n.into())).collect();
    let numbers = NSArray::from_retained_slice(&numbers);
    let move_ = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str(path)));
    // SAFETY: every path this is used with takes numbers.
    unsafe { move_.setValues(Some(numbers.cast_unchecked())) };
    move_.setDuration(FLIGHT.as_secs_f64());
    move_.setRemovedOnCompletion(false);
    // SAFETY: an immutable Core Animation constant.
    move_.setFillMode(unsafe { kCAFillModeForwards });
    move_
}

impl Flight {
    /// Both frames are on the screen, and `part` is how much of the height of
    /// the picture still shows at the end.
    fn start(
        mtm: MainThreadMarker,
        image: &CGImage,
        screen: CGRect,
        from: CGRect,
        to: CGRect,
        part: f64,
    ) -> Self {
        let (panel, root) = ghost(mtm, screen);
        panel.setLevel(NSStatusWindowLevel + 1);
        let (shade, face) = (CALayer::layer(), CALayer::layer());
        // The way counts from the top.
        let tall = screen.size.height;
        let place = |r: CGRect| {
            let CGRect { origin, size } = r;
            let y = screen.origin.y + tall - origin.y - size.height;
            crate::draw::rect(
                (origin.x - screen.origin.x) as f32,
                y as f32,
                size.width as f32,
                size.height as f32,
            )
        };
        let (start, end) = (place(from), place(to));
        // Enough for every picture of a fast display.
        let steps = (FLIGHT.as_secs_f64() * 120.).round() as u16;
        let way: Vec<_> = (0..=steps)
            .map(|i| Way::at(f32::from(i) / f32::from(steps), start, end, part as f32))
            .collect();
        let first = f64::from(way[0].part);
        quietly(|| {
            for layer in [&shade, &face] {
                layer.setBounds(CGRect::new(CGPoint::default(), from.size));
                layer.setCornerRadius(4.);
            }
            shade.setAnchorPoint(CGPoint::new(0., 1.));
            shade.setPosition(CGPoint::new(start.x.into(), tall - f64::from(start.y)));
            shade.setBackgroundColor(Some(&button::color(0xffffff, 1.).CGColor()));
            shade.setShadowOpacity(0.4);
            shade.setShadowRadius(24.);
            shade.setShadowOffset(CGSize::new(0., -14.));
            face.setAnchorPoint(CGPoint::default());
            face.setMasksToBounds(true);
            face.setBorderWidth(1.);
            face.setBorderColor(Some(&button::color(0xffffff, 0.8).CGColor()));
            // SAFETY: a layer accepts and retains a CGImage. The gravity is an
            // immutable constant.
            unsafe {
                face.setContents(Some(&*std::ptr::from_ref(image).cast::<AnyObject>()));
                face.setContentsGravity(kCAGravityResize);
            }
            face.setContentsRect(rect(0., 1. - first, 1., first));
            shade.addSublayer(&face);
            root.addSublayer(&shade);
        });
        panel.orderFrontRegardless();

        let add = |layer: &CALayer, path: &str, value: &dyn Fn(&Way) -> f32| {
            let move_ = key(path, way.iter().map(value));
            layer.addAnimation_forKey(&move_, Some(&NSString::from_str(path)));
        };
        let tall = tall as f32;
        add(&shade, "position.x", &|w| w.at.x);
        add(&shade, "position.y", &|w| tall - w.at.y);
        add(&shade, "shadowOpacity", &|w| 0.4 * w.shade);
        for layer in [&shade, &face] {
            add(layer, "bounds.size.width", &|w| w.at.w);
            add(layer, "bounds.size.height", &|w| w.at.h);
            add(layer, "cornerRadius", &|w| w.round);
        }
        // The aspect of what shows changes on the way, never its scale.
        add(&face, "contentsRect.size.height", &|w| w.part);
        add(&face, "contentsRect.origin.y", &|w| 1. - w.part);
        add(&face, "borderWidth", &|w| w.edge);
        Self {
            panel,
            began: Instant::now(),
        }
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

/// The display with this point on it.
pub fn home(mtm: MainThreadMarker, near: CGPoint) -> Option<Retained<NSScreen>> {
    let screens = NSScreen::screens(mtm);
    let on = screens.iter().find(|s| {
        let f = s.frame();
        (f.origin.x..f.origin.x + f.size.width).contains(&near.x)
            && (f.origin.y..f.origin.y + f.size.height).contains(&near.y)
    });
    on.or_else(|| NSScreen::mainScreen(mtm))
}

/// What a new card shows and where it comes from.
pub struct News<'a> {
    pub pictures: Pictures,
    pub title: &'a str,
    /// Of a recording.
    pub length: Option<&'a str>,
    pub from: Option<CGRect>,
}

pub struct Card {
    mtm: MainThreadMarker,
    k: f64,
    panel: Retained<NSPanel>,
    whole: Retained<Whole>,
    /// Everything on the plate.
    sheet: Retained<NSView>,
    picture: Retained<Picture>,
    inner: Retained<CALayer>,
    foot: Retained<NSView>,
    parts: RefCell<(Option<Foot>, Vec<Retained<Part>>)>,
    /// What it says until those are there.
    wait: RefCell<Option<Label>>,
    /// On the lower edge of the picture.
    chip: RefCell<Option<Retained<Part>>>,
    size: CGSize,
    screen: Retained<NSScreen>,
    glide: Retained<Glide>,
    flight: RefCell<Option<Flight>>,
    inbox: Rc<Inbox>,
}

impl Card {
    /// Comes to the corner of the display it was taken on. `arrange` places it.
    pub fn show(news: News, side: Side, k: f64, wake: Wake) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("A card requires the main thread")?;
        let near = news.from.map_or_else(NSEvent::mouseLocation, |r| {
            CGPoint::new(
                r.origin.x + r.size.width / 2.,
                r.origin.y + r.size.height / 2.,
            )
        });
        let screen = home(mtm, near).context("No display available")?;
        let fit = fit(news.pictures.size, k);
        let size = fit.card(k);
        let start = on(&screen, side, pile::first(size, k));
        let size = CGSize::new(size.0, size.1);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0., 0., size.width + OUT * k, size.height + OUT * k),
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&NSString::from_str(news.title));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setAllowsToolTipsWhenApplicationIsInactive(true);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let inbox = Inbox::new(wake.clone());
        let body = Body {
            wake: wake.clone(),
            over: Cell::new(false),
            shut: OnceCell::new(),
        };
        let all = panel.frame().size;
        // SAFETY: NSView's designated initializer, on the main thread.
        let whole: Retained<Whole> = unsafe {
            msg_send![super(Whole::alloc(mtm).set_ivars(body)),
                initWithFrame: rect(0., 0., all.width, all.height)]
        };
        whole.setWantsLayer(true);
        let (plate, floor) = glass(mtm, size, 18. * k);
        plate.setFrameOrigin(CGPoint::new(OUT * k, 0.));
        whole.addSubview(&plate);
        // Its top stays in place while the plate changes its height.
        let sheet = leaf(mtm, rect(0., 0., size.width, size.height));
        sheet.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        sheet.setWantsLayer(true);
        floor.addSubview(&sheet);

        let hand = Hand {
            wake,
            inbox: inbox.clone(),
            menu: deeds(news.length.is_some(), false, Press::Card),
            parcel: RefCell::new(None),
            drag: RefCell::new(None),
            pressed: Cell::new(None),
            pushing: Cell::new(false),
            side: Cell::new(side),
            asleep: Cell::new(false),
            glide: OnceCell::new(),
        };
        let place = rect(EDGE * k, EDGE * k, fit.all.0, fit.all.1);
        // SAFETY: as above.
        let picture: Retained<Picture> =
            unsafe { msg_send![super(Picture::alloc(mtm).set_ivars(hand)), initWithFrame: place] };
        let back = CALayer::layer();
        back.setCornerRadius(12. * k);
        back.setBorderWidth(0.5);
        back.setBorderColor(Some(&button::color(0, 0.18).CGColor()));
        picture.setLayer(Some(&back));
        picture.setWantsLayer(true);
        picture.setClipsToBounds(true);
        back.setBackgroundColor(Some(&Shade::Under.on(&picture).CGColor()));
        let inner = CALayer::layer();
        let [left, above, wide, shown] = fit.inner;
        let from_top = fit.all.1 - above - shown;
        inner.setFrame(rect(left, from_top, wide, shown));
        inner.setZPosition(-1.);
        // SAFETY: an immutable Core Animation constant.
        inner.setContentsGravity(unsafe { kCAGravityResize });
        back.addSublayer(&inner);
        sheet.addSubview(&picture);
        if let Some(length) = news.length {
            let image = tag(length, k);
            let size = image.size();
            let view = NSImageView::imageViewWithImage(&image, mtm);
            view.setFrame(rect(6. * k, 6. * k, size.width, size.height));
            view.setAccessibilityElement(false);
            picture.addSubview(&view);
        }
        picture.setToolTip(Some(&NSString::from_str(pile::TIP)));
        picture.setAccessibilityElement(true);
        // SAFETY: an immutable AppKit constant.
        picture.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        let name = match news.length {
            Some(length) => format!("Edit {}, recording, {length}", news.title),
            None => format!("Edit {}", news.title),
        };
        picture.setAccessibilityLabel(Some(&NSString::from_str(&name)));

        let foot = leaf(
            mtm,
            rect(EDGE * k, EDGE * k + fit.all.1, fit.all.0, (FOOT + EDGE) * k),
        );
        foot.setWantsLayer(true);
        sheet.addSubview(&foot);
        let shut = Spec::new(Press::Card(Tap::Close), Face::Shut, None, "", pile::SHUT);
        let shut = Part::new(mtm, shut, k, inbox.clone());
        let cross = 24. * k;
        let high = whole.bounds().size.height - cross - k;
        shut.setFrame(rect(k, high, cross, cross));
        shut.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        shut.setAlphaValue(0.);
        whole.addSubview(&shut);
        whole.ivars().shut.fill(shut.clone());
        // SAFETY: the view owns the area. InVisibleRect tracks its size.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                objc2::AnyThread::alloc(),
                whole.bounds(),
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&whole),
                None,
            )
        };
        whole.addTrackingArea(&tracking);
        panel.setContentView(Some(&whole));

        let edges = [Side::Left, Side::Right].map(|side| corner(&screen, side).0);
        // The panel leads to this spring, so it can't hold on to the panel.
        let (own, view) = (Weak::from_retained(&panel), Weak::from_retained(&plate));
        let shut = Weak::from_retained(&shut);
        let out = OUT * k;
        // The panel ends at the edges of its display, or it would show up on
        // the one beside it.
        let glide = Glide::new(mtm, start, 0., move |f, seen| {
            let (Some(own), Some(view)) = (own.load(), view.load()) else {
                return;
            };
            let from = (f.origin.x - out).max(edges[0]);
            let to = (f.origin.x + f.size.width).min(edges[1]);
            // How much of the plate the left edge hides.
            let hidden = from - (f.origin.x - out);
            let gone = to - from.max(f.origin.x) < 1.;
            let at = rect(from, f.origin.y, (to - from).max(1.), f.size.height + out);
            if own.frame() != at {
                own.setFrame_display(at, true);
            }
            if view.frame().size != f.size {
                view.setFrameSize(f.size);
            }
            let left = CGPoint::new(out - hidden, 0.);
            if view.frame().origin != left {
                view.setFrameOrigin(left);
                if let Some(shut) = shut.load() {
                    shut.setFrameOrigin(CGPoint::new(k - hidden, shut.frame().origin.y));
                }
            }
            let seen = if gone { 0. } else { seen };
            if own.alphaValue() != seen {
                own.setAlphaValue(seen);
                own.setIgnoresMouseEvents(seen < 0.5);
            }
        });
        picture.ivars().glide.fill(glide.clone());
        panel.orderFrontRegardless();

        let card = Self {
            mtm,
            k,
            panel,
            whole,
            sheet,
            picture,
            inner,
            foot,
            parts: RefCell::default(),
            wait: RefCell::default(),
            chip: RefCell::default(),
            size,
            screen,
            glide,
            flight: RefCell::new(None),
            inbox,
        };
        let Pictures {
            small, large, part, ..
        } = news.pictures;
        card.set(small)?;
        if let Some(from) = news.from.filter(|_| !calm()) {
            let to = rect(
                start.origin.x + EDGE * k + left,
                start.origin.y + (EDGE + FOOT) * k + from_top,
                wide,
                shown,
            );
            let screen = card.screen.frame();
            let image = vision::image(large)?;
            let flight = Flight::start(mtm, &image, screen, from, to, fit.part / part);
            card.flight.replace(Some(flight));
        }
        Ok(card)
    }

    /// Replace the picture with one of the same shape.
    pub fn update(&self, picture: &Frame) -> Result<()> {
        self.set(Pictures::of(picture, None)?.small)
    }

    fn set(&self, small: Frame) -> Result<()> {
        let image = vision::image(small)?;
        quietly(|| {
            // SAFETY: a layer accepts and retains a CGImage.
            unsafe {
                self.inner
                    .setContents(Some(&*std::ptr::from_ref(&*image).cast::<AnyObject>()));
            }
        });
        Ok(())
    }

    pub fn next(&self) -> Option<Tap> {
        let drag = &self.picture.ivars().drag;
        let outcome = drag.borrow().as_ref().and_then(Drag::outcome);
        if let Some(outcome) = outcome {
            *drag.borrow_mut() = None;
            if outcome == Outcome::Dropped {
                return Some(Tap::Dropped);
            }
        }
        loop {
            match self.inbox.next()? {
                Press::Card(tap) => return Some(tap),
                // Until then a menu kept the pointer to itself.
                Press::Closed => {
                    let at = NSEvent::mouseLocation();
                    self.whole.hover(inside(self.panel.frame(), at));
                }
                _ => {}
            }
        }
    }

    pub fn hovered(&self) -> bool {
        self.whole.ivars().over.get()
    }

    pub fn dragging(&self) -> bool {
        let hand = self.picture.ivars();
        hand.drag.borrow().is_some() || hand.pushing.get()
    }

    /// What a drag takes along. Nothing while the picture changes.
    pub fn offer(&self, parcel: Option<Arc<Parcel>>) {
        *self.picture.ivars().parcel.borrow_mut() = parcel;
    }

    /// Bring the row under the picture up to date.
    pub fn foot(&self, now: Foot) {
        let mut parts = self.parts.borrow_mut();
        let before = parts.0.replace(now);
        if before == Some(now) {
            return;
        }
        let k = self.k;
        self.chip(now.chip());
        let middle = 22. * k;
        if now.busy != before.is_some_and(|b| b.busy) || before.is_none() {
            for old in self.foot.subviews().to_vec() {
                old.removeFromSuperview();
            }
            parts.1.clear();
        }
        if now.busy
            && before.is_some_and(|b| b.busy)
            && let Some(label) = &*self.wait.borrow()
        {
            let tall = label.say(&now.wait()).height;
            label.put(30. * k, middle - tall / 2.);
            return;
        }
        if now.busy {
            let wheel = NSProgressIndicator::initWithFrame(
                NSProgressIndicator::alloc(self.mtm),
                rect(8. * k, middle - 8., 16., 16.),
            );
            wheel.setStyle(NSProgressIndicatorStyle::Spinning);
            wheel.setControlSize(NSControlSize::Small);
            // SAFETY: the sender may be nil.
            unsafe { wheel.startAnimation(None) };
            let words = font(13. * k, Weight::Regular);
            let label = Label::new(self.mtm, &words, &Shade::Sub.living());
            let tall = label.say(&now.wait()).height;
            label.put(30. * k, middle - tall / 2.);
            self.foot.addSubview(&wheel);
            self.foot.addSubview(label.view());
            *self.wait.borrow_mut() = Some(label);
            return;
        }
        let [copy, save, edit, more] = now.row();
        let more = more.menu(self.picture.ivars().menu.clone());
        let row = [copy, save, edit, more];
        let fresh = parts.1.is_empty();
        let mut x = self.foot.bounds().size.width - 3. * 32. * k;
        for (i, spec) in row.into_iter().enumerate() {
            if fresh {
                let part = Part::new(self.mtm, spec.clone(), k, self.inbox.clone());
                self.foot.addSubview(&part);
                parts.1.push(part);
            }
            let part = &parts.1[i];
            part.adopt(&spec);
            let size = part.space();
            let at = if i == 0 { 0. } else { x };
            part.setFrame(rect(
                at,
                (middle - size.height / 2.).round(),
                size.width,
                size.height,
            ));
            if i > 0 {
                x += size.width;
            }
        }
    }

    fn chip(&self, now: Option<Spec>) {
        let mut chip = self.chip.borrow_mut();
        let Some(spec) = now else {
            if let Some(old) = chip.take() {
                old.removeFromSuperview();
            }
            return;
        };
        let part = chip.get_or_insert_with(|| {
            let part = Part::new(self.mtm, spec.clone(), self.k, self.inbox.clone());
            self.picture.addSubview(&part);
            part.setAlphaValue(0.);
            let view = part.clone();
            ease(
                Duration::from_millis(180),
                move || view.animator().setAlphaValue(1.),
                None,
            );
            part
        });
        part.adopt(&spec);
        let (size, k) = (part.space(), self.k);
        // The length of a recording is in the other corner.
        let x = match spec.press {
            Press::Card(Tap::Agent) => self.picture.bounds().size.width - 8. * k - size.width,
            _ => 8. * k,
        };
        part.setFrame(rect(x, 8. * k, size.width, size.height));
    }

    fn part(&self, tap: Tap) -> Option<Retained<Part>> {
        let parts = &self.parts.borrow().1;
        let found = parts.iter().find(|p| p.press() == Press::Card(tap));
        found.cloned()
    }

    /// Open the share menu above its button.
    pub fn share(&self, file: &std::path::Path, wake: Wake) -> Result<Picker> {
        let button = self.part(Tap::More).context("The capture is not ready")?;
        Picker::show(file, &button, button.bounds(), wake)
    }

    /// Keep going until the picture has landed. Returns when to look again.
    pub fn tick(&self) -> Option<Duration> {
        let began = self.flight.borrow().as_ref()?.began;
        let gone = began.elapsed();
        if gone >= OVER {
            self.flight.take();
            return None;
        }
        Some(MEETS.checked_sub(gone).unwrap_or(OVER - gone))
    }

    fn flying(&self) -> bool {
        let flight = self.flight.borrow();
        flight.as_ref().is_some_and(|f| f.began.elapsed() < MEETS)
    }

    /// Where its picture is on the screen.
    pub fn place(&self) -> CGRect {
        let at = self.picture.convertRect_toView(self.picture.bounds(), None);
        self.panel.convertRectToScreen(at)
    }

    /// Cards on different displays wait in separate piles.
    pub fn display(&self) -> (i64, i64) {
        let origin = self.screen.frame().origin;
        (origin.x as i64, origin.y as i64)
    }

    pub fn send(&self, tap: Tap) {
        self.inbox.send(Press::Card(tap));
    }

    /// Leave for good.
    pub fn leave(&self, aside: bool) {
        self.flight.take();
        let panel = self.panel.clone();
        let mut frame = self.glide.now();
        if aside {
            let screen = self.screen.frame();
            frame.origin.x = match self.picture.ivars().side.get() {
                Side::Right => screen.origin.x + screen.size.width + 40.,
                Side::Left => screen.origin.x - frame.size.width - 40.,
            };
        }
        self.panel.setIgnoresMouseEvents(true);
        let feel = if aside { Feel::SOFT } else { Feel::QUICK };
        let seen = if aside { 1. } else { 0. };
        let end: Box<dyn FnOnce()> = Box::new(move || panel.orderOut(None));
        self.glide.to(&self.whole, frame, seen, feel, Some(end));
    }

    /// Back from Undo.
    pub fn back(&self) {
        self.panel.orderFrontRegardless();
        self.whole.hover(false);
    }
}

/// Put the cards of one display in their places, the newest first. All of
/// them are out of sight while someone chooses what to capture.
pub fn arrange(cards: &[&Card], side: Side, pose: Pose, hidden: bool) {
    let Some(first) = cards.first() else {
        return;
    };
    // The others stay as they are until the new one covers them.
    if cards.len() > 1 && first.flying() {
        arrange(&cards[1..], side, pose, hidden);
        return arrange(&cards[..1], side, pose, hidden);
    }
    // From the back, so the newest ends up in front.
    for card in cards.iter().rev() {
        if card.panel.isVisible() {
            continue;
        }
        card.panel.orderFrontRegardless();
    }
    let clear = first.screen.visibleFrame().size.height;
    let sizes: Vec<_> = cards
        .iter()
        .map(|c| (c.size.width, c.size.height))
        .collect();
    let seats = pile::seats(&sizes, pose, first.k, clear);
    for (card, seat) in cards.iter().zip(seats) {
        let (seen, behind) = (seat.seen, seat.behind);
        let frame = on(&first.screen, side, seat.at);
        let seen = seen && !hidden && !card.flying();
        let hand = card.picture.ivars();
        hand.asleep.set(pose == Pose::Lean);
        hand.side.set(side);
        let shown = if behind { 0. } else { 1. };
        if card.sheet.alphaValue() != shown {
            fade(&card.sheet, shown);
        }
        let foot = if pose == Pose::Lean { 0. } else { 1. };
        if card.foot.alphaValue() != foot {
            fade(&card.foot, foot);
        }
        if hand.pushing.get() {
            continue;
        }
        let seen = match (seen, hand.drag.borrow().is_some()) {
            (false, _) => 0.,
            // The file is under the pointer now.
            (_, true) => 0.35,
            _ => 1.,
        };
        let feel = match pose {
            Pose::Lean => Feel::SOFT,
            _ if hidden || card.flight.borrow().is_some() => Feel::QUICK,
            _ => Feel::SETTLE,
        };
        card.glide.to(&card.whole, frame, seen, feel, None);
    }
}

fn fade(view: &NSView, to: f64) {
    let view = view.retain();
    super::bar::ease(
        Duration::from_millis(140),
        move || view.animator().setAlphaValue(to),
        None,
    );
}

/// Whether the pointer is close enough to keep the cards apart.
pub fn near(cards: &[&Card], side: Side) -> bool {
    let at = NSEvent::mouseLocation();
    cards.first().is_some_and(|first| {
        let (end, low) = corner(&first.screen, side);
        let ends = cards.iter().map(|c| c.glide.end());
        let ends = ends.map(|f| {
            let CGSize { width, height } = f.size;
            let x = side.mirror(f.origin.x - end, width);
            [x, f.origin.y - low, width, height]
        });
        let reach = pile::reach(ends, first.size.width, first.k);
        inside(on(&first.screen, side, reach), at)
    })
}

/// Above the cards while they are apart: the way to all the others.
pub struct Others {
    panel: Retained<NSPanel>,
    inbox: Rc<Inbox>,
    size: CGSize,
    shown: Cell<bool>,
}

impl Others {
    pub fn new(k: f64, wake: Wake) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let inbox = Inbox::new(wake);
        let spec = Spec::new(Press::Shots, Face::Wide, None, "Show All", "");
        let part = Part::new(mtm, spec, k, inbox.clone());
        let size = part.space();
        let all = CGRect::new(CGPoint::default(), size);
        let (panel, _) = ghost(mtm, all);
        let (outer, floor) = glass(mtm, size, size.height / 2.);
        part.setFrame(all);
        floor.addSubview(&part);
        panel.setContentView(Some(&outer));
        panel.setTitle(&NSString::from_str("Show all captures"));
        panel.setHasShadow(true);
        panel.setLevel(NSStatusWindowLevel);
        panel.setAlphaValue(0.);
        Some(Self {
            panel,
            inbox,
            size,
            shown: Cell::new(false),
        })
    }

    pub fn show(&self, cards: &[&Card], on: bool) {
        if on && let Some(first) = cards.first() {
            let clear = first.screen.visibleFrame();
            let high = clear.origin.y + clear.size.height;
            let tops = cards.iter().take(FANNED).map(|c| c.glide.end());
            let tops = tops.map(|f| f.origin.y + f.size.height);
            // Those without room don't show.
            let top = tops.filter(|t| *t <= high).fold(0., f64::max);
            let at = CGPoint::new(
                first.glide.end().origin.x,
                (top + 18. * first.k)
                    .min(high - self.size.height - 4.)
                    .round(),
            );
            if self.panel.frame().origin != at {
                self.panel.setFrameOrigin(at);
            }
        }
        if self.shown.replace(on) == on {
            return;
        }
        self.panel.setIgnoresMouseEvents(!on);
        if on {
            self.panel.orderFrontRegardless();
        }
        let panel = self.panel.clone();
        super::bar::ease(
            Duration::from_millis(160),
            move || panel.animator().setAlphaValue(if on { 1. } else { 0. }),
            None,
        );
    }

    pub fn pressed(&self) -> bool {
        self.inbox.next().is_some()
    }
}

impl Drop for Others {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        // Someone who left on purpose finishes on the way out.
        if self.panel.ignoresMouseEvents() && self.panel.isVisible() {
            return;
        }
        self.panel.orderOut(None);
    }
}
