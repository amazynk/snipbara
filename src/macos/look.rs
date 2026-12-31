//! Colors, icons and glass for everything that floats over other apps. They
//! follow the system's light and dark appearance.
pub use crate::shade::{Shade, Tint};
use crate::{capture::Frame, icons::Icon};
use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::AnyClass,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSObjectProtocol};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ptr::NonNull,
};

impl Shade {
    /// As it looks in this view right now.
    pub fn on(self, view: &NSView) -> Retained<NSColor> {
        self.color(dark(view))
    }

    pub fn color(self, dark: bool) -> Retained<NSColor> {
        let (rgb, part) = self.when(dark);
        super::button::color(rgb, f64::from(part) / 100.)
    }

    /// For text that AppKit draws. It asks again when the system changes.
    pub fn living(self) -> Retained<NSColor> {
        let pick = RcBlock::new(move |look: NonNull<NSAppearance>| {
            // SAFETY: AppKit passes the appearance to draw with.
            let color = self.color(is_dark(unsafe { look.as_ref() }));
            // The caller expects an object that it doesn't have to release.
            NonNull::new(Retained::autorelease_ptr(color)).unwrap()
        });
        // SAFETY: the block returns a color on any thread.
        unsafe { NSColor::colorWithName_dynamicProvider(None, &pick) }
    }

    pub fn when(self, dark: bool) -> Tint {
        self.tint(dark, solid())
    }

    pub fn now(self, view: &NSView) -> Tint {
        self.when(dark(view))
    }
}

/// Someone asked for more contrast or for less transparency.
pub fn solid() -> bool {
    let space = NSWorkspace::sharedWorkspace();
    // SAFETY: plain getters that every supported macOS has.
    unsafe {
        let contrast: bool = msg_send![&*space, accessibilityDisplayShouldIncreaseContrast];
        let opaque: bool = msg_send![&*space, accessibilityDisplayShouldReduceTransparency];
        contrast || opaque
    }
}

/// Someone asked for less motion.
pub fn calm() -> bool {
    // SAFETY: a plain getter that every supported macOS has.
    unsafe {
        msg_send![
            &*NSWorkspace::sharedWorkspace(),
            accessibilityDisplayShouldReduceMotion
        ]
    }
}

pub fn dark(view: &NSView) -> bool {
    is_dark(&view.effectiveAppearance())
}

fn is_dark(look: &NSAppearance) -> bool {
    // SAFETY: immutable AppKit constants.
    let names =
        unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua].map(objc2::Message::retain) };
    look.bestMatchFromAppearancesWithNames(&NSArray::from_retained_slice(&names))
        .is_some_and(|best| *best == *names[1])
}

/// The icon, its size, color and opacity.
type Tinted = (Icon, u32, u32, u8);

thread_local! {
    static ICONS: RefCell<HashMap<Tinted, Retained<NSImage>>> = RefCell::default();
}

/// An icon in one color.
pub fn icon(icon: Icon, points: f64, (rgb, part): Tint) -> Option<Retained<NSImage>> {
    let key = (icon, (points * 10.) as u32, rgb, part);
    if let Some(image) = ICONS.with_borrow(|all| all.get(&key).cloned()) {
        return Some(image);
    }
    // Sharp on a Retina display and scaled down on others.
    let side = (points * 2.).round() as u32;
    let coverage = icon.coverage(side, (points as f32 / 6.).clamp(2.6, 3.4));
    let channel = |shift: u32, a: u32| ((rgb >> shift & 0xff) * a / 255) as u8;
    let pixels = coverage
        .iter()
        .flat_map(|c| {
            let a = u32::from(*c) * u32::from(part) / 100;
            [channel(0, a), channel(8, a), channel(16, a), a as u8]
        })
        .collect();
    let frame = Frame::from_bgra(side, side, pixels).ok()?.with_alpha();
    let image = picture(frame, CGSize::new(points, points))?;
    ICONS.with_borrow_mut(|all| all.insert(key, image.clone()));
    Some(image)
}

pub fn picture(frame: Frame, size: CGSize) -> Option<Retained<NSImage>> {
    let image = super::vision::image(frame).ok()?;
    Some(NSImage::initWithCGImage_size(
        NSImage::alloc(),
        &image,
        size,
    ))
}

