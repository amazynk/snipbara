//! Scroll another app's page during a scrolling screenshot. macOS asks for
//! the Accessibility permission before it lets an app do that.
use crate::{
    capture::{ScrollHandle, ScrollProgress},
    jobs::{self, Wake},
};
use anyhow::Result;
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
    CGPreflightPostEventAccess, CGRequestPostEventAccess, CGScrollEventUnit,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub fn allowed() -> bool {
    CGPreflightPostEventAccess()
}

/// Whether someone may have scrolled a moment ago. A page also changes while a
/// video plays.
pub fn used() -> bool {
    /// How long a page glides on in seconds after a flick. macOS counts from
    /// its beginning, so right after the fastest ones nobody was told that the
    /// page was lost.
    const GLIDE: f64 = 2.;
    let kinds = [
        CGEventType::ScrollWheel,
        CGEventType::KeyDown,
        CGEventType::LeftMouseDragged,
    ];
    kinds.into_iter().any(|kind| {
        let state = CGEventSourceStateID::CombinedSessionState;
        CGEventSource::seconds_since_last_event_type(state, kind) < GLIDE
    })
}

/// Put Snipbara on the list in System Settings.
pub fn ask() {
    CGRequestPostEventAccess();
}

/// Scrolls until this is dropped or the page ends.
pub struct Wheel {
    stop: Arc<AtomicBool>,
}

impl Drop for Wheel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Wheel {
    /// `area` is the captured part of the screen, measured from the top.
    pub fn start(area: CGRect, page: ScrollHandle, wake: Wake) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, over) = (stop.clone(), stop.clone());
        let turn = move || {
            if roll(area, &page, &stopped).is_some() {
                page.finish();
            }
            Ok(())
        };
        jobs::run("wheel", turn, move |_| {
            over.store(true, Ordering::Release);
            wake();
        })?;
        Ok(Self { stop })
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// Moves the page like two fingers on a trackpad. Tools that smooth or
/// reverse a mouse wheel leave those events alone. The fingers stay down
/// between steps, because macOS lets a page coast when they leave in motion.
struct Fingers {
    /// The page under this point scrolls. The pointer stays where it is.
    at: CGPoint,
    down: bool,
}

impl Fingers {
    fn new(area: CGRect) -> Self {
        Self {
            at: CGPoint::new(
                area.origin.x + area.size.width / 2.,
                area.origin.y + area.size.height / 2.,
            ),
            down: false,
        }
    }

    fn send(&self, points: i32, sideways: bool, phase: i64) {
        let (down, right) = if sideways { (0, points) } else { (points, 0) };
        // Positive values move toward the start.
        let unit = CGScrollEventUnit::Pixel;
        let event = CGEvent::new_scroll_wheel_event2(None, unit, 2, -down, -right, 0);
        let event = event.as_deref();
        CGEvent::set_location(event, self.at);
        CGEvent::set_integer_value_field(event, CGEventField::ScrollWheelEventScrollPhase, phase);
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
    }

    fn drag(&mut self, points: i32, sideways: bool) {
        const PARTS: i32 = 6;
        let mut sent = 0;
        for i in 1..=PARTS {
            let part = points * i / PARTS - sent;
            sent += part;
            // kCGScrollPhaseBegan, then Changed.
            self.send(part, sideways, if self.down { 2 } else { 1 });
            self.down = true;
            thread::sleep(Duration::from_millis(6));
        }
    }

    fn lift(&mut self) {
        if self.down {
            self.down = false;
            // kCGScrollPhaseEnded.
            self.send(0, false, 4);
        }
    }
}

impl Drop for Fingers {
    fn drop(&mut self) {
        self.lift();
    }
}

/// Milliseconds without a new line after which a page has come to rest, has
/// not reacted at all, or has bounced back after it was let go.
const REST: u64 = 60;
const STILL: u64 = 300;
const BOUNCE: u64 = 700;

/// Returns at the end of the page, or nothing if someone has to help.
fn roll(area: CGRect, page: &ScrollHandle, stop: &AtomicBool) -> Option<()> {
    /// How often a page may stand still before that counts as its end. Some
    /// load the next part only when it is needed.
    const PATIENCE: u32 = 5;
    let mut now = settle(page, None, REST, stop)?;
    let (first, mut sideways) = (now, now.sideways);
    // Pixels per point.
    let scale = f64::from(now.width) / area.size.width;
    let mut fingers = Fingers::new(area);
    let mut share = 0.4;
    let (mut idle, mut lost) = (0, 0);
    loop {
        let room = if sideways {
            area.size.width
        } else {
            area.size.height
        };
        let step = (room * share).max(24.) as i32;
        let before = now;
        // Without an overlap go back until the picture connects again, and
        // take smaller steps from there.
        fingers.drag(if now.seeking { -step } else { step }, sideways);
        now = settle(page, Some(before), REST, stop)?;
        if now.seeking {
            lost += 1;
            if lost == 1 {
                share = f64::max(share / 2., 0.1);
            } else if lost > 12 {
                return None;
            }
            continue;
        }
        lost = 0;
        // The page may bounce at its end, which adds a little every time.
        let grown = (now.width - before.width).max(now.height - before.height);
        if before.seeking || f64::from(grown) > f64::from(step) * scale * 0.2 {
            idle = 0;
            continue;
        }
        idle += 1;
        let height = f64::from(now.height - first.height) / scale;
        if !sideways && height < room / 2. && idle == 2 {
            // It may only scroll sideways. Undo what the page bounced and
            // start a new gesture, because one keeps its direction.
            fingers.drag(-(height as i32) - 40, false);
            fingers.lift();
            now = settle(page, None, BOUNCE, stop)?;
            (sideways, idle) = (true, 0);
        } else if idle == PATIENCE {
            // Let it bounce back before the last picture.
            fingers.lift();
            return settle(page, None, BOUNCE, stop).map(|_| ());
        }
    }
}

/// Wait until the page has moved, come to rest and been matched. Nothing if
/// told to stop.
fn settle(
    page: &ScrollHandle,
    before: Option<ScrollProgress>,
    rest: u64,
    stop: &AtomicBool,
) -> Option<ScrollProgress> {
    let start = Instant::now();
    let mut last = (before, start);
    loop {
        thread::sleep(Duration::from_millis(8));
        if stop.load(Ordering::Acquire) || page.done() {
            return None;
        }
        let now = page.progress();
        if now != last.0 {
            last = (now, Instant::now());
        }
        let enough = if now == before { STILL } else { rest };
        if now.is_some() && last.1.elapsed() > Duration::from_millis(enough) {
            return now;
        }
    }
}
