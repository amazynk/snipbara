//! Draw on the screen during a recording. Captures leave this out like every
//! Snipbara window. The strokes become ordinary marks of the edit instead, so
//! they can still be changed or removed afterwards.
use super::{
    bar::quietly,
    button::color,
    look::{calm, rect},
};
use crate::{
    ink::{FADES, STAYS, Stroke},
    media::Wake,
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType, CGMutablePath};
use objc2_foundation::{NSNumber, NSObjectNSDelayedPerforming as _, NSObjectProtocol, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CALayer, CAMediaTiming, CAShapeLayer,
    kCAFillModeBackwards, kCALineCapRound, kCALineJoinRound,
};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// Seconds without scrolling until the pen is back. A wheel turns in steps, and
/// fingers leave the trackpad between two swipes.
const REST: f64 = 1.;

struct Sheet {
    wake: Wake,
    /// Someone wants to see every step of a line.
    steps: bool,
    changed: Cell<bool>,
    /// Since then the page below gets what is meant for it.
    through: Cell<Option<Scrolled>>,
    size: CGSize,
    width: f64,
    ink: u32,
    points: RefCell<Vec<CGPoint>>,
    from: Cell<Option<Instant>>,
    line: RefCell<Option<Retained<CAShapeLayer>>>,
    /// They fade by themselves. Until then they are only in the way.
    old: RefCell<Vec<(Instant, Retained<CAShapeLayer>)>>,
    done: RefCell<Vec<Stroke>>,
}

define_class!(
    // SAFETY: AppKit sends input to this view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="SnipbaraInkView"]
    #[ivars=Sheet]
    struct Paper;
    unsafe impl NSObjectProtocol for Paper {}
    impl Paper {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_e:Option<&NSEvent>)->bool {true}
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent) {self.begin(e.locationInWindow());}
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,e:&NSEvent) {self.extend(e.locationInWindow());}
        #[unsafe(method(mouseUp:))]
        fn up(&self,_e:&NSEvent) {self.end();}
        #[unsafe(method(scrollWheel:))]
        fn scrolled(&self,_e:&NSEvent) {self.let_through();}
        #[unsafe(method(listenAgain))]
        fn again(&self) {self.listen_again();}
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::crosshairCursor());
        }
    }
);

impl Paper {
    fn begin(&self, p: CGPoint) {
        let sheet = self.ivars();
        let Some(root) = self.layer() else {
            return;
        };
        let line = CAShapeLayer::layer();
        line.setFrame(self.bounds());
        line.setFillColor(None);
        line.setStrokeColor(Some(&color(sheet.ink >> 8, 1.).CGColor()));
        line.setLineWidth(sheet.width);
        // SAFETY: immutable Core Animation constants.
        unsafe {
            line.setLineCap(kCALineCapRound);
            line.setLineJoin(kCALineJoinRound);
        }
        quietly(|| root.addSublayer(&line));
        sheet.line.replace(Some(line));
        sheet.from.set(Some(Instant::now()));
        sheet.points.borrow_mut().clear();
        self.extend(p);
        sheet.changed.set(true);
        (sheet.wake)();
    }

