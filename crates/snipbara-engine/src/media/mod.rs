//! The common frame clock and edit decisions are shared by all desktops.
//! Codec handles are created, used and dropped on a single worker thread.
use crate::capture::Area;

#[cfg(target_os = "macos")]
mod ahead;
mod before;
mod captions;
mod clip;
mod closeup;
mod combine;
mod decoder;
mod edit;
mod encoder;
mod follow;
mod format;
mod gif;
pub(crate) mod image;
#[cfg(not(windows))]
mod inked;
mod jpeg;
mod lens;
mod lulls;
mod project;
mod recording;
mod recovery;
mod speed;
mod timeline;
use timeline::{Reader, Timeline, Track};

pub use project::{Glance, Project, Still, unpack};
pub use recovery::Recovery;

pub use crate::audio::Player;
#[cfg(target_os = "macos")]
pub use ahead::Drawing;
pub use before::Before;
pub use captions::{Caption, Word};
pub use clip::{Clip, Place, Show, save};
pub use closeup::{Closeup, View, suggest};
pub use decoder::Decoder;
pub use edit::{Edit, Position};
pub use follow::Followed;
pub use format::{Format, Quality, Size};
pub use image::{read_png, write_png};
pub use recording::{Control, Preview, Recording, RecordingEvent};
pub use speed::Speed;

pub use crate::jobs::Wake;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod backend;
#[cfg(windows)]
#[path = "windows.rs"]
mod backend;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod backend;

#[cfg(any(windows, target_os = "linux"))]
mod yuv;

#[cfg(any(windows, target_os = "linux"))]
impl backend::Writer {
    fn write_capture(
        &mut self,
        source: &crate::capture::SourceFrame,
        span: std::ops::Range<u64>,
        #[cfg(target_os = "linux")] ink: &[crate::markup::Markup],
    ) -> anyhow::Result<()> {
        use crate::capture::SourceFrame;
        let frame = cfg_select! {
            target_os = "linux" => {{
                let (SourceFrame::Packed(frame) | SourceFrame::Pointed(frame, _)) = source;
                frame
            }}
            _ => {{
                let SourceFrame::Packed(frame) = source;
                frame
            }}
        };
        #[cfg(target_os = "linux")]
        if !ink.is_empty() {
            return self.write(&inked::painted(ink, span.start, frame), span);
        }
        self.write(frame, span)
    }
}

#[derive(Clone, Copy)]
struct Video {
    area: Area,
    fps: u32,
    audio: bool,
    /// Prefer a smaller file.
    small: bool,
}

impl Video {
    fn size(self) -> (u32, u32) {
        (
            self.area.w.next_multiple_of(2),
            self.area.h.next_multiple_of(2),
        )
    }
    fn sample_at(self, frame: u64) -> u64 {
        frame * u64::from(crate::audio::RATE / self.fps)
    }

    fn bitrate(self) -> u32 {
        let (w, h) = self.size();
        let rate = u64::from(w) * u64::from(h) * u64::from(self.fps);
        if self.small {
            return (rate / 20).clamp(400_000, 20_000_000) as u32;
        }
        (rate / 5).clamp(1_000_000, 80_000_000) as u32
    }
}
