//! Choose what to capture directly on the screen. The panels appear before
//! the first frame arrives and freeze the picture once it does. They accept
//! keys without activating Snipbara, so the app underneath keeps its focus.
//! The bar above them says what is being chosen.
use super::{
    Target,
    bar::letter,
    button::color,
    look::{Shade, inside, rect},
    text::{Label, Line, Pill, Weight, font},
    vision,
};
use crate::bar::{Inbox, Phase, Press, Unhidden};
use crate::shape::{beside, grow, line_beside, stretch};
use crate::{
    capture::{self, Area, Display, Frame, Omit, Session, Snapshot, Source, Window, WindowInfo},
    jobs::{self, Job},
    media::Wake,
    plan::{Aim, Plan},
    sized::{self, Typed},
};
use anyhow::{Context, Result, anyhow};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::{NSArray, NSNumber, NSObjectProtocol, NSProcessInfo};
use objc2_quartz_core::{CALayer, CAShapeLayer, CATransaction, kCAFilterNearest};
use snipbara_engine::FrameRate;
use snipbara_engine::errors::Fill;
use std::{
    cell::{Cell, OnceCell, RefCell},
    ptr,
    rc::Rc,
};
use winit::platform::macos::MonitorHandleExtMacOS;

mod hide;

/// Captured pixels across and down the magnifier, and how large each one is.
const LOUPE: (f64, f64) = (15., 11.);
const PIXEL: f64 = 8.;
/// Room for the color below them.
const CAPTION: f64 = 24.;
/// A dragged edge jumps to the edge of a window this close.
const SNAP: f64 = 6.;
const TEAL: u32 = 0x35c4b6;

pub enum Picked {
    Area {
        source: Source,
        session: Session,
        frame: Frame,
        area: Area,
        /// The pixel in it that a click was on.
        on: Option<(u32, u32)>,
        /// On screen, in AppKit's global points.
        at: CGRect,
        /// A recording leaves them out.
        hidden: Vec<Window>,
    },
    Window {
        target: Window,
        /// On screen, in AppKit's global points.
        at: CGRect,
    },
}

#[derive(Clone, Copy)]
enum Gesture {
    /// On something that a click takes. It can still become a drag.
    Press(CGPoint),
    Draw(CGPoint),
    Move(CGPoint, CGRect),
    /// Horizontal and vertical edge. -1 is left or bottom, 1 right or top.
    Resize(i8, i8, CGRect),
}

/// A window on screen, front to back, in AppKit's global points.
struct Pane {
    target: Window,
    rect: CGRect,
}

/// What was chosen, to put it back if a new drag comes to nothing.
type Chosen = (Option<CGRect>, Option<Window>, bool);

/// A finished choice, as it was at that moment. The pointer goes on moving
/// until the app takes it, and must not change it.
#[derive(Clone, Copy)]
struct Made {
    owner: usize,
    phase: Phase,
    window: Option<Window>,
    area: Area,
    /// The pixel in the area that a click was on.
    on: Option<(u32, u32)>,
    /// On screen, in AppKit's global points.
    at: CGRect,
}

struct Shared {
    plan: Cell<Plan>,
    wake: Wake,
    inbox: Rc<Inbox>,
    views: RefCell<Vec<Retained<Surface>>>,
    /// The display being used. Its rectangle is in that view's points.
    owner: Cell<usize>,
    rect: Cell<Option<CGRect>>,
    set: Cell<bool>,
    before: Cell<Option<Chosen>>,
    /// What someone was after before they drew an area instead.
    meant: Cell<Option<Aim>>,
    drag: Cell<Option<Gesture>>,
    /// The pointer, in the points of the owner's view.
    pointer: Cell<CGPoint>,
    /// Where macOS says the pointer is after a key has moved it, and where it
    /// really is. macOS only puts it on whole points.
    steered: Cell<Option<(CGPoint, CGPoint)>>,
    /// Where a click chose something, not a drag.
    clicked: Cell<Option<CGPoint>>,
    /// It is over a view, not over the bar.
    seen: Cell<bool>,
    /// Over which one. Once something is chosen that may not be the owner.
    over: Cell<usize>,
    /// Space is down, so a drag moves the whole selection.
    carrying: Cell<bool>,
    /// Edges of windows that the last drag jumped to.
    guides: Cell<(Option<f64>, Option<f64>)>,
    /// A size being typed, like "1280x720" or "16:9", and whether it was no
    /// size at all.
    typed: RefCell<Option<String>>,
    wrong: Cell<bool>,
    /// Where the pointer was when its color was copied.
    copied: Cell<Option<CGPoint>>,
    window: Cell<Option<Window>>,
    known: RefCell<Vec<WindowInfo>>,
    panes: RefCell<Vec<Pane>>,
    /// They stay out of the recording.
    hidden: RefCell<Vec<Window>>,
    last: Option<(u32, Area)>,
    /// A picture waits for Return, so its area can be changed.
    adjust: bool,
    /// How much larger than usual the labels are.
    enlarged: f64,
    made: Cell<Option<Made>>,
    /// Where the bar is among all displays, with its hint.
    bar: Cell<Option<CGRect>>,
}

impl Shared {
    fn new(plan: Plan, inbox: Rc<Inbox>, wake: &Wake) -> Self {
        Self {
            plan: Cell::new(plan),
            wake: wake.clone(),
            inbox,
            views: RefCell::default(),
            owner: Cell::new(0),
            rect: Cell::new(None),
            set: Cell::new(false),
            before: Cell::new(None),
            meant: Cell::new(None),
            drag: Cell::new(None),
            pointer: Cell::default(),
            steered: Cell::default(),
            clicked: Cell::new(None),
            seen: Cell::new(false),
            over: Cell::new(0),
            carrying: Cell::new(false),
            guides: Cell::default(),
            typed: RefCell::new(None),
            wrong: Cell::new(false),
            copied: Cell::new(None),
            window: Cell::new(None),
            known: RefCell::default(),
            panes: RefCell::default(),
            hidden: RefCell::default(),
            last: None,
            adjust: false,
            enlarged: 1.,
            made: Cell::new(None),
            bar: Cell::new(None),
        }
    }

    fn refresh(&self) {
        if self.made.get().is_some() {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        for view in &*self.views.borrow() {
            view.arrange();
        }
        CATransaction::commit();
        // The bar and the camera go along.
        (self.wake)();
    }

    /// The first choice counts, and what is on the screen stays as it is.
    fn finish(&self) {
        let owner = self.owner.get();
        let view = self.views.borrow()[owner].clone();
        let (None, Some(area), Some(at)) = (self.made.get(), view.area(), self.spot()) else {
            return;
        };
        let on = self.clicked.get().and_then(|p| view.pixel(p));
        self.made.set(Some(Made {
            owner,
            phase: self.phase(),
            window: self.window.get(),
            area,
            on: on.map(|(x, y)| (x.saturating_sub(area.x), y.saturating_sub(area.y))),
            at,
        }));
        (self.wake)();
    }

    /// What is chosen, in AppKit's global points.
    fn spot(&self) -> Option<CGRect> {
        if let Some(made) = self.made.get() {
            return Some(made.at);
        }
        let mut r = self.rect.get()?;
        let origin = self.views.borrow()[self.owner.get()].ivars().origin;
        r.origin.x += origin.x;
        r.origin.y += origin.y;
        Some(r)
    }

    fn aim(&self) -> Aim {
        self.plan.get().aim
    }

    fn phase(&self) -> Phase {
        if let Some(made) = self.made.get() {
            return made.phase;
        }
        match (self.drag.get(), self.set.get()) {
            (Some(Gesture::Draw(_)), _) => Phase::Drag,
            (_, true) => Phase::Set,
            _ => Phase::Aim,
        }
    }

    /// Nothing is chosen yet.
    fn clear(&self) {
        self.rect.set(None);
        self.window.set(None);
        self.set.set(false);
        self.drag.set(None);
        self.before.set(None);
        self.meant.set(None);
        self.guides.set((None, None));
        self.typed.replace(None);
        self.made.set(None);
    }

    fn after(&self, aim: Aim) {
        let mut plan = self.plan.get();
        plan.aim(aim);
        self.plan.set(plan);
    }

    /// Chosen. A recording can be adjusted first. A picture only on request.
    fn chosen(&self, look: bool) {
        let plan = self.plan.get();
        self.typed.replace(None);
        self.before.set(None);
        self.meant.set(None);
        if plan.aim.still() || !plan.film && !look {
            return self.finish();
        }
        self.drag.set(None);
        self.set.set(true);
        self.refresh();
    }
}

struct Chrome {
    /// One layer with a border that reaches past every edge of the screen.
    /// Its inside is what stays bright.
    shade: Retained<CALayer>,
    veil: Retained<CALayer>,
    border: Retained<CALayer>,
    /// The last area, dashed, because nothing is chosen yet.
    dash: Retained<CAShapeLayer>,
    ghost: Retained<Pill>,
    grips: Vec<Retained<CALayer>>,
    lines: [Retained<CALayer>; 4],
    chip: Retained<Pill>,
    entry: Entry,
    loupe: Loupe,
    hides: hide::Hides,
}

/// Where a size is typed.
struct Entry {
    view: Retained<NSView>,
    text: Label,
    keys: Label,
}

struct Loupe {
    picture: Retained<CALayer>,
    swatch: Retained<CALayer>,
    name: Label,
    /// The key that copies the color, and what is around it.
    key: Label,
    cap: Retained<CALayer>,
    view: Retained<NSView>,
}

struct Place {
    index: usize,
    display: u32,
    full: Area,
    origin: CGPoint,
    shared: Rc<Shared>,
    chrome: OnceCell<Chrome>,
    still: RefCell<Option<Frame>>,
}

define_class!(
    // SAFETY: AppKit dispatches input and key status on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraSelectionPanel"]
    struct Cover;
    unsafe impl NSObjectProtocol for Cover {}
    impl Cover {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self)->bool {true}
    }
);