    fn extend(&self, p: CGPoint) {
        let sheet = self.ivars();
        let line = sheet.line.borrow();
        let Some(line) = &*line else {
            return;
        };
        let p = CGPoint::new(
            p.x.clamp(0., sheet.size.width),
            p.y.clamp(0., sheet.size.height),
        );
        let mut points = sheet.points.borrow_mut();
        if points
            .last()
            .is_some_and(|l| (l.x - p.x).hypot(l.y - p.y) < 1.)
        {
            return;
        }
        points.push(p);
        let path = CGMutablePath::new();
        // SAFETY: no transform is passed, and the path starts with a point.
        unsafe {
            let first = points[0];
            CGMutablePath::move_to_point(Some(&path), std::ptr::null(), first.x, first.y);
            // Through the middle between two points, so corners are round.
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let (x, y) = ((a.x + b.x) / 2., (a.y + b.y) / 2.);
                CGMutablePath::add_quad_curve_to_point(
                    Some(&path),
                    std::ptr::null(),
                    a.x,
                    a.y,
                    x,
                    y,
                );
            }
            let last = points[points.len() - 1];
            CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), last.x, last.y);
        }
        quietly(|| line.setPath(Some(&path)));
        if sheet.steps {
            sheet.changed.set(true);
            (sheet.wake)();
        }
    }

    fn end(&self) {
        let sheet = self.ivars();
        let (Some(line), Some(from)) = (sheet.line.take(), sheet.from.take()) else {
            return;
        };
        let now = Instant::now();
        let points = sheet.points.take();
        sheet.changed.set(true);
        // A click is no drawing.
        if points.len() < 2 {
            line.removeFromSuperlayer();
            (sheet.wake)();
            return;
        }
        fade(&line);
        let mut old = sheet.old.borrow_mut();
        old.retain(|(at, line)| {
            let gone = at.elapsed() > STAYS + Duration::from_secs(1);
            if gone {
                line.removeFromSuperlayer();
            }
            !gone
        });
        old.push((now, line));
        sheet.done.borrow_mut().push(Stroke {
            points: sheet.parts(&points),
            from,
            until: now,
        });
        (sheet.wake)();
    }

    /// A pen has no use for scrolling, so the page below gets it. Nothing can
    /// hand it over: macOS only lets an app send such events that may control
    /// others. But it asks for every one who is under the pointer, and for a
    /// moment that isn’t this sheet.
    fn let_through(&self) {
        let sheet = self.ivars();
        let (Some(panel), None) = (self.window(), sheet.from.get()) else {
            return;
        };
        panel.setIgnoresMouseEvents(true);
        sheet.through.set(Some(Scrolled {
            at: NSEvent::mouseLocation(),
        }));
        self.look_again();
    }

    fn look_again(&self) {
        // SAFETY: the method takes no argument, and AppKit keeps the view until
        // then.
        unsafe {
            self.performSelector_withObject_afterDelay(sel!(listenAgain), None, 0.05);
        }
    }

    /// The pen is back as soon as the pointer moves somewhere else, or nobody
    /// has scrolled for a while.
    fn listen_again(&self) {
        let sheet = self.ivars();
        let (Some(panel), Some(scrolled)) = (self.window(), sheet.through.get()) else {
            return;
        };
        let at = NSEvent::mouseLocation();
        let moved = (at.x - scrolled.at.x).hypot(at.y - scrolled.at.y) > 6.;
        if moved || since_scroll() > REST {
            sheet.through.set(None);
            panel.setIgnoresMouseEvents(false);
        } else {
            self.look_again();
        }
    }
}

#[derive(Clone, Copy)]
struct Scrolled {
    at: CGPoint,
}

impl Sheet {
    /// From the top left, as parts of the whole.
    fn parts(&self, points: &[CGPoint]) -> Vec<(f64, f64)> {
        let CGSize { width, height } = self.size;
        let points = points.iter();
        points.map(|p| (p.x / width, 1. - p.y / height)).collect()
    }
}

fn since_scroll() -> f64 {
    let state = CGEventSourceStateID::CombinedSessionState;
    CGEventSource::seconds_since_last_event_type(state, CGEventType::ScrollWheel)
}

fn fade(line: &CALayer) {
    let path = NSString::from_str("opacity");
    let gone = CABasicAnimation::animationWithKeyPath(Some(&path));
    // SAFETY: an opacity is a number, and the fill mode a constant.
    unsafe {
        gone.setFromValue(Some(&NSNumber::new_f64(1.)));
        gone.setToValue(Some(&NSNumber::new_f64(0.)));
        // It stays as it is until the animation begins.
        gone.setFillMode(kCAFillModeBackwards);
    }
    gone.setBeginTime(CACurrentMediaTime() + STAYS.as_secs_f64());
    gone.setDuration(if calm() { 0.01 } else { FADES });
    quietly(|| {
        line.setOpacity(0.);
        line.addAnimation_forKey(&gone, Some(&path));
    });
}

