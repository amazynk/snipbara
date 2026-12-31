//! The pointer beside a recording. The movie keeps the pointer that the
//! system drew, so an unchanged recording needs no work after Stop. A side
//! file remembers the clean pixels under it along with its position, shape
//! and clicks. That is enough to remove it later and draw it differently.
use crate::frame::{Area, Frame};
use anyhow::{Context, Result, ensure};
#[cfg(any(not(windows), test))]
use std::io::Write;
use std::{ops::Range, path::Path, sync::Arc};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use macos::draw;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Key, Taps, View, Watcher};
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::Log;
#[cfg(any(target_os = "macos", test))]
mod buttons;
mod deeds;
mod keys;
mod paint;
pub use deeds::{Deed, Way};
pub(crate) use paint::Cursor;

pub(crate) const FILE: &str = "pointer";
const LIMIT: u64 = 1 << 30;
type Pixel = [u8; 4];

/// How to draw the pointer. An edit without this leaves it as recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Percent of its usual size. Zero hides it.
    pub size: u16,
    /// Even out small, hasty movements.
    pub smooth: bool,
    /// Show where buttons were pressed.
    pub clicks: bool,
}

impl Look {
    pub(crate) fn valid(&self) -> bool {
        self.size <= 800
    }
}

struct Shape {
    /// Often several times larger than on screen, so it stays sharp.
    image: Frame,
    /// Size and hot spot in recorded pixels.
    size: (f32, f32),
    hot: (f32, f32),
}

#[derive(Clone)]
struct Moment {
    tick: u64,
    at: (f32, f32),
    /// Missing while the pointer is hidden or elsewhere.
    shape: Option<u16>,
    /// False if the pointer can't be separated from the picture here.
    known: bool,
    /// Clean pixels from just before the pointer was drawn over them.
    under: Area,
    data: Range<usize>,
}

struct Click {
    from: u64,
    until: u64,
    at: (f32, f32),
    /// Where the button came up.
    end: (f32, f32),
    /// The one that isn't the main one.
    other: bool,
}

/// Everything known about the pointer in one recording.
#[derive(Default)]
pub struct Track {
    bytes: Vec<u8>,
    shapes: Vec<Shape>,
    moments: Vec<Moment>,
    clicks: Vec<Click>,
    /// Shortcuts in order, and the last one with its count.
    presses: Vec<keys::Press>,
    last: (Arc<str>, u32),
    fps: u64,
}

/// Shared by every version of an edit. Two are equal if they are the same.
#[derive(Clone)]
pub struct Trail(Arc<Track>);
impl PartialEq for Trail {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl std::fmt::Debug for Trail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Trail({} moments)", self.0.moments.len())
    }
}
impl std::ops::Deref for Trail {
    type Target = Track;
    fn deref(&self) -> &Track {
        &self.0
    }
}

/// Little-endian fields of one record.
struct Fields<'a>(&'a [u8]);
impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk().context("Short record")?;
        self.0 = rest;
        Ok(*head)
    }
    fn short(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn tick(&mut self) -> Result<u64> {
        Ok(u64::from(u32::from_le_bytes(self.take()?)))
    }
    fn place(&mut self) -> Result<(f32, f32)> {
        let mut one = || -> Result<f32> {
            let v = f32::from_le_bytes(self.take()?);
            ensure!(v.is_finite() && v.abs() < 1e6, "Invalid position");
            Ok(v)
        };
        Ok((one()?, one()?))
    }
}

const SHAPE: u8 = b'S';
const MOMENT: u8 = b'M';
const CLICK: u8 = b'C';
const KEY: u8 = b'K';
const UNKNOWN: u16 = u16::MAX - 1;
/// The pointer is not in the picture.
#[cfg(any(not(windows), test))]
const NONE: u16 = u16::MAX;