define_class!(
    // SAFETY: All callbacks, layers and controls belong to this main-thread view.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraSelectionView"]
    #[ivars=Place]
    struct Surface;
    unsafe impl NSObjectProtocol for Surface {}
    impl Surface {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self)->bool {true}
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        /// Labels lie on it that go away with the first movement. macOS then
        /// drops the rest of a drag that began on one, so only a button takes
        /// the mouse for itself.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self,p:CGPoint)->Option<Retained<NSView>> {
            // SAFETY: the signature of NSView's own method.
            let hit:Option<Retained<NSView>>=unsafe {msg_send![super(self),hitTest:p]};
            hit.map(|hit| if hit.downcast_ref::<NSButton>().is_some() {hit} else {Retained::into_super(self.retain())})
        }
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent) {self.press(e);}
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self,_:Option<&AnyObject>) {self.step();}
        #[unsafe(method(rightMouseDown:))]
        fn right(&self,_e:&NSEvent) {self.step();}
        #[unsafe(method(mouseMoved:))]
        fn moved(&self,e:&NSEvent) {self.hover(self.place(e.locationInWindow()));}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,e:&NSEvent) {self.hover(self.place(e.locationInWindow()));}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_e:&NSEvent) {self.leave();}
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent) {self.begin(self.place(e.locationInWindow()));}
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,e:&NSEvent) {self.update(self.place(e.locationInWindow()),e.modifierFlags());}
        #[unsafe(method(mouseUp:))]
        fn up(&self,e:&NSEvent) {
            self.update(self.place(e.locationInWindow()),e.modifierFlags());
            self.end();
        }
        #[unsafe(method(flagsChanged:))]
        fn flags(&self,e:&NSEvent) {
            self.update(self.shared().pointer.get(),e.modifierFlags());
        }
        #[unsafe(method(keyUp:))]
        fn released(&self,e:&NSEvent) {
            if e.keyCode() == 49 {self.shared().carrying.set(false);}
        }
    }
);

fn block(color: &NSColor, radius: f64) -> Retained<CALayer> {
    let layer = CALayer::layer();
    layer.setBackgroundColor(Some(&color.CGColor()));
    layer.setCornerRadius(radius);
    layer
}

fn intersect(a: CGRect, b: CGRect) -> Option<CGRect> {
    let x = a.origin.x.max(b.origin.x);
    let y = a.origin.y.max(b.origin.y);
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let top = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (right > x && top > y).then(|| rect(x, y, right - x, top - y))
}

/// Include every captured pixel that the rectangle touches.
fn pixels(r: CGRect, size: CGSize, full: Area) -> Option<Area> {
    let x = f64::from(full.w) / size.width;
    let y = f64::from(full.h) / size.height;
    // Arrow keys move by exact pixels. Absorb the rounding of that division.
    let down = |n: f64| (n + 0.01).floor().max(0.) as u32;
    let up = |n: f64| (n - 0.01).ceil().max(0.) as u32;
    let left = down(r.origin.x * x);
    let top = down((size.height - r.origin.y - r.size.height) * y);
    let right = up((r.origin.x + r.size.width) * x).min(full.w);
    let bottom = up((size.height - r.origin.y) * y).min(full.h);
    (right > left + 2 && bottom > top + 2).then(|| Area {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    })
}

fn points(a: Area, size: CGSize, full: Area) -> CGRect {
    let x = size.width / f64::from(full.w);
    let y = size.height / f64::from(full.h);
    rect(
        f64::from(a.x) * x,
        size.height - f64::from(a.y + a.h) * y,
        f64::from(a.w) * x,
        f64::from(a.h) * y,
    )
}

/// macOS 15 added cursors for every edge and corner.
fn resize_cursor(edge: (i8, i8)) -> Retained<NSCursor> {
    use NSCursorFrameResizePosition as P;
    if !NSCursor::class()
        .metaclass()
        .responds_to(sel!(frameResizeCursorFromPosition:inDirections:))
    {
        return NSCursor::crosshairCursor();
    }
    let position = match edge {
        (-1, 1) => P::TopLeft,
        (0, 1) => P::Top,
        (1, 1) => P::TopRight,
        (-1, 0) => P::Left,
        (1, 0) => P::Right,
        (-1, -1) => P::BottomLeft,
        (0, -1) => P::Bottom,
        _ => P::BottomRight,
    };
    NSCursor::frameResizeCursorFromPosition_inDirections(
        position,
        NSCursorFrameResizeDirections::All,
    )
}

/// Windows have had rounder corners since macOS 26.
fn corner() -> f64 {
    if NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 26
    {
        16.
    } else {
        10.
    }
}

fn label(mtm: MainThreadMarker, size: f64, weight: Weight) -> Label {
    Label::new(mtm, &font(size, weight), &NSColor::whiteColor())
}

fn backed(mtm: MainThreadMarker, layer: &CALayer) -> Retained<NSView> {
    let view = NSView::initWithFrame(NSView::alloc(mtm), CGRect::default());
    view.setLayer(Some(layer));
    view.setWantsLayer(true);
    view
}

/// A small dark label, if there is anything to say.
fn tell(pill: &Pill, text: &str, place: impl FnOnce(CGSize) -> CGPoint) {
    pill.setHidden(text.is_empty());
    if !text.is_empty() {
        let line = Line::default().gap(9.);
        let line = line.words(text, 12., Weight::Medium, Shade::White);
        pill.say(line.gap(9.), place);
    }
}

