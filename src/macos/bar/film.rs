//! The captures from before, side by side with the newest first. Every
//! picture is whole and equally high. Only very long pages are cut, at the
//! bottom.
use super::{Mark, Part, Plate, capy::quietly};
use crate::bar::{Entry, Face, Inbox, Press, Reel, Spec, Still, Tap, deeds};
use crate::{
    icons::Icon,
    macos::{
        drag::Drag,
        glide::{Feel, Glide},
        look::{Shade, calm, leaf, rect},
        menu,
        text::{Label, Weight, font, tag},
    },
    media::Wake,
    parcel::{Outcome, Parcel},
    reel::{self, ABOVE, APART, ARROW, HIGH, NOTCH, SIDE, TALL, Wheel},
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGPath;
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityCenter, kCAGravityResizeAspect};
use snipbara_engine::errors::Fill;
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

struct Look {
    still: RefCell<Still>,
    at: Cell<usize>,
    chosen: Cell<bool>,
    over: Cell<bool>,
    k: f64,
    inbox: Rc<Inbox>,
    wake: Wake,
    ring: Retained<CALayer>,
    page: Retained<CALayer>,
    tag: Retained<CALayer>,
    pressed: Cell<Option<(CGPoint, Instant)>>,
    parcel: RefCell<Option<Arc<Parcel>>>,
    drag: RefCell<Option<Drag>>,
    /// Under the pointer: what people do most, and a menu with the rest.
    tools: OnceCell<(Retained<NSView>, [Retained<Part>; 3])>,
}

define_class!(
    // SAFETY: AppKit sends the mouse to the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraStill"]
    #[ivars=Look]
    struct Shot;
    unsafe impl NSObjectProtocol for Shot {}
    impl Shot {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self)->bool {false}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_e:&NSEvent) {self.hover(true);}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_e:&NSEvent) {self.hover(false);}
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent) {
            let look = self.ivars();
            look.pressed.set(Some((e.locationInWindow(), Instant::now())));
            look.inbox.send(Press::Grab(look.at.get()));
            if e.clickCount() == 2 {
                look.pressed.set(None);
                look.inbox.send(Press::Card(Tap::Edit));
            }
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,e:&NSEvent) {self.pull(e.locationInWindow());}
        #[unsafe(method(mouseUp:))]
        fn up(&self,_e:&NSEvent) {self.ivars().pressed.set(None);}
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self,_e:&NSEvent)->Option<Retained<NSMenu>> {
            Some(menu::build(MainThreadMarker::from(self), &self.deeds(), &self.ivars().inbox))
        }
        #[unsafe(method(didCloseMenu:withEvent:))]
        fn closed(&self,_menu:&NSMenu,_e:Option<&NSEvent>) {
            self.look_again();
            self.ivars().inbox.send(Press::Closed);
        }
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn changed(&self) {self.paint(false);}
        #[unsafe(method(accessibilityPerformPress))]
        fn chosen(&self)->bool {
            let look = self.ivars();
            look.inbox.send(Press::Choose(look.at.get()));
            true
        }
    }
);

