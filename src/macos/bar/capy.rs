//! The capybara looks over the edge of the bar. Its light is on while
//! recording, and it sleeps while paused. Clicks pass through.
use crate::bar::Mood;
use crate::macos::look::{calm, rect};
use objc2::{
    AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol},
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{NSArray, NSData, NSNumber, NSString};
use objc2_quartz_core::{
    CAAnimation, CABasicAnimation, CACurrentMediaTime, CAFrameRateRange, CAKeyframeAnimation,
    CALayer, CAMediaTiming, CASpringAnimation, CATransaction, kCAFillModeBackwards,
};
use std::cell::Cell;

/// Made from the drawing in `design/js/bar.js`.
const ART: [&[u8]; 6] = [
    include_bytes!("art/body.png"),
    include_bytes!("art/aura.png"),
    include_bytes!("art/lamp.png"),
    include_bytes!("art/eye.png"),
    include_bytes!("art/shut.png"),
    include_bytes!("art/paws.png"),
];

/// The part above the bar, and how far the paws hang over it.
pub const TALL: f64 = 47.;
const HANG: f64 = 8.;
const WIDE: f64 = 76.;
const HEAD: f64 = 54.2;
/// From the left edge of the bar.
pub const LEFT: f64 = 28.;

pub struct Capy {
    pub panel: Retained<NSPanel>,
    head: Retained<CALayer>,
    aura: Retained<CALayer>,
    lamp: Retained<CALayer>,
    eye: Retained<CALayer>,
    shut: Retained<CALayer>,
    paws: Retained<CALayer>,
    size: f64,
    mood: Cell<Mood>,
}

define_class!(
    // SAFETY: AppKit places windows on the main thread.
    #[unsafe(super=NSPanel)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraGhostPanel"]
    struct Ghost;
    unsafe impl NSObjectProtocol for Ghost {}
    impl Ghost {
        // Otherwise it would move out from under the menu bar.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn stay(&self,frame:CGRect,_screen:Option<&NSScreen>)->CGRect {frame}
    }
);

/// A panel that only shows something.
pub fn ghost(mtm: MainThreadMarker, frame: CGRect) -> (Retained<NSPanel>, Retained<CALayer>) {
    // SAFETY: NSPanel's designated initializer, on the main thread.
    let panel: Retained<Ghost> = unsafe {
        msg_send![super(Ghost::alloc(mtm).set_ivars(())),
        initWithContentRect:frame,styleMask:NSWindowStyleMask::NonactivatingPanel,backing:NSBackingStoreType::Buffered,defer:false]
    };
    let panel: Retained<NSPanel> = Retained::into_super(panel);
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setOpaque(false);
    panel.setHasShadow(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setIgnoresMouseEvents(true);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        CGRect::new(CGPoint::default(), frame.size),
    );
    let layer = CALayer::layer();
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    panel.setContentView(Some(&view));
    (panel, layer)
}

/// Slow light needs few frames, so a recording keeps the machine to itself.
pub fn pulse(layer: &CALayer, path: &str, from: f64, to: f64) {
    let name = NSString::from_str("pulse");
    if calm() {
        return;
    }
    let beat = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(path)));
    // SAFETY: numbers fit both paths this is used with.
    unsafe {
        beat.setFromValue(Some(&NSNumber::new_f64(from)));
        beat.setToValue(Some(&NSNumber::new_f64(to)));
    }
    beat.setDuration(0.9);
    beat.setAutoreverses(true);
    beat.setRepeatCount(f32::INFINITY);
    beat.setPreferredFrameRateRange(CAFrameRateRange {
        minimum: 8.,
        maximum: 20.,
        preferred: 15.,
    });
    layer.addAnimation_forKey(&beat, Some(&name));
}