impl Surface {
    fn new(mtm: MainThreadMarker, place: Place, frame: CGRect) -> Retained<Self> {
        // SAFETY: NSView's designated initializer, on the main thread.
        let view: Retained<Self> =
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(place)), initWithFrame: frame] };
        view.install();
        view
    }

    fn shared(&self) -> &Shared {
        &self.ivars().shared
    }

    fn owns(&self) -> bool {
        self.shared().owner.get() == self.ivars().index
    }

    fn whole(&self) -> CGRect {
        self.bounds()
    }

    fn area(&self) -> Option<Area> {
        pixels(
            self.shared().rect.get()?,
            self.bounds().size,
            self.ivars().full,
        )
    }

    /// The pixel under a point of this view.
    fn pixel(&self, p: CGPoint) -> Option<(u32, u32)> {
        let around = rect(p.x - 2., p.y - 2., 4., 4.);
        let area = pixels(around, self.bounds().size, self.ivars().full)?;
        Some((area.x + area.w / 2, area.y + area.h / 2))
    }

    fn remembered(&self) -> Option<CGRect> {
        let place = self.ivars();
        let (display, area) = place.shared.last?;
        (display == place.display && area.checked(place.full.w, place.full.h).is_ok())
            .then(|| points(area, self.bounds().size, place.full))
    }

    fn aiming(&self) -> bool {
        let shared = self.shared();
        self.owns() && shared.phase() == Phase::Aim && shared.drag.get().is_none()
    }

    /// The edge or corner under the pointer.
    fn edge(&self, p: CGPoint) -> Option<(i8, i8)> {
        let shared = self.shared();
        let r = shared.rect.get()?;
        if !self.owns() || !shared.set.get() {
            return None;
        }
        let near = |a: f64, b: f64| (a - b).abs() <= 10.;
        let (right, top) = (r.origin.x + r.size.width, r.origin.y + r.size.height);
        let around = rect(
            r.origin.x - 10.,
            r.origin.y - 10.,
            r.size.width + 20.,
            r.size.height + 20.,
        );
        if !inside(around, p) {
            return None;
        }
        let side = |v: f64, low: f64, high: f64| {
            if near(v, low) {
                -1
            } else if near(v, high) {
                1
            } else {
                0
            }
        };
        let hit = (side(p.x, r.origin.x, right), side(p.y, r.origin.y, top));
        (hit != (0, 0)).then_some(hit)
    }

    fn leave(&self) {
        let shared = self.shared();
        if shared.drag.get().is_none() && shared.seen.replace(false) {
            NSCursor::arrowCursor().set();
            shared.refresh();
        }
    }

    fn hover(&self, p: CGPoint) {
        let shared = self.shared();
        if shared.drag.get().is_some() {
            return;
        }
        // The bar has the ordinary pointer. It lies above this view.
        shared.seen.set(true);
        shared.over.set(self.ivars().index);
        shared.pointer.set(p);
        let held = |c: &Chrome| c.hides.holds(p);
        let held = self.ivars().chrome.get().is_some_and(held);
        if shared.set.get() {
            match self.edge(p) {
                _ if held => NSCursor::pointingHandCursor().set(),
                Some(edge) => resize_cursor(edge).set(),
                None if self.chipped(p) => NSCursor::IBeamCursor().set(),
                None if self.movable(p) => NSCursor::openHandCursor().set(),
                None => NSCursor::crosshairCursor().set(),
            }
            if shared.plan.get().film {
                // The button goes to another window.
                shared.refresh();
            }
            return;
        }
        match shared.aim() {
            _ if held => NSCursor::pointingHandCursor().set(),
            Aim::Area | Aim::Text => NSCursor::crosshairCursor().set(),
            _ => NSCursor::pointingHandCursor().set(),
        }
        // Before a choice, everything follows the pointer between displays.
        if !self.owns() {
            shared.owner.set(self.ivars().index);
            if let Some(window) = self.window() {
                window.makeKeyWindow();
            }
        }
        shared.rect.set(self.under(p));
        shared.refresh();
    }

    /// What a click would choose here.
    fn under(&self, p: CGPoint) -> Option<CGRect> {
        match self.shared().aim() {
            Aim::Screen => Some(self.whole()),
            Aim::Window | Aim::Scroll => self.pane(p).map(|(_, r)| r),
            Aim::Area | Aim::Text => None,
        }
    }

    fn movable(&self, p: CGPoint) -> bool {
        self.owns() && self.shared().rect.get().is_some_and(|r| inside(r, p))
    }

    fn pane(&self, p: CGPoint) -> Option<(Window, CGRect)> {
        let origin = self.ivars().origin;
        let global = CGPoint::new(p.x + origin.x, p.y + origin.y);
        let panes = self.shared().panes.borrow();
        let pane = panes.iter().find(|w| inside(w.rect, global))?;
        Some((pane.target, self.local(pane.rect)?))
    }

    /// The part of a window that is on this display.
    fn local(&self, mut r: CGRect) -> Option<CGRect> {
        let origin = self.ivars().origin;
        r.origin.x -= origin.x;
        r.origin.y -= origin.y;
        intersect(r, self.whole())
    }

    /// Choose what the pointer is on, or nothing.
    fn click(&self, p: CGPoint) {
        let shared = self.shared();
        let hit = match shared.aim() {
            Aim::Screen => Some((None, self.whole())),
            Aim::Window => self.pane(p).map(|(w, r)| (Some(w), r)),
            // A page scrolls inside its display, not as a window.
            Aim::Scroll => self.pane(p).map(|(_, r)| (None, r)),
            Aim::Area | Aim::Text => None,
        };
        if let Some((window, r)) = hit {
            shared.clicked.set(Some(p));
            shared.window.set(window);
            shared.rect.set(Some(r));
            shared.chosen(false);
        }
    }

    fn begin(&self, p: CGPoint) {
        let shared = self.shared();
        shared.owner.set(self.ivars().index);
        let editing = shared.typed.replace(None).is_some();
        shared.clicked.set(None);
        shared.pointer.set(p);
        if shared.set.get() {
            let current = shared.rect.get().unwrap_or_default();
            if self.chipped(p) {
                // The size can be typed instead.
                shared.typed.replace(Some(String::new()));
                shared.wrong.set(false);
                return shared.refresh();
            }
            if let Some((x, y)) = self.edge(p) {
                // Only an area can have any size.
                shared.window.set(None);
                shared.drag.set(Some(Gesture::Resize(x, y, current)));
                return shared.refresh();
            }
            if self.movable(p) {
                NSCursor::closedHandCursor().set();
                shared.drag.set(Some(Gesture::Move(p, current)));
                return shared.refresh();
            }
        } else if editing {
            return shared.refresh();
        }
        if matches!(shared.aim(), Aim::Area | Aim::Text) {
            self.draw(p);
            return shared.refresh();
        }
        // What it would take stays lit until it is a drag.
        shared.drag.set(Some(Gesture::Press(p)));
    }

    /// Start a new selection.
    fn draw(&self, p: CGPoint) {
        let shared = self.shared();
        if shared.set.replace(false) {
            let old = (shared.rect.get(), shared.window.take(), true);
            shared.before.set(Some(old));
        }
        let (x, y) = if shared.aim() == Aim::Area {
            self.snapped(p)
        } else {
            (None, None)
        };
        let from = CGPoint::new(x.unwrap_or(p.x), y.unwrap_or(p.y));
        shared.rect.set(None);
        shared.drag.set(Some(Gesture::Draw(from)));
    }

    /// Edges of windows next to the pointer.
    fn snapped(&self, p: CGPoint) -> (Option<f64>, Option<f64>) {
        let panes = self.shared().panes.borrow();
        let closest = |at: f64, edges: &mut dyn Iterator<Item = f64>| {
            edges
                .filter(|e| (e - at).abs() < SNAP)
                .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
        };
        let own: Vec<_> = panes.iter().filter_map(|w| self.local(w.rect)).collect();
        let mut across = own
            .iter()
            .flat_map(|r| [r.origin.x, r.origin.x + r.size.width]);
        let mut down = own
            .iter()
            .flat_map(|r| [r.origin.y, r.origin.y + r.size.height]);
        (closest(p.x, &mut across), closest(p.y, &mut down))
    }

    /// The pointer is on the size of what is chosen.
    fn chipped(&self, p: CGPoint) -> bool {
        self.owns()
            && self
                .ivars()
                .chrome
                .get()
                .is_some_and(|c| !c.chip.isHidden() && inside(c.chip.frame(), p))
    }

    fn update(&self, p: CGPoint, held: NSEventModifierFlags) {
        let shared = self.shared();
        let Some(mut drag) = shared.drag.get() else {
            return;
        };
        let size = self.bounds().size;
        let p = CGPoint::new(p.x.clamp(0., size.width), p.y.clamp(0., size.height));
        let from = shared.pointer.replace(p);
        if let Gesture::Press(start) = drag {
            if (p.x - start.x).hypot(p.y - start.y) < 5. {
                return;
            }
            // Part of a window or of the screen is an area.
            let aim = shared.aim();
            if aim != Aim::Scroll {
                shared.after(Aim::Area);
                shared.meant.set(Some(aim));
            }
            NSCursor::crosshairCursor().set();
            self.draw(start);
            drag = shared.drag.get().unwrap_or(drag);
        }
        // Whoever steers by keys wants that line and no other. Shift only
        // makes the steps larger then.
        let steered = shared.steered.get().is_some();
        let keep = held.contains(NSEventModifierFlags::Shift) && !steered;
        let center = held.contains(NSEventModifierFlags::Option);
        let free = held.contains(NSEventModifierFlags::Command) || steered;
        if shared.carrying.get()
            && let Some(old) = shared.rect.get()
        {
            let dx = (p.x - from.x).clamp(
                -old.origin.x,
                (size.width - old.origin.x - old.size.width).max(0.),
            );
            let dy = (p.y - from.y).clamp(
                -old.origin.y,
                (size.height - old.origin.y - old.size.height).max(0.),
            );
            match &mut drag {
                Gesture::Draw(at) => (at.x, at.y) = (at.x + dx, at.y + dy),
                Gesture::Resize(_, _, r) => {
                    (r.origin.x, r.origin.y) = (r.origin.x + dx, r.origin.y + dy);
                }
                Gesture::Press(_) | Gesture::Move(..) => {}
            }
            shared.drag.set(Some(drag));
        }
        let mut to = (p.x, p.y);
        shared.guides.set((None, None));
        let jumps = matches!(drag, Gesture::Draw(_) | Gesture::Resize(..))
            && !(free || keep || center || shared.carrying.get());
        if jumps && shared.aim() != Aim::Text {
            let guides = self.snapped(p);
            to = (guides.0.unwrap_or(p.x), guides.1.unwrap_or(p.y));
            shared.guides.set(guides);
        }
        let all = (size.width, size.height);
        let r = match drag {
            Gesture::Press(a) | Gesture::Draw(a) => {
                let [x, y, w, h] = grow((a.x, a.y), to, all, keep.then_some(1.), center);
                rect(x, y, w, h)
            }
            Gesture::Move(from, r) => {
                if (p.x - from.x).hypot(p.y - from.y) > 2. {
                    // It is no longer where the window is.
                    shared.window.set(None);
                }
                rect(
                    (r.origin.x + p.x - from.x).clamp(0., size.width - r.size.width),
                    (r.origin.y + p.y - from.y).clamp(0., size.height - r.size.height),
                    r.size.width,
                    r.size.height,
                )
            }
            Gesture::Resize(x, y, r) => {
                let ratio = keep.then_some(r.size.width / r.size.height.max(1.));
                let old = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                let [x, y, w, h] = stretch(old, (x, y), to, all, ratio, center);
                rect(x, y, w, h)
            }
        };
        shared.rect.set(Some(r));
        shared.refresh();
    }

    fn end(&self) {
        let shared = self.shared();
        let Some(drag) = shared.drag.get() else {
            return;
        };
        shared.carrying.set(false);
        shared.guides.set((None, None));
        if let Gesture::Press(_) = drag {
            shared.drag.set(None);
            return self.click(shared.pointer.get());
        }
        let drawn = matches!(drag, Gesture::Draw(_));
        let mut r = shared.rect.get().unwrap_or_default();
        if drawn && shared.aim() == Aim::Text && r.size.width >= 8. && r.size.height < 8. {
            // Straight across a line, the way text is selected elsewhere.
            r.origin.y += r.size.height / 2. - 4.;
            r.size.height = 8.;
            shared.rect.set(Some(r));
        }
        // A plain click or a sliver leaves things as they were.
        let large = r.size.width >= 8. && r.size.height >= 8. && self.area().is_some();
        if drawn && large {
            return shared.chosen(shared.adjust);
        }
        shared.drag.set(None);
        if !drawn {
            NSCursor::openHandCursor().set();
            return shared.refresh();
        }
        self.undraw();
        if !shared.set.get() {
            // A hand that isn't steady meant to click.
            self.click(shared.pointer.get());
        }
        shared.refresh();
    }

    /// The drag came to nothing. Everything is as it was before.
    fn undraw(&self) {
        let shared = self.shared();
        let (r, window, set) = shared.before.take().unwrap_or_default();
        shared.rect.set(r);
        shared.window.set(window);
        shared.set.set(set);
        if let Some(aim) = shared.meant.take() {
            shared.after(aim);
        }
    }

    /// Go back exactly one step.
    fn step(&self) {
        let shared = self.shared();
        if shared.made.get().is_some() {
            return shared.inbox.send(Press::Step);
        }
        match shared.drag.take() {
            Some(Gesture::Press(_)) => {}
            Some(Gesture::Draw(_)) => {
                shared.guides.set((None, None));
                self.undraw();
            }
            Some(Gesture::Move(_, r) | Gesture::Resize(_, _, r)) => shared.rect.set(Some(r)),
            None if shared.typed.replace(None).is_some() => {}
            None if shared.set.get() => {
                shared.clear();
                self.look_again();
            }
            None => return shared.inbox.send(Press::Step),
        }
        shared.refresh();
    }

    /// The pointer didn't move, but what it is on changed.
    fn look_again(&self) {
        if let Some(window) = self.window().filter(|_| self.owns()) {
            self.hover(self.place(window.mouseLocationOutsideOfEventStream()));
        }
    }

    fn press(&self, e: &NSEvent) {
        let shared = self.shared();
        let flags = e.modifierFlags();
        let command = flags.contains(NSEventModifierFlags::Command);
        let text = e
            .charactersIgnoringModifiers()
            .map(|s| s.to_string().to_lowercase());
        let code = e.keyCode();
        if shared.drag.get().is_some() {
            match code {
                49 => shared.carrying.set(true),
                53 => self.step(),
                123..=126 => self.steer(code, flags),
                _ => {}
            }
            return;
        }
        if !command && self.type_size(code, text.as_deref()) {
            return;
        }
        match code {
            53 => self.step(),
            _ if command => {
                if text.as_deref() == Some("a") {
                    self.select(self.whole());
                }
            }
            36 | 76 => self.accept(),
            49 => shared.inbox.send(Press::Aim(match shared.aim() {
                Aim::Window => Aim::Area,
                _ => Aim::Window,
            })),
            123..=126 if shared.set.get() => {
                self.nudge(
                    code,
                    flags.contains(NSEventModifierFlags::Shift),
                    flags.contains(NSEventModifierFlags::Option),
                );
            }
            123..=126 if shared.aim() == Aim::Window => self.next_pane(matches!(code, 124 | 125)),
            123..=126 if matches!(shared.aim(), Aim::Area | Aim::Text) => self.steer(code, flags),
            // For a recording that key turns the camera on.
            _ if text.as_deref() == Some("c") && !shared.plan.get().film => {
                if let Some(color) = self.magnified().and_then(|frame| self.color(&frame)) {
                    shared.copied.set(Some(shared.pointer.get()));
                    shared.inbox.send(Press::Color(color));
                    shared.refresh();
                }
            }
            _ => {
                if let Some(press) = letter(code, text.as_deref()).filter(|_| !e.isARepeat()) {
                    shared.inbox.send(press);
                }
            }
        }
    }

    /// The picture that the magnifier shows a part of, while it does.
    fn magnified(&self) -> Option<Frame> {
        let shared = self.shared();
        let drawing = matches!(
            shared.drag.get(),
            Some(Gesture::Draw(_) | Gesture::Resize(..))
        );
        let near = drawing || self.aiming() && shared.seen.get();
        let show = self.owns()
            && near
            && !self
                .ivars()
                .chrome
                .get()
                .is_some_and(|c| c.hides.holds(shared.pointer.get()))
            && shared.aim() == Aim::Area
            && !shared.carrying.get()
            && shared.typed.borrow().is_none();
        self.ivars().still.borrow().clone().filter(|_| show)
    }

    /// The pixel under the pointer, from the top left of the picture.
    fn below(&self) -> (u32, u32) {
        let (all, full) = (self.bounds().size, self.ivars().full);
        let p = self.shared().pointer.get();
        let pixel = |at: f64, all: f64, full: u32| {
            let at = (at / all * f64::from(full)).floor();
            at.clamp(0., f64::from(full) - 1.) as u32
        };
        // The picture starts at the top.
        (
            pixel(p.x, all.width, full.w),
            pixel(all.height - p.y, all.height, full.h),
        )
    }

    fn color(&self, frame: &Frame) -> Option<u32> {
        let (x, y) = self.below();
        let inside = x < frame.width() && y < frame.height();
        inside.then(|| frame.color((x, y)))
    }

    /// Return takes what is chosen, or what is most likely meant.
    fn accept(&self) {
        let shared = self.shared();
        if shared.set.get() {
            return shared.finish();
        }
        match shared.aim() {
            Aim::Area => self.select(self.remembered().unwrap_or_else(|| self.whole())),
            Aim::Screen | Aim::Text => self.select(self.whole()),
            Aim::Window | Aim::Scroll => {
                let front = shared
                    .panes
                    .borrow()
                    .iter()
                    .find_map(|w| self.local(w.rect));
                let at = shared.rect.get().or(front);
                if let Some(r) = at {
                    self.click(CGPoint::new(
                        r.origin.x + r.size.width / 2.,
                        r.origin.y + r.size.height - 4.,
                    ));
                }
            }
        }
    }

    /// The arrows go from window to window.
    fn next_pane(&self, ahead: bool) {
        let shared = self.shared();
        let rects: Vec<_> = {
            let panes = shared.panes.borrow();
            panes.iter().filter_map(|w| self.local(w.rect)).collect()
        };
        if rects.is_empty() {
            return;
        }
        let now = rects.iter().position(|r| Some(*r) == shared.rect.get());
        let next = match (now, ahead) {
            (None, _) => 0,
            (Some(i), true) => (i + 1) % rects.len(),
            (Some(i), false) => (i + rects.len() - 1) % rects.len(),
        };
        shared.rect.set(Some(rects[next]));
        shared.refresh();
    }

    /// Returns whether the key was part of a size.
    fn type_size(&self, code: u16, text: Option<&str>) -> bool {
        let shared = self.shared();
        if !matches!(shared.aim(), Aim::Area | Aim::Window | Aim::Screen) {
            return false;
        }
        let mut typed = shared.typed.borrow_mut();
        let key = text.and_then(|t| t.chars().next());
        shared.wrong.set(false);
        match (&mut *typed, code, key) {
            (Some(_), 53, _) => *typed = None,
            (Some(now), 36 | 76, _) => {
                let size = sized::parse(now);
                drop(typed);
                match size {
                    Some(size) => self.take(size),
                    None => shared.wrong.set(true),
                }
                shared.refresh();
                return true;
            }
            (Some(now), 51, _) => {
                now.pop();
            }
            (Some(now), _, Some(c)) => sized::push(now, c),
            (None, _, Some(c @ '1'..='9')) => *typed = Some(c.into()),
            _ => return false,
        }
        drop(typed);
        shared.refresh();
        true
    }

    /// Change the selection to a typed size around its middle.
    fn take(&self, typed: Typed) {
        let shared = self.shared();
        let (all, full) = (self.bounds().size, self.ivars().full);
        let scale = f64::from(full.w) / all.width;
        let most = (f64::from(full.w), f64::from(full.h));
        let now = shared.rect.get().filter(|_| self.owns());
        let base = now.unwrap_or_else(|| {
            let part = 0.6;
            rect(
                all.width * (1. - part) / 2.,
                all.height * (1. - part) / 2.,
                all.width * part,
                all.height * part,
            )
        });
        // Measured from the top left, like the capture.
        let top = all.height - base.origin.y - base.size.height;
        let base = [base.origin.x, top, base.size.width, base.size.height];
        let area = typed.around(base.map(|n| n * scale), most);
        shared.owner.set(self.ivars().index);
        shared.window.set(None);
        shared.rect.set(Some(points(area, all, full)));
        shared.chosen(true);
    }

    fn select(&self, r: CGRect) {
        let shared = self.shared();
        shared.window.set(None);
        shared.owner.set(self.ivars().index);
        shared.rect.set(Some(r));
        shared.chosen(false);
    }

    /// The pointer goes one captured pixel further, for an exact corner.
    fn steer(&self, key: u16, held: NSEventModifierFlags) {
        let shared = self.shared();
        let on = shared.over.get() == self.ivars().index;
        let Some(window) = self.window().filter(|_| on) else {
            return;
        };
        let (full, size) = (self.ivars().full, self.bounds().size);
        // An edge that has jumped to a window goes on from there.
        let (jumped, p) = (shared.guides.get(), shared.pointer.get());
        let from = CGPoint::new(jumped.0.unwrap_or(p.x), jumped.1.unwrap_or(p.y));
        let step = if held.contains(NSEventModifierFlags::Shift) {
            10.
        } else {
            1.
        };
        let along = |by| {
            let scale = f64::from(full.w) / size.width;
            line_beside(from.x, by, scale, full.w.into()) / scale
        };
        // Pixels count from the top.
        let down = |by| {
            let scale = f64::from(full.h) / size.height;
            size.height - line_beside(size.height - from.y, by, scale, full.h.into()) / scale
        };
        let to = match key {
            123 => CGPoint::new(along(-step), from.y),
            124 => CGPoint::new(along(step), from.y),
            125 => CGPoint::new(from.x, down(step)),
            _ => CGPoint::new(from.x, down(-step)),
        };
        // The last line is where the next display begins.
        let last = CGPoint::new(to.x.min(size.width - 1.), to.y.max(1.));
        let place = window.convertPointToScreen(last);
        let ceiling = CGDisplayBounds(CGMainDisplayID()).size.height;
        let place = CGPoint::new(place.x.floor(), (ceiling - place.y).floor());
        CGWarpMouseCursorPosition(place);
        // Otherwise the mouse stands still for a quarter of a second.
        CGAssociateMouseAndMouseCursorPosition(true);
        let there = window.convertPointFromScreen(CGPoint::new(place.x, ceiling - place.y));
        shared.steered.set(Some((there, to)));
        if shared.drag.get().is_some() {
            self.update(to, held);
        } else {
            self.hover(to);
        }
    }

    /// Where the pointer is. Only the mouse ends what the keys have done.
    fn place(&self, p: CGPoint) -> CGPoint {
        let steered = &self.shared().steered;
        match steered.get() {
            Some((there, to)) if (p.x - there.x).hypot(p.y - there.y) < 0.1 => to,
            _ => {
                steered.set(None);
                p
            }
        }
    }

    /// One captured pixel at a time. Option changes the size instead.
    fn nudge(&self, key: u16, large: bool, resize: bool) {
        let shared = self.shared();
        let Some(mut r) = shared.rect.get() else {
            return;
        };
        if !self.owns() {
            return;
        }
        shared.window.set(None);
        let size = self.bounds().size;
        let step = if large { 10. } else { 1. } * size.width / f64::from(self.ivars().full.w);
        let (dx, dy) = match key {
            123 => (-step, 0.),
            124 => (step, 0.),
            125 => (0., -step),
            _ => (0., step),
        };
        if resize {
            // Keep the top left corner still, like dragging the bottom right.
            r.size.width = (r.size.width + dx).clamp(step * 4., size.width - r.origin.x);
            let top = r.origin.y + r.size.height;
            r.origin.y = (r.origin.y + dy).clamp(0., top - step * 4.);
            r.size.height = top - r.origin.y;
        } else {
            r.origin.x = (r.origin.x + dx).clamp(0., size.width - r.size.width);
            r.origin.y = (r.origin.y + dy).clamp(0., size.height - r.size.height);
        }
        shared.rect.set(Some(r));
        shared.refresh();
    }

    fn install(&self) {
        let mtm = MainThreadMarker::from(self);
        let k = self.shared().enlarged;
        let layer = CALayer::layer();
        self.setLayer(Some(&layer));
        self.setWantsLayer(true);
        let veil = block(&color(0, 0.28), 0.);
        veil.setFrame(self.bounds());
        let shade = CALayer::layer();
        shade.setBorderColor(Some(&color(0, 0.42).CGColor()));
        shade.setHidden(true);
        let border = CALayer::layer();
        let dash = CAShapeLayer::layer();
        dash.setFillColor(None);
        dash.setStrokeColor(Some(&color(0xffffff, 0.8).CGColor()));
        dash.setLineWidth(1.5);
        let pattern = [6., 5.].map(NSNumber::new_f64);
        dash.setLineDashPattern(Some(&NSArray::from_retained_slice(&pattern)));
        let lines = [
            color(0xffffff, 0.55),
            color(0xffffff, 0.55),
            color(TEAL, 1.),
            color(TEAL, 1.),
        ]
        .map(|c| {
            let line = block(&c, 0.);
            line.setHidden(true);
            line
        });
        let grips: Vec<_> = (0..8)
            .map(|_| {
                let grip = block(&NSColor::whiteColor(), 6.);
                grip.setBorderColor(Some(&color(0, 0.3).CGColor()));
                grip.setBorderWidth(0.5);
                grip.setShadowOpacity(0.35);
                grip.setShadowRadius(2.5);
                grip.setShadowOffset(CGSize::new(0., -1.));
                grip
            })
            .collect();
        for part in [&*veil, &*shade, &*border, &**dash]
            .into_iter()
            .chain(lines.iter().chain(&grips).map(|l| &**l))
        {
            layer.addSublayer(part);
        }
        let ghost = Pill::new(mtm, 24., k);
        let chip = Pill::new(mtm, 24., k);
        let entry = Entry::new(mtm, k);
        let loupe = Loupe::new(mtm, k);
        let hides = hide::Hides::new(mtm, k, &self.shared().inbox);
        let button = hides.button();
        for view in [&**ghost, &**chip, button, &*entry.view, &*loupe.view] {
            self.addSubview(view);
        }
        self.ivars().chrome.fill(Chrome {
            shade,
            veil,
            border,
            dash,
            ghost,
            grips,
            lines,
            chip,
            entry,
            loupe,
            hides,
        });
        // SAFETY: the view owns the area and outlives its tracking callbacks.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                self.bounds(),
                NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways,
                Some(self),
                None,
            )
        };
        self.addTrackingArea(&tracking);
    }

    fn arrange(&self) {
        let Some(chrome) = self.ivars().chrome.get() else {
            return;
        };
        let shared = self.shared();
        let k = shared.enlarged;
        let all = self.whole();
        let CGSize { width, height } = all.size;
        let (aim, phase) = (shared.aim(), shared.phase());
        // Whole pixels, or the edges look soft.
        let current = shared.rect.get().filter(|_| self.owns());
        let current = current.map(|r| {
            self.area()
                .map_or(r, |a| points(a, all.size, self.ivars().full))
        });
        // The words around the chosen ones stay readable.
        let light = aim == Aim::Text;
        chrome.veil.setHidden(current.is_some());
        chrome.veil.setOpacity(if light { 0.7 } else { 1. });
        chrome.shade.setHidden(current.is_none());
        chrome.shade.setOpacity(if light { 0.5 } else { 1. });
        let picking = phase == Phase::Aim && matches!(aim, Aim::Window | Aim::Scroll);
        let radius = match (aim, shared.window.get().is_some() || picking) {
            (Aim::Window | Aim::Scroll, true) => corner(),
            _ => 0.,
        };
        let r = current.unwrap_or_default();
        let top = r.origin.y + r.size.height;
        if current.is_some() {
            let far = width.max(height);
            chrome.shade.setBorderWidth(far);
            chrome.shade.setCornerRadius(far + radius);
            chrome.shade.setFrame(rect(
                r.origin.x - far,
                r.origin.y - far,
                r.size.width + 2. * far,
                r.size.height + 2. * far,
            ));
        }

        // Outline the last area until someone starts a new one.
        let last = (self.owns() && phase == Phase::Aim && aim == Aim::Area)
            .then(|| self.remembered())
            .flatten();
        chrome.dash.setHidden(last.is_none());
        if let Some(l) = last {
            chrome.dash.setFrame(l);
            let inner = rect(0., 0., l.size.width, l.size.height);
            // SAFETY: no transform is passed.
            let path = unsafe { CGPath::with_rect(inner, std::ptr::null()) };
            chrome.dash.setPath(Some(&path));
        }
        chrome.border.setHidden(current.is_none());
        let bold = aim != Aim::Area && !light && phase == Phase::Aim;
        let (wide, shade) = if bold { (3., TEAL) } else { (1.5, 0xffffff) };
        let shade = color(shade, 1.);
        chrome.border.setBorderWidth(wide);
        chrome.border.setBorderColor(Some(&shade.CGColor()));
        if let Some(o) = current {
            // Around the whole display there is no room outside.
            let out = if aim == Aim::Screen { 0. } else { wide };
            chrome
                .border
                .setCornerRadius(if radius > 0. { radius + out } else { out });
            chrome.border.setFrame(rect(
                o.origin.x - out,
                o.origin.y - out,
                o.size.width + 2. * out,
                o.size.height + 2. * out,
            ));
        }
        let ghost = if last.is_some() { "Last area" } else { "" };
        tell(&chrome.ghost, ghost, |size| {
            let l = last.unwrap_or_default();
            let y = l.origin.y + l.size.height - size.height - 8.;
            CGPoint::new((l.origin.x + 8.).min(width - size.width - 8.), y.max(8.))
        });

        self.put_grips(&chrome.grips, r, phase == Phase::Set && self.owns());
        self.put_lines(&chrome.lines);
        chrome.hides.show(self, &chrome.border);
        chrome.loupe.show(self);

        let sized = current.is_some() && !light && (r.size.width > 30. || phase == Phase::Set);
        let size = self.area().filter(|_| sized);
        let size = size.map_or(String::new(), |a| format!("{} × {}", a.w, a.h));
        // Handles around a tiny area are outside of it.
        let tiny = phase == Phase::Set && (r.size.width < 56. || r.size.height < 56.);
        let gap = if tiny { 24. } else { 10. };
        tell(&chrome.chip, &size, |size| {
            let above = top + gap;
            let y = if above + size.height + 32. < height {
                above
            } else if r.origin.y - gap - size.height > 8. {
                r.origin.y - gap - size.height
            } else {
                top - size.height - 40.
            };
            let x = r.origin.x + if y > top { 0. } else { 10. };
            CGPoint::new(x.clamp(8., (width - size.width - 8.).max(8.)).round(), y)
        });
        let typed = shared.typed.borrow();
        let typed = typed.as_deref().filter(|_| self.owns());
        chrome.entry.show(typed, shared.wrong.get(), all, k);
    }

    /// At the edge of the screen they step inside it. Around a tiny area
    /// they step outside, so it can still be moved.
    fn put_grips(&self, grips: &[Retained<CALayer>], r: CGRect, shown: bool) {
        let CGSize { width, height } = self.whole().size;
        let tiny = r.size.width < 56. || r.size.height < 56.;
        let out = if tiny { 11. } else { 0. };
        let (left, low) = (r.origin.x - out, r.origin.y - out);
        let right = r.origin.x + r.size.width + out;
        let top = r.origin.y + r.size.height + out;
        let (mx, my) = ((left + right) / 2., (low + top) / 2.);
        let spots = [
            (left, low),
            (right, low),
            (left, top),
            (right, top),
            (mx, low),
            (left, my),
            (right, my),
            (mx, top),
        ];
        for (i, (grip, (x, y))) in grips.iter().zip(spots).enumerate() {
            grip.setHidden(!shown || tiny && i > 3);
            let x = x.clamp(8., width - 8.);
            let y = y.clamp(8., height - 8.);
            grip.setFrame(rect(x - 6., y - 6., 12., 12.));
        }
    }

    /// A cross through the pointer, and the edges that it jumped to.
    fn put_lines(&self, [down, across, x, y]: &[Retained<CALayer>; 4]) {
        let shared = self.shared();
        let all = self.whole().size;
        let p = shared.pointer.get();
        let cross = self.aiming()
            && shared.seen.get()
            && matches!(shared.aim(), Aim::Area | Aim::Text)
            && shared.typed.borrow().is_none();
        let guides = if self.owns() {
            shared.guides.get()
        } else {
            (None, None)
        };
        let upright = |line: &CALayer, at: Option<f64>| {
            line.setHidden(at.is_none());
            line.setFrame(rect(at.unwrap_or(0.).floor(), 0., 1., all.height));
        };
        let level = |line: &CALayer, at: Option<f64>| {
            line.setHidden(at.is_none());
            line.setFrame(rect(0., at.unwrap_or(0.).floor(), all.width, 1.));
        };
        upright(down, cross.then_some(p.x));
        level(across, cross.then_some(p.y));
        upright(x, guides.0);
        level(y, guides.1);
    }
}

