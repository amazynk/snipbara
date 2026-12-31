//! A window that stays out of a recording. While someone points at it there is
//! a button on it, and once it is out it is covered. Nobody knows yet what is
//! behind it.
use super::{super::bar::Part, *};
use crate::{
    bar::{Unhidden, hider},
    icons::Icon,
    shape::{Span, seen, tag},
};

const PLATE: u32 = 0x1c1c1e;

pub(super) struct Hides {
    button: Retained<Part>,
    plates: RefCell<Vec<Plate>>,
}

/// Over one window, as far as no other one covers it.
struct Plate {
    /// As round as the window.
    root: Retained<CALayer>,
    shape: Retained<CAShapeLayer>,
    words: Retained<Pill>,
}

impl Hides {
    pub fn new(mtm: MainThreadMarker, k: f64, inbox: &Rc<Inbox>) -> Self {
        let button = Part::new(mtm, hider(false), k, inbox.clone());
        button.setHidden(true);
        Self {
            button,
            plates: RefCell::default(),
        }
    }

    pub fn button(&self) -> &NSView {
        &self.button
    }

    /// The pointer is on the button, so it does nothing else there.
    pub fn holds(&self, p: CGPoint) -> bool {
        !self.button.isHidden() && inside(self.button.frame(), p)
    }

    /// `above` is the layer that the plates lie on.
    pub fn show(&self, surface: &Surface, above: &CALayer) {
        let mtm = MainThreadMarker::from(surface);
        let k = surface.shared().enlarged;
        let covered = surface.covered();
        let mut plates = self.plates.borrow_mut();
        while plates.len() > covered.len() {
            if let Some(old) = plates.pop() {
                old.root.removeFromSuperlayer();
                old.words.removeFromSuperview();
            }
        }
        while plates.len() < covered.len() {
            let plate = Plate::new(mtm, k);
            if let Some(layer) = surface.layer() {
                layer.insertSublayer_above(&plate.root, Some(above));
            }
            surface.addSubview(&plate.words);
            plates.push(plate);
        }
        let tall = surface.whole().size.height;
        for (plate, (window, pieces)) in plates.iter().zip(&covered) {
            plate.lay(*window, pieces, tall);
        }
        // Always as wide as with the longer words, so it stays in its corner.
        let mut size = CGSize::default();
        for hidden in [true, false] {
            self.button.adopt(&hider(hidden));
            let own = self.button.space();
            size = CGSize::new(own.width.max(size.width), own.height);
        }
        let at = surface.tagged(size);
        self.button.setHidden(at.is_none());
        if let Some((at, hidden)) = at {
            self.button.adopt(&hider(hidden));
            self.button.setFrame(CGRect::new(at, size));
        }
    }
}

impl Plate {
    fn new(mtm: MainThreadMarker, k: f64) -> Self {
        let root = CALayer::layer();
        root.setCornerRadius(corner());
        root.setMasksToBounds(true);
        let shape = CAShapeLayer::layer();
        shape.setFillColor(Some(&color(PLATE, 0.94).CGColor()));
        root.addSublayer(&shape);
        let words = Pill::new(mtm, 24., k);
        Self { root, shape, words }
    }

    /// Both count from the top, like windows do.
    fn lay(&self, [x, y, w, h]: Span, pieces: &[Span], tall: f64) {
        self.root.setFrame(rect(x, tall - y - h, w, h));
        self.shape.setFrame(rect(0., 0., w, h));
        let path = CGMutablePath::new();
        for [px, py, pw, ph] in pieces {
            let piece = rect(px - x, y + h - py - ph, *pw, *ph);
            // SAFETY: no transform is passed.
            unsafe { CGMutablePath::add_rect(Some(&path), std::ptr::null(), piece) };
        }
        self.shape.setPath(Some(&path));
        let size = |piece: &Span| piece[2] * piece[3];
        let largest = pieces.iter().max_by(|a, b| size(a).total_cmp(&size(b)));
        let [px, py, pw, ph] = largest.copied().unwrap_or_default();
        let line = Line::default()
            .gap(9.)
            .icon(Icon::Hidden, 14., Shade::White);
        let line = line.gap(6.);
        let line = line.words("Not in the recording", 12., Weight::Medium, Shade::White);
        self.words.say(line.gap(10.), |size| {
            let (x, y) = (px + (pw - size.width) / 2., py + (ph - size.height) / 2.);
            CGPoint::new(x.round(), (tall - y - size.height).round())
        });
        let own = self.words.frame().size;
        self.words.setHidden(own.width > pw || own.height > ph);
    }
}