impl Track {
    /// Read up to the last complete record, so a crash costs only the end.
    pub(crate) fn load(path: &Path, full: Area, fps: u32, frames: u64) -> Result<Option<Trail>> {
        let size = match path.metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            info => info?.len(),
        };
        ensure!(size <= LIMIT, "The pointer data is too large");
        let bytes = std::fs::read(path)?;
        let mut track = Self {
            fps: u64::from(fps),
            ..Self::default()
        };
        let mut at = 0;
        while let Some(head) = bytes.get(at..at + 5) {
            let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
            let start = at + 5;
            let Some(record) = bytes.get(start..start + length) else {
                break;
            };
            at = start + length;
            track.record(head[0], record, start, full, frames)?;
        }
        track.bytes = bytes;
        let useful = track.separable() || track.has_keys();
        Ok(useful.then(|| Trail(track.into())))
    }

    /// Whether the pointer can be told apart from the picture anywhere.
    pub fn separable(&self) -> bool {
        self.moments.iter().any(|m| m.known && m.shape.is_some())
    }

    fn record(
        &mut self,
        kind: u8,
        record: &[u8],
        start: usize,
        full: Area,
        frames: u64,
    ) -> Result<()> {
        let mut f = Fields(record);
        match kind {
            SHAPE => {
                let (w, h) = (f.short()?, f.short()?);
                let (size, hot) = (f.place()?, f.place()?);
                ensure!(
                    (1..=1024).contains(&w)
                        && (1..=1024).contains(&h)
                        && size.0 > 0.
                        && size.1 > 0.,
                    "Invalid pointer image"
                );
                let pixels = expand(f.0, usize::from(w) * usize::from(h))?;
                let image = Frame::from_bgra(w.into(), h.into(), pixels.into_flattened())?;
                self.shapes.push(Shape {
                    image: image.with_alpha(),
                    size,
                    hot,
                });
            }
            MOMENT => {
                let (tick, at, shape) = (f.tick()?, f.place()?, f.short()?);
                let [x, y, w, h] = [f.short()?, f.short()?, f.short()?, f.short()?].map(u32::from);
                let under = Area { x, y, w, h };
                if tick >= frames {
                    return Ok(());
                }
                ensure!(
                    self.moments.last().is_none_or(|m| m.tick < tick)
                        && (w == 0 || h == 0 || under.checked(full.w, full.h).is_ok())
                        && (shape >= UNKNOWN || usize::from(shape) < self.shapes.len()),
                    "Invalid pointer record"
                );
                let from = start + record.len() - f.0.len();
                self.moments.push(Moment {
                    tick,
                    at,
                    shape: (shape < UNKNOWN).then_some(shape),
                    known: shape != UNKNOWN,
                    under,
                    data: from..start + record.len(),
                });
            }
            CLICK => {
                let (tick, at, down) = (f.tick()?, f.place()?, f.take::<1>()? == [1]);
                if down {
                    self.clicks.push(Click {
                        from: tick,
                        until: u64::MAX,
                        at,
                        end: at,
                        // Recordings from before don't say which one it was.
                        other: f.0.first() == Some(&1),
                    });
                } else if let Some(click) = self.clicks.last_mut()
                    && click.until == u64::MAX
                {
                    click.until = tick.max(click.from + 1);
                    click.end = at;
                }
            }
            KEY => {
                let tick = f.tick()?;
                if tick < frames {
                    self.press(tick, f.0)?;
                }
            }
            // A newer version may know more.
            _ => {}
        }
        Ok(())
    }

    fn moment(&self, tick: u64) -> Option<&Moment> {
        let i = self.moments.partition_point(|m| m.tick <= tick);
        self.moments.get(i.checked_sub(1)?)
    }

    /// Ticks on either side that count towards a smooth position.
    fn reach(&self) -> u64 {
        self.fps / 6
    }

    fn place(&self, look: Look, tick: u64, now: &Moment) -> (f32, f32) {
        if !look.smooth {
            return now.at;
        }
        let reach = self.reach() as i64;
        let (mut sum, mut total) = ((0., 0.), 0.);
        for by in -reach..=reach {
            let Some(m) = tick.checked_add_signed(by).and_then(|t| self.moment(t)) else {
                continue;
            };
            if m.known && m.shape.is_some() {
                let near = by as f32 / (reach + 1) as f32;
                let weight = 1. - near * near;
                sum = (sum.0 + m.at.0 * weight, sum.1 + m.at.1 * weight);
                total += weight;
            }
        }
        if total > 0. {
            (sum.0 / total, sum.1 / total)
        } else {
            now.at
        }
    }

    /// The first tick after this one where the drawn pointer can differ.
    pub(crate) fn change_after(&self, look: Look, tick: u64) -> u64 {
        let reach = if look.smooth { self.reach() } else { 0 };
        let moving = self
            .moments
            .partition_point(|m| m.tick <= tick.saturating_sub(reach));
        let mut next = self
            .moments
            .get(moving)
            .map_or(u64::MAX, |m| m.tick.saturating_sub(reach).max(tick + 1));
        if look.clicks {
            for click in &self.clicks {
                let end = click.until.saturating_add(self.fade());
                if click.from > tick {
                    next = next.min(click.from);
                    break;
                }
                if tick < end {
                    let start = if tick + 1 < click.until && tick >= click.from + self.fade() {
                        click.until
                    } else {
                        tick + 1
                    };
                    next = next.min(start);
                }
            }
        }
        next
    }

    fn fade(&self) -> u64 {
        self.fps / 4
    }

    /// Where the pointer was, if it was over the picture.
    pub fn position(&self, tick: u64) -> Option<(f32, f32)> {
        let next = self.moments.partition_point(|m| m.tick <= tick);
        let moment = self.moments.get(next.checked_sub(1)?)?;
        moment.shape.is_some().then_some(moment.at)
    }

    /// Where it was, and whether a button was down.
    pub(crate) fn pointed(&self, tick: u64) -> Option<((f32, f32), bool)> {
        let next = self.clicks.partition_point(|c| c.from <= tick);
        let held = next > 0 && tick < self.clicks[next - 1].until;
        Some((self.position(tick)?, held))
    }

    pub(crate) fn fps(&self) -> u64 {
        self.fps
    }

    /// Whether it is known where the pointer was.
    pub fn located(&self) -> bool {
        self.moments.iter().any(|m| m.shape.is_some())
    }

    /// Moments when a button went down, for suggestions.
    pub fn presses(&self) -> impl Iterator<Item = (u64, (f32, f32))> + '_ {
        self.clicks.iter().map(|c| (c.from, c.at))
    }
}