impl Entry {
    fn new(mtm: MainThreadMarker, k: f64) -> Self {
        let layer = block(&color(0x1e1e1e, 0.94), 30. * k);
        layer.setBorderWidth(0.5);
        layer.setBorderColor(Some(&color(0xffffff, 0.2).CGColor()));
        let view = backed(mtm, &layer);
        let text = label(mtm, 22. * k, Weight::Regular);
        let keys = label(mtm, 13. * k, Weight::Regular);
        keys.ink(&color(0xffffff, 0.68));
        view.addSubview(text.view());
        view.addSubview(keys.view());
        view.setHidden(true);
        Self { view, text, keys }
    }

    fn show(&self, typed: Option<&str>, wrong: bool, all: CGRect, k: f64) {
        self.view.setHidden(typed.is_none());
        let Some(typed) = typed else {
            return;
        };
        let (text, ink) = match typed {
            "" => ("1280 × 720 or 16:9".to_owned(), color(0xffffff, 0.58)),
            t => (format!("{}▏", t.replace('x', " × ")), color(0xffffff, 1.)),
        };
        self.text.ink(&ink);
        let hint = if wrong {
            "Type a size like 1280 × 720, or a shape like 16:9"
        } else {
            "⏎"
        };
        let (inner, end) = (self.text.say(&text), self.keys.say(hint));
        let room = inner.width.max(230. * k);
        let size = CGSize::new(24. * k + room + 12. * k + end.width + 22. * k, 60. * k);
        self.text.put(24. * k, (size.height - inner.height) / 2.);
        let after = 24. * k + room + 12. * k;
        self.keys.put(after, (size.height - end.height) / 2.);
        let at = CGPoint::new(
            (all.size.width - size.width) / 2.,
            all.size.height * 0.58 - size.height / 2.,
        );
        self.view.setFrame(CGRect::new(at, size));
    }
}

