//! The webcam on screen before and during a recording. The recording leaves
//! out our own windows and gets the camera on its own. Drag it anywhere, and
//! the editor starts with it in the same place.
use anyhow::{Context, Result};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityResizeAspectFill};
use snipbara_engine::{
    camera::{Camera, Face},
    capture::Snapshot,
};
use std::cell::Cell;

define_class!(
    // SAFETY: AppKit sends input to this view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraCameraView"]
    #[ivars=Cell<bool>]
    struct Sheet;
    unsafe impl NSObjectProtocol for Sheet {}
    impl Sheet {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent) {
            self.ivars().set(true);
            if let Some(window) = self.window() {window.performWindowDragWithEvent(e);}
        }
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::openHandCursor());
        }
    }
);

/// Core Animation takes new contents on any thread inside a transaction.
struct Screen(Retained<CALayer>);
// SAFETY: only `show` uses the layer, one picture at a time.
unsafe impl Send for Screen {}
unsafe impl Sync for Screen {}

impl Screen {
    fn show(&self, picture: &Snapshot) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if let Some(p) = picture.presentation() {
            // SAFETY: a layer accepts and retains an IOSurface.
            unsafe {
                let surface = std::ptr::from_ref(&*p.surface).cast::<AnyObject>();
                self.0.setContents(Some(&*surface));
            }
        } else if let Some(now) = picture.packed()
            && let Ok(image) = super::vision::image(now.uncovered().clone())
        {
            // SAFETY: a layer accepts and retains a CGImage.
            unsafe {
                let image = std::ptr::from_ref(&*image).cast::<AnyObject>();
                self.0.setContents(Some(&*image));
            }
        }
        CATransaction::commit();
        CATransaction::flush();
    }
}

pub struct Bubble {
    pub camera: Camera,
    panel: Retained<NSPanel>,
    view: Retained<Sheet>,
    /// The circle and the picture in it.
    parts: [Retained<CALayer>; 2],
}

impl Bubble {
    /// Switch the camera on and show it in a corner of the area.
    pub fn show(area: CGRect) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("The camera needs the main thread")?;
        let frame = corner(area);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&NSString::from_str("Camera"));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setLevel(NSMainMenuWindowLevel + 3);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let local = CGRect::new(CGPoint::default(), frame.size);
        // SAFETY: NSView's designated initializer, on the main thread.
        let view: Retained<Sheet> = unsafe {
            msg_send![super(Sheet::alloc(mtm).set_ivars(Cell::new(false))), initWithFrame: local]
        };
        let ground = CALayer::layer();
        ground.setFrame(local);
        ground.setCornerRadius(frame.size.width / 2.);
        ground.setMasksToBounds(true);
        ground.setBackgroundColor(Some(&super::button::color(0x23262b, 1.).CGColor()));
        let picture = CALayer::layer();
        picture.setFrame(local);
        // SAFETY: an immutable Core Animation constant.
        picture.setContentsGravity(unsafe { kCAGravityResizeAspectFill });
        // People expect to see themselves like in a mirror. The recording
        // stays as it is, so text in it can be read.
        picture.setAffineTransform(CGAffineTransform {
            a: -1.,
            b: 0.,
            c: 0.,
            d: 1.,
            tx: 0.,
            ty: 0.,
        });
        ground.addSublayer(&picture);
        // AppKit decides whether the layer of a view clips, so cut the circle
        // one level below.
        let host = CALayer::layer();
        host.addSublayer(&ground);
        view.setLayer(Some(&host));
        view.setWantsLayer(true);
        view.setToolTip(Some(&NSString::from_str("Drag to move")));
        panel.setContentView(Some(&view));
        let screen = Screen(picture.clone());
        let seen = move |picture: &Snapshot| screen.show(picture);
        let camera = Camera::open(seen)?;
        panel.orderFrontRegardless();
        Ok(Self {
            camera,
            panel,
            view,
            parts: [ground, picture],
        })
    }

    /// Stay in the corner of a changing area until someone moves it.
    pub fn follow(&self, area: CGRect) {
        if self.view.ivars().get() {
            return;
        }
        let frame = corner(area);
        if frame != self.panel.frame() {
            self.panel.setFrame_display(frame, true);
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            for part in &self.parts {
                part.setFrame(CGRect::new(CGPoint::default(), frame.size));
            }
            self.parts[0].setCornerRadius(frame.size.width / 2.);
            CATransaction::commit();
            self.panel.invalidateShadow();
        }
    }

    /// Take it off the screen without switching the camera off.
    pub fn hide(&self, hidden: bool) {
        if hidden {
            self.panel.orderOut(None);
        } else {
            self.panel.orderFrontRegardless();
        }
    }

    /// Selecting is over. Keep it above other apps but below menus.
    pub fn settle(&self) {
        self.panel.setLevel(NSFloatingWindowLevel);
    }

    /// The same place in the recorded area.
    pub fn face(&self, area: CGRect) -> Face {
        let frame = self.panel.frame();
        let mid = |start: f64, size: f64| start + size / 2.;
        let x = (mid(frame.origin.x, frame.size.width) - area.origin.x) / area.size.width;
        let y = (mid(frame.origin.y, frame.size.height) - area.origin.y) / area.size.height;
        let usual = Face::default();
        if !(0. ..=1.).contains(&x) || !(0. ..=1.).contains(&y) {
            // It was next to the area, not in it.
            return usual;
        }
        let short = area.size.width.min(area.size.height);
        let size = (frame.size.height / short * 100.).round() as u8;
        Face {
            at: (x as f32, 1. - y as f32),
            size: size.clamp(*Face::SIZE.start(), *Face::SIZE.end()),
            ..usual
        }
    }
}

impl Drop for Bubble {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

/// The bottom left corner, where a face covers the least in most apps.
fn corner(area: CGRect) -> CGRect {
    let short = area.size.width.min(area.size.height);
    let size = (short * 0.26).clamp(80., 260.).min(short);
    let gap = (short * 0.04).min(24.);
    CGRect::new(
        CGPoint::new(area.origin.x + gap, area.origin.y + gap),
        CGSize::new(size, size),
    )
}