impl Shot {
    fn new(
        mtm: MainThreadMarker,
        still: &Still,
        k: f64,
        inbox: Rc<Inbox>,
        wake: Wake,
    ) -> Retained<Self> {
        let look = Look {
            still: RefCell::new(still.clone()),
            at: Cell::new(0),
            chosen: Cell::new(false),
            over: Cell::new(false),
            k,
            inbox,
            wake,
            ring: CALayer::layer(),
            page: CALayer::layer(),
            tag: CALayer::layer(),
            pressed: Cell::new(None),
            parcel: RefCell::new(None),
            drag: RefCell::new(None),
            tools: OnceCell::new(),
        };
        let frame = CGRect::default();
        // SAFETY: NSView's designated initializer, on the main thread.
        let this: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(look)), initWithFrame: frame] };
        let host = CALayer::layer();
        this.setLayer(Some(&host));
        this.setWantsLayer(true);
        let Look {
            ring, page, tag, ..
        } = this.ivars();
        for layer in [ring, page, tag] {
            host.addSublayer(layer);
        }
        host.setShadowOpacity(0.2);
        host.setShadowRadius(6. * k);
        host.setShadowOffset(CGSize::new(0., -3. * k));
        ring.setBorderWidth(3. * k);
        ring.setCornerRadius(13. * k);
        page.setCornerRadius(8. * k);
        page.setMasksToBounds(true);
        page.setBorderWidth(0.5);
        // SAFETY: the view owns the area. InVisibleRect tracks its size.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                objc2::AnyThread::alloc(),
                frame,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&tracking);
        this.setAccessibilityElement(true);
        // SAFETY: an immutable AppKit constant.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
        this
    }

    fn show(&self, still: &Still, at: usize, chosen: bool, frame: CGRect) {
        let look = self.ivars();
        look.at.set(at);
        let moved = self.frame() != frame;
        if moved {
            self.setFrame(frame);
        }
        let new = *look.still.borrow() != *still || look.page.bounds().size.width == 0.;
        let turned = look.chosen.replace(chosen) != chosen;
        if new {
            look.still.replace(still.clone());
        }
        if new || moved {
            self.fill();
            self.equip();
        }
        if new || moved || turned {
            self.paint(false);
        }
        self.setAccessibilitySelected(chosen);
    }

    fn fill(&self) {
        let look = self.ivars();
        let (still, k) = (look.still.borrow(), look.k);
        let name = match still.length.as_str() {
            "" => still.name.clone(),
            length => format!("{}, recording, {length}", still.name),
        };
        self.setAccessibilityLabel(Some(&NSString::from_str(&name)));
        let all = self.bounds();
        let page = rect(RING * k, RING * k, all.size.width - 2. * RING * k, HIGH * k);
        quietly(|| {
            look.page.setFrame(page);
            look.ring.setFrame(rect(
                page.origin.x - 5. * k,
                page.origin.y - 5. * k,
                page.size.width + 10. * k,
                page.size.height + 10. * k,
            ));
            // SAFETY: a layer accepts an NSImage as its contents. Both
            // gravities are immutable constants.
            unsafe {
                look.page.setContentsScale(2.);
                look.page.setContentsGravity(if still.tiny {
                    kCAGravityCenter
                } else {
                    kCAGravityResizeAspect
                });
                look.page
                    .setContents(still.picture.as_deref().map(|i| i as _));
            }
            look.tag.setHidden(still.length.is_empty());
            if !still.length.is_empty() {
                let image = tag(&still.length, k);
                let size = image.size();
                look.tag.setFrame(rect(
                    page.origin.x + 6. * k,
                    page.origin.y + 6. * k,
                    size.width,
                    size.height,
                ));
                // SAFETY: as above.
                unsafe { look.tag.setContents(Some(&image)) };
            }
            let radius = 8. * k;
            // SAFETY: no transform is passed.
            let path = unsafe { CGPath::with_rounded_rect(page, radius, radius, std::ptr::null()) };
            if let Some(host) = self.layer() {
                host.setShadowPath(Some(&path));
            }
        });
    }

    fn deeds(&self) -> Vec<Entry> {
        let look = self.ivars();
        let at = look.at.get();
        deeds(look.still.borrow().movie, true, |tap| Press::On(at, tap))
    }

    fn hover(&self, on: bool) {
        self.ivars().over.set(on);
        if on && self.ivars().tools.get().is_none() {
            self.arm();
        }
        self.paint(true);
        if let Some((sheet, _)) = self.ivars().tools.get() {
            let sheet = sheet.clone();
            let seen = if on { 1. } else { 0. };
            super::ease(
                Duration::from_millis(120),
                move || sheet.animator().setAlphaValue(seen),
                None,
            );
        }
    }

    /// A menu kept the pointer to itself. See where it is now.
    fn look_again(&self) {
        let over = self.window().is_some_and(|w| {
            let at = w.mouseLocationOutsideOfEventStream();
            self.mouse_inRect(self.convertPoint_fromView(at, None), self.bounds())
        });
        self.hover(over);
    }

    /// Make the buttons, for the first time that the pointer comes by.
    fn arm(&self) {
        let look = self.ivars();
        let mtm = MainThreadMarker::from(self);
        let sheet = leaf(mtm, CGRect::default());
        sheet.setWantsLayer(true);
        if let Some(layer) = sheet.layer() {
            layer.setCornerRadius(8. * look.k);
            let shade = super::super::button::color(0, 0.32);
            layer.setBackgroundColor(Some(&shade.CGColor()));
        }
        sheet.setAlphaValue(0.);
        let parts = self.specs().map(|spec| {
            let part = Part::new(mtm, spec, look.k, look.inbox.clone());
            sheet.addSubview(&part);
            part
        });
        self.addSubview(&sheet);
        look.tools.fill((sheet, parts));
        self.equip();
    }

    fn specs(&self) -> [Spec; 3] {
        let at = self.ivars().at.get();
        let one = |tap, face, icon, name: &str, about: &str| {
            Spec::new(Press::On(at, tap), face, icon, name, about)
        };
        [
            one(Tap::Copy, Face::Over, Some(Icon::Copy), "Copy", ""),
            one(Tap::Edit, Face::Over, Some(Icon::Pencil), "Edit", ""),
            one(Tap::More, Face::Dots, Some(Icon::More), "", "More").menu(self.deeds()),
        ]
    }

    /// Both words in the middle, and the dots in the corner.
    fn equip(&self) {
        let look = self.ivars();
        let Some((sheet, parts)) = look.tools.get() else {
            return;
        };
        let k = look.k;
        let all = self.bounds().size;
        let size = CGSize::new(all.width - 2. * RING * k, HIGH * k);
        sheet.setFrame(rect(RING * k, RING * k, size.width, size.height));
        let sizes = parts.each_ref().map(|p| p.space());
        let wide = sizes[0].width.max(sizes[1].width);
        let apart = 8. * k;
        let mut y = (size.height - sizes[0].height - sizes[1].height - apart) / 2.;
        let specs = self.specs();
        for (i, part) in parts.iter().enumerate() {
            part.adopt(&specs[i]);
            let place = if i == 2 {
                let CGSize { width, height } = sizes[2];
                rect(size.width - width - 5. * k, 5. * k, width, height)
            } else {
                let place = rect((size.width - wide) / 2., y, wide, sizes[i].height);
                y += sizes[i].height + apart;
                place
            };
            part.setFrame(CGRect::new(
                CGPoint::new(place.origin.x.round(), place.origin.y.round()),
                place.size,
            ));
        }
    }

    /// The ring, and a little lift under the pointer.
    fn paint(&self, softly: bool) {
        let look = self.ivars();
        let (chosen, over) = (look.chosen.get(), look.over.get());
        let shade = if chosen { Shade::Accent } else { Shade::Faint };
        CATransaction::begin();
        if !softly || calm() {
            CATransaction::setDisableActions(true);
        } else {
            CATransaction::setAnimationDuration(0.14);
        }
        look.ring.setBorderColor(Some(&shade.on(self).CGColor()));
        look.ring.setOpacity(if chosen || over { 1. } else { 0. });
        look.page
            .setBackgroundColor(Some(&Shade::Under.on(self).CGColor()));
        look.page
            .setBorderColor(Some(&super::super::button::color(0, 0.2).CGColor()));
        CATransaction::commit();
    }

    fn pull(&self, at: CGPoint) {
        let look = self.ivars();
        let Some((from, since)) = look.pressed.get() else {
            return;
        };
        if (at.x - from.x).hypot(at.y - from.y) < 4. || look.drag.borrow().is_some() {
            return;
        }
        let Some(parcel) = look.parcel.borrow().clone() else {
            return;
        };
        // Most apps want a file. Give it a moment before promising one.
        if parcel.file().is_none() && since.elapsed() < Duration::from_millis(700) {
            return;
        }
        look.pressed.set(None);
        match Drag::begin(self, &parcel, look.wake.clone()) {
            Ok(drag) => {
                *look.drag.borrow_mut() = Some(drag);
                look.inbox.send(Press::Lift(look.at.get()));
            }
            Err(e) => snipbara_engine::note!("Could not start the drag: {e:#}"),
        }
    }
}