pub struct Ink {
    panel: Retained<NSPanel>,
    paper: Retained<Paper>,
    pub area: CGRect,
}

impl Ink {
    /// `width` is in points on the screen, `ink` a color with its opacity. With
    /// `steps` it also wakes the app while a line grows.
    pub fn show(area: CGRect, width: f64, ink: u32, wake: Wake, steps: bool) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let (panel, _) = super::bar::ghost(mtm, area);
        let sheet = Sheet {
            wake,
            steps,
            changed: Cell::new(false),
            through: Cell::new(None),
            size: area.size,
            width,
            ink,
            points: RefCell::default(),
            from: Cell::new(None),
            line: RefCell::new(None),
            old: RefCell::default(),
            done: RefCell::default(),
        };
        let all = rect(0., 0., area.size.width, area.size.height);
        // SAFETY: NSView's designated initializer, on the main thread.
        let paper: Retained<Paper> =
            unsafe { msg_send![super(Paper::alloc(mtm).set_ivars(sheet)), initWithFrame: all] };
        let layer = CALayer::layer();
        // The system passes clicks through whatever is fully transparent.
        layer.setBackgroundColor(Some(&color(0, 0.004).CGColor()));
        paper.setLayer(Some(&layer));
        paper.setWantsLayer(true);
        panel.setTitle(&NSString::from_str("Drawing"));
        panel.setContentView(Some(&paper));
        panel.setLevel(NSFloatingWindowLevel + 1);
        panel.setIgnoresMouseEvents(false);
        panel.orderFrontRegardless();
        Some(Self { panel, paper, area })
    }

    /// Clicks go to the apps below again. What was drawn fades by itself.
    pub fn listen(&self, on: bool) {
        if !on {
            self.paper.end();
        }
        self.paper.ivars().through.set(None);
        self.panel.setIgnoresMouseEvents(!on);
    }

    /// Whether there is something new since the last time.
    pub fn changed(&self) -> bool {
        self.paper.ivars().changed.take()
    }

    /// The line that is being drawn, and since when.
    pub fn drawing(&self) -> Option<(Instant, Vec<(f64, f64)>)> {
        let sheet = self.paper.ivars();
        let points = sheet.points.borrow();
        let from = sheet.from.get().filter(|_| points.len() > 1)?;
        Some((from, sheet.parts(&points)))
    }

    pub fn take(&self) -> Vec<Stroke> {
        self.paper.ivars().done.take()
    }
}

impl Drop for Ink {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::testing::on_main;
    use std::sync::Arc;

    /// Someone drew on a page and wanted to scroll it, and nothing happened.
    #[test]
    fn a_page_scrolls_below_the_pen_and_a_line_is_known_while_it_grows() {
        on_main(|_| {
            let area = rect(0., 0., 200., 100.);
            let ink = Ink::show(area, 4., 0xFF3B_30FF, Arc::new(|| {}), true).unwrap();
            ink.listen(true);
            ink.paper.let_through();
            assert!(ink.panel.ignoresMouseEvents());
            // The pointer is somewhere else by now.
            let sheet = ink.paper.ivars();
            sheet.through.set(Some(Scrolled {
                at: CGPoint::new(-9000., -9000.),
            }));
            ink.paper.listen_again();
            assert!(!ink.panel.ignoresMouseEvents());

            assert!(!ink.changed());
            ink.paper.begin(CGPoint::new(20., 80.));
            ink.paper.extend(CGPoint::new(100., 50.));
            // A line in the middle of being drawn is not a wish to scroll.
            ink.paper.let_through();
            assert!(!ink.panel.ignoresMouseEvents());
            assert!(ink.changed() && !ink.changed());
            let (_, points) = ink.drawing().unwrap();
            let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9;
            assert!(near(points[0], (0.1, 0.2)) && near(points[1], (0.5, 0.5)));
            ink.paper.end();
            assert!(ink.changed() && ink.drawing().is_none());
            assert_eq!(ink.take().len(), 1);
        });
    }
}
