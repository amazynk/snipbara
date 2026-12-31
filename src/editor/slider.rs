//! Values that are set by dragging a knob. One drag is one undo step.
use super::*;
use snipbara_engine::{TrackLevel, media::Quality};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Volume(AudioTrack),
    /// Of the background around the picture.
    Padding,
    Corners,
    Shadow,
    Camera,
    Pointer,
    /// How closely a JPG follows the picture.
    Quality,
    /// How thick a line is, or how large letters are.
    Weight,
    /// How much of the timeline is in view.
    Timeline,
}

/// What the background's sliders reach at their right end.
const PADDING: f32 = 20.;
const CORNERS: f32 = 5.;
/// Where the other sliders start and end, in percent.
const CAMERA: (f32, f32) = (14., 60.);
const POINTER: (f32, f32) = (70., 300.);
const QUALITY: (f32, f32) = (*Quality::RANGE.start() as f32, *Quality::RANGE.end() as f32);

impl Editor {
    /// Where the knob is, from 0 to 1, and what to write beside it.
    pub fn slider(&self, slider: Slider) -> (f32, String) {
        let look = self.edit.backdrop.unwrap_or(self.style.backdrop);
        let within = |v: f32, (from, to): (f32, f32)| (v - from) / (to - from);
        let level = |track| self.edit.audio.level(track).volume();
        let part = match slider {
            Slider::Volume(track) => f32::from(level(track)) / f32::from(TrackLevel::LOUDEST),
            Slider::Camera => within(self.face().size.into(), CAMERA),
            Slider::Pointer => within(self.pointer().size.into(), POINTER),
            Slider::Quality => within(self.edit.format.quality.percent().into(), QUALITY),
            Slider::Timeline => self.zoom_part(),
            Slider::Weight => self.thickness(),
            Slider::Padding => look.padding / PADDING,
            Slider::Corners => look.corners / CORNERS,
            Slider::Shadow => look.shadow,
        };
        let label = match slider {
            Slider::Corners => format!("{:.0} px", look.radius(self.edit.crop, false)),
            Slider::Volume(track) => format!("{}%", level(track)),
            Slider::Camera => format!("{}%", self.face().size),
            Slider::Pointer => format!("{:.1}×", f32::from(self.pointer().size) / 100.),
            Slider::Quality => format!("{}%", self.edit.format.quality.percent()),
            Slider::Timeline => format!("{:.1}×", self.zoom),
            _ => format!("{:.0}%", part * 100.),
        };
        (part.clamp(0., 1.), label)
    }

    fn put(&mut self, slider: Slider, part: f32) {
        let part = part.clamp(0., 1.);
        let along = |(from, to): (f32, f32)| from + (to - from) * part;
        match slider {
            Slider::Volume(track) => {
                let percent = (part * f32::from(TrackLevel::LOUDEST)).round() as u8;
                self.edit.audio.level_mut(track).set_volume(percent);
                return;
            }
            Slider::Camera => {
                if let Some(face) = &mut self.edit.face {
                    face.size = along(CAMERA).round() as u8;
                }
                return;
            }
            Slider::Pointer => {
                // In steps, so the usual size is easy to find again.
                let size = (along(POINTER) / 10.).round() as u16 * 10;
                self.set_pointer_size(size);
                return;
            }
            Slider::Quality => {
                let percent = along(QUALITY).round() as u8;
                self.edit.format.quality = Quality::new(percent);
                return;
            }
            Slider::Timeline => return self.set_zoom_part(part),
            Slider::Weight => return self.thicken(part),
            _ => {}
        }
        let Some(look) = &mut self.edit.backdrop else {
            return;
        };
        match slider {
            Slider::Padding => look.padding = part * PADDING,
            Slider::Corners => look.corners = part * CORNERS,
            _ => look.shadow = part,
        }
        self.style.backdrop = *look;
    }

    pub fn begin_slide(&mut self, slider: Slider, rail: Rect, p: Point) {
        self.finish_typing();
        self.drag = Some(Drag {
            kind: Gesture::Slide(slider, rail),
            start: p,
            source: (0., 0.),
            grabbed: 0.,
            before: self.edit.clone(),
            frame: self.frame,
            origin: None,
            origin_view: None,
            moved: false,
            again: false,
            copied: false,
        });
        self.slide(slider, rail, p);
    }

    pub(super) fn slide(&mut self, slider: Slider, rail: Rect, p: Point) {
        self.put(slider, (p.0 - rail.x) / rail.w);
    }

    /// Move the knob to a place without dragging it.
    pub fn turn(&mut self, slider: Slider, part: f32) {
        self.finish_typing();
        let before = self.edit.clone();
        self.put(slider, part);
        self.remember(before);
    }
}
