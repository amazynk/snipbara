//! Plays a recording the way it is saved, without writing a file. Every
//! picture goes through the same painter as an export.
use super::*;
use crate::jobs::{self, Job};
use std::{
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    time::Instant,
};

/// One round through a recording. Dropping it ends the work.
pub struct Show {
    pictures: Receiver<(Range<u64>, Frame)>,
    job: Option<Job<()>>,
    clock: Arc<OnceLock<Instant>>,
    fps: u32,
    length: u64,
}

impl Show {
    /// The first pictures are painted right away, the others when their time
    /// comes. One that is more than twice as large as `longest` gets smaller.
    pub fn new(clip: &Clip, edit: &Edit, longest: u32, wake: Wake) -> Result<Self> {
        let fps = clip
            .rate()
            .context("This capture is not a recording")?
            .fps();
        edit.validate(clip.frames())?;
        // Two are enough to be on time, and nobody needs more in memory.
        let (send, pictures) = mpsc::sync_channel(2);
        let clock = Arc::new(OnceLock::<Instant>::new());
        let (clip, edit, time) = (clip.clone(), edit.clone(), clock.clone());
        let length = edit.length().ticks();
        let woken = wake.clone();
        let job = jobs::work(wake, move |work| {
            let on_time = |at: &Range<u64>| {
                let end = f64::from(at.end as u32) / f64::from(fps);
                time.get().is_none_or(|t| t.elapsed().as_secs_f64() < end)
            };
            let put = |picture: &Frame, at| {
                let small = picture.w.max(picture.h) > longest * 2;
                let picture = if small {
                    picture.shrink(longest)
                } else {
                    picture.clone()
                };
                send.send((at, picture)).context("Nobody looks any more")?;
                woken();
                Ok(())
            };
            clip.pictures(&edit, &edit.pieces(), work, false, on_time, put)?;
            Ok(())
        });
        Ok(Self {
            pictures,
            job: Some(job),
            clock,
            fps,
            length,
        })
    }

    /// The first picture was there at this moment. Until someone says so, the
    /// others wait.
    pub fn begin(&self, at: Instant) {
        self.clock.get_or_init(|| at);
    }

    /// The next picture, and for which moments it is there.
    pub fn take(&mut self) -> Result<Option<(Range<u64>, Frame)>> {
        if let Ok(next) = self.pictures.try_recv() {
            return Ok(Some(next));
        }
        // It can have ended right after its last picture.
        match jobs::finished(&mut self.job) {
            Some(Err(e)) => Err(e),
            Some(Ok(())) => Ok(self.pictures.try_recv().ok()),
            None => Ok(None),
        }
    }

    /// When something at this place in the output is due.
    pub fn due(&self, tick: u64) -> Option<Instant> {
        let after = f64::from(tick as u32) / f64::from(self.fps);
        Some(*self.clock.get()? + std::time::Duration::from_secs_f64(after))
    }

    /// When this round is over.
    pub fn end(&self) -> Option<Instant> {
        self.due(self.length)
    }
}