struct Way {
    /// Back, and on to the ones further right.
    arrows: [Retained<Part>; 2],
    /// Moves it for a wheel and the buttons.
    glide: OnceCell<Retained<Glide>>,
    wheel: Cell<Wheel>,
}

/// Around each picture, for the ring that shows which one is chosen.
const RING: f64 = 7.;

define_class!(
    // SAFETY: AppKit scrolls on the main thread.
    #[unsafe(super=NSScrollView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraFilm"]
    #[ivars=Way]
    struct Slide;
    unsafe impl NSObjectProtocol for Slide {}
    impl Slide {
        // A mouse wheel only turns one way.
        #[unsafe(method(scrollWheel:))]
        fn scroll(&self,e:&NSEvent) {
            if e.scrollingDeltaY().abs() <= e.scrollingDeltaX().abs() {
                // SAFETY: the same event goes to the superclass.
                let () = unsafe {msg_send![super(self),scrollWheel:e]};
                return;
            }
            let x = self.contentView().bounds().origin.x;
            let mut on = -e.scrollingDeltaY();
            // Fingers on a trackpad have phases, a wheel doesn't.
            if (e.phase() | e.momentumPhase()).is_empty() {
                let mut wheel = self.ivars().wheel.get();
                on = wheel.turn(-on, x <= 1., Instant::now());
                self.ivars().wheel.set(wheel);
            }
            if e.hasPreciseScrollingDeltas() {
                self.go(x + on, false);
            } else {
                // The first notch of a slow turn says 0.1.
                self.by(on.signum() * on.abs().clamp(1., 4.) * NOTCH);
            }
        }
        #[unsafe(method(reflectScrolledClipView:))]
        fn moved(&self,clip:&NSClipView) {
            // SAFETY: the same view goes to the superclass.
            let () = unsafe {msg_send![super(self),reflectScrolledClipView:clip]};
            self.point(self.aim().unwrap_or(clip.bounds().origin.x));
        }
    }
);

