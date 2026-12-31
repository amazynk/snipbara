# snipbara-engine

The engine records, plays and exports media without starting the desktop app. From the workspace root, create a two-second synthetic clip with a fresh output name.

```sh
cargo run --locked --release -p snipbara-engine --example record -- sample.mp4
```

The [example](examples/record.rs) uses two synthetic tones and needs no display or microphone access. The desktop uses the recoverable recording API. For macOS window capture, call `capture::windows(work)` off the UI thread and pass the chosen `WindowInfo::target` to `Source::Window`. ScreenCaptureKit checks the window ID and owning process again. A missing window is an error. The capture never switches to the display.

## Work and errors

Anything that decodes, recognizes or writes takes a `&jobs::Work`. `jobs::work(wake, task)` starts a worker, hands one to the task and returns a `Job`. Ask `job.wanted()` or `work.check()?` whether to go on, and `job.percent()` how far it is. `finish` or `jobs::finished` takes the result out once. Dropping the job cancels the work. `jobs::run` is for a thread that goes on, and tells how it ended, also after a panic.

Clippy refuses `let _ =` and a bare `.ok()` on a result. `errors.rs` has the ways to pass over one: `told` for a channel whose other side is gone, `swept` for a file nobody needs, `fill` for a cell that keeps its first value and `or_note` for something that also works without it.

## Originals

A picture as it was recorded is an `Original`. `edit.render` and `edit.finish` turn it into a `Frame` with everything covered that someone covered. `uncovered()` returns the raw pixels, for private storage and for a preview that draws the edit on top. `Place::Kept` marks a file as private, so `Still` and `Clip` never give out its path. `Place::Scratch` goes away with its clip.

## Recording contract

1. Start a `capture::Session` with a source and `FrameRate`. After the ready callback, `latest()` returns the frozen selection frame or an error. Coordinates are physical pixels with the origin at the upper left.
2. Pass the session by value to `media::Recording::start` with a checked area and a fresh local output path. The wake callback runs on a worker thread. Drain `poll()` on the caller's thread after each wake.
3. `Started` means the encoder accepted a frame. Use `Control` to pause, resume, stop or cancel. The recorder subtracts paused time from its clock.
4. `Preview` carries the poster, thumbnail strip and frame count while the writer finishes. A terminal `Finished` delivers a finalized `Clip` or an error. Check `Clip::warning()` for an interrupted source. `Cancelled` discards staged output.

## Scrolling capture

On macOS, pass a ready selection to `capture::ScrollCapture::start(session, area, aim, wake)`. `aim` is the pixel of the area that someone clicked, if they did. The page under it is meant when more than one thing scrolls. It opens a cursor-free stream of the same window or display. It never starts the video encoder or audio. Read `progress()` on wake. A zero height means the first frame is pending. If `seeking` stays true after someone scrolled, ask them to go back until the page reconnects. `way` says where it went last. A video that fills the view can set `seeking` as well while the page rests.

Call `finish()` to drain the bounded queue, then `poll()` for the image. Also poll during capture so source loss and the limit of 268 million pixels (`capture::MOST_PIXELS`) end the session promptly. Dropping the handle cancels. Use `media::Clip::scrolling_png(shot, place, work)` to preserve any partial-capture warning.

The platform-independent `capture::Stitcher` accepts equal-sized BGRA frames. `Alignment::Moved` and `Alignment::Still` say whether the page went on. `Alignment::Seeking` leaves the last trusted viewport and both ends intact. `Alignment::Full` leaves the last complete image available to `finish()`. The matcher assumes translation in one direction with visible detail: vertical, or horizontal after `Stitcher::sideways`. `finish()` cuts off lists and panels beside the page, so the image can be narrower than the frames. `ScrollCapture` tries both and `progress().sideways` says which one the page took. Identical sections can be indistinguishable, and content skipped between delivered frames cannot be recovered from pixels alone.

`cargo test --locked -p snipbara-engine --lib` draws pages with the usual difficulties, scrolls over them and compares every picture. It takes about 10 seconds. The pages are in `src/capture/scrolling/tests.rs`.