pub fn quietly(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

fn numbers<const N: usize>(list: [f64; N]) -> Retained<NSArray<AnyObject>> {
    NSArray::from_retained_slice(&list.map(|n| NSNumber::new_f64(n).into()))
}

/// The animal for the first run. It comes up from behind the edge it looks
/// over, turns on its light and blinks now and then. Without `rise` it is
/// there already.
pub fn greeter(mtm: MainThreadMarker, wide: f64, rise: bool) -> Retained<NSView> {
    let k = wide / WIDE;
    let all = rect(0., 0., wide, HEAD * k);
    let view = NSView::initWithFrame(NSView::alloc(mtm), all);
    let root = CALayer::layer();
    view.setLayer(Some(&root));
    view.setWantsLayer(true);
    view.setAccessibilityElement(false);
    // Below the edge there is nothing to see. The view decides about cutting
    // off its own layer, so this one does it.
    let ground = CALayer::layer();
    ground.setFrame(all);
    ground.setMasksToBounds(true);
    root.addSublayer(&ground);
    let head = CALayer::layer();
    head.setFrame(all);
    let [body, aura, lamp, eye] = std::array::from_fn(|i| picture(ART[i], all));
    around_eye(&eye, all);
    aura.setOpacity(0.2);
    for part in [&body, &aura, &lamp, &eye] {
        head.addSublayer(part);
    }
    ground.addSublayer(&head);
    if calm() {
        return view;
    }
    let mut lit = 0.;
    if rise {
        let now = CACurrentMediaTime();
        let path = NSString::from_str("position.y");
        let jump = CASpringAnimation::animationWithKeyPath(Some(&path));
        jump.setStiffness(190.);
        // Any less and it would lift off the edge.
        jump.setDamping(27.5);
        let up = head.position().y;
        // SAFETY: a position is a number, and so is an opacity below.
        unsafe {
            jump.setFromValue(Some(&NSNumber::new_f64(up - HEAD * k * 1.04)));
            jump.setToValue(Some(&NSNumber::new_f64(up)));
        }
        jump.setDuration(jump.settlingDuration());
        jump.setBeginTime(now + 0.25);
        // SAFETY: an immutable Core Animation constant.
        jump.setFillMode(unsafe { kCAFillModeBackwards });
        head.addAnimation_forKey(&jump, Some(&path));
        lit = 1.05;
        let path = NSString::from_str("opacity");
        for (part, to) in [(&lamp, 1.), (&aura, 0.2)] {
            let light = CAKeyframeAnimation::animationWithKeyPath(Some(&path));
            // SAFETY: as above.
            unsafe { light.setValues(Some(&numbers([0., 0., to]))) };
            let times = [0., lit / (lit + 0.25), 1.].map(NSNumber::new_f64);
            light.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
            light.setDuration(lit + 0.25);
            part.addAnimation_forKey(&light, Some(&path));
        }
    }
    let path = NSString::from_str("transform.scale.y");
    let blink = CAKeyframeAnimation::animationWithKeyPath(Some(&path));
    // SAFETY: a scale is a number.
    unsafe { blink.setValues(Some(&numbers([1., 1., 0.1, 1., 1.]))) };
    let times = [0., 0.4, 0.42, 0.44, 1.].map(NSNumber::new_f64);
    blink.setKeyTimes(Some(&NSArray::from_retained_slice(&times)));
    blink.setDuration(4.2);
    blink.setBeginTime(CACurrentMediaTime() + lit);
    blink.setRepeatCount(f32::INFINITY);
    eye.addAnimation_forKey(&blink, Some(&path));
    view
}

fn picture(art: &[u8], frame: CGRect) -> Retained<CALayer> {
    let layer = CALayer::layer();
    layer.setFrame(frame);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(art)) {
        // SAFETY: a layer accepts and retains an image.
        unsafe { layer.setContents(Some(&image)) };
    }
    layer
}

/// It blinks around the middle of the eye.
fn around_eye(eye: &CALayer, all: CGRect) {
    eye.setAnchorPoint(CGPoint::new(116. / 192., 1. - 75. / 137.));
    eye.setFrame(all);
}