impl Slide {
    /// Where it goes, if it moves by itself.
    fn aim(&self) -> Option<f64> {
        let glide = self.ivars().glide.get().filter(|glide| glide.moving())?;
        Some(glide.end().origin.x)
    }

    fn by(&self, step: f64) {
        // Several notches add up, although the first one still moves.
        let here = || self.contentView().bounds().origin.x;
        self.go(self.aim().unwrap_or_else(here) + step, true);
    }

    fn go(&self, x: f64, softly: bool) {
        let clip = self.contentView();
        let mut to = clip.bounds();
        to.origin.x = x;
        let x = clip.constrainBoundsRect(to).origin.x;
        let Some(glide) = self.ivars().glide.get() else {
            return;
        };
        let at = |x: f64| rect(x, 0., 0., 0.);
        if !softly {
            return glide.jump(at(x), 1.);
        }
        if !glide.moving() {
            // Fingers may have moved it since.
            glide.jump(at(clip.bounds().origin.x), 1.);
        }
        glide.to(self, at(x), 1., Feel::SCROLL, None);
        self.point(x);
    }

    /// Show an arrow wherever there is more.
    fn point(&self, x: f64) {
        let wide = self.contentView().bounds().size.width;
        let all = self.documentView().map_or(0., |v| v.frame().size.width);
        for (arrow, more) in self
            .ivars()
            .arrows
            .iter()
            .zip([x > 1., x + wide < all - 1.])
        {
            arrow.setHidden(!more);
        }
    }
}

pub struct Film {
    pub view: Retained<Plate>,
    slide: Retained<Slide>,
    track: Retained<NSView>,
    shots: RefCell<Vec<Retained<Shot>>>,
    /// The chosen one and its place, to bring it into sight once.
    chosen: RefCell<Option<(String, usize)>>,
    none: Label,
    k: f64,
    inbox: Rc<Inbox>,
}

impl Film {
    pub fn new(mtm: MainThreadMarker, k: f64, inbox: Rc<Inbox>) -> Self {
        let view = Plate::new(mtm, Mark::Shelf, k);
        // SAFETY: NSScrollView's designated initializer, on the main thread.
        let arrows = [
            (false, Icon::Back, "Newer Captures"),
            (true, Icon::Next, "Older Captures"),
        ];
        let arrows = arrows.map(|(on, icon, about)| {
            let spec = Spec::new(Press::Page(on), Face::Arrow, Some(icon), "", about);
            let part = Part::new(mtm, spec, k, inbox.clone());
            part.setHidden(true);
            part
        });
        let way = Way {
            arrows,
            glide: OnceCell::new(),
            wheel: Cell::default(),
        };
        // SAFETY: as above.
        let slide: Retained<Slide> = unsafe {
            msg_send![super(Slide::alloc(mtm).set_ivars(way)), initWithFrame: CGRect::default()]
        };
        slide.setDrawsBackground(false);
        slide.setHasHorizontalScroller(false);
        slide.setHasVerticalScroller(false);
        slide.setVerticalScrollElasticity(NSScrollElasticity::None);
        let track = leaf(mtm, CGRect::default());
        slide.setDocumentView(Some(&track));
        // The view holds on to it, so not the other way round.
        let own = Weak::from_retained(&slide);
        let put = move |at: CGRect, _: f64| {
            let Some(slide) = own.load() else { return };
            let clip = slide.contentView();
            let x = (at.origin.x * 2.).round() / 2.;
            if clip.bounds().origin.x != x {
                clip.setBoundsOrigin(CGPoint::new(x, 0.));
                slide.reflectScrolledClipView(&clip);
            }
        };
        let glide = Glide::new(mtm, CGRect::default(), 1., put);
        slide.ivars().glide.fill(glide);
        view.addSubview(&slide);
        for arrow in &slide.ivars().arrows {
            view.addSubview(arrow);
        }
        view.setAccessibilityElement(false);
        let none = Label::new(mtm, &font(13. * k, Weight::Regular), &Shade::Sub.living());
        view.addSubview(none.view());
        Self {
            view,
            none,
            slide,
            track,
            shots: RefCell::default(),
            chosen: RefCell::default(),
            k,
            inbox,
        }
    }

