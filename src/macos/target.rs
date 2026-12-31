//! Where on the screen the captured pixels are.
use crate::capture::{Area, Source};
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGRect};
use objc2_core_graphics::*;

#[derive(Clone, Copy)]
pub struct Target {
    source: Source,
    pub full: Area,
    pub crop: Area,
}
impl Target {
    pub fn new(source: Source) -> Option<Self> {
        (!matches!(source, Source::Sample)).then_some(Self {
            source,
            full: Area::full(0, 0),
            crop: Area::full(0, 0),
        })
    }

    pub fn display(self) -> Option<u32> {
        match self.source {
            Source::Display(d) => Some(d.id),
            _ => None,
        }
    }

    /// The captured area in AppKit's coordinates.
    pub fn bounds(self) -> Option<CGRect> {
        let mut frame = self.on_screen()?;
        // Quartz uses the top of the main display. AppKit uses its bottom.
        frame.origin.y =
            CGDisplayBounds(CGMainDisplayID()).size.height - frame.origin.y - frame.size.height;
        Some(frame)
    }

    /// The captured area, measured from the top of the main display.
    pub fn on_screen(self) -> Option<CGRect> {
        let mut frame = match self.source {
            Source::Sample => return None,
            Source::Display(d) => CGDisplayBounds(d.id),
            Source::Window(w) => {
                // Re-read the live origin on every press. A moved window may
                // now be on a different screen from the recording controls.
                let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
                if front.processIdentifier() as u32 != w.process_id() {
                    return None;
                }
                let list = CGWindowListCopyWindowInfo(
                    CGWindowListOption::OptionIncludingWindow,
                    w.window_id(),
                )?;
                // SAFETY: WindowServer returns immutable dictionaries. Check
                // the owner and visibility before mapping any input.
                unsafe {
                    let info = list
                        .cast_unchecked::<CFDictionary<CFString, CFType>>()
                        .get(0)?;
                    info.get_unchecked(kCGWindowIsOnscreen.as_ref())?;
                    let pid = info
                        .get_unchecked(kCGWindowOwnerPID.as_ref())?
                        .downcast_ref::<CFNumber>()?
                        .as_f64()?;
                    if pid != f64::from(w.process_id()) {
                        return None;
                    }
                    let bounds = info
                        .get_unchecked(kCGWindowBounds.as_ref())?
                        .downcast_ref::<CFDictionary>()?;
                    let mut r = CGRect::default();
                    if !CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut r) {
                        return None;
                    }
                    r
                }
            }
        };
        self.crop.checked(self.full.w, self.full.h).ok()?;
        let dx = frame.size.width / f64::from(self.full.w);
        let dy = frame.size.height / f64::from(self.full.h);
        if dx <= 0. || dy <= 0. || (dx - dy).abs() > 0.02 {
            return None;
        }
        frame.origin.x += f64::from(self.crop.x) * dx;
        frame.origin.y += f64::from(self.crop.y) * dy;
        frame.size.width = f64::from(self.crop.w) * dx;
        frame.size.height = f64::from(self.crop.h) * dy;
        Some(frame)
    }
}
