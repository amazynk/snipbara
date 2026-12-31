//! Shows what is being captured: corners around the area, and the rest of the
//! display a little darker. Clicks pass through, and captures leave out every
//! Snipbara window.
use super::{
    bar::{ghost, quietly},
    button::color,
    look::rect,
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_quartz_core::CALayer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// Counting down, or scrolling a page.
    Waiting,
    Live,
    Paused,
}

pub struct Brackets {
    panels: Vec<Retained<NSPanel>>,
    shades: Vec<Retained<CALayer>>,
    corners: Vec<Retained<CALayer>>,
    pub area: CGRect,
    tone: std::cell::Cell<Option<Tone>>,
}

/// Length of a corner, its thickness and how far outside the area it is.
const ARM: f64 = 26.;
const THICK: f64 = 3.;
const OUT: f64 = 6.;

impl Brackets {
    pub fn show(area: CGRect) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let middle = CGPoint::new(
            area.origin.x + area.size.width / 2.,
            area.origin.y + area.size.height / 2.,
        );
        let screens = NSScreen::screens(mtm);
        let all = screens.iter().map(|s| s.frame()).find(|f| {
            (f.origin.x..f.origin.x + f.size.width).contains(&middle.x)
                && (f.origin.y..f.origin.y + f.size.height).contains(&middle.y)
        })?;
        let (right, top) = (
            all.origin.x + all.size.width,
            all.origin.y + all.size.height,
        );
        let (end, over) = (
            area.origin.x + area.size.width,
            area.origin.y + area.size.height,
        );
        // One window around everything would make the system blend all of
        // the display again for every new picture.
        let sides = [
            rect(
                all.origin.x,
                all.origin.y,
                all.size.width,
                area.origin.y - all.origin.y,
            ),
            rect(all.origin.x, over, all.size.width, top - over),
            rect(
                all.origin.x,
                area.origin.y,
                area.origin.x - all.origin.x,
                area.size.height,
            ),
            rect(end, area.origin.y, right - end, area.size.height),
        ];
        let mut out = Self {
            panels: vec![],
            shades: vec![],
            corners: vec![],
            area,
            tone: std::cell::Cell::new(None),
        };
        for side in sides {
            if side.size.width >= 1. && side.size.height >= 1. {
                // Windows start and end on whole points, an area on pixels.
                let (x, y) = (side.origin.x.floor(), side.origin.y.floor());
                let whole = rect(
                    x,
                    y,
                    (side.origin.x + side.size.width).ceil() - x,
                    (side.origin.y + side.size.height).ceil() - y,
                );
                let (panel, layer) = ghost(mtm, whole);
                let shade = CALayer::layer();
                shade.setFrame(rect(
                    side.origin.x - x,
                    side.origin.y - y,
                    side.size.width,
                    side.size.height,
                ));
                shade.setBackgroundColor(Some(&color(0, 1.).CGColor()));
                layer.addSublayer(&shade);
                out.shades.push(shade);
                out.panels.push(panel);
            }
        }
        // The corners stay on the screen when the area goes to its edge.
        let low = CGPoint::new(
            (area.origin.x - OUT).max(all.origin.x),
            (area.origin.y - OUT).max(all.origin.y),
        );
        let high = CGPoint::new((end + OUT).min(right), (over + OUT).min(top));
        for (x, y) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let at = CGPoint::new(
                low.x + x * (high.x - low.x - ARM),
                low.y + y * (high.y - low.y - ARM),
            );
            let (panel, layer) = ghost(mtm, CGRect::new(at, CGSize::new(ARM, ARM)));
            layer.setMasksToBounds(true);
            // Most of each frame lies outside its window.
            let far = 4. * ARM;
            let whole = rect(-x * (far - ARM), -y * (far - ARM), far, far);
            for (edge, width, shade) in [(0., THICK + 1., 0.35), (0.5, THICK, 1.)] {
                let line = CALayer::layer();
                line.setFrame(rect(
                    whole.origin.x + edge,
                    whole.origin.y + edge,
                    far - 2. * edge,
                    far - 2. * edge,
                ));
                line.setCornerRadius(9.);
                line.setBorderWidth(width);
                line.setBorderColor(Some(&color(0, shade).CGColor()));
                layer.addSublayer(&line);
                if edge > 0. {
                    out.corners.push(line);
                }
            }
            out.panels.push(panel);
        }
        out.set(Tone::Waiting);
        for panel in &out.panels {
            panel.setLevel(NSFloatingWindowLevel);
            panel.orderFrontRegardless();
        }
        Some(out)
    }

    pub fn set(&self, tone: Tone) {
        if self.tone.replace(Some(tone)) == Some(tone) {
            return;
        }
        let ink = match tone {
            Tone::Live => color(0xff383c, 1.),
            _ => color(0xffffff, 1.),
        };
        let dark = if tone == Tone::Waiting { 0.36 } else { 0.18 };
        quietly(|| {
            for corner in &self.corners {
                corner.setBorderColor(Some(&ink.CGColor()));
            }
            for shade in &self.shades {
                shade.setOpacity(dark);
            }
        });
    }
}

impl Drop for Brackets {
    fn drop(&mut self) {
        for panel in &self.panels {
            panel.orderOut(None);
        }
    }
}

/// The screen blinks where a picture was taken.
pub struct Flash(Retained<NSPanel>);

impl Flash {
    pub fn show(area: CGRect, radius: f64) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let (panel, layer) = ghost(mtm, area);
        layer.setBackgroundColor(Some(&color(0xffffff, 1.).CGColor()));
        layer.setCornerRadius(radius);
        panel.setLevel(NSStatusWindowLevel);
        panel.setAlphaValue(0.85);
        panel.orderFrontRegardless();
        let (fading, gone) = (panel.clone(), panel.clone());
        super::bar::ease(
            std::time::Duration::from_millis(340),
            move || fading.animator().setAlphaValue(0.),
            Some(Box::new(move || gone.orderOut(None))),
        );
        Some(Self(panel))
    }
}

impl Drop for Flash {
    fn drop(&mut self) {
        self.0.orderOut(None);
    }
}