impl Loupe {
    fn new(mtm: MainThreadMarker, k: f64) -> Self {
        let (w, h) = (LOUPE.0 * PIXEL, LOUPE.1 * PIXEL);
        let all = rect(0., 0., w, h + CAPTION);
        let layer = CALayer::layer();
        let view = backed(mtm, &layer);
        view.setFrame(all);
        view.setHidden(true);
        layer.setShadowOpacity(0.4);
        layer.setShadowRadius(9.);
        layer.setShadowOffset(CGSize::new(0., -4.));
        let plate = block(&color(0x1e1e1e, 1.), 16.);
        plate.setFrame(all);
        plate.setMasksToBounds(true);
        layer.addSublayer(&plate);
        let picture = CALayer::layer();
        picture.setFrame(rect(0., CAPTION, w, h));
        // SAFETY: an immutable Core Animation constant.
        picture.setMagnificationFilter(unsafe { kCAFilterNearest });
        plate.addSublayer(&picture);
        // One line between every two pixels.
        let grid = color(0x6e828a, 0.28);
        for i in 1..LOUPE.0 as i32 {
            let line = block(&grid, 0.);
            line.setFrame(rect(f64::from(i) * PIXEL, CAPTION, 0.5, h));
            plate.addSublayer(&line);
        }
        for i in 1..LOUPE.1 as i32 {
            let line = block(&grid, 0.);
            line.setFrame(rect(0., CAPTION + f64::from(i) * PIXEL, w, 0.5));
            plate.addSublayer(&line);
        }
        for (grow, shade) in [(1., 0x1e1e1e), (0., 0xffffff)] {
            // Outline the pixel in the middle on any background.
            let middle = CALayer::layer();
            let x = (w - PIXEL) / 2. - grow;
            let y = CAPTION + (h - PIXEL) / 2. - grow;
            middle.setFrame(rect(x, y, PIXEL + 2. * grow, PIXEL + 2. * grow));
            middle.setBorderColor(Some(&color(shade, 1.).CGColor()));
            middle.setBorderWidth(1.);
            plate.addSublayer(&middle);
        }
        let rim = CALayer::layer();
        rim.setFrame(all);
        rim.setCornerRadius(16.);
        rim.setBorderColor(Some(&color(0xffffff, 0.92).CGColor()));
        rim.setBorderWidth(1.5);
        layer.addSublayer(&rim);
        let swatch = block(&NSColor::blackColor(), 3.);
        swatch.setBorderWidth(1.);
        swatch.setBorderColor(Some(&color(0xffffff, 0.3).CGColor()));
        layer.addSublayer(&swatch);
        let name = label(mtm, 11. * k.min(1.2), Weight::Medium);
        view.addSubview(name.view());
        let cap = block(&color(0xffffff, 0.18), 4.);
        layer.addSublayer(&cap);
        let key = label(mtm, 10. * k.min(1.2), Weight::Medium);
        key.ink(&color(0xffffff, 0.86));
        key.say("C");
        view.addSubview(key.view());
        Self {
            picture,
            swatch,
            name,
            key,
            cap,
            view,
        }
    }

