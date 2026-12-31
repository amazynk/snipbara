//! Counts down in the middle of the area before a capture. There is time to
//! open a menu or to point at something, and nothing of it ends up in the
//! picture.
use super::{
    bar::{ghost, quietly},
    button::color,
    look::{calm, rect},
    text::{Label, Weight, font},
};
use anyhow::{Context, Result};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::*;
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect};
use objc2_core_graphics::CGPath;
use objc2_foundation::{NSNumber, NSString};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming, CAShapeLayer, kCALineCapRound};
use std::cell::Cell;

const SIDE: f64 = 124.;

pub struct Countdown {
    panel: Retained<NSPanel>,
    number: Label,
    shown: Cell<u64>,
    size: f64,
}

impl Countdown {
    pub fn show(area: CGRect, seconds: u64, size: f64) -> Result<Self> {
        let mtm = MainThreadMarker::new().context("Waiting needs the main thread")?;
        let side = SIDE * size;
        let middle = CGPoint::new(
            area.origin.x + area.size.width / 2.,
            area.origin.y + area.size.height / 2.,
        );
        let at = rect(middle.x - side / 2., middle.y - side / 2., side, side);
        let (panel, root) = ghost(mtm, at);
        root.setBackgroundColor(Some(&color(0x1e1e1e, 0.82).CGColor()));
        root.setCornerRadius(side / 2.);
        let ring = |alpha: f64| {
            let ring = CAShapeLayer::layer();
            let inner = 7. * size;
            let circle = rect(inner, inner, side - 2. * inner, side - 2. * inner);
            // SAFETY: no transform is passed.
            let path = unsafe { CGPath::with_ellipse_in_rect(circle, std::ptr::null()) };
            ring.setFrame(rect(0., 0., side, side));
            ring.setPath(Some(&path));
            ring.setFillColor(None);
            ring.setStrokeColor(Some(&color(0xffffff, alpha).CGColor()));
            ring.setLineWidth(5. * size);
            // SAFETY: an immutable Core Animation constant.
            ring.setLineCap(unsafe { kCALineCapRound });
            // It starts at the top.
            ring.setAffineTransform(CGAffineTransform {
                a: 0.,
                b: 1.,
                c: 1.,
                d: 0.,
                tx: 0.,
                ty: 0.,
            });
            root.addSublayer(&ring);
            ring
        };
        ring(0.22);
        let left = ring(1.);
        let path = NSString::from_str("strokeEnd");
        let run = CABasicAnimation::animationWithKeyPath(Some(&path));
        // SAFETY: the end of a stroke is a number.
        unsafe {
            run.setFromValue(Some(&NSNumber::new_f64(1.)));
            run.setToValue(Some(&NSNumber::new_f64(0.)));
        }
        run.setDuration(seconds as f64);
        left.setStrokeEnd(0.);
        left.addAnimation_forKey(&run, Some(&path));
        let words = font(54. * size, Weight::Bold);
        let number = Label::new(mtm, &words, &NSColor::whiteColor());
        number.view().setWantsLayer(true);
        if let Some(view) = panel.contentView() {
            view.addSubview(number.view());
        }
        panel.setLevel(NSMainMenuWindowLevel + 3);
        panel.orderFrontRegardless();
        Ok(Self {
            panel,
            number,
            shown: Cell::new(0),
            size,
        })
    }

    pub fn say(&self, seconds: u64) {
        if self.shown.replace(seconds) == seconds {
            return;
        }
        let side = SIDE * self.size;
        let size = self.number.say(&seconds.to_string());
        self.number
            .put((side - size.width) / 2., (side - size.height) / 2.);
        let Some(layer) = self.number.view().layer().filter(|_| !calm()) else {
            return;
        };
        let path = NSString::from_str("opacity");
        let show = CABasicAnimation::animationWithKeyPath(Some(&path));
        // SAFETY: an opacity is a number.
        unsafe { show.setFromValue(Some(&NSNumber::new_f64(0.))) };
        show.setDuration(0.2);
        quietly(|| layer.addAnimation_forKey(&show, Some(&path)));
        let _: &CALayer = &layer;
    }
}

impl Drop for Countdown {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}