    pub fn show(&self, mtm: MainThreadMarker, reel: &Reel, wide: f64) {
        let k = self.k;
        // The glass swings a little further than its size. The ground goes on
        // past its edges for that long.
        let more = 8. * k;
        self.view
            .setFrame(rect(-more, -more, wide + 2. * more, TALL * k + more));
        self.slide.setFrame(rect(more, more, wide, TALL * k));
        let all = (reel::all(reel) * k).max(wide);
        self.track.setFrameSize(CGSize::new(all, TALL * k));
        let side = ARROW * k;
        let y = more + ((TALL * k - side) / 2.).round();
        for (i, arrow) in self.slide.ivars().arrows.iter().enumerate() {
            let x = if i == 0 {
                10. * k
            } else {
                wide - side - 10. * k
            };
            arrow.setFrame(rect(more + x, y, side, side));
        }
        let mut old = std::mem::take(&mut *self.shots.borrow_mut());
        let mut x = SIDE * k;
        for (i, still) in reel.stills.iter().enumerate() {
            let known = old
                .iter()
                .position(|s| s.ivars().still.borrow().name == still.name);
            let shot = match known {
                Some(at) => old.swap_remove(at),
                None => {
                    let shot = Shot::new(mtm, still, k, self.inbox.clone(), self.inbox.wake());
                    self.track.addSubview(&shot);
                    shot
                }
            };
            let width = reel::wide(still) * k;
            let ring = RING * k;
            let place = rect(
                x - ring,
                ABOVE * k - ring,
                width + 2. * ring,
                HIGH * k + 2. * ring,
            );
            shot.show(still, i, i == reel.chosen, place);
            x += width + APART * k;
            self.shots.borrow_mut().push(shot);
        }
        for gone in old {
            gone.removeFromSuperview();
        }
        let empty = reel.stills.is_empty();
        self.none.view().setHidden(!empty);
        if empty {
            // It repeats what someone typed.
            self.none.say(&reel.none);
            let size = self.none.within(wide - 2. * SIDE * k, 1);
            self.none.put(
                more + ((wide - size.width) / 2.).round(),
                more + ((TALL * k - size.height) / 2.).round(),
            );
        }
        let chosen = reel.stills.get(reel.chosen);
        let chosen = chosen.map(|s| (s.name.clone(), reel.chosen));
        let before = self.chosen.replace(chosen.clone());
        if chosen.is_some() && before != chosen {
            self.reveal(reel.chosen, before.is_none());
        }
        self.slide.point(self.slide.contentView().bounds().origin.x);
    }

    /// On by almost as much as fits.
    pub fn page(&self, on: bool) {
        let step = self.slide.contentView().bounds().size.width - 120. * self.k;
        self.slide.by(if on { step } else { -step });
    }

    /// Bring one into the middle, as far as that goes.
    fn reveal(&self, index: usize, at_once: bool) {
        let shots = self.shots.borrow();
        let Some(shot) = shots.get(index) else { return };
        let clip = self.slide.contentView();
        let (at, now) = (shot.frame(), clip.bounds());
        let place = (at.origin.x, at.size.width);
        let to = reel::reveal(place, now.origin.x, now.size.width, 12. * self.k);
        if let Some(to) = to {
            self.slide.go(to, !at_once);
        }
    }

    /// The file behind a picture, before someone drags it out.
    pub fn offer(&self, index: usize, parcel: &Arc<Parcel>) {
        if let Some(shot) = self.shots.borrow().get(index) {
            shot.ivars().parcel.replace(Some(parcel.clone()));
        }
    }

    /// Whether one is being dragged out.
    pub fn dragging(&self) -> bool {
        let shots = self.shots.borrow();
        shots.iter().any(|s| s.ivars().drag.borrow().is_some())
    }

    /// How a drag ended, once.
    pub fn dropped(&self) -> Option<Outcome> {
        self.shots.borrow().iter().find_map(|s| {
            let drag = &s.ivars().drag;
            let outcome = drag.borrow().as_ref().and_then(Drag::outcome)?;
            drag.replace(None);
            Some(outcome)
        })
    }

    /// Where a picture is on the screen.
    pub fn place(&self, index: usize) -> Option<CGRect> {
        let shots = self.shots.borrow();
        let shot = shots.get(index)?;
        let k = self.k;
        let all = shot.bounds();
        let page = rect(RING * k, RING * k, all.size.width - 2. * RING * k, HIGH * k);
        let frame = shot.convertRect_toView(page, None);
        Some(shot.window()?.convertRectToScreen(frame))
    }
}
