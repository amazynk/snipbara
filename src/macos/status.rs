//! The menu bar item lasts as long as the app. Its icon, time and commands
//! follow the recording even when every Snipbara window is hidden.
use super::look;
use crate::ui::Action;
use block2::RcBlock;
use objc2::{Message, rc::Retained, runtime::Bool};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSCopying, NSObjectProtocol, NSString};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Light {
    Idle,
    Recording,
    Paused,
}

pub(super) struct Status {
    item: Retained<NSStatusItem>,
    toggle: Retained<NSMenuItem>,
    idle: Vec<Retained<NSMenuItem>>,
    live: Vec<Retained<NSMenuItem>>,
    /// Keeps the last minute, while Snipbara remembers it.
    last: Retained<NSMenuItem>,
    remembers: bool,
    /// Their title and the last captures.
    recent: Vec<Retained<NSMenuItem>>,
    /// Unlock and remove pinned captures, while there are any.
    pins: Vec<Retained<NSMenuItem>>,
    light: Light,
    title: String,
}

/// Capture brackets around a record light. AppKit tints the template for
/// light, dark and highlighted menu bars.
fn glyph(light: Light) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_: CGRect| {
        let point = |x: f64, y: f64| CGPoint { x, y };
        NSColor::blackColor().set();
        let path = NSBezierPath::new();
        path.setLineWidth(1.6);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        for (x, dx) in [(2., 1.), (16., -1.)] {
            for (y, dy) in [(3., 1.), (15., -1.)] {
                path.moveToPoint(point(x + dx * 3.5, y));
                path.lineToPoint(point(x, y));
                path.lineToPoint(point(x, y + dy * 3.));
            }
        }
        let circle = |r: f64| {
            NSBezierPath::bezierPathWithOvalInRect(CGRect {
                origin: point(9. - r, 9. - r),
                size: CGSize {
                    width: r * 2.,
                    height: r * 2.,
                },
            })
        };
        match light {
            Light::Idle => {
                let ring = circle(2.6);
                ring.setLineWidth(1.4);
                ring.stroke();
            }
            Light::Recording => circle(3.4).fill(),
            Light::Paused => {
                for x in [7.2, 10.8] {
                    path.moveToPoint(point(x, 6.8));
                    path.lineToPoint(point(x, 11.2));
                }
            }
        }
        path.stroke();
        Bool::YES
    });
    let size = CGSize {
        width: 18.,
        height: 18.,
    };
    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw);
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str(match light {
        Light::Idle => "Snipbara",
        Light::Recording => "Snipbara is recording",
        Light::Paused => "Snipbara recording paused",
    })));
    image
}

/// Since macOS 27 a menu hides its pictures. These show which capture it is.
fn keep_picture(entry: &NSMenuItem) {
    const VISIBLE: isize = 1;
    if entry.respondsToSelector(objc2::sel!(setPreferredImageVisibility:)) {
        // SAFETY: the item has the method, which takes an NSInteger.
        unsafe { objc2::msg_send![entry, setPreferredImageVisibility: VISIBLE] }
    }
}

/// What an entry is about, as a small picture that follows the menu's colors.
fn symbol(action: Action) -> Option<Retained<NSImage>> {
    use crate::{analysis::Command, icons::Icon, plan::Aim};
    let icon = match action {
        Action::Select => Icon::Camera,
        Action::SameArea => Icon::Repeat,
        Action::KeepLast => Icon::Past,
        Action::Inspect(Command::Quick) => Icon::Copytext,
        Action::Start(_, Aim::Area) => Icon::Area,
        Action::Start(_, Aim::Window) => Icon::Window,
        Action::Start(_, Aim::Screen) => Icon::Screen,
        Action::Start(_, Aim::Scroll) => Icon::Scroll,
        _ => return None,
    };
    // The one from the cache belongs to buttons as well.
    let image = look::icon(icon, 16., (0, 100))?.copy();
    image.setTemplate(true);
    Some(image)
}

/// Every picture in the menu has the same size, whatever its shape is.
fn small(image: &NSImage) -> Retained<NSImage> {
    let image = image.retain();
    let draw = RcBlock::new(move |all: CGRect| {
        let size = image.size();
        let scale = (all.size.width / size.width).max(all.size.height / size.height);
        let part = CGSize::new(all.size.width / scale, all.size.height / scale);
        // Pages are long. Their beginning says the most.
        let from = CGPoint::new((size.width - part.width) / 2., size.height - part.height);
        look::round(all, 4.).addClip();
        image.drawInRect_fromRect_operation_fraction(
            all,
            CGRect::new(from, part),
            NSCompositingOperation::SourceOver,
            1.,
        );
        Bool::YES
    });
    let size = CGSize::new(44., 28.);
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw)
}

