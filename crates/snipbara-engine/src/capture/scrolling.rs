//! Cursor-free scrolling captures consume changed surfaces directly. Holding
//! three waiting surfaces leaves room for the worker and the next callback
//! in ScreenCaptureKit's five-surface pool.
use super::{Alignment, Area, Frame, Session, Stitcher, Surface, stitch::View};
#[cfg(target_os = "macos")]
use super::{Feed, State};
use crate::{
    activity::Activity,
    jobs::{self, Job, Wake},
};
#[cfg(target_os = "macos")]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        nonpoison::{Condvar, Mutex},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollProgress {
    /// Zero until the first cursor-free frame arrives.
    pub width: u32,
    pub height: u32,
    pub seeking: bool,
    /// The page turned out to scroll to the left and right.
    pub sideways: bool,
    /// Where it went last.
    pub way: Option<Way>,
}

/// Which way someone scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

pub struct ScrollShot {
    pub image: Frame,
    pub warning: Option<String>,
}

#[derive(Default)]
struct Queue {
    frames: VecDeque<Surface>,
    progress: ScrollProgress,
    /// A frame has left the queue but isn't part of the progress yet.
    working: bool,
    closed: bool,
    cancelled: bool,
    warning: Option<String>,
}

#[derive(Default)]
pub(super) struct Stream {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Stream {
    pub(super) fn offer(&self, surface: Surface) {
        let mut q = self.queue.lock();
        if q.closed {
            return;
        }
        let replaced = if q.frames.len() == 3 {
            q.frames.pop_back()
        } else {
            None
        };
        q.frames.push_back(surface);
        drop(q);
        self.ready.notify_one();
        drop(replaced);
    }

    pub(super) fn close(&self, warning: Option<String>) {
        let mut q = self.queue.lock();
        if !q.closed {
            q.closed = true;
            q.warning = warning;
        }
        self.ready.notify_one();
    }

    fn collect(&self, mut page: Page, wake: &Wake) -> Result<ScrollShot> {
        let start = Instant::now();
        let warning = loop {
            let frame = {
                let mut q = self.queue.lock();
                while !q.closed && q.frames.is_empty() {
                    if q.progress.height == 0 {
                        let remaining = Duration::from_secs(8).saturating_sub(start.elapsed());
                        ensure!(
                            !remaining.is_zero(),
                            "No screen frames arrived. Check screen access."
                        );
                        self.ready.wait_timeout(&mut q, remaining);
                    } else {
                        self.ready.wait(&mut q);
                    }
                }
                ensure!(!q.cancelled, "Scrolling capture cancelled");
                q.working = !q.frames.is_empty();
                let Some(frame) = q.frames.pop_front() else {
                    break q.warning.take().or_else(|| {
                        q.progress
                            .seeking
                            .then(|| "Overlap lost. Kept the last connected section.".into())
                    });
                };
                frame
            };
            let alignment = frame.with_pixels(|pixels, pitch, area| {
                page.push(View {
                    pixels,
                    pitch,
                    area,
                })
            });
            drop(frame);
            let alignment = match alignment {
                Err(e) => break Some(e.to_string()),
                Ok(Alignment::Full) => {
                    break Some(
                        "This is as long as a picture can be. The rest of the page isn’t in it."
                            .into(),
                    );
                }
                Ok(alignment) => alignment,
            };
            let (width, height) = page.0[page.lead()].size();
            let progress = ScrollProgress {
                width,
                height,
                seeking: alignment == Alignment::Seeking,
                sideways: page.sideways(),
                way: page.way(),
            };
            let mut q = self.queue.lock();
            let notify = progress != q.progress;
            q.progress = progress;
            q.working = false;
            drop(q);
            if notify {
                wake();
            }
        };
        let lead = page.lead();
        let stitch = page.0.swap_remove(lead);
        if stitch.size() == (0, 0) {
            bail!(
                "{}",
                warning.unwrap_or_else(|| "No page was captured".into())
            );
        }
        Ok(ScrollShot {
            image: stitch.finish()?,
            warning,
        })
    }
}

/// Both directions at first, and then only the one in which the page moved.
struct Page(Vec<Stitcher>);

impl Page {
    fn new(area: Area, aim: Option<(u32, u32)>) -> Result<Self> {
        Stitcher::fits(area.w, area.h)?;
        let both = [
            Stitcher::new(area.w, area.h),
            Stitcher::sideways(area.w, area.h),
        ];
        let mut both: Vec<_> = both.into_iter().flatten().collect();
        if let Some((x, y)) = aim {
            both.iter_mut().for_each(|page| page.aim(x, y));
        }
        Ok(Self(both))
    }

    fn sideways(&self) -> bool {
        matches!(&self.0[..], [only] if only.is_sideways())
    }

