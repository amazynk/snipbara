//! Short news at the bottom of the screen, shaped like the bar. It waits
//! while someone points at it.
use super::{Row, arrive, leave, screen_at};
use crate::bar::{Inbox, Item, Name};
use crate::macos::{
    glide::Glide,
    look::{glass, rect},
};
use crate::spring::Feel;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const TALL: f64 = 40.;
/// Our own news fit in here. Longer ones take another line.
const WIDE: f64 = 660.;

pub struct Toast {
    panel: Retained<NSPanel>,
    glide: Retained<Glide>,
    _row: Row,
    until: Cell<Instant>,
    time: Duration,
    size: f64,
}

fn screen_of(mtm: MainThreadMarker, bar: Option<CGRect>) -> Option<Retained<NSScreen>> {
    let middle = bar.map(|b| CGPoint::new(b.origin.x + b.size.width / 2., b.origin.y));
    screen_at(mtm, middle.unwrap_or_else(NSEvent::mouseLocation))
}

/// Where news of that size belongs. Above the bar, if there is one.
fn place(
    mtm: MainThreadMarker,
    bar: Option<CGRect>,
    CGSize { width, height }: CGSize,
    size: f64,
) -> Option<CGRect> {
    let screen = screen_of(mtm, bar)?;
    let (all, clear) = (screen.frame(), screen.visibleFrame());
    let y = match bar {
        // Over the capybara and the hint too.
        Some(bar) => bar.origin.y + bar.size.height + 62. * size,
        None => (all.origin.y + 34.).max(clear.origin.y + 14.),
    };
    let x = all.origin.x + (all.size.width - width) / 2.;
    Some(rect(x.round(), y.round(), width, height))
}

impl Toast {
    pub fn show(
        items: &[Item],
        time: Duration,
        size: f64,
        bar: Option<CGRect>,
        inbox: &Rc<Inbox>,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let screen = screen_of(mtm, bar)?;
        let mut row = Row::new(mtm, Name::News, size, TALL);
        let most = (screen.frame().size.width - 40.).min(WIDE * size);
        row.fill(mtm, items, size, None, most, inbox);
        let CGSize { width, height } = row.size;
        let place = place(mtm, bar, row.size, size)?;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(place.origin.x, place.origin.y - 22., width, height),
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&NSString::from_str("News"));
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setOpaque(false);
        panel.setHasShadow(true);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        // Above a bigger look at a capture as well.
        panel.setLevel(NSMainMenuWindowLevel + 6);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        let (outer, floor) = glass(mtm, row.size, TALL * size / 2.);
        floor.addSubview(&row.view);
        panel.setContentView(Some(&outer));
        panel.setAlphaValue(0.);
        panel.orderFrontRegardless();
        Some(Self {
            glide: arrive(mtm, &panel, place),
            panel,
            _row: row,
            until: Cell::new(Instant::now() + time),
            time,
            size,
        })
    }

    /// Stay clear of the bar while it grows, moves or comes back.
    pub fn follow(&self, bar: Option<CGRect>) {
        let Some(view) = self.panel.contentView().filter(|_| bar.is_some()) else {
            return;
        };
        let end = self.glide.end();
        if let Some(place) = place(view.mtm(), bar, end.size, self.size)
            && place.origin != end.origin
        {
            self.glide.to(&view, place, 1., Feel::SETTLE, None);
        }
    }

    /// How much longer it stays. Nothing if its time is over.
    pub fn left(&self) -> Option<Duration> {
        let (at, frame) = (NSEvent::mouseLocation(), self.panel.frame());
        let over = (frame.origin.x..frame.origin.x + frame.size.width).contains(&at.x)
            && (frame.origin.y..frame.origin.y + frame.size.height).contains(&at.y);
        if over {
            self.until.set(Instant::now() + self.time);
        }
        let left = self.until.get().saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| left.min(Duration::from_millis(500)))
    }
}

impl Drop for Toast {
    fn drop(&mut self) {
        leave(&self.panel, &self.glide);
    }
}