impl Status {
    /// `add` connects a command to the shared handler and appends it.
    pub fn new(
        mtm: MainThreadMarker,
        mut add: impl FnMut(&NSMenu, Action, &str) -> Retained<NSMenuItem>,
    ) -> Self {
        let mut add = |menu: &NSMenu, action: Action, name: &str| {
            let item = add(menu, action, name);
            item.setImage(symbol(action).as_deref());
            item
        };
        use crate::{analysis::Command, plan::Aim};
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let mut group = |list: &[(Action, &str)]| -> Vec<_> {
            list.iter().map(|&(a, name)| add(&menu, a, name)).collect()
        };
        let live = group(&[
            (Action::Pause, "Pause"),
            (Action::Mark, "Mark This Moment"),
            (Action::Stop, "Stop Recording"),
        ]);
        let line = |menu: &NSMenu| {
            let line = NSMenuItem::separatorItem(mtm);
            menu.addItem(&line);
            line
        };
        let head = |menu: &NSMenu, title: &str| {
            let title = super::header(mtm, title);
            menu.addItem(&title);
            title
        };
        let mut idle = group(&[
            (Action::Select, "Capture…"),
            (Action::SameArea, "Same Area Again"),
            (Action::Inspect(Command::Quick), "Copy Text"),
        ]);
        let last = group(&[(Action::KeepLast, "Keep the Last Minute")]).remove(0);
        last.setHidden(true);
        for entry in group(&[(Action::Recover, "Recover Interrupted Recording")]) {
            entry.setHidden(true);
        }
        let kinds = [
            (Aim::Area, "Area"),
            (Aim::Window, "Window"),
            (Aim::Screen, "Screen"),
            (Aim::Scroll, "Scrolling Page"),
        ];
        for (film, title) in [(false, "Picture"), (true, "Recording")] {
            idle.extend([line(&menu), head(&menu, title)]);
            for (aim, name) in kinds {
                if !(film && aim.still()) {
                    idle.push(add(&menu, Action::Start(Some(film), aim), name));
                }
            }
        }
        idle.push(line(&menu));
        let title = head(&menu, "Recent");
        let mut group = |list: &[(Action, &str)]| -> Vec<_> {
            list.iter().map(|&(a, name)| add(&menu, a, name)).collect()
        };
        let mut recent = vec![title];
        for index in 0..super::RECENTS {
            recent.extend(group(&[(Action::Recent(index), "")]));
        }
        idle.extend(group(&[(Action::Captures, "Show All")]));
        line(&menu);
        let mut pins = group(&[
            (Action::UnlockPins, "Unlock Pinned Pictures"),
            (Action::RemovePins, "Remove Pinned Pictures"),
        ]);
        pins.push(line(&menu));
        let mut group = |list: &[(Action, &str)]| -> Vec<_> {
            list.iter().map(|&(a, name)| add(&menu, a, name)).collect()
        };
        group(&[(Action::Settings, "Settings…")]);
        line(&menu);
        group(&[(Action::Quit, "Quit Snipbara")]);
        item.setMenu(Some(&menu));
        if let Some(button) = item.button(mtm) {
            // Fixed-width digits keep neighboring items still.
            button.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
                NSFont::systemFontSize(),
                // SAFETY: an immutable AppKit constant.
                unsafe { NSFontWeightRegular },
            )));
            button.setImagePosition(NSCellImagePosition::ImageLeading);
            button.setImage(Some(&glyph(Light::Idle)));
        }
        for entry in live.iter().chain(&pins).chain(&recent) {
            entry.setHidden(true);
        }
        Self {
            item,
            toggle: live[0].clone(),
            last,
            remembers: false,
            idle,
            live,
            recent,
            pins,
            light: Light::Idle,
            title: String::new(),
        }
    }

    pub fn remembers(&mut self, on: bool) {
        self.remembers = on;
        self.last.setHidden(!on || self.light != Light::Idle);
    }

    pub fn pins(&self, any: bool, locked: bool) {
        for (entry, on) in self.pins.iter().zip([locked, any, any]) {
            entry.setHidden(!on);
        }
    }

    pub fn latest(&self, list: &[super::Latest]) {
        self.recent[0].setHidden(list.is_empty() || self.light != Light::Idle);
        for (index, entry) in self.recent[1..].iter().enumerate() {
            let shown = list.get(index);
            entry.setHidden(shown.is_none() || self.light != Light::Idle);
            let Some(shown) = shown else {
                // It stays away after a recording as well.
                entry.setTitle(&NSString::from_str(""));
                continue;
            };
            let name = match shown.length.as_str() {
                "" => shown.name.clone(),
                length => format!("{} · {length}", shown.name),
            };
            entry.setTitle(&NSString::from_str(&name));
            entry.setImage(shown.picture.as_deref().map(small).as_deref());
            keep_picture(entry);
        }
    }

    pub fn show(&mut self, time: Option<&str>, paused: bool, offline: bool) {
        let light = match time {
            None => Light::Idle,
            Some(_) if paused => Light::Paused,
            Some(_) => Light::Recording,
        };
        let title = match time {
            Some(time) if offline => format!("⚠ Audio {time}"),
            Some(time) => time.to_owned(),
            None => String::new(),
        };
        if (self.light, &self.title) == (light, &title) {
            return;
        }
        let button = self.item.button(MainThreadMarker::new().unwrap());
        if self.light != light {
            self.toggle
                .setTitle(&NSString::from_str(if paused { "Resume" } else { "Pause" }));
            for entry in &self.live {
                entry.setHidden(light == Light::Idle);
            }
            for entry in &self.idle {
                entry.setHidden(light != Light::Idle);
            }
            self.last.setHidden(!self.remembers || light != Light::Idle);
            let any = self.recent[1..].iter().any(|e| !e.title().is_empty());
            for (index, entry) in self.recent.iter().enumerate() {
                let known = index == 0 && any || index > 0 && !entry.title().is_empty();
                entry.setHidden(light != Light::Idle || !known);
            }
            if let Some(button) = &button {
                button.setImage(Some(&glyph(light)));
            }
        }
        if let Some(button) = &button {
            button.setTitle(&NSString::from_str(&title));
        }
        (self.light, self.title) = (light, title);
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// macOS 27 hides the pictures in menus, so the last captures had none.
    #[test]
    fn recent_captures_keep_their_pictures() {
        crate::macos::testing::on_main(|mtm| {
            let entry = NSMenuItem::new(mtm);
            keep_picture(&entry);
            if entry.respondsToSelector(objc2::sel!(preferredImageVisibility)) {
                // SAFETY: a plain getter that the item has.
                let shown: isize = unsafe { objc2::msg_send![&entry, preferredImageVisibility] };
                assert_eq!(shown, 1);
            }
        });
    }
}
