use super::{Clip, Reader, Wake};
use crate::errors::told;
use crate::{Original, jobs};
use anyhow::Result;
use std::{
    collections::VecDeque,
    ops::Range,
    sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError},
    time::Instant,
};

/// A nonblocking preview handle. The playback worker owns all codec state.
/// Rapid seeks supersede earlier pending requests. Results carry their frame
/// number so a caller can discard an already-decoding frame after a new seek.
pub struct Decoder {
    request: Sender<Request>,
    frames: Receiver<Decoded>,
}

type Decoded = Result<(u64, Original)>;

#[derive(Clone, Copy)]
enum Request {
    Exact(u64),
    Scrub(u64),
}

impl Decoder {
    pub fn open(clip: Clip, wake: Wake) -> Self {
        let (request, rx) = mpsc::channel();
        let (send, frames) = mpsc::sync_channel(1);
        let (broken, woken) = (send.clone(), wake.clone());
        let started = jobs::run(
            "decoder",
            move || {
                serve(clip, &rx, &send, &wake);
                Ok(())
            },
            move |result| {
                if let Err(e) = result
                    && broken.send(Err(e)).is_ok()
                {
                    woken();
                }
            },
        );
        if let Err(e) = started {
            crate::note!("No preview: {e:#}");
        }
        Self { request, frames }
    }

    pub fn seek(&self, n: u64) {
        told(self.request.send(Request::Exact(n)));
    }

    /// For a playhead that is still moving. The frame can be smaller than the
    /// recording. During a fast sweep it is the keyframe before `n`, so check
    /// the number that comes with it. Finish with `seek`.
    pub fn scrub(&self, n: u64) {
        told(self.request.send(Request::Scrub(n)));
    }

    pub fn poll(&self) -> Option<Decoded> {
        self.frames.try_recv().ok()
    }
}

fn serve(clip: Clip, rx: &Receiver<Request>, send: &SyncSender<Decoded>, wake: &Wake) {
    let mut playback = Playback::new(clip.clone());
    let mut scrub = Scrub::new(clip);
    while let Some(request) = scrub.next(rx, send, wake) {
        let target = rx.try_iter().last().unwrap_or(request);
        let result = match target {
            Request::Scrub(n) => {
                // The reader of the last exact frame is far behind.
                playback.cursor = None;
                scrub.want(n);
                continue;
            }
            Request::Exact(n) => {
                scrub.rest();
                playback.frame_at(n).map(|frame| (n, frame))
            }
        };
        if send.send(result).is_err() {
            break;
        }
        wake();
    }
}

/// Decoding one picture means decoding everything since its keyframe. While
/// the playhead moves back, those pictures are needed next. Keep them at the
/// size of the preview and continue with the ones before.
struct Scrub {
    clip: Clip,
    kept: VecDeque<(Range<u64>, Original)>,
    wanted: Option<u64>,
    last: u64,
    backward: bool,
    reader: Option<(Reader, Range<u64>)>,
    /// About one keyframe interval.
    stretch: u64,
    /// Keyframes found so far, each with the last tick known to need it.
    keys: Vec<Range<u64>>,
    /// Ticks the decoder manages in a second, roughly.
    pace: f64,
    asked: Instant,
}

impl Scrub {
    const CACHE_BYTES: usize = 192 << 20;
    /// Wide enough for the preview, a quarter of the bytes at 5K.
    const WIDTH: u32 = 1280;

    fn new(clip: Clip) -> Self {
        Self {
            stretch: clip.rate().map_or(1, |r| u64::from(r.fps() / 3)).max(1),
            clip,
            kept: VecDeque::new(),
            wanted: None,
            last: 0,
            backward: false,
            reader: None,
            keys: vec![],
            pace: 150.,
            asked: Instant::now(),
        }
    }

    fn want(&mut self, n: u64) {
        let moved = n.abs_diff(self.last);
        if moved > 0 {
            self.backward = n < self.last;
        }
        let seconds = self.asked.elapsed().as_secs_f64().max(0.004);
        self.asked = Instant::now();
        self.last = n;
        // Nobody can see single frames fly by, and decoding them all would
        // leave the preview behind. Keyframes need no others.
        let fast = seconds < 0.1 && moved as f64 / seconds > 1.5 * self.pace;
        self.wanted = Some(if fast { self.key(n) } else { n });
    }

    fn key(&mut self, n: u64) -> u64 {
        if let Some(part) = self.keys.iter().find(|k| k.contains(&n)) {
            return part.start;
        }
        let key = self.clip.keyframe(n);
        match self.keys.iter_mut().find(|k| k.start == key) {
            Some(known) => known.end = known.end.max(n + 1),
            None => self.keys.push(key..n + 1),
        }
        key
    }

    /// Stop reading ahead. The pictures stay for the next drag.
    fn rest(&mut self) {
        self.wanted = None;
        self.reader = None;
    }

    fn found(&self, n: u64) -> Option<&Original> {
        self.kept
            .iter()
            .find(|(span, _)| span.contains(&n))
            .map(|(_, frame)| frame)
    }

