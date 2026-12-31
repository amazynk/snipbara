//! Encodes what someone drew on while the recording still runs. Left for the
//! end, sixteen circles in two minutes took 16 seconds, and whoever wanted to
//! paste them had to wait. The marks stay marks: a piece only counts as long as
//! it shows exactly what the edit does. All others are made again.
use super::{
    Clip, Edit, Place, Timeline, Track, Video, backend,
    clip::{Stretch, Way},
};
use crate::{
    FrameRate, Original,
    errors::told,
    jobs::{self, Job, Work},
    markup::Markup,
};
use anyhow::{Result, ensure};
use std::{
    convert::Infallible,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        nonpoison::Mutex,
    },
    time::{Duration, Instant},
};
use tempfile::TempDir;

/// Pixels per second that leave room beside them. A screen of 5120 × 2880 at 60
/// pictures a second keeps the encoder busy, and with a second one beside it the
/// recording lost every fourth picture.
const ROOM: u64 = 600_000_000;

/// How often to look whether the file has grown.
const GROWS: Duration = Duration::from_millis(300);

/// What someone has drawn so far.
#[derive(Default)]
pub struct Drawing {
    pub marks: Vec<Markup>,
    /// Somebody is drawing since this tick, so nothing after it is certain.
    pub since: Option<u64>,
}

pub(super) enum Say {
    Drawn(Drawing),
    Over,
}

/// Ticks of a recording in a movie of their own, with what was drawn on them.
pub(super) struct Piece {
    pub ticks: Range<u64>,
    pub track: Track,
    pub path: PathBuf,
    pub way: Way,
    marks: Vec<Markup>,
    /// The recording goes on with a whole picture after it.
    pub closed: bool,
}

impl Piece {
    /// Whether it shows what this edit shows at that time.
    pub fn fits(&self, edit: &Edit) -> bool {
        edit.only_marks(&self.ticks).as_ref() == Some(&self.marks)
    }
}

struct Made {
    folder: TempDir,
    /// In order.
    pieces: Mutex<Vec<Arc<Piece>>>,
}

pub(super) struct Ahead {
    say: Sender<Say>,
    made: Arc<Made>,
    /// Closes when nothing is made any more, even after a panic.
    over: Mutex<Receiver<Infallible>>,
    /// Without it nobody wants them.
    _job: Job<()>,
}

/// The recording as far as it is.
pub(super) struct Source {
    pub movie: PathBuf,
    pub video: Video,
    pub poster: Original,
    pub rate: FrameRate,
    pub timing: Arc<Mutex<Timeline>>,
}

enum Next {
    Make(Box<Order>),
    /// The recording has to go on first.
    Wait,
    Nothing,
}

struct Order {
    clip: Clip,
    edit: Edit,
    ticks: Range<u64>,
    closed: bool,
}

impl Ahead {
    /// Nothing if the recording needs the encoder for itself.
    pub fn start(source: Source, say: Sender<Say>, hear: Receiver<Say>) -> Result<Option<Self>> {
        let (w, h) = source.video.size();
        if u64::from(w) * u64::from(h) * u64::from(source.video.fps) > ROOM {
            return Ok(None);
        }
        let made = Arc::new(Made {
            folder: tempfile::tempdir()?,
            pieces: Mutex::default(),
        });
        let (open, over) = mpsc::channel();
        let mine = made.clone();
        let job = jobs::work(Arc::new(|| {}), move |work| {
            let _open: Sender<Infallible> = open;
            if let Err(e) = source.follow(&mine, &hear, work) {
                crate::note!("Drawings wait for the end: {e:#}");
            }
            Ok(())
        });
        Ok(Some(Self {
            say,
            made,
            over: Mutex::new(over),
            _job: job,
        }))
    }

    /// The recording is over. What is being made right now is still finished.
    pub fn end(&self) {
        told(self.say.send(Say::Over));
    }

    /// All there are. Waits for the last one.
    pub fn pieces(&self) -> Vec<Arc<Piece>> {
        self.end();
        told(self.over.lock().recv());
        self.made.pieces.lock().clone()
    }
}

