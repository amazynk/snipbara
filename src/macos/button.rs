//! Flat dark buttons for the panel that floats beside System Settings, with
//! the same icons as the main window.
use crate::{capture::Frame, icons::Icon};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_quartz_core::CALayer;
use std::cell::Cell;

define_class!(
    // SAFETY: AppKit draws and sends actions to buttons on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraFlatButton"]
    #[ivars=Cell<bool>]
    pub struct Flat;
    unsafe impl NSObjectProtocol for Flat {}
    impl Flat {
        // The first click must work while another app is active.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_e:&NSEvent) {self.ivars().set(true);self.paint();}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_e:&NSEvent) {self.ivars().set(false);self.paint();}
    }
);

pub fn color(rgb: u32, alpha: f64) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(rgb >> shift & 0xff) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

/// The dark surface of a floating control.
pub fn surface(radius: f64) -> Retained<CALayer> {
    let layer = CALayer::layer();
    layer.setBackgroundColor(Some(&color(0x1e1f22, 0.97).CGColor()));
    layer.setCornerRadius(radius);
    layer.setBorderWidth(0.5);
    layer.setBorderColor(Some(&color(0xffffff, 0.2).CGColor()));
    layer
}

/// An icon that takes the color of its control.
pub fn image(icon: Icon, points: f64, about: &str) -> Option<Retained<NSImage>> {
    // Sharp on a Retina display and scaled down on others.
    let side = (points * 2.) as u32;
    let coverage = icon.coverage(side, if points < 14. { 2.6 } else { 3. });
    let pixels = coverage.iter().flat_map(|a| [0, 0, 0, *a]).collect();
    let frame = Frame::from_bgra(side, side, pixels).ok()?.with_alpha();
    let image = super::vision::image(frame).ok()?;
    let image =
        NSImage::initWithCGImage_size(NSImage::alloc(), &image, CGSize::new(points, points));
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str(about)));
    Some(image)
}

impl Flat {
    pub fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        size: f64,
        icon: Option<(Icon, f64)>,
        title: &str,
        about: &str,
    ) -> Retained<Self> {
        // SAFETY: NSButton's designated initializer, on the main thread.
        let this: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(Cell::new(false))), initWithFrame: frame]
        };
        this.setBordered(false);
        // AppKit leaves no room between an icon and its title.
        let gap = if icon.is_some() && !title.is_empty() {
            "\u{2005}"
        } else {
            ""
        };
        this.setTitle(&NSString::from_str(&format!("{gap}{title}")));
        this.setFont(Some(&NSFont::systemFontOfSize_weight(
            13. * size,
            // SAFETY: an immutable AppKit constant.
            unsafe { NSFontWeightMedium },
        )));
        if let Some((icon, points)) = icon {
            this.setImage(image(icon, points * size, about).as_deref());
            this.setImagePosition(if title.is_empty() {
                NSCellImagePosition::ImageOnly
            } else {
                NSCellImagePosition::ImageLeading
            });
            this.setImageHugsTitle(true);
        }
        this.setToolTip(Some(&NSString::from_str(about)));
        // Without the thin space in the title.
        let name = if title.is_empty() { about } else { title };
        this.setAccessibilityTitle(Some(&NSString::from_str(name)));
        this.setRefusesFirstResponder(true);
        // SAFETY: an immutable AppKit constant.
        this.setAppearance(
            NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref(),
        );
        let back = CALayer::layer();
        back.setCornerRadius(8.);
        this.setLayer(Some(&back));
        this.setWantsLayer(true);
        // SAFETY: the button owns the area. InVisibleRect tracks its size.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                this.bounds(),
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&tracking);
        this.paint();
        this
    }

    /// Show whether it is on and under the pointer.
    pub fn paint(&self) {
        let on = self.state() == NSControlStateValueOn;
        let over = self.ivars().get() && self.isEnabled();
        let back = match (on, over) {
            (true, _) => color(0x40d6c3, if over { 0.3 } else { 0.2 }),
            (_, true) => color(0xffffff, 0.15),
            _ => color(0xffffff, 0.),
        };
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&back.CGColor()));
        }
        let ink = if on { 0x40d6c3 } else { 0xffffff };
        self.setContentTintColor(Some(&color(ink, if on { 1. } else { 0.94 })));
    }
}