    /// Eight times larger, with the pixel under the pointer in the middle.
    fn show(&self, surface: &Surface) {
        let shared = surface.shared();
        let Some(frame) = surface.magnified() else {
            self.view.setHidden(true);
            return;
        };
        let (all, full) = (surface.bounds().size, surface.ivars().full);
        let p = shared.pointer.get();
        let (fw, fh) = (f64::from(full.w), f64::from(full.h));
        let (x, y) = surface.below();
        let (x, y) = (f64::from(x), f64::from(y));
        let (across, down) = ((LOUPE.0 / 2.).floor(), (LOUPE.1 / 2.).floor());
        let low = fh - 1. - y;
        self.picture.setContentsRect(CGRect::new(
            CGPoint::new((x - across) / fw, (low - down) / fh),
            CGSize::new(LOUPE.0 / fw, LOUPE.1 / fh),
        ));
        // For a recording that key turns the camera on, and in a drag no
        // letter does anything.
        let still = !shared.plan.get().film && shared.drag.get().is_none();
        if let Some(rgb) = surface.color(&frame) {
            self.swatch
                .setBackgroundColor(Some(&color(rgb, 1.).CGColor()));
            let copied = shared.copied.get() == Some(p);
            self.name.say(&if copied {
                "Copied".to_owned()
            } else {
                format!("#{rgb:06X}")
            });
        }
        self.key.view().setHidden(!still);
        self.cap.setHidden(!still);
        let (w, h) = (LOUPE.0 * PIXEL, LOUPE.1 * PIXEL + CAPTION);
        let text = self.name.view().frame().size;
        let sign = self.key.view().frame().size;
        let cap = CGSize::new(sign.width + 10., 16.);
        let more = if still { 7. + cap.width } else { 0. };
        let from = (w - text.width - 17. - more) / 2.;
        self.swatch
            .setFrame(rect(from, (CAPTION - 11.) / 2., 11., 11.));
        self.name.put(from + 17., (CAPTION - text.height) / 2.);
        let after = from + 17. + text.width + 7.;
        let low = (CAPTION - cap.height) / 2.;
        self.cap
            .setFrame(CGRect::new(CGPoint::new(after, low), cap));
        self.key.put(after + 5., (CAPTION - sign.height) / 2.);
        // The bar is gone during a drag.
        let bar = shared.bar.get().filter(|_| shared.drag.get().is_none());
        let from = surface.ivars().origin;
        let way = bar.map(|b| {
            let top = b.origin.y + b.size.height - from.y;
            let [x, y] = [b.origin.x - from.x, all.height - top];
            [x, y, b.size.width, b.size.height]
        });
        let at = (p.x, all.height - p.y);
        let (x, y) = beside(at, (w, h), (all.width, all.height), way);
        let low = all.height - y - h;
        self.view.setFrameOrigin(CGPoint::new(x, low));
        self.view.setHidden(false);
    }
}