## When the encoder falls behind

The recorder timestamps each picture on a 30 or 60 Hz clock and writes the separate PCM tracks independently of the codec. The Mac writer holds up to two waiting pictures to absorb short stalls. Other backends keep one. The oldest waiting picture is dropped first, preserving the initial poster and current encoder input. The encoder uses the next timestamp or Stop to set the current picture’s duration. A slow encoder reduces motion detail without creating a queue of old pictures.

`Clip::frames()` counts editable time intervals. `Clip::skipped_frames()` counts intervals covered by a previous picture. At 60 fps a picture held for three intervals covers 50 ms and 2,400 stereo samples on each track. Seeking into that hold returns the same picture. Trimming it keeps just the selected duration.

On macOS a recording holds an activity assertion so App Nap cannot delay its clock while the app is hidden. It also prevents idle system sleep, including while paused. The display can still turn off.

On macOS the capture callback keeps one current surface. ScreenCaptureKit may deliver at up to 1.5 times the recording rate to accommodate scheduling jitter. The recording clock still runs at 30 or 60 Hz. AVFoundation uses HEVC above 4,096 pixels on either axis or 4,096 × 2,304 total pixels, otherwise H.264.

The encoder normally receives the mixed audio from memory. If the pending mix exceeds half a second, it rereads the missing range from the existing PCM files. Only samples written to all enabled tracks are eligible. Native writer failures, exhausted storage and loss of the video source can still interrupt a recording.

## Audio clock

Use `Recording::start_with_audio(session, area, path, sources, wake)` with `AudioSources { microphone: true, system: true }` to capture both inputs separately. Set either field to false for the other source alone. `Recording::start` keeps video silent. `Source::Sample` substitutes two tones for real devices.

Each source timestamps PCM blocks in monotonic time. One clock interval covers 800 stereo samples at 60 fps or 1,600 at 30 fps. The recorder retains a short window for delayed packets and closes the current time span at Pause. Resume shifts the common clock once. The mixer reads only the active parts of each block. Missing samples produce silence and overlapping blocks cannot shift subsequent audio.

The mixer estimates a packet’s duration from consecutive monotonic timestamps. It interpolates small clock differences within that packet. Device outages leave silence on the missing track. `RecordingEvent::AudioOffline` reports changes in the set of unavailable sources. An empty set means all requested inputs have returned. Initial setup errors still fail the recording.

The Mac backend uses the existing `objc2-core-audio` bindings directly to read the default endpoint IDs. The crate offers an MIT license and adds no new package to the lockfile.

Each recorded source has a private PCM file for the lifetime of the clip. Use `Clip::audio_sources().tracks()` to enumerate them. The original MP4 contains the default stereo mix, so an unchanged capture is ready to share.

Send `Control::Listen(sources)` while recording to mute or unmute tracks that were on from the start. The change counts from the moment it is sent. Muted samples are written as zeros, never as sound that is only hidden.

## Camera

`Camera::open(seen)` switches the default camera on. It runs until its last clone is dropped, and `seen` gets each new picture on the camera's thread. Only macOS has a backend. Check `camera::access()` first and call `camera::request()` on a worker. `Camera::sample` draws a moving face without any device.

Pass `Some((camera, face))` to `Recording::start_recoverable` to record it beside the screen. `Clip::camera()` returns the result as a silent clip with the same ticks, which can end a little earlier. `edit.face` says where it goes and `None` hides it. `Clip::picture(&edit, tick, work)` renders one moment the way it will be saved. For a preview, draw `Face::bubble(&picture, size)` over the crop. `Clip::finished()` tells whether the original file already looks right or needs an export.

Send `Control::Look(false)` to hide the camera while recording, and `Control::Look(true)` to bring it back. Hidden pictures are black in the camera's own file, and `Clip::camera_hidden(tick)` tells where. The device stays on.

## Crash recovery