impl Surface {
    /// The windows of all displays from the top left corner of this one.
    fn spans(&self) -> Vec<Span> {
        let (origin, tall) = (self.ivars().origin, self.whole().size.height);
        let panes = self.shared().panes.borrow();
        let span = |pane: &Pane| {
            let CGRect { origin: at, size } = pane.rect;
            let top = tall - (at.y - origin.y) - size.height;
            [at.x - origin.x, top, size.width, size.height]
        };
        panes.iter().map(span).collect()
    }

    /// The hidden windows, and what someone sees of each.
    fn covered(&self) -> Vec<(Span, Vec<Span>)> {
        let shared = self.shared();
        if !shared.plan.get().film || shared.alone() {
            return vec![];
        }
        let hidden = shared.hidden.borrow();
        let panes = shared.panes.borrow();
        let places = panes.iter().enumerate();
        let places = places.filter(|(_, pane)| hidden.contains(&pane.target));
        let all = self.spans();
        places.map(|(i, _)| (all[i], seen(&all, i))).collect()
    }

    /// Where a button of this size goes on the window under the pointer, and
    /// whether that one is hidden.
    fn tagged(&self, size: CGSize) -> Option<(CGPoint, bool)> {
        let shared = self.shared();
        let rests = shared.drag.get().is_none() && shared.typed.borrow().is_none();
        if !rests || !self.owns() || shared.hides().is_err() {
            return None;
        }
        let which = shared.pointed()?;
        let CGSize { width, height } = self.whole().size;
        let set = shared.rect.get().filter(|_| shared.set.get());
        let within = set.map_or([0., 0., width, height], |r| {
            let top = height - r.origin.y - r.size.height;
            [r.origin.x, top, r.size.width, r.size.height]
        });
        let (x, y) = tag(&self.spans(), which, within, (size.width, size.height))?;
        let target = shared.panes.borrow()[which].target;
        let at = CGPoint::new(x.round(), (height - y - size.height).round());
        Some((at, shared.hidden.borrow().contains(&target)))
    }
}

impl Shared {
    /// One window by itself has nothing to leave out.
    fn alone(&self) -> bool {
        self.window.get().is_some() || self.aim() == Aim::Window
    }

    /// Whether a window can be left out of what is being chosen.
    fn hides(&self) -> Result<(), Unhidden> {
        if !self.plan.get().film {
            Err(Unhidden::Picture)
        } else if self.alone() {
            Err(Unhidden::Alone)
        } else {
            Ok(())
        }
    }

    /// The window under the pointer.
    fn pointed(&self) -> Option<usize> {
        if !self.seen.get() {
            return None;
        }
        let origin = self.views.borrow().get(self.over.get())?.ivars().origin;
        let p = self.pointer.get();
        let global = CGPoint::new(p.x + origin.x, p.y + origin.y);
        let panes = self.panes.borrow();
        panes.iter().position(|w| inside(w.rect, global))
    }

    /// Keep the window under the pointer out of the recording, or let it in
    /// again.
    pub(super) fn hide(&self) -> Result<(), Unhidden> {
        self.hides()?;
        let which = self.pointed().ok_or(Unhidden::Nothing)?;
        let target = self.panes.borrow()[which].target;
        let mut hidden = self.hidden.borrow_mut();
        match hidden.iter().position(|w| *w == target) {
            Some(at) => drop(hidden.remove(at)),
            None => hidden.push(target),
        }
        drop(hidden);
        self.refresh();
        Ok(())
    }
}