/// Add one record to the side file.
#[cfg(any(not(windows), test))]
fn record(out: &mut impl Write, kind: u8, data: &[u8]) -> Result<()> {
    out.write_all(&[kind])?;
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(data)?;
    Ok(())
}

/// A shape, with its size and hot spot in recorded pixels.
#[cfg(any(not(windows), test))]
fn write_shape(
    out: &mut impl Write,
    (w, h, pixels): (u32, u32, &[Pixel]),
    size: (f32, f32),
    hot: (f32, f32),
) -> Result<()> {
    let mut data = vec![];
    for side in [w, h] {
        data.extend((side as u16).to_le_bytes());
    }
    for v in [size.0, size.1, hot.0, hot.1] {
        data.extend(v.to_le_bytes());
    }
    compact(pixels, &mut data, true);
    record(out, SHAPE, &data)
}

/// Where it is from this tick on, and the clean pixels in this area.
#[cfg(any(not(windows), test))]
fn write_moment(
    out: &mut impl Write,
    tick: u64,
    (x, y, shape): (f32, f32, u16),
    under: Area,
    pixels: &[Pixel],
) -> Result<()> {
    let mut data = (tick as u32).to_le_bytes().to_vec();
    data.extend(x.to_le_bytes());
    data.extend(y.to_le_bytes());
    data.extend(shape.to_le_bytes());
    for v in [under.x, under.y, under.w, under.h] {
        data.extend((v as u16).to_le_bytes());
    }
    compact(pixels, &mut data, false);
    record(out, MOMENT, &data)
}

/// Runs of equal pixels. Screen content behind a pointer is mostly flat.
#[cfg(any(not(windows), test))]
fn compact(pixels: &[Pixel], out: &mut Vec<u8>, alpha: bool) {
    let mut rest = pixels;
    while let Some(&first) = rest.first() {
        let run = rest.iter().take(255).take_while(|p| **p == first).count();
        out.push(run as u8);
        out.extend_from_slice(&first[..if alpha { 4 } else { 3 }]);
        rest = &rest[run..];
    }
}

fn runs(data: &[u8], count: usize, alpha: bool) -> Result<Vec<Pixel>> {
    let step = if alpha { 5 } else { 4 };
    let mut out = Vec::with_capacity(count);
    for run in data.chunks_exact(step) {
        let pixel = [run[1], run[2], run[3], if alpha { run[4] } else { 255 }];
        out.extend(std::iter::repeat_n(pixel, usize::from(run[0])));
        ensure!(out.len() <= count, "Invalid pointer pixels");
    }
    ensure!(out.len() == count, "Incomplete pointer pixels");
    Ok(out)
}

fn expand(data: &[u8], count: usize) -> Result<Vec<Pixel>> {
    runs(data, count, true)
}
