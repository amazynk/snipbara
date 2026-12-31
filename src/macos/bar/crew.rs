//! What goes along with the bar: the capybara and the hint. Their places
//! follow from where the bar is and from what the hint says. Both only change
//! in here, so one can't be forgotten.
use super::{Capy, capy, ghost};
use crate::bar::Hint;
use crate::macos::{
    look::{Shade, rect},
    text::{Line, Pill, Weight},
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::NSPanel;
#[cfg(test)]
use objc2_app_kit::NSWindowOrderingMode;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::Cell;

const TALL: f64 = 28.;

pub struct Crew {
    pub capy: Capy,
    /// The hint has a window of its own, as large as itself.
    pub slip: Retained<NSPanel>,
    hint: Retained<Pill>,
    size: f64,
    scene: Cell<Scene>,
}

#[derive(Clone, Copy, Default)]
pub struct Scene {
    /// Where the bar was put. A drag moves it from there without a word.
    pub bar: CGRect,
    /// The display and what to stay clear of.
    pub screen: CGRect,
    pub avoid: Option<CGRect>,
}

impl Crew {
    pub fn new(mtm: MainThreadMarker, size: f64) -> Self {
        let (slip, _) = ghost(mtm, rect(0., 0., 1., 1.));
        let hint = Pill::new(mtm, TALL, size);
        if let Some(ground) = slip.contentView() {
            ground.addSubview(&hint);
        }
        slip.setAlphaValue(0.);
        Self {
            capy: Capy::new(mtm, size),
            slip,
            hint,
            size,
            scene: Cell::default(),
        }
    }

    pub fn scene(&self) -> Scene {
        self.scene.get()
    }

    pub fn change(&self, change: impl FnOnce(&mut Scene)) {
        let mut scene = self.scene.get();
        change(&mut scene);
        self.scene.set(scene);
        self.arrange();
    }

    /// Nothing to say leaves the last words, so they can fade out.
    pub fn say(&self, hint: &[Hint]) {
        let Some((first, more)) = hint.split_first() else {
            return;
        };
        let add = |line: Line, hint: &Hint| match hint {
            Hint::Say(text) => line.words(text, 13., Weight::Regular, Shade::White),
            Hint::Key(text) => line.words(text, 13., Weight::Bold, Shade::White),
        };
        let start = add(Line::default().gap(14.), first);
        let line = more
            .iter()
            .fold(start, |line, hint| add(line.gap(6.), hint));
        self.hint.say(line.gap(14.), |_| CGPoint::default());
        self.arrange();
    }

    fn arrange(&self) {
        let k = self.size;
        let Scene { bar, screen, avoid } = self.scene.get();
        let panel = &self.capy.panel;
        // Ask the bar itself. They would stay behind when someone drags it.
        let bar = panel.parentWindow().map_or(bar, |bar| bar.frame());
        let top = bar.origin.y + bar.size.height;
        let left = bar.origin.x + capy::LEFT * k;
        let tall = panel.frame().size.height - capy::TALL * k;
        panel.setFrameOrigin(CGPoint::new(left, top - tall));

        let CGSize { width, height } = self.hint.frame().size;
        let (low, high) = (
            screen.origin.x + 8.,
            screen.origin.x + screen.size.width - width - 8.,
        );
        let x = bar.origin.x + bar.size.width / 2. - width / 2.;
        let x = x.clamp(low, high.max(low));
        // Nobody covers the capybara.
        let meet = self.capy.up() && x < left + (capy::LEFT + 52.) * k;
        let mut y = top + 14. + if meet { 44. * k } else { 0. };
        if let Some(r) = avoid
            && x < r.origin.x + r.size.width
            && x + width > r.origin.x
            && y + height > r.origin.y - 14.
            && y < r.origin.y + 14.
        {
            // Not on the handles along the bottom of the chosen area.
            y = r.origin.y + 18.;
        }
        if y + height > screen.origin.y + screen.size.height - 30. {
            y = bar.origin.y - 10. - height;
        }
        let place = rect(x.round(), y.round(), width, height);
        if self.slip.frame() != place {
            self.slip.setFrame_display(place, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::testing::on_main;

    /// Nobody hears about a drag before it ends, and the capybara stayed
    /// where the bar had been.
    #[test]
    fn everyone_comes_along_when_the_bar_is_dragged() {
        on_main(|mtm| {
            let crew = Crew::new(mtm, 1.);
            let bar = rect(300., 100., 400., 60.);
            let (panel, _) = ghost(mtm, bar);
            // SAFETY: both panels live as long as this test.
            unsafe {
                panel.addChildWindow_ordered(&crew.capy.panel, NSWindowOrderingMode::Above);
            }
            crew.capy.feel(crate::bar::Mood::Live);
            crew.change(|scene| {
                (scene.bar, scene.screen) = (bar, rect(0., 0., 1600., 1000.));
            });
            crew.say(&[Hint::Say("This bar stays out of the recording")]);
            let places = || [crew.capy.panel.frame().origin, crew.slip.frame().origin];
            let before = places();
            panel.setFrameOrigin(CGPoint::new(700., 400.));
            crew.arrange();
            for (a, b) in before.iter().zip(places()) {
                assert_eq!((b.x - a.x, b.y - a.y), (400., 300.));
            }
        });
    }

    /// The box kept the size of an earlier hint.
    #[test]
    fn the_box_of_a_hint_fits_its_words() {
        on_main(|mtm| {
            let (used, fresh) = (Crew::new(mtm, 1.), Crew::new(mtm, 1.));
            let short = [Hint::Say("Drag over it"), Hint::Key("Esc")];
            used.say(&[Hint::Say("Click the part that scrolls, or drag over it")]);
            used.say(&short);
            fresh.say(&short);
            assert!(used.slip.frame().size.width > 60.);
            assert_eq!(used.slip.frame().size, fresh.slip.frame().size);
            assert_eq!(used.slip.frame().size, used.hint.frame().size);
        });
    }
}