/// Draw an image upright in a flipped view.
pub fn put(image: &NSImage, frame: CGRect) {
    // SAFETY: no hints are passed.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            frame,
            CGRect::default(),
            NSCompositingOperation::SourceOver,
            1.,
            true,
            None,
        );
    }
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w.max(0.), h.max(0.)))
}

pub fn inside(r: CGRect, p: CGPoint) -> bool {
    p.x >= r.origin.x
        && p.y >= r.origin.y
        && p.x < r.origin.x + r.size.width
        && p.y < r.origin.y + r.size.height
}

pub fn round(frame: CGRect, radius: f64) -> Retained<NSBezierPath> {
    let radius = radius
        .min(frame.size.height / 2.)
        .min(frame.size.width / 2.);
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, radius, radius)
}

/// Fill the inside of a view that nothing else draws.
pub struct Ground {
    radius: f64,
    /// Under Apple's glass, which has an edge of its own.
    glass: bool,
    warn: Cell<bool>,
}

define_class!(
    // SAFETY: AppKit calls the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraGround"]
    #[ivars=Ground]
    pub struct Floor;
    unsafe impl NSObjectProtocol for Floor {}
    impl Floor {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn changed(&self) {self.paint();}
        #[unsafe(method(viewDidMoveToWindow))]
        fn moved(&self) {self.paint();}
    }
);

impl Floor {
    fn paint(&self) {
        let Some(layer) = self.layer() else {
            return;
        };
        let Ground {
            radius,
            glass,
            warn,
        } = self.ivars();
        layer.setCornerRadius(*radius);
        layer.setBackgroundColor(Some(&Shade::Glass.on(self).CGColor()));
        let (wide, edge) = match (warn.get(), glass) {
            (true, _) => (2., Shade::Red),
            (_, true) => (0., Shade::Edge),
            _ => (0.5, Shade::Edge),
        };
        layer.setBorderWidth(wide);
        layer.setBorderColor(Some(&edge.on(self).CGColor()));
    }

    /// A red edge while something needs attention.
    pub fn warn(&self, warn: bool) {
        if self.ivars().warn.replace(warn) != warn {
            self.paint();
        }
    }
}

define_class!(
    // SAFETY: AppKit asks the view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraLeaf"]
    struct Leaf;
    impl Leaf {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
    }
);

/// Holds other views, counted from the top.
pub fn leaf(mtm: MainThreadMarker, frame: CGRect) -> Retained<NSView> {
    // SAFETY: NSView's designated initializer, on the main thread.
    let leaf: Retained<Leaf> =
        unsafe { msg_send![super(Leaf::alloc(mtm).set_ivars(())), initWithFrame: frame] };
    Retained::into_super(leaf)
}

/// Apple's glass gives the edge and the light on it. Text on glass alone is
/// hard to read over a black or white window, so most of it is filled.
/// Returns the view for the window and the one for the content.
pub fn glass(
    mtm: MainThreadMarker,
    size: CGSize,
    radius: f64,
) -> (Retained<NSView>, Retained<Floor>) {
    let all = CGRect::new(CGPoint::default(), size);
    let glass = AnyClass::get(c"NSGlassEffectView").is_some();
    let ground = Ground {
        radius,
        glass,
        warn: Cell::new(false),
    };
    // SAFETY: NSView's designated initializer, on the main thread.
    let floor: Retained<Floor> =
        unsafe { msg_send![super(Floor::alloc(mtm).set_ivars(ground)), initWithFrame: all] };
    // AppKit makes the layer. With one of ours, Core Animation would fade the
    // whole surface for 0.25 s whenever a view on it goes away.
    floor.setWantsLayer(true);
    floor.setClipsToBounds(true);
    floor.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    floor.paint();
    if !glass {
        return (Retained::into_super(floor.clone()), floor);
    }
    let view = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), all);
    view.setCornerRadius(radius);
    view.setContentView(Some(&floor));
    view.setAutoresizingMask(floor.autoresizingMask());
    // With the keyboard, glass has a soft shadow of its own. The window would
    // cut it off in its corners, and draw its shadow around that.
    let clip = NSView::initWithFrame(NSView::alloc(mtm), all);
    clip.setWantsLayer(true);
    clip.setClipsToBounds(true);
    if let Some(layer) = clip.layer() {
        layer.setCornerRadius(radius);
    }
    clip.addSubview(&view);
    (clip, floor)
}
