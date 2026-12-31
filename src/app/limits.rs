//! How large the window may get. Nothing else sets these limits, because
//! Wayland ends an app whose smallest size is above its largest, even for a
//! moment. winit makes that easy: a window that may be resized again keeps the
//! size it was fixed at as its largest.
use winit::{dpi::LogicalSize, window::Window};

type Size = LogicalSize<f64>;

#[derive(Clone, Copy)]
pub(super) enum Limits {
    /// Nobody can resize it.
    Exactly(Size),
    AtLeast(Size),
}

impl Limits {
    pub fn apply(self, window: &impl Limited) {
        let (free, least, most) = match self {
            Self::Exactly(size) => (false, size, Some(size)),
            Self::AtLeast(size) => (true, size, None),
        };
        window.resizable(free);
        // Without a smallest size, any largest one will do.
        window.least(None);
        window.most(most);
        window.least(Some(least));
    }
}

/// A window, or what a test puts in its place.
pub(super) trait Limited {
    fn resizable(&self, free: bool);
    fn least(&self, size: Option<Size>);
    fn most(&self, size: Option<Size>);
}

#[expect(clippy::disallowed_methods, reason = "`Limits` puts them in order")]
impl Limited for Window {
    fn resizable(&self, free: bool) {
        self.set_resizable(free);
    }
    fn least(&self, size: Option<Size>) {
        self.set_min_inner_size(size);
    }
    fn most(&self, size: Option<Size>) {
        self.set_max_inner_size(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Does what winit 0.30 does on Wayland, and is as strict as KDE.
    struct Wayland {
        size: Cell<Size>,
        free: Cell<bool>,
        least: Cell<Size>,
        most: Cell<Option<Size>>,
    }

    impl Wayland {
        fn check(&self) {
            let (least, most) = (self.least.get(), self.most.get());
            assert!(
                most.is_none_or(|m| least.width <= m.width && least.height <= m.height),
                "minimum {least:?} can't be bigger than the maximum {most:?}"
            );
        }
    }

    impl Limited for Wayland {
        fn resizable(&self, free: bool) {
            // The largest size stays when it becomes free.
            if self.free.replace(free) != free && !free {
                self.least(Some(self.size.get()));
                self.most(Some(self.size.get()));
            }
        }
        fn least(&self, size: Option<Size>) {
            self.least.set(size.unwrap_or(Size::new(2., 1.)));
            self.check();
        }
        fn most(&self, size: Option<Size>) {
            self.most.set(size);
            self.check();
        }
    }

    #[test]
    fn wayland_accepts_every_change_of_size() {
        let home = Size::new(640., 200.);
        let window = Wayland {
            size: Cell::new(home),
            free: Cell::new(false),
            least: Cell::new(home),
            most: Cell::new(Some(home)),
        };
        let fixed = [home, Size::new(640., 268.), Size::new(446., 60.)].map(Limits::Exactly);
        let all = [&fixed[..], &[Limits::AtLeast(Size::new(880., 480.))]].concat();
        for (from, to) in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
            for limits in [from, to] {
                limits.apply(&window);
                let (size, most) = match *limits {
                    Limits::Exactly(size) => (size, Some(size)),
                    Limits::AtLeast(_) => (Size::new(1080., 740.), None),
                };
                window.size.set(size);
                assert_eq!(window.most.get(), most);
            }
        }
    }
}