impl Source {
    fn follow(&self, made: &Made, hear: &Receiver<Say>, work: &Work) -> Result<()> {
        let mut drawing = Drawing::default();
        let mut wait = None;
        let mut failed = 0;
        loop {
            let first = match wait {
                None => hear.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(time) => hear.recv_timeout(time),
            };
            let first = match first {
                Ok(say) => Some(say),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            for say in first.into_iter().chain(hear.try_iter()) {
                match say {
                    Say::Drawn(now) => drawing = now,
                    Say::Over => return Ok(()),
                }
            }
            work.check()?;
            let mut room = true;
            let step = self.next(&drawing, made).and_then(|next| match next {
                Next::Make(order) => {
                    room = self.try_out(*order, made, work)?;
                    Ok(Some(Duration::ZERO))
                }
                Next::Wait => Ok(Some(GROWS)),
                Next::Nothing => Ok(None),
            });
            if !room {
                crate::note!("No room to encode drawings beside the recording");
                return Ok(());
            }
            wait = match step {
                Ok(wait) => {
                    failed = 0;
                    wait
                }
                // The end of the file is always in the middle of something.
                Err(e) => {
                    failed += 1;
                    work.check()?;
                    ensure!(failed < 5, e);
                    Some(GROWS)
                }
            };
        }
    }

    fn next(&self, drawing: &Drawing, made: &Made) -> Result<Next> {
        let Some(last) = drawing
            .marks
            .iter()
            .filter_map(Markup::span)
            .map(|s| s.end)
            .max()
        else {
            return Ok(Next::Nothing);
        };
        let second = u64::from(self.rate.fps());
        // The last parts of the file can still be on their way.
        let reach = backend::Track::reach(&self.movie, self.video)?.saturating_sub(second * 2 / 3);
        let certain = drawing.since.map_or(reach, |since| since.min(reach));
        let timing = self.timing.lock().until(certain);
        let frames = timing.frames();
        if frames == 0 {
            return Ok(Next::Wait);
        }
        let track = Track::new(backend::Track::growing(self.video, frames), timing);
        let place = Place::Kept(self.movie.clone());
        let poster = self.poster.clone();
        let clip = Clip::video(place, poster, track, None, self.rate, frames, None);
        let mut edit = clip.original();
        edit.set_marks(drawing.marks.clone());
        let pieces = made.pieces.lock().clone();
        let plan = clip.plan(&edit, &pieces)?;
        let left = plan
            .into_iter()
            .flatten()
            .find_map(|stretch| match stretch {
                Stretch::Encode(ticks) => Some(ticks),
                Stretch::Copy(_) | Stretch::Made(_) => None,
            });
        Ok(match left {
            Some(Range { start, end })
                if end < frames || last > frames && end - start >= second =>
            {
                // Short ones, so nobody waits long for the last. The first only
                // finds out whether there is room.
                let most = if pieces.is_empty() {
                    second / 3
                } else {
                    second * 2
                };
                let stop = end.min(start + most);
                Next::Make(Box::new(Order {
                    clip,
                    edit,
                    ticks: start..stop,
                    closed: stop == end && end < frames,
                }))
            }
            None if last < frames => Next::Nothing,
            Some(_) | None => Next::Wait,
        })
    }

    /// Whether the recording got along with it. That one always comes first.
    fn try_out(&self, order: Order, made: &Made, work: &Work) -> Result<bool> {
        let long = (order.ticks.end - order.ticks.start) as f64 / f64::from(self.video.fps);
        let (before, began) = (self.timing.lock().skipped(), Instant::now());
        self.make(order, made, work)?;
        let lost = self.timing.lock().skipped().saturating_sub(before);
        // An encoder takes a moment to begin.
        Ok(lost <= 1 && began.elapsed().as_secs_f64() < long + 0.5)
    }

    fn make(&self, order: Order, made: &Made, work: &Work) -> Result<()> {
        let Order {
            clip,
            edit,
            ticks,
            closed,
        } = order;
        let count = made.pieces.lock().len();
        let path = made.folder.path().join(format!("{count}.mp4"));
        let way = Way::first(self.video.small);
        // One that failed before can have left something.
        crate::errors::swept(std::fs::remove_file(&path));
        let track = clip.piece(&edit, ticks.clone(), &path, way, work)?;
        let Some(marks) = edit.only_marks(&ticks) else {
            return Ok(());
        };
        let piece = Arc::new(Piece {
            ticks,
            track,
            path,
            way,
            marks,
            closed,
        });
        let mut pieces = made.pieces.lock();
        let at = pieces.partition_point(|other| other.ticks.start <= piece.ticks.start);
        pieces.insert(at, piece);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AudioSources,
        capture::{Session, Source as Screen},
        media::{Control, Recording, RecordingEvent},
    };
    use std::{path::Path, time::Instant};

    fn circle(span: Range<u64>, x: f32) -> Markup {
        let points: Vec<_> = (0..40)
            .map(|i| i as f32 / 6.3)
            .map(|t| (x + 90. * t.cos(), 270. + 90. * t.sin()))
            .collect();
        let mut mark = Markup::ink(&points, 0xFF3B_30FF, 8.);
        mark.set_span(Some(span));
        mark
    }

    /// Two seconds of the sample, with someone who draws after half of one.
    fn record(root: &Path, draw: impl Fn(&Recording)) -> Clip {
        let session = Session::start(Screen::Sample, FrameRate::Fps30).unwrap();
        let (tx, woken) = mpsc::channel();
        let ready = tx.clone();
        session.on_ready(move || told(ready.send(())));
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        let area = session.latest().unwrap().unwrap().rect();
        let mut recording = Recording::start_recoverable(
            session,
            area,
            root.to_owned(),
            AudioSources::default(),
            None,
            Arc::new(move || told(tx.send(()))),
        )
        .unwrap();
        let began = Instant::now();
        let (mut drawn, mut stopped) = (false, false);
        loop {
            assert!(began.elapsed() < Duration::from_secs(15), "It never ended");
            told(woken.recv_timeout(Duration::from_millis(20)));
            if !drawn && began.elapsed() > Duration::from_millis(900) {
                draw(&recording);
                drawn = true;
            }
            if !stopped && began.elapsed() > Duration::from_millis(3500) {
                recording.command(Control::Stop);
                stopped = true;
            }
            while let Some(event) = recording.poll() {
                if let RecordingEvent::Finished(clip) = event {
                    return clip.unwrap();
                }
            }
        }
    }

    /// The pixels of every tick, small enough to compare.
    fn seen(clip: &Clip, edit: &Edit, path: &Path) -> Vec<Vec<u8>> {
        let made = clip.copy(edit, path, &Work::headless()).unwrap();
        let mut reader = made.expect("a copy").reader(path, 0).unwrap();
        let ticks = 0..clip.frames();
        let pictures = ticks.map(|_| reader.read().unwrap());
        pictures
            .map(|p| {
                p.uncovered()
                    .bgra()
                    .iter()
                    .step_by(4 * 97 + 1)
                    .copied()
                    .collect()
            })
            .collect()
    }

    /// Two minutes with sixteen circles took 16 seconds at the end. Whatever is
    /// made before that has to look like the edit, also after a mark has gone.
    #[test]
    fn drawings_made_during_a_recording_look_like_the_edit() {
        // GitHub's Macs have no video chip. A recording there needs all the
        // time for itself, and its pictures don't fit to those made later, so
        // everything is encoded again.
        if std::env::var_os("CI").is_some() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let marks = [circle(8..32, 300.), circle(20..41, 600.)];
        let clip = record(root.path(), |recording| {
            recording.draw(Drawing {
                marks: marks.to_vec(),
                since: None,
            });
        });
        let frames = clip.frames();
        assert!(frames > 41, "Only {frames}");
        let mut edit = clip.original();
        edit.set_marks(marks.to_vec());
        let left = |clip: &Clip, edit: &Edit, early: &[Arc<Piece>]| -> u64 {
            let plan = clip.plan(edit, early).unwrap().unwrap();
            plan.iter().map(Stretch::effort).sum()
        };
        let early = clip.ahead().pieces();
        assert_eq!(left(&clip, &edit, &early), 0, "All of it was over by then");
        let fast = seen(&clip, &edit, &root.path().join("fast.mp4"));
        // Without one of them, only what showed the other alone still counts.
        let mut fewer = edit.clone();
        fewer.set_marks(marks[..1].to_vec());
        assert!((12..40).contains(&left(&clip, &fewer, &early)));
        let one = seen(&clip, &fewer, &root.path().join("one.mp4"));
        let bare = clip.with_ahead(None);
        let slow = seen(&bare, &edit, &root.path().join("slow.mp4"));
        let other = seen(&bare, &fewer, &root.path().join("other.mp4"));
        for (a, b) in [(&fast, &slow), (&one, &other)] {
            for (tick, (a, b)) in a.iter().zip(b).enumerate() {
                let off = a
                    .iter()
                    .zip(b)
                    .filter(|(a, b)| a.abs_diff(**b) > 40)
                    .count();
                assert!(off * 200 < a.len(), "Tick {tick}: {off} of {}", a.len());
            }
        }
        assert_ne!(fast[25], one[25]);
        bare.recovery().unwrap().discard();
    }

    /// Someone who doesn't want to change them has them in the pictures, and
    /// an agent still hears what was drawn where.
    #[test]
    fn what_is_drawn_into_a_recording_is_in_it() {
        let root = tempfile::tempdir().unwrap();
        let mark = circle(35..u64::MAX, 480.);
        let clip = record(root.path(), |recording| recording.ink(vec![mark.clone()]));
        let edit = clip.original();
        assert!(clip.unchanged(&edit), "There is nothing left to do");
        let red = |tick| {
            let picture = clip.frame_at(tick, &Work::headless()).unwrap();
            let bgra = picture.uncovered().bgra();
            let at = (270 * picture.width() as usize + 570) * 4;
            bgra[at + 2] > 180 && bgra[at] < 110
        };
        assert!(!red(10) && red(clip.frames() - 2));
        let [kept] = edit.inked() else {
            panic!("It should know of one");
        };
        assert_eq!(kept.span(), Some(&(35..clip.frames())));
        clip.recovery().unwrap().discard();
    }
}