    /// The next part worth decoding around the playhead. It starts with a
    /// keyframe, because the pictures after that have to be decoded anyway.
    fn plan(&mut self) -> Option<Range<u64>> {
        let end = self.clip.frames();
        let next = match self.wanted {
            Some(n) => n,
            None if self.kept.is_empty() => return None,
            // Walk from the playhead to the first gap.
            None => {
                let reach = 2 * self.stretch;
                let mut behind = (self.last.saturating_sub(reach)..self.last).rev();
                let mut ahead = self.last..(self.last + reach).min(end);
                if self.backward {
                    behind.find(|&n| self.found(n).is_none())?
                } else {
                    ahead.find(|&n| self.found(n).is_none())?
                }
            }
        };
        let start = self.key(next);
        Some(if self.backward {
            start..next + 1
        } else {
            start..(next + self.stretch).min(end)
        })
    }

    /// Answer the playhead and read ahead until another request arrives.
    fn next(
        &mut self,
        rx: &Receiver<Request>,
        send: &SyncSender<Decoded>,
        wake: &Wake,
    ) -> Option<Request> {
        loop {
            if let Some(n) = self.wanted
                && let Some(frame) = self.found(n).cloned()
            {
                self.wanted = None;
                send.send(Ok((n, frame))).ok()?;
                wake();
            }
            match rx.try_recv() {
                Ok(request) => return Some(request),
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            match self.step() {
                Ok(true) => {}
                Ok(false) => return rx.recv().ok(),
                Err(e) => {
                    self.reader = None;
                    if self.wanted.take().is_some() {
                        send.send(Err(e)).ok()?;
                        wake();
                    } else {
                        // Reading ahead failed. Nobody waits for this picture.
                        return rx.recv().ok();
                    }
                }
            }
        }
    }

    /// Decode one picture. Returns false once there is enough.
    fn step(&mut self) -> Result<bool> {
        let useful = |part: &Range<u64>| match self.wanted {
            Some(n) => part.contains(&n) || (!self.backward && n >= part.start && n < part.end + 4),
            None => true,
        };
        let running = self
            .reader
            .take()
            .filter(|(_, part)| !part.is_empty() && useful(part));
        let running = running.and_then(|(reader, mut part)| {
            if self.backward {
                // The playhead has left the later pictures behind.
                part.end = part.end.min(self.last + 1);
            }
            (!part.is_empty()).then_some((reader, part))
        });
        let (mut reader, mut part) = match running {
            Some(running) => running,
            None => {
                let Some(part) = self.plan() else {
                    return Ok(false);
                };
                let end = if self.backward || self.wanted == Some(part.start) {
                    part.end
                } else {
                    self.clip.frames()
                };
                (self.clip.small_reader(part.start..end, Self::WIDTH)?, part)
            }
        };
        let (frame, span) = reader.read_until(self.clip.frames())?;
        part.start = span.end;
        if !self.backward
            && part.is_empty()
            && span.end < self.clip.frames()
            && self.last + self.stretch > span.end
        {
            // Moving forward needs no new reader.
            part.end = (span.end + self.stretch).min(self.clip.frames());
        }
        if self.found(span.start).is_none() {
            let capacity = (Self::CACHE_BYTES / frame.uncovered().bgra().len()).clamp(2, 400);
            if self.kept.len() >= capacity {
                // Drop the picture farthest from the playhead.
                let far = |s: &Range<u64>| s.start.abs_diff(self.last);
                let index = (0..self.kept.len()).max_by_key(|&i| far(&self.kept[i].0));
                index.and_then(|i| self.kept.remove(i));
            }
            self.kept.push_back((span, frame));
        }
        self.reader = (!part.is_empty()).then_some((reader, part));
        Ok(true)
    }
}

struct Playback {
    clip: Clip,
    cursor: Option<(u64, Reader)>,
    recent: VecDeque<(u64, Original)>,
    capacity: usize,
}

impl Playback {
    const CACHE_BYTES: usize = 64 * 1024 * 1024;
    const MAX_PREROLL: u64 = 8;

    fn new(clip: Clip) -> Self {
        let capacity = (Self::CACHE_BYTES / clip.poster().uncovered().bgra().len()).min(30);
        Self {
            clip,
            cursor: None,
            recent: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    fn frame_at(&mut self, target: u64) -> Result<Original> {
        if let Some(pos) = self.recent.iter().position(|(n, _)| *n == target)
            && let Some((_, frame)) = self.recent.remove(pos)
        {
            self.recent.push_front((target, frame.clone()));
            return Ok(frame);
        }

        // Take ownership until a successful read. On a decoder error the
        // next seek opens a fresh reader at a known frame.
        let mut reader = match self.cursor.take() {
            Some((next, reader)) if (next..=next + Self::MAX_PREROLL).contains(&target) => reader,
            _ => self.clip.reader(target)?,
        };
        reader.skip_to(target)?;
        let frame = reader.read()?;
        self.cursor = Some((target + 1, reader));
        if self.capacity > 0 {
            if self.recent.len() == self.capacity {
                self.recent.pop_back();
            }
            self.recent.push_front((target, frame.clone()));
        }
        Ok(frame)
    }
}