Use `Recording::start_recoverable(session, area, root, sources, camera, wake)` with an app-owned local directory. Dropping a protected recording requests Stop. An explicit Cancel discards it. Keep the returned clip alive while editing. Call `discard()` on its `clip.recovery()` handle after saving and closing, or when the user confirms discard. Once the last handle drops, Snipbara removes the take’s files. Call `keep()` instead to hold on to a finished take. `discover` still lists it and `kept()` tells it apart.

`Recording::start_passing(session, area, root, wake)` records what may turn out to be worth keeping, without sound and as cheaply as possible. Dropping it deletes it, and `discover` deletes the ones that a crash left behind. `rescue()` ends it and keeps it.

`media::Recovery::discover(root)` returns unlocked takes, newest first. Each handle holds an exclusive OS file lock. Call `restore(output, work)` with a fresh destination. It reports its progress and stops when the job is dropped. The original stays available after any failure. `thumbnails(work)` makes new pictures for the timeline.

`Recovery::glance(work)` returns one picture of a take as it was last edited, and its length, without rebuilding the movie. `Still::glance(work)` does the same for a stored picture.

Mac and Windows use native fragmented MP4. Linux journals AVC configuration, offsets, sizes, durations and keyframes alongside the movie. Recovery copies compressed video, mixes the surviving PCM and pads short tracks with silence. It restores recorded content through the last readable frame. The recording itself holds no editor decisions. `Clip::store_edit` saves them beside the original.

## Track levels

Read `Recording::take_levels()` for each input’s peak magnitude since the last read, normalized to 0–1. The desktop polls at 20 Hz during active capture. The callback never waits for the UI.

Start with `let mut edit = clip.original()`. For example, `edit.audio.microphone.set_volume(75)` sets mic volume to 75% and `edit.audio.system.muted = true` silences system sound. Mute preserves the slider setting. A two-source mix always reserves half the output range per input, even if one is muted. This keeps the remaining track at the same level.

- Start with `clip.play_edit(&edit, from, wake)` where `from` is a source tick. Update `player.set_mix(edit.audio)` during playback. A short ramp smooths changes without restarting the clock. Drive the preview from `Player::started()` and drop the player to stop.
- `clip.export(edit.clone(), path, work)` renders the same mix. If all inputs are muted or at 0%, the output has no audio stream. When only the levels change, the writer copies the original compressed video samples.
- `clip.export_audio_tracks(edit, parent, work)` returns a fresh subfolder containing 48 kHz stereo PCM WAVs. Each file has the kept ranges and source volume before mixing. Muted and zero-volume sources are excluded.

## Reading media for search

The desktop owns recognition. Use the engine from a worker with a cloned `Clip` and an immutable edit snapshot.

- `clip.frame_at(tick, work)?` reads a full-resolution source picture independently of the playback decoder. A still accepts only tick zero. The returned pixels are private source material. Call `edit.render(&frame, tick)?` before recognition so the crop and existing masks apply.
- Walk `edit.kept()` in source ticks. Retain each match's source tick for seeking. Display `edit.position(tick).seconds(fps)`. A search tile's origin must be added back to its local pixel bounds before creating a mask.
- For speech, bound each temporary export to one kept interval. Resolve filenames with `AudioTrack::wav_name()` and skip tracks whose gain is zero. Convert segment offsets relative to the exported interval, including any leading context.
- Apply reviewed boxes with `edit.redact_many(rects)?`. Invalid input leaves the edit unchanged. `cover_many` does the same with a blur or a pattern. The desktop saves one undo snapshot for the group.

## Editing contract

