use super::*;
use media::Position;

pub(super) struct Playback {
    first: Position,
    epoch: Option<Instant>,
    audio: Option<media::Player>,
}

/// The peaks of every track, in steps of equal length.
pub(super) type Waves = Vec<(snipbara_engine::AudioTrack, Vec<u8>)>;

impl Open {
    /// Read how loud a recording is without holding up its picture.
    pub(super) fn measure(&mut self, wake: &media::Wake) {
        let clip = self.clip().filter(|c| c.has_audio()).cloned();
        self.waves.clear();
        self.measuring = clip.map(|clip| {
            jobs::work(wake.clone(), move |work| {
                let steps = clip.frames().clamp(1, 8000) as usize;
                clip.waves(steps, work)
            })
        });
    }

    /// Look for the picture under the playhead.
    pub(super) fn seek(&mut self, canvas: &mut Canvas) {
        let editor = &self.editor;
        if editor.fps == 0 {
            return;
        }
        let Media::Ready {
            decoder: Some(decoder),
            lens,
            ..
        } = &mut self.media
        else {
            canvas.approximate(editor.frame);
            return;
        };
        let drag = editor.dragging_timeline();
        // A sharp picture from a moment ago beats a thumbnail.
        let near = self
            .shown
            .as_ref()
            .is_some_and(|s| s.distance(editor.frame) <= u64::from(editor.fps) / 6);
        if drag && !near {
            canvas.approximate(editor.frame);
        }
        if let Some(lens) = lens {
            lens.seek(editor.frame, drag);
        }
        if drag {
            decoder.scrub(editor.frame);
        } else {
            decoder.seek(editor.frame);
        }
        self.waiting = Some(editor.frame);
    }

    /// Go on to the picture of this moment. Returns whether it is the last.
    fn advance(&mut self, canvas: &mut Canvas) -> bool {
        let Some(Playback {
            epoch: Some(time),
            first,
            ..
        }) = &self.playing
        else {
            return false;
        };
        let editor = &mut self.editor;
        let passed = (time.elapsed().as_secs_f64() * f64::from(editor.fps)) as i64;
        let (target, end) = (first.moved(passed), editor.edit.length());
        let next = editor.edit.source_frame(target.min(end.moved(-1)));
        let next = next.unwrap_or(editor.frame);
        let over = target >= end;
        if over {
            self.playing = None;
        }
        if editor.frame != next {
            editor.frame = next;
            if !editor.dragging() {
                editor.follow(true);
            }
            self.seek(canvas);
        }
        over
    }

    /// Take in what was decoded. Returns whether there is something to draw.
    fn decoded(&mut self, canvas: &mut Canvas) -> Result<bool> {
        let Media::Ready {
            decoder: Some(decoder),
            lens,
            ..
        } = &mut self.media
        else {
            return Ok(false);
        };
        let face = lens.as_mut().is_some_and(lens::Lens::poll);
        let (n, frame) = match decoder.poll() {
            None => return Ok(face),
            Some(Ok(found)) => found,
            Some(Err(e)) => {
                (self.waiting, self.playing) = (None, None);
                return Err(e);
            }
        };
        let (ed, shown) = (&self.editor, self.shown.as_ref());
        let wanted = self.waiting == Some(n);
        // During a drag anything closer than the picture on screen helps.
        let closer = ed.dragging_timeline()
            && shown.is_none_or(|s| n.abs_diff(ed.frame) < s.distance(ed.frame));
        let plays = self.playing.is_some() && ed.edit.source_frame(ed.edit.position(n)) == Some(n);
        if !(wanted || closer || plays || shown.is_some_and(|s| s.sharper(n, &frame))) {
            return Ok(face);
        }
        if wanted {
            self.waiting = None;
        }
        self.show(canvas, frame, n);
        Ok(true)
    }

    /// When the next picture is due. Work that ends wakes the event loop by
    /// itself, even while the playhead rests.
    fn due(&self) -> Option<Duration> {
        let play = self.playing.as_ref()?;
        let (time, editor) = (play.epoch?, &self.editor);
        // The next picture, which a slow part shows later than one tick.
        let next = editor.edit.position(editor.frame + 1);
        let due = next.seconds(editor.fps) - play.first.seconds(editor.fps);
        Some(Duration::from_secs_f64(due.max(0.)).saturating_sub(time.elapsed()))
    }
}

impl App {
    pub(super) fn poll_waves(&mut self) {
        let Some(open) = self.now.open_mut() else {
            return;
        };
        match jobs::finished(&mut open.measuring) {
            None => return,
            Some(Ok(waves)) => open.waves = waves,
            // The recording plays all the same.
            Some(Err(e)) => note!("{e:#}"),
        }
        self.window.request_redraw();
    }

    pub(super) fn seek(&mut self) {
        if let Now::Review(open) = &mut self.now {
            open.seek(&mut self.canvas);
        }
    }

    /// Something in the edit is different.
    pub(super) fn edited(&mut self) {
        self.notice = Notice::Nothing;
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let edit = &open.editor.edit;
        if let Some(player) = open.playing.as_ref().and_then(|p| p.audio.as_ref()) {
            player.set_mix(edit.audio);
        }
        if let Media::Writing { queued, .. } = &mut open.media
            && queued.take().is_some()
        {
            self.notice = Notice::news("Pending action cancelled after edit");
        }
        if open.export.take_if(|job| job.with.outdated(edit)).is_some() {
            self.notice = Notice::news("Copy cancelled because the edit changed");
        }
    }

    pub(super) fn play(&mut self) {
        let Now::Review(open) = &mut self.now else {
            return;
        };
        let editor = &mut open.editor;
        if editor.fps == 0 || open.playing.take().is_some() {
            return;
        }
        if editor.edit.position(editor.frame).moved(1) >= editor.edit.length() {
            editor.frame = editor.edit.first();
            editor.follow(true);
        }
        let first = editor.edit.position(editor.frame);
        let Some(clip) = open.media.clip() else {
            return;
        };
        match clip.play_edit(&editor.edit, editor.frame, self.wake.clone()) {
            Ok(audio) => {
                open.playing = Some(Playback {
                    first,
                    epoch: audio.is_none().then(Instant::now),
                    audio,
                });
                open.seek(&mut self.canvas);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Returns when the next picture is due.
    pub(super) fn playback(&mut self) -> Option<Duration> {
        let open = self.now.open_mut()?;
        // The notes show another picture.
        if open.feedback.panel().is_some() {
            return None;
        }
        if let Some(play) = &mut open.playing
            && let Some(audio) = &play.audio
        {
            match audio.started() {
                Ok(epoch) => play.epoch = epoch,
                Err(e) => {
                    open.playing = None;
                    self.fail(e);
                    return None;
                }
            }
        }
        let before = open.editor.frame;
        let over = open.advance(&mut self.canvas);
        if over || open.editor.frame != before {
            self.window.request_redraw();
        }
        if over && open.editor.looping {
            self.play();
        }
        match self.now.open_mut()?.decoded(&mut self.canvas) {
            Ok(false) => {}
            Ok(true) => self.window.request_redraw(),
            Err(e) => self.fail(e),
        }
        self.now.open()?.due()
    }
}
