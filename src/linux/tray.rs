//! The icon in the tray. Snipbara waits there while its window is closed.
use super::{ID, Post, Want, Watch};
use crate::note;
use ksni::{
    OfflineReason,
    blocking::{Handle, TrayMethods},
    menu::{MenuItem, StandardItem},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// What the icon and its menu depend on.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct State {
    pub recording: bool,
    /// There are captures from before.
    pub past: bool,
    /// A recording was cut short, and someone can still bring it back.
    pub cut: bool,
    /// Pictures are pinned, and clicks go through one of them.
    pub pinned: (bool, bool),
    /// An area was captured before.
    pub area: bool,
    /// The last minute can be kept.
    pub last: bool,
    pub keys: super::Labels,
}

struct Icon {
    state: State,
    post: Post,
    there: Arc<AtomicBool>,
}

pub struct Tray {
    handle: Handle<Icon>,
    state: State,
    there: Arc<AtomicBool>,
}

impl Tray {
    /// Fails on a desktop without a tray, like GNOME without an extension.
    pub fn show(post: Post) -> Result<Self, ksni::Error> {
        let there = Arc::new(AtomicBool::new(true));
        let icon = Icon {
            state: State::default(),
            post,
            there: there.clone(),
        };
        Ok(Self {
            handle: icon.spawn()?,
            state: State::default(),
            there,
        })
    }

    pub fn there(&self) -> bool {
        self.there.load(Ordering::Acquire) && !self.handle.is_closed()
    }

    pub fn tell(&mut self, state: State) {
        if self.state != state {
            self.state = state.clone();
            if self.handle.update(|icon| icon.state = state).is_none() {
                note!("The tray has gone");
            }
        }
    }
}

impl Icon {
    fn ask(&self, want: Want) {
        self.post.send(want, ksni::current_xdg_activation_token());
    }
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        ID.into()
    }

    fn title(&self) -> String {
        if self.state.recording {
            "Snipbara is recording. Click to stop".into()
        } else {
            "Snipbara".into()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let sizes: [&[u8]; 3] = [
            include_bytes!("../../packaging/icons/linux/snipbara-24.png"),
            include_bytes!("../../packaging/icons/linux/snipbara-48.png"),
            include_bytes!("../../packaging/icons/linux/snipbara-64.png"),
        ];
        sizes.map(|png| picture(png, self.state.recording)).into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.ask(Want::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: String, want: Want| {
            MenuItem::Standard(StandardItem {
                // One would underline the letter after it.
                label: label.replace('_', "__"),
                activate: Box::new(move |icon: &mut Self| icon.ask(want.clone())),
                ..Default::default()
            })
        };
        let keyed = |name: &str, watch: Watch| {
            let keys = self.state.keys[watch as usize].as_ref();
            let label = keys.map_or(name.to_owned(), |keys| format!("{name} ({keys})"));
            item(label, watch.want())
        };
        if self.state.recording {
            return vec![keyed("Stop Recording", Watch::Capture)];
        }
        let mut items = vec![keyed("New Capture", Watch::Capture)];
        if self.state.area {
            items.push(keyed("Same Area Again", Watch::Again));
        }
        items.push(keyed("Copy Text", Watch::Text));
        if self.state.last {
            items.push(keyed("Keep the Last Minute", Watch::Last));
        }
        if self.state.past {
            items.push(item("Recent Captures".into(), Want::Past));
        }
        if self.state.cut {
            items.push(item("Recover Recording".into(), Want::Recover));
        }
        if self.state.pinned.1 {
            items.push(item("Unlock Pinned Pictures".into(), Want::Unlock));
        }
        if self.state.pinned.0 {
            items.push(item("Remove Pinned Pictures".into(), Want::Unpin));
        }
        items.extend([
            item("Open Snipbara".into(), Want::Show),
            MenuItem::Separator,
            item("Open a File…".into(), Want::Choose),
            item("Try the Sample Clip".into(), Want::Demo),
            MenuItem::Separator,
            item("Settings…".into(), Want::Settings),
            item("Show Log File".into(), Want::ShowLog),
            item("Copy Log for a Bug Report".into(), Want::CopyLog),
            item("Quit".into(), Want::Quit),
        ]);
        items
    }

    fn watcher_online(&self) {
        self.there.store(true, Ordering::Release);
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        note!("No tray for now: {reason:?}");
        self.there.store(false, Ordering::Release);
        true
    }
}

/// The desktop wants the alpha in front. A red dot shows that a recording runs.
fn picture(png: &[u8], recording: bool) -> ksni::Icon {
    let (mut data, w, h) = crate::draw::decode(png);
    for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let radius = w as f32 * 0.24;
        let at = |n: u32, size: u32| n as f32 + 0.5 - (size as f32 - radius);
        let near = radius + 0.5 - at(x, w).hypot(at(y, h));
        if recording && near > 0. {
            *pixel = [0xe5, 0x3d, 0x37, (near.min(1.) * 255.) as u8];
        }
        pixel.rotate_right(1);
    }
    ksni::Icon {
        width: w as i32,
        height: h as i32,
        data,
    }
}