- `Clip::original()` describes the entire clip. An `Edit` keeps frames in `from..until` and a crop in source pixels. A still has one frame. Pixel data is tightly packed BGRA8.
- Use `edit.remove(start..end)?` to remove source ticks. Adjacent or overlapping cuts merge. `kept()` has the source ranges that are left, `set_cuts` replaces the whole list, to move the ends of a cut. `position(tick)` and `source_frame(position)` map the playhead across joins. A moment in the finished video is a `Position`, so it can't be taken for a source tick. Clone the edit to keep an undo snapshot.
- `edit.set_speeds(list)` plays source ticks faster or slower, with the values in `Speed::CHOICES`. Keep the list in order and without overlaps. `length()` and `position` count the ticks of the finished clip. A slow part shows a source tick more than once and a fast one skips some. `heard()` leaves out the parts that are too fast for their sound.
- `Caption::group(&words, fps, frames)` turns recognized words with their source ticks into captions, and `edit.set_captions` with `edit.captioned = true` draws them. The recognizer is up to you. `rewrite` corrects the text of one caption and keeps its timing.
- `edit.audio` holds the volume of each track, up to `TrackLevel::LOUDEST`. Louder samples are limited instead of wrapping around. `clip.waves(count, work)` returns the peaks of every track for a timeline.
- `edit.turn_by(Turn::RIGHT, clip.poster().rect())` turns a picture along with its crop and its marks. From then on their coordinates are in the turned picture, which has the size `edit.full(clip.poster().rect())`. Only stills can be turned.
- `edit.redact(rect)?` adds a fixed mask in source pixels. `edit.render(&frame, tick)?` crops and paints opaque black for image sharing. Video exports apply the same operation before encoding. Middle cuts, crops and redactions disable compressed passthrough. Trims and cuts alone are copied on Mac and Linux, except for the pictures from a cut to the next keyframe. Those are encoded again, so a file never holds a picture that someone cut off.
- `Decoder` reads on its own thread. Seeks coalesce and results include the frame number. Ignore stale results after a newer seek. Use `scrub` while the playhead moves. It can return smaller frames and, when that is too fast to decode, the keyframe before the requested one. Finish with `seek`.
- On Mac and on Wayland, a recoverable recording also saves its pointer. `edit.trail()` tells whether that data exists and `edit.pointer` draws the pointer differently. Without a value the pictures stay as recorded.
- `edit.set_closeups` zooms into parts of a recording. Keep the list in order and without overlaps. With `follow` it goes along with the recorded pointer. `media::suggest` proposes one from recorded clicks, and `edit.view(tick)` returns the visible part. `render` leaves zooms out, and `finish` applies them.
- Set `edit.format` to save a smaller picture, a smaller file or a GIF. `Clip::extension` names the matching file type and `Clip::estimate` samples the export to predict its size.
- Give `Clip::export` a snapshot of the edit and a new path. Changing the edit later doesn't reach it, and dropping the job cancels it.
- Direct recording and export stage files beside the destination and publish by hard link to avoid overwriting an existing clip. Use `media::save` for a user-selected destination where replacement is intended. The caller owns the lifetime of published files.

## Review marks

`review::Review` associates a recoverable take with its immutable source images and a replaceable index of notes, strokes and order. Keep writes serialized. Adopt the returned review only when `append`, `note_deeds`, `update` or `restore` succeeds.

`Review::unnoted` lists the clicks that have no mark yet, and `note_deeds` adds one for each. Pass it a function that names what is at a pixel. `Review::guide` turns the marks into steps, `Guide::page` into a web page and `Guide::picture` into one picture.

Use `Mark::visible` and `Mark::shared_note` when deciding what can leave the take. `VoicePlan` uses microphone intervals around marks. A recording search can also use system audio, but its results never become saved notes automatically. `Review::export` writes a folder for an agent: marks, drawings, clicks and what someone `said`, in order, each with a picture unless another one already shows the same. `Report::prompt` is what to paste. It derives its close-ups from the cropped, masked image and leaves the movie free of the ink of notes.

## Boundaries

`capture/` owns screen callbacks and the latest frame. `camera/` owns the camera and the shape of its picture. `audio/` owns device streams, mixing and playback. `media/recording.rs` owns the clock and event order. `media/encoder.rs` handles the queue and codec worker. `media/timeline.rs` maps clock intervals to encoded pictures. `media/clip.rs` owns validation and publication. `media/decoder.rs` owns the playback cursor. Native handles stay within the selected platform adapter. The desktop owns windowing, gestures, clipboard and dialogs.