impl Shared {
    /// Windows that can be captured, front to back.
    fn list(&self) -> Vec<Pane> {
        let known = self.known.borrow();
        let Some(list) = CGWindowListCopyWindowInfo(
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
            0,
        ) else {
            return vec![];
        };
        let ceiling = CGDisplayBounds(CGMainDisplayID()).size.height;
        // With a Space for each display, a window between two of them is only
        // visible on the one that has most of it.
        let mtm = MainThreadMarker::new().unwrap();
        let displays: Vec<_> = if NSScreen::screensHaveSeparateSpaces(mtm) {
            let screens = NSScreen::screens(mtm);
            screens.iter().map(|s| s.frame()).collect()
        } else {
            vec![]
        };
        let visible = |r: CGRect| {
            let parts = displays.iter().filter_map(|d| intersect(r, *d));
            let space = |r: &CGRect| r.size.width * r.size.height;
            parts
                .max_by(|a, b| space(a).total_cmp(&space(b)))
                .unwrap_or(r)
        };
        // SAFETY: WindowServer returns an array of immutable dictionaries
        // with these documented value types.
        unsafe {
            let list = list.cast_unchecked::<CFDictionary<CFString, CFType>>();
            (0..list.len())
                .filter_map(|i| {
                    let info = list.get(i)?;
                    let id = info
                        .get_unchecked(kCGWindowNumber.as_ref())?
                        .downcast_ref::<CFNumber>()?
                        .as_i64()?;
                    let target = known
                        .iter()
                        .find(|w| i64::from(w.target.window_id()) == id)?
                        .target;
                    let bounds = info
                        .get_unchecked(kCGWindowBounds.as_ref())?
                        .downcast_ref::<CFDictionary>()?;
                    let mut r = CGRect::default();
                    if !CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut r) {
                        return None;
                    }
                    r.origin.y = ceiling - r.origin.y - r.size.height;
                    let r = visible(r);
                    (r.size.width > 40. && r.size.height > 40.).then_some(Pane { target, rect: r })
                })
                .collect()
        }
    }
}

struct Screen {
    panel: Retained<Cover>,
    backdrop: Retained<CALayer>,
    source: Source,
    session: Option<Session>,
    frame: Option<Frame>,
    /// The memory of the picture on the backdrop.
    shown: Option<Snapshot>,
    error: Option<String>,
}

pub struct Selector {
    screens: Vec<Screen>,
    shared: Rc<Shared>,
    windows: Option<Job<Vec<WindowInfo>>>,
}

/// Every display with its captured size and its AppKit frame.
/// Every display and where it is.
pub fn displays(window: &winit::window::Window) -> Vec<(Display, CGRect)> {
    window
        .available_monitors()
        .filter_map(|m| {
            let size = m.size();
            let display = Display {
                id: m.native_id(),
                width: size.width,
                height: size.height,
            };
            let mut target = Target::new(Source::Display(display))?;
            target.full = Area::full(size.width, size.height);
            target.crop = target.full;
            Some((display, target.bounds()?))
        })
        .collect()
}

/// Whether the pointer is somewhere in there.
pub fn points_at(place: CGRect) -> bool {
    let p = NSEvent::mouseLocation();
    (place.origin.x..place.origin.x + place.size.width).contains(&p.x)
        && (place.origin.y..=place.origin.y + place.size.height).contains(&p.y)
}

/// Where an area from before is now, if its display is still there.
pub fn whereabouts(
    window: &winit::window::Window,
    id: u32,
    area: Area,
) -> Option<(Display, CGRect)> {
    let (display, frame) = displays(window).into_iter().find(|(d, _)| d.id == id)?;
    let area = area.checked(display.width, display.height).ok()?;
    let mut at = points(area, frame.size, Area::full(display.width, display.height));
    at.origin.x += frame.origin.x;
    at.origin.y += frame.origin.y;
    Some((display, at))
}

impl Selector {
    #[expect(clippy::too_many_arguments, reason = "Everything about one selection")]
    pub fn open(
        window: &winit::window::Window,
        plan: Plan,
        rate: FrameRate,
        last: Option<(u32, Area)>,
        adjust: bool,
        omit: Omit,
        enlarged: f64,
        inbox: Rc<Inbox>,
        wake: &Wake,
    ) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("Selecting requires the main thread")?;
        let displays = displays(window);
        let mouse = NSEvent::mouseLocation();
        let owner = displays
            .iter()
            .position(|(_, frame)| inside(*frame, mouse))
            .unwrap_or(0);
        let mut shared = Shared::new(plan, inbox, wake);
        shared.owner.set(owner);
        (shared.last, shared.adjust, shared.enlarged) = (last, adjust, enlarged);
        let shared = Rc::new(shared);
        let mut selector = Self {
            screens: vec![],
            shared: shared.clone(),
            windows: Some(jobs::work(wake.clone(), capture::windows)),
        };
        for (index, (display, frame)) in displays.into_iter().enumerate() {
            let source = Source::Display(display);
            let session = Session::start_without(source, rate, omit)?;
            let ready = wake.clone();
            session.on_ready(move || ready());
            // SAFETY: NSPanel's designated initializer, on the main thread.
            let panel: Retained<Cover> = unsafe {
                msg_send![super(Cover::alloc(mtm).set_ivars(())),
                initWithContentRect:frame,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
            };
            panel.setHidesOnDeactivate(false);
            panel.setCanHide(false);
            panel.setHasShadow(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setAcceptsMouseMovedEvents(true);
            panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
            panel.setLevel(NSMainMenuWindowLevel + 2);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary,
            );
            let local = CGRect::new(CGPoint::default(), frame.size);
            let root = NSView::initWithFrame(NSView::alloc(mtm), local);
            let backdrop = CALayer::layer();
            root.setLayer(Some(&backdrop));
            root.setWantsLayer(true);
            let place = Place {
                index,
                display: display.id,
                full: Area::full(display.width, display.height),
                origin: frame.origin,
                shared: shared.clone(),
                chrome: OnceCell::new(),
                still: RefCell::new(None),
            };
            let view = Surface::new(mtm, place, local);
            root.addSubview(&view);
            panel.setContentView(Some(&root));
            panel.makeFirstResponder(Some(&view));
            shared.views.borrow_mut().push(view);
            selector.screens.push(Screen {
                panel,
                backdrop,
                source,
                session: Some(session),
                frame: None,
                shown: None,
                error: None,
            });
        }
        anyhow::ensure!(!selector.screens.is_empty(), "No display available");
        shared.refresh();
        for screen in &selector.screens {
            screen.panel.orderFrontRegardless();
        }
        selector.screens[owner].panel.makeKeyWindow();
        selector.look_again();
        Ok(selector)
    }

    fn look_again(&self) {
        let views = self.shared.views.borrow();
        if let Some(view) = views.get(self.shared.owner.get()).cloned() {
            drop(views);
            view.look_again();
        }
    }