    fn way(&self) -> Option<Way> {
        let page = &self.0[self.lead()];
        match (page.is_sideways(), page.step()) {
            (_, 0) => None,
            (false, 1..) => Some(Way::Down),
            (false, _) => Some(Way::Up),
            (true, 1..) => Some(Way::Right),
            (true, _) => Some(Way::Left),
        }
    }

    /// The direction in which the page has moved more often so far. A photo can
    /// look as if it went to the side once.
    fn lead(&self) -> usize {
        let mut all = 0..self.0.len();
        let first = all.next().unwrap_or(0);
        all.fold(first, |best, i| {
            let more = self.0[i].moves() > self.0[best].moves();
            if more { i } else { best }
        })
    }

    fn push(&mut self, view: View) -> Alignment {
        // Each view has to be done before the display shows the next one.
        let all: Vec<_> = match &mut self.0[..] {
            [one, other] => thread::scope(|scope| {
                let other = scope.spawn(|| other.push_view(view));
                vec![one.push_view(view), other.join().unwrap()]
            }),
            pages => pages.iter_mut().map(|page| page.push_view(view)).collect(),
        };
        let lead = self.lead();
        // Pages also bounce a little in the direction they don't scroll.
        if self.0[lead].settled() || all[lead] == Alignment::Full {
            self.0.swap(0, lead);
            self.0.truncate(1);
            return all[lead];
        }
        // The other direction can't follow the page.
        if all.contains(&Alignment::Moved) {
            return Alignment::Moved;
        }
        all[lead]
    }
}

/// A new stream uses exactly the selected source, without the cursor,
/// audio devices or video encoder.
#[cfg(target_os = "macos")]
fn follow(selection: Session, area: Area, stream: &Arc<Stream>) -> Result<Session> {
    let state = {
        let selected = selection.feed.state.lock();
        if let Some(error) = &selected.error {
            bail!("{error}");
        }
        let (w, h) = selected.size.context("Wait for a selection preview")?;
        State {
            crop: Some(area.checked(w, h)?),
            size: Some((w, h)),
            geometry: selected.geometry,
            ..State::default()
        }
    };
    let (source, rate) = (selection.source, selection.rate);
    let omit = selection.feed.omit;
    drop(selection);
    let feed = Feed {
        scrolling: stream.clone().into(),
        state: Mutex::new(state),
        omit,
        ..Feed::default()
    };
    Session::launch(source, rate, feed, || {})
}

/// The desktop shares the screen already, and would ask for another stream. It
/// begins again with all of the picture.
#[cfg(target_os = "linux")]
fn follow(selection: Session, area: Area, stream: &Arc<Stream>) -> Result<Session> {
    use crate::errors::Fill;
    selection.feed.scrolling.fill(stream.clone());
    selection.select(area)?;
    Ok(selection)
}

/// Dropping the handle cancels it.
pub struct ScrollCapture {
    stream: Arc<Stream>,
    shot: Option<Job<ScrollShot>>,
}

impl ScrollCapture {
    /// `aim` is a point in the area that someone chose, in pixels. The page
    /// under it is meant if more than one thing scrolls.
    pub fn start(
        selection: Session,
        area: Area,
        aim: Option<(u32, u32)>,
        wake: Wake,
    ) -> Result<Self> {
        ensure!(!selection.demo, "Choose a real page to scroll");
        let page = Page::new(area, aim)?;
        let stream = Arc::new(Stream::default());
        let session = follow(selection, area, &stream)?;
        let worker = stream.clone();
        let shot = jobs::work(wake.clone(), move |_| {
            // No encoder runs here to keep a hidden app from napping.
            let _awake = Activity::begin("Capturing a scrolling page");
            let shot = worker.collect(page, &wake);
            drop(session);
            shot
        });
        Ok(Self {
            stream,
            shot: Some(shot),
        })
    }

    pub fn progress(&self) -> ScrollProgress {
        self.stream.queue.lock().progress
    }

    /// Follow the capture from another thread.
    pub fn handle(&self) -> ScrollHandle {
        ScrollHandle(self.stream.clone())
    }

    /// Drain only the surfaces received before the user pressed Finish.
    pub fn finish(&self) {
        self.stream.close(None);
    }

    pub fn poll(&mut self) -> Option<Result<ScrollShot>> {
        jobs::finished(&mut self.shot)
    }
}

pub struct ScrollHandle(Arc<Stream>);

impl ScrollHandle {
    /// Nothing while frames are still waiting to be matched.
    pub fn progress(&self) -> Option<ScrollProgress> {
        let q = self.0.queue.lock();
        (!q.working && q.frames.is_empty()).then_some(q.progress)
    }

    pub fn done(&self) -> bool {
        self.0.queue.lock().closed
    }

    pub fn finish(&self) {
        self.0.close(None);
    }
}

impl Drop for ScrollCapture {
    fn drop(&mut self) {
        let mut q = self.stream.queue.lock();
        q.cancelled = true;
        q.closed = true;
        self.stream.ready.notify_one();
    }
}

#[cfg(test)]
mod tests;