impl Capy {
    pub fn new(mtm: MainThreadMarker, size: f64) -> Self {
        let k = size;
        let (panel, root) = ghost(mtm, rect(0., 0., WIDE * k, (TALL + HANG) * k));
        // Behind the bar there is nothing to see.
        let window = CALayer::layer();
        window.setFrame(rect(0., HANG * k, WIDE * k, TALL * k));
        window.setMasksToBounds(true);
        root.addSublayer(&window);
        let head = CALayer::layer();
        head.setBounds(rect(0., 0., WIDE * k, HEAD * k));
        let all = rect(0., 0., WIDE * k, HEAD * k);
        let [body, aura, lamp, eye, shut] = std::array::from_fn(|i| picture(ART[i], all));
        around_eye(&eye, all);
        for part in [&body, &aura, &lamp, &eye, &shut] {
            head.addSublayer(part);
        }
        window.addSublayer(&head);
        let paws = picture(ART[5], rect(10. * k, 0., 40. * k, 13. * k));
        root.addSublayer(&paws);
        let capy = Self {
            panel,
            head,
            aura,
            lamp,
            eye,
            shut,
            paws,
            size,
            mood: Cell::new(Mood::Happy),
        };
        quietly(|| {
            capy.head
                .setPosition(CGPoint::new(WIDE * k / 2., capy.level(false)));
            capy.dress(Mood::Away);
            capy.paws.setOpacity(0.);
        });
        capy.mood.set(Mood::Away);
        capy
    }

    /// Where the middle of the head is.
    fn level(&self, up: bool) -> f64 {
        let k = self.size;
        (TALL - HEAD / 2. - 0.3 - if up { 0. } else { HEAD * 1.04 }) * k
    }

    fn dress(&self, mood: Mood) {
        let shown = |on: bool| if on { 1. } else { 0. };
        let asleep = matches!(mood, Mood::Nap | Mood::Happy);
        self.eye.setOpacity(shown(!asleep));
        self.shut.setOpacity(shown(asleep));
        self.lamp.setOpacity(shown(mood == Mood::Live));
        self.aura
            .setOpacity(if mood == Mood::Live { 0.2 } else { 0. });
    }

    /// Whether it is, or will be, above the bar.
    pub fn up(&self) -> bool {
        self.mood.get() != Mood::Away
    }

    pub fn feel(&self, mood: Mood) {
        let before = self.mood.replace(mood);
        if before == mood {
            return;
        }
        let name = NSString::from_str("pulse");
        self.aura.removeAnimationForKey(&name);
        self.dress(if mood == Mood::Away { before } else { mood });
        if mood == Mood::Live {
            pulse(&self.aura, "opacity", 0.12, 0.42);
        }
        if mood == Mood::Watch && !calm() {
            self.blink();
        }
        let up = mood != Mood::Away;
        if up != (before != Mood::Away) {
            self.rise(up);
        }
    }

    fn rise(&self, up: bool) {
        // SAFETY: a copy of the layer as it is on screen.
        let from = unsafe { self.head.presentationLayer() }
            .map_or_else(|| self.level(!up), |l| l.position().y);
        let to = self.level(up);
        quietly(|| {
            self.head
                .setPosition(CGPoint::new(WIDE * self.size / 2., to));
        });
        self.paws.setOpacity(if up { 1. } else { 0. });
        if calm() {
            return;
        }
        let path = NSString::from_str("position.y");
        let jump = CASpringAnimation::animationWithKeyPath(Some(&path));
        jump.setStiffness(420.);
        jump.setDamping(if up { 25. } else { 46. });
        // SAFETY: a position is a number.
        unsafe {
            jump.setFromValue(Some(&NSNumber::new_f64(from)));
            jump.setToValue(Some(&NSNumber::new_f64(to)));
        }
        jump.setDuration(jump.settlingDuration());
        self.head.addAnimation_forKey(&jump, Some(&path));
    }

    fn blink(&self) {
        let path = NSString::from_str("transform.scale.y");
        let blink = CAKeyframeAnimation::animationWithKeyPath(Some(&path));
        // SAFETY: a scale is a number.
        unsafe {
            blink.setValues(Some(&numbers([1., 1., 0.1, 1.])));
        }
        blink.setKeyTimes(Some(&NSArray::from_retained_slice(
            &[0., 0.84, 0.92, 1.].map(NSNumber::new_f64),
        )));
        blink.setDuration(1.1);
        let blink: &CAAnimation = &blink;
        self.eye.addAnimation_forKey(blink, Some(&path));
    }
}