    /// Someone wants something else. A chosen area survives a change between
    /// a picture and a recording.
    pub fn adopt(&self, plan: Plan) {
        let before = self.shared.plan.replace(plan);
        if before.aim != plan.aim {
            self.shared.clear();
        }
        self.look_again();
        self.shared.refresh();
    }

    /// The magnifier stays clear of the bar.
    pub fn clear(&self, bar: Option<CGRect>) {
        self.shared.bar.set(bar);
    }

    /// Keys go to the selection again, after a menu on the bar.
    pub fn listen(&self) {
        self.screens[self.shared.owner.get()].panel.makeKeyWindow();
    }

    pub fn phase(&self) -> Phase {
        self.shared.phase()
    }

    /// What is being chosen. A drag turns a window into an area.
    pub fn aim(&self) -> Aim {
        self.shared.aim()
    }

    /// Return uses the area from before.
    pub fn remembers(&self) -> bool {
        let views = self.shared.views.borrow();
        views[self.shared.owner.get()].remembered().is_some()
    }

    /// Keep the window under the pointer out of the recording, or let it in
    /// again.
    pub fn hide(&self) -> Result<(), Unhidden> {
        self.shared.hide()
    }

    /// Someone types the size of an area.
    pub fn typing(&self) -> bool {
        self.shared.typed.borrow().is_some()
    }

    /// Take what is chosen, or what Return would take.
    pub fn go(&self) {
        let view = self.shared.views.borrow()[self.shared.owner.get()].clone();
        view.accept();
    }

    /// Choose this again after a step back, without these windows.
    pub fn put(&self, at: CGRect, hidden: Vec<Window>) {
        self.shared.hidden.replace(hidden);
        let views = self.shared.views.borrow().clone();
        let middle = CGPoint::new(
            at.origin.x + at.size.width / 2.,
            at.origin.y + at.size.height / 2.,
        );
        for view in views {
            let place = view.ivars();
            let own = CGRect::new(place.origin, view.bounds().size);
            if inside(own, middle)
                && let Some(r) = view.local(at)
            {
                self.shared.owner.set(place.index);
                self.shared.rect.set(Some(r));
                self.shared.set.set(true);
                self.shared.refresh();
            }
        }
    }

    /// What is chosen, in AppKit's global points.
    pub fn spot(&self) -> Option<CGRect> {
        self.shared.spot()
    }

    /// Returns None while the user is still choosing.
    pub fn poll(&mut self) -> Result<Option<Picked>> {
        for (index, screen) in self.screens.iter_mut().enumerate() {
            let Some(session) = screen.session.as_ref().filter(|_| screen.frame.is_none()) else {
                continue;
            };
            match session.latest() {
                Ok(Some(frame)) => {
                    // Core Animation would copy a picture for each display
                    // before the next drag, but not a surface.
                    screen.shown = session.first();
                    let surface = screen.shown.as_ref().and_then(Snapshot::presentation);
                    let image = match &surface {
                        Some(_) => None,
                        None => Some(vision::image(frame.clone())?),
                    };
                    let contents = match (&surface, &image) {
                        (Some(p), _) => ptr::from_ref(&*p.surface).cast::<AnyObject>(),
                        (_, Some(image)) => ptr::from_ref(&**image).cast(),
                        _ => ptr::null(),
                    };
                    let view = self.shared.views.borrow()[index].clone();
                    let loupe = view.ivars().chrome.get().map(|c| c.loupe.picture.clone());
                    for layer in [Some(screen.backdrop.clone()), loupe].into_iter().flatten() {
                        // SAFETY: a layer accepts and retains an IOSurface
                        // or a CGImage, and one of them is still here.
                        unsafe { layer.setContents(contents.as_ref()) };
                    }
                    view.ivars().still.replace(Some(frame.clone()));
                    screen.frame = Some(frame);
                }
                Ok(None) => {}
                Err(e) => {
                    screen.error = Some(e.to_string());
                    screen.session = None;
                }
            }
        }
        if let Some(error) = &self.screens[0].error
            && self.screens.iter().all(|s| s.error.is_some())
        {
            return Err(anyhow!("{error}"));
        }
        if let Some(result) = jobs::finished(&mut self.windows) {
            // Without a list, windows can't be chosen and nothing snaps.
            self.shared.known.replace(result.unwrap_or_default());
            let panes = self.shared.list();
            self.shared.panes.replace(panes);
            if self.shared.phase() == Phase::Aim {
                self.look_again();
            }
            // One that stays out from before is covered as soon as someone
            // can know where it is.
            self.shared.refresh();
        }
        let Some(made) = self.shared.made.get() else {
            return Ok(None);
        };
        let at = made.at;
        if let Some(target) = made.window {
            return Ok(Some(Picked::Window { target, at }));
        }
        let screen = &mut self.screens[made.owner];
        if let Some(error) = &screen.error {
            return Err(anyhow!("{error}"));
        }
        // The choice can come before the first frame.
        let Some(frame) = screen.frame.take() else {
            return Ok(None);
        };
        let session = screen.session.take().context("The capture session ended")?;
        Ok(Some(Picked::Area {
            source: screen.source,
            session,
            area: made.area.checked(frame.width(), frame.height())?,
            frame,
            on: made.on,
            at,
            hidden: self.shared.hidden.take(),
        }))
    }
}

impl Drop for Selector {
    fn drop(&mut self) {
        // The views and their shared state refer to each other.
        self.shared.views.borrow_mut().clear();
        for screen in &self.screens {
            screen.panel.orderOut(None);
        }
        NSCursor::arrowCursor().set();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::testing::on_main;

    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
    const LAST: Area = Area {
        x: 400,
        y: 300,
        w: 600,
        h: 500,
    };

    /// A display of 800 by 600 points with a window on it.
    fn display(mtm: MainThreadMarker, aim: Aim) -> (Rc<Shared>, Retained<Surface>) {
        let wake: Wake = std::sync::Arc::new(|| {});
        let plan = Plan {
            aim,
            ..Plan::default()
        };
        let mut shared = Shared::new(plan, Inbox::new(wake.clone()), &wake);
        shared.last = Some((1, LAST));
        let shared = Rc::new(shared);
        let place = Place {
            index: 0,
            display: 1,
            full: Area::full(1600, 1200),
            origin: CGPoint::default(),
            shared: shared.clone(),
            chrome: OnceCell::new(),
            still: RefCell::new(None),
        };
        let view = Surface::new(mtm, place, rect(0., 0., 800., 600.));
        shared.views.borrow_mut().push(view.clone());
        (shared, view)
    }

    fn drag(view: &Surface, from: (f64, f64), to: (f64, f64)) {
        view.begin(CGPoint::new(from.0, from.1));
        view.update(CGPoint::new(to.0, to.1), NONE);
        view.end();
    }

    /// A mouse that still moved after the button came up cleared the area,
    /// and copying text ended in "Select a larger area".
    #[test]
    fn a_finished_choice_stays_wherever_the_pointer_goes() {
        on_main(|mtm| {
            for aim in [Aim::Area, Aim::Text] {
                let (shared, view) = display(mtm, aim);
                drag(&view, (100., 100.), (300., 250.));
                let made = shared.made.get().expect("the drag chose something");
                assert_eq!((made.area.w, made.area.h), (400, 300));
                view.hover(CGPoint::new(700., 20.));
                drag(&view, (10., 10.), (12., 11.));
                drag(&view, (500., 300.), (780., 580.));
                assert_eq!(shared.made.get().unwrap().area, made.area);
                assert_eq!(shared.spot(), Some(made.at));
            }
        });
    }

    /// The label of the last area is where someone begins to drag it again. It
    /// took the press and went away, and the drag never ended.
    #[test]
    fn a_drag_can_begin_on_a_label() {
        on_main(|mtm| {
            let (shared, view) = display(mtm, Aim::Area);
            shared.refresh();
            let ghost = &view.ivars().chrome.get().unwrap().ghost;
            assert!(!ghost.isHidden());
            let CGRect { origin, size } = ghost.frame();
            let middle = CGPoint::new(origin.x + size.width / 2., origin.y + size.height / 2.);
            let hit = view.hitTest(middle).expect("the point is on it");
            assert!(std::ptr::addr_eq(&raw const *hit, &raw const *view));
        });
    }

    /// Straight across a line, the way people select text, did nothing.
    #[test]
    fn a_drag_along_a_line_of_text_counts() {
        on_main(|mtm| {
            let (shared, view) = display(mtm, Aim::Text);
            drag(&view, (100., 200.), (400., 201.));
            let area = shared.made.get().expect("the drag chose something").area;
            assert_eq!((area.w, area.h), (600, 16));
        });
    }

    /// With Window chosen there was no way to take only a part of it.
    #[test]
    fn a_drag_takes_a_part_of_a_window_or_of_the_screen() {
        on_main(|mtm| {
            for aim in [Aim::Window, Aim::Screen] {
                let (shared, view) = display(mtm, aim);
                drag(&view, (100., 100.), (300., 250.));
                let made = shared.made.get().expect("the drag chose something");
                assert_eq!((made.area.w, made.window.is_none()), (400, true));
                assert_eq!(shared.aim(), Aim::Area);
            }
        });
    }
}
