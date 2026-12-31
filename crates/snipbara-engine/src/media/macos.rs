//! AVFoundation owns H.264 and HEVC, MP4 timestamps, and the pixel buffer pool.
//! All calls except the two completion handlers run on the owning worker.
#[path = "macos/audio.rs"]
mod audio;
#[path = "macos/formats.rs"]
mod formats;
use super::{Timeline, Video, timeline::Part};
use crate::capture::{Area, Frame, SourceFrame};
use crate::errors::told;
use crate::markup::Markup;
use anyhow::{Context, Result, anyhow, ensure};
use block2::RcBlock;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_av_foundation::*;
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMFormatDescription, CMSampleBuffer, CMSampleTimingInfo, CMTime, CMTimeRange,
    CMVideoFormatDescriptionCreateForImageBuffer, kCMTimeInvalid,
};
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};
use std::{
    ops::Range,
    path::Path,
    ptr::{self, NonNull},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

type Settings = NSDictionary<NSString, AnyObject>;

fn detail(error: Option<Retained<NSError>>, message: &str) -> anyhow::Error {
    match error {
        Some(e) => anyhow!("{message} ({})", e.localizedDescription()),
        None => anyhow!("{message}"),
    }
}

fn settings(entries: &[(&NSString, &AnyObject)]) -> Retained<Settings> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
    Settings::from_slices(&keys, &values)
}

fn timestamp(frame: u64, fps: u32) -> CMTime {
    // SAFETY: Snipbara's clock uses a positive, constant frame rate.
    unsafe { CMTime::new(frame as i64, fps as i32) }
}

/// Large displays can outrun the H.264 encoder.
fn large(video: Video) -> bool {
    let (w, h) = video.size();
    w.max(h) > 4096 || u64::from(w) * u64::from(h) > 4096 * 2304
}

pub(super) struct Writer {
    writer: Retained<AVAssetWriter>,
    audio: Option<audio::Audio>,
    input: Retained<AVAssetWriterInput>,
    adaptor: Option<Retained<AVAssetWriterInputPixelBufferAdaptor>>,
    video: Video,
    live: Option<Arc<AtomicBool>>,
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    static kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: &'static NSString;
}

impl Writer {
    pub(super) fn new(path: &Path, video: Video, live: bool) -> Result<Self> {
        Self::with(path, video, live, true)
    }

    /// A small live movie next to a large one. The hardware encoder has no
    /// time left at 5K and 60 fps, and a second movie made it miss pictures.
    pub(super) fn beside(path: &Path, video: Video) -> Result<Self> {
        Self::with(path, video, true, false)
    }

    fn with(path: &Path, video: Video, live: bool, hardware: bool) -> Result<Self> {
        // SAFETY: the constant keys below are Apple's AVVideoSettings and
        // CVPixelBuffer keys. All dictionary values have the documented types.
        autoreleasepool(|_| unsafe {
            let (w, h) = video.size();
            let width = NSNumber::numberWithUnsignedInt(w);
            let height = NSNumber::numberWithUnsignedInt(h);
            let fps = NSNumber::numberWithUnsignedInt(video.fps);
            // Whole pictures make scrubbing quick, and files large.
            let gop = if video.small {
                video.fps
            } else {
                video.fps / 3
            };
            let gop = NSNumber::numberWithUnsignedInt(gop);
            let rate = NSNumber::numberWithUnsignedInt(video.bitrate());
            let reorder = NSNumber::numberWithBool(false);
            let compression = settings(&[
                (AVVideoAverageBitRateKey.unwrap(), &rate),
                (AVVideoExpectedSourceFrameRateKey.unwrap(), &fps),
                (AVVideoMaxKeyFrameIntervalKey.unwrap(), &gop),
                (AVVideoAllowFrameReorderingKey.unwrap(), &reorder),
            ]);
            // Keep the full pixel dimensions of those as well.
            let codec = if large(video) {
                AVVideoCodecTypeHEVC
            } else {
                AVVideoCodecTypeH264
            };
            let hardware = NSNumber::numberWithBool(hardware);
            let encoder = settings(&[(
                kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
                &hardware,
            )]);
            let properties = settings(&[
                (
                    AVVideoCodecKey.unwrap(),
                    codec.context("Video codec unavailable")?,
                ),
                (AVVideoWidthKey.unwrap(), &width),
                (AVVideoHeightKey.unwrap(), &height),
                (AVVideoCompressionPropertiesKey.unwrap(), &compression),
                (AVVideoEncoderSpecificationKey.unwrap(), &encoder),
            ]);
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(
                AVMediaTypeVideo.unwrap(),
                Some(&properties),
            );
            let bgra = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
            let attributes = settings(&[
                (kCVPixelBufferWidthKey.as_ref(), &width),
                (kCVPixelBufferHeightKey.as_ref(), &height),
                (kCVPixelBufferPixelFormatTypeKey.as_ref(), &bgra),
            ]);
            let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, Some(&attributes));
            Self::start(path, video, live, input, Some(adaptor))
        })
    }

    fn start(
        path: &Path,
        video: Video,
        live: bool,
        input: Retained<AVAssetWriterInput>,
        adaptor: Option<Retained<AVAssetWriterInputPixelBufferAdaptor>>,
    ) -> Result<Self> {
        // SAFETY: the writer retains the configured input. Compressed input
        // uses the source track's format hint and needs no pixel buffer pool.
        autoreleasepool(|_| unsafe {
            let (w, h) = video.size();
            let url = NSURL::from_file_path(path).context("Invalid MP4 destination")?;
            let writer =
                AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.unwrap())
                    .map_err(|e| detail(Some(e), "Couldn’t create the MP4"))?;
            // We push in timestamp order. Offline interleaving expects
            // independently scheduled pull callbacks per track. It makes the
            // H.264 encoder nearly twice as fast, and the one for HEVC slower.
            let push = live || video.audio || adaptor.is_some() && large(video);
            input.setExpectsMediaDataInRealTime(push);
            input.setMediaTimeScale(600);
            ensure!(
                writer.canAddInput(&input),
                "Video encoding is unavailable for {w} × {h} pixels"
            );
            writer.addInput(&input);
            let audio = video
                .audio
                .then(|| audio::Audio::attach(&writer, push))
                .transpose()?;
            writer.setMovieTimeScale(600);
            if live {
                // Match the encoder's keyframe cadence so a short take
                // can survive a crash before its first full second.
                writer.setMovieFragmentInterval(timestamp(1, 3));
            }
            if !writer.startWriting() {
                return Err(detail(writer.error(), "Couldn’t start the video encoder"));
            }
            writer.startSessionAtSourceTime(timestamp(0, video.fps));
            Ok(Self {
                writer,
                audio,
                input,
                adaptor,
                video,
                live: None,
            })
        })
    }

    pub(super) fn set_closing(&mut self, closing: Arc<AtomicBool>) {
        self.live = Some(closing);
    }

    /// `ink` is drawn into this picture for good.
    pub(super) fn write_capture(
        &mut self,
        source: &SourceFrame,
        span: Range<u64>,
        ink: &[Markup],
    ) -> Result<()> {
        match source {
            SourceFrame::Packed(frame) => {
                let area = self.video.area.checked(frame.w, frame.h)?;
                self.copy_crop(&frame.pixels, frame.w as usize * 4, area, span, ink)
            }
            SourceFrame::Surface(surface) => {
                if ink.is_empty()
                    && surface.area == surface.full
                    && self.video.size() == (surface.full.w, surface.full.h)
                {
                    // No CPU mapping or repack on a full, even-sized display.
                    // The sample retains the buffer until the encode completes.
                    self.append(&surface.pixel, span)
                } else {
                    surface.with_pixels(|bytes, stride, area| {
                        self.copy_crop(bytes, stride, area, span, ink)
                    })?
                }
            }
        }
    }
    pub(super) fn write(&mut self, frame: &Frame, span: Range<u64>) -> Result<()> {
        let area = self.video.area.checked(frame.w, frame.h)?;
        self.copy_crop(&frame.pixels, frame.w as usize * 4, area, span, &[])
    }
    fn copy_crop(
        &self,
        src: &[u8],
        stride: usize,
        area: Area,
        span: Range<u64>,
        ink: &[Markup],
    ) -> Result<()> {
        // SAFETY: the writer and pool live on this thread. Each pool allocation
        // returns a +1 reference. The write guard is released before append.
        autoreleasepool(|_| unsafe {
            ensure!(
                (area.w, area.h) == (self.video.area.w, self.video.area.h),
                "Capture size changed"
            );
            let pool = self
                .adaptor
                .as_ref()
                .context("Expected a pixel encoder")?
                .pixelBufferPool()
                .context("No pixel buffer pool")?;
            let mut raw = ptr::null_mut();
            let status =
                CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut raw));
            ensure!(status == 0, "Couldn’t allocate a video frame ({status})");
            let pixel = CFRetained::from_raw(NonNull::new(raw).context("Empty video buffer")?);
            let (w, h) = self.video.size();
            {
                let lock = Locked::new(&pixel, w, h, false)?;
                for y in 0..h as usize {
                    let dst = std::slice::from_raw_parts_mut(
                        lock.base.add(y * lock.pitch),
                        w as usize * 4,
                    );
                    let used = if y < area.h as usize {
                        let offset = (area.y as usize + y) * stride + area.x as usize * 4;
                        let len = area.w as usize * 4;
                        dst[..len].copy_from_slice(&src[offset..offset + len]);
                        len
                    } else {
                        0
                    };
                    for pad in dst[used..].as_chunks_mut::<4>().0 {
                        *pad = [0, 0, 0, 255];
                    }
                }
                if !ink.is_empty() {
                    let all = std::slice::from_raw_parts_mut(lock.base, lock.pitch * h as usize);
                    let full = Area::full(area.w, area.h);
                    super::inked::paint(ink, full, span.start, all, lock.pitch);
                }
            }
            self.append(&pixel, span)
        })
    }
    fn wait_ready(&self, input: &AVAssetWriterInput) -> Result<()> {
        unsafe {
            let mut start = Instant::now();
            while !input.isReadyForMoreMediaData() {
                if self.writer.status() != AVAssetWriterStatus::Writing {
                    return Err(detail(self.writer.error(), "Video encoder stopped"));
                }
                // During capture, the independent recorder continues to
                // spool audio and replace the waiting picture. Only bound
                // waits on shutdown or when exporting an offline clip.
                if self
                    .live
                    .as_ref()
                    .is_some_and(|closing| !closing.load(Ordering::Acquire))
                {
                    start = Instant::now();
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(5),
                    "MP4 writer stalled on {}",
                    if std::ptr::eq(input, &*self.input) {
                        "video"
                    } else {
                        "audio"
                    }
                );
                thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }

    pub(super) fn write_audio(&mut self, offset: u64, pcm: &[crate::audio::Stereo]) -> Result<()> {
        autoreleasepool(|_| {
            let audio = self.audio.as_ref().context("Missing audio input")?;
            self.wait_ready(&audio.input)
                .with_context(|| format!("Audio sample {offset}"))?;
            audio.append(&self.writer, offset, pcm)
        })
    }

    fn append(&self, pixel: &CVPixelBuffer, span: Range<u64>) -> Result<()> {
        // SAFETY: the immutable pixel is retained throughout the append.
        // Keep the adaptor fast path for single-tick frames. A hold needs
        // an explicit duration, especially the last picture before Stop.
        autoreleasepool(|_| unsafe {
            self.wait_ready(&self.input)
                .with_context(|| format!("Video frame {}", span.start))?;
            let pts = timestamp(span.start, self.video.fps);
            let duration = span.end - span.start;
            let accepted = if duration == 1 {
                self.adaptor
                    .as_ref()
                    .context("Expected a pixel encoder")?
                    .appendPixelBuffer_withPresentationTime(pixel, pts)
            } else {
                let mut raw = ptr::null();
                let status = CMVideoFormatDescriptionCreateForImageBuffer(
                    None,
                    pixel,
                    NonNull::from(&mut raw),
                );
                ensure!(status == 0, "Invalid video format ({status})");
                let format = CFRetained::from_raw(
                    NonNull::new(raw.cast_mut()).context("Missing video format")?,
                );
                let mut timing = CMSampleTimingInfo {
                    duration: timestamp(duration, self.video.fps),
                    presentationTimeStamp: pts,
                    decodeTimeStamp: kCMTimeInvalid,
                };
                let mut sample = ptr::null_mut();
                let status = CMSampleBuffer::create_ready_with_image_buffer(
                    None,
                    pixel,
                    &format,
                    NonNull::from(&mut timing),
                    NonNull::from(&mut sample),
                );
                ensure!(status == 0, "Could not timestamp video ({status})");
                let sample =
                    CFRetained::from_raw(NonNull::new(sample).context("Missing video sample")?);
                self.input.appendSampleBuffer(&sample)
            };
            if !accepted {
                return Err(detail(self.writer.error(), "Couldn’t encode this frame"));
            }
            Ok(())
        })
    }

    pub(super) fn finish(self, frames: u64) -> Result<Track> {
        // Give the last sample a duration even for a one-frame recording.
        autoreleasepool(|_| unsafe {
            self.writer
                .endSessionAtSourceTime(timestamp(frames, self.video.fps));
            self.input.markAsFinished();
            if let Some(audio) = &self.audio {
                audio.input.markAsFinished();
            }
            let (tx, rx) = mpsc::channel();
            let done = RcBlock::new(move || {
                told(tx.send(()));
            });
            self.writer.finishWritingWithCompletionHandler(&done);
            rx.recv_timeout(Duration::from_secs(60))
                .context("MP4 finalization timed out")?;
            if self.writer.status() != AVAssetWriterStatus::Completed {
                return Err(detail(self.writer.error(), "Couldn’t finish the movie"));
            }
            Ok(Track {
                video: self.video,
                frames,
            })
        })
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            if self.writer.status() == AVAssetWriterStatus::Writing {
                self.writer.cancelWriting();
            }
        })
    }
}

struct Locked<'a> {
    pixel: &'a CVPixelBuffer,
    flags: CVPixelBufferLockFlags,
    base: *mut u8,
    pitch: usize,
}
impl<'a> Locked<'a> {
    fn new(pixel: &'a CVPixelBuffer, w: u32, h: u32, read: bool) -> Result<Self> {
        // SAFETY: callers own a retained, packed buffer and keep the guard
        // alive around every access. Drop always unlocks with the original mode.
        unsafe {
            ensure!(
                CVPixelBufferGetWidth(pixel) == w as usize
                    && CVPixelBufferGetHeight(pixel) == h as usize
                    && CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
                "Unexpected video frame format"
            );
            let flags = if read {
                CVPixelBufferLockFlags::ReadOnly
            } else {
                CVPixelBufferLockFlags::empty()
            };
            ensure!(
                CVPixelBufferLockBaseAddress(pixel, flags) == 0,
                "Couldn’t lock a video frame"
            );
            let lock = Self {
                pixel,
                flags,
                base: CVPixelBufferGetBaseAddress(pixel).cast(),
                pitch: CVPixelBufferGetBytesPerRow(pixel),
            };
            ensure!(
                !lock.base.is_null()
                    && lock.pitch >= w as usize * 4
                    && lock.pitch.saturating_mul(h as usize) <= CVPixelBufferGetDataSize(pixel),
                "Invalid video buffer"
            );
            Ok(lock)
        }
    }
}
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        unsafe {
            CVPixelBufferUnlockBaseAddress(self.pixel, self.flags);
        }
    }
}

#[derive(Clone)]
pub(super) struct Track {
    video: Video,
    frames: u64,
}

pub(super) struct Reader {
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderTrackOutput>,
    video: Video,
}

// SAFETY: a non-mutable asset track is transferred once from the public
// AVFoundation loading callback to the worker that requested it.
struct Loaded(Retained<AVAssetTrack>);
unsafe impl Send for Loaded {}

/// Call inside an autorelease pool.
fn load(path: &Path) -> Result<(Retained<AVURLAsset>, Retained<AVAssetTrack>)> {
    // SAFETY: the callback retains the first video track before Apple's
    // temporary array goes away.
    unsafe {
        let url = NSURL::from_file_path(path).context("Invalid recording path")?;
        let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
        let (tx, rx) = mpsc::channel();
        let loaded = RcBlock::new(
            move |tracks: *mut NSArray<AVAssetTrack>, err: *mut NSError| {
                let track = tracks
                    .as_ref()
                    .and_then(|t| t.firstObject())
                    .map(Loaded)
                    .ok_or_else(|| detail(Retained::retain(err), "No video track"));
                told(tx.send(track));
            },
        );
        asset.loadTracksWithMediaType_completionHandler(AVMediaTypeVideo.unwrap(), &loaded);
        let track = rx
            .recv_timeout(Duration::from_secs(10))
            .context("Opening video timed out")??
            .0;
        Ok((asset, track))
    }
}

impl Track {
    pub(super) fn recover(
        path: &Path,
        video: Video,
        active: impl Fn() -> bool,
    ) -> Result<(Self, Timeline)> {
        let mut track = Self { video, frames: 0 };
        let mut reader = track.open(path, 0, None)?;
        let timing = Timeline::scan(
            || {
                let sample = reader.sample()?;
                // SAFETY: the sample is retained while inspecting both times.
                let (pts, duration) = unsafe {
                    (
                        sample.presentation_time_stamp().seconds(),
                        sample.duration().seconds(),
                    )
                };
                ensure!(pts.is_finite() && pts >= 0., "Invalid frame timestamp");
                let ticks = |seconds: f64| (seconds * f64::from(video.fps)).round() as u64;
                Ok((
                    ticks(pts),
                    if duration.is_finite() {
                        ticks(duration)
                    } else {
                        1
                    },
                ))
            },
            active,
        )?;
        track.frames = timing.frames();
        Ok((track, timing))
    }

    /// A movie that is still being written.
    pub(super) fn growing(video: Video, frames: u64) -> Self {
        Self { video, frames }
    }

    /// The last picture that the file knows of.
    pub(super) fn reach(path: &Path, video: Video) -> Result<u64> {
        // SAFETY: the cursor only looks into the sample table of our own MP4.
        autoreleasepool(|_| unsafe {
            let (_asset, track) = load(path)?;
            let cursor = track
                .makeSampleCursorAtLastSampleInDecodeOrder()
                .context("Cannot find video samples")?;
            let at = cursor.presentationTimeStamp().seconds();
            Ok((at.max(0.) * f64::from(video.fps)).round() as u64)
        })
    }

    /// Whether one movie can have pictures of both.
    pub(super) fn fit((a, at): (&Self, &Path), (b, bt): (&Self, &Path)) -> Result<bool> {
        let format = |track: &Self, path| -> Result<CFRetained<CMFormatDescription>> {
            let first = track.open(path, 0, None)?.sample()?;
            // SAFETY: the format belongs to its retained first sample.
            unsafe { first.format_description() }.context("Missing video format")
        };
        Ok(formats::common(&format(a, at)?, &format(b, bt)?).is_some())
    }

    pub(super) fn join(
        parts: &[Part],
        dest: &Path,
        video: Video,
        frames: u64,
        audio_at: impl Fn(u64) -> Result<Option<Vec<crate::audio::Stereo>>>,
    ) -> Result<Option<Track>> {
        let mut readers = vec![];
        for part in parts {
            let mut reader = part.track.open(&part.path, part.start, None)?;
            let first = reader.sample()?;
            // SAFETY: the format belongs to its retained first sample.
            let format = unsafe { first.format_description() };
            let format = format.context("Missing video format")?;
            readers.push((reader, Some(first), format));
        }
        let mut formats = readers.iter().map(|(_, _, format)| format);
        let first = formats.next().context("Nothing to copy")?;
        let Some(format) = formats.try_fold(first, formats::common) else {
            return Ok(None);
        };
        let format = format.clone();
        // SAFETY: compressed video comes from our own completed movies.
        let mut writer = autoreleasepool(|_| unsafe {
            let input =
                AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings_sourceFormatHint(
                    AVMediaTypeVideo.unwrap(),
                    None,
                    Some(&format),
                );
            Writer::start(dest, video, false, input, None)
        })?;
        for (part, (reader, first, _)) in parts.iter().zip(&mut readers) {
            let out = part.spans[0].start;
            for span in &part.spans {
                let sample = match first.take() {
                    Some(first) => first,
                    None => reader.sample()?,
                };
                autoreleasepool(|_| unsafe {
                    ensure!(
                        sample
                            .presentation_time_stamp()
                            .compare(timestamp(part.start + span.start - out, video.fps))
                            == 0,
                        "Unexpected video timestamp"
                    );
                    let timing = CMSampleTimingInfo {
                        duration: timestamp(span.end - span.start, video.fps),
                        presentationTimeStamp: timestamp(span.start, video.fps),
                        decodeTimeStamp: kCMTimeInvalid,
                    };
                    let sample = formats::moved(&sample, &format, timing)?;
                    writer.wait_ready(&writer.input)?;
                    if !writer.input.appendSampleBuffer(&sample) {
                        return Err(detail(writer.writer.error(), "Couldn’t copy video"));
                    }
                    Ok(())
                })?;
                for n in span.clone() {
                    if let Some(pcm) = audio_at(n)? {
                        writer.write_audio(video.sample_at(n), &pcm)?;
                    }
                }
            }
        }
        writer.finish(frames).map(Some)
    }

    pub(super) fn video(&self) -> Video {
        self.video
    }

    /// The first picture from there on that needs no other.
    pub(super) fn next_keyframe(&self, path: &Path, tick: u64) -> Result<Option<u64>> {
        // SAFETY: the cursor only walks the sample table of our own MP4.
        autoreleasepool(|_| unsafe {
            let (_asset, track) = load(path)?;
            let cursor = track
                .makeSampleCursorWithPresentationTimeStamp(timestamp(tick, self.video.fps))
                .context("Cannot find video samples")?;
            loop {
                let at = cursor.presentationTimeStamp().seconds();
                let at = (at.max(0.) * f64::from(self.video.fps)).round() as u64;
                if at >= tick && cursor.currentSampleSyncInfo().sampleIsFullSync.as_bool() {
                    return Ok(Some(at));
                }
                if cursor.stepInDecodeOrderByCount(1) == 0 {
                    return Ok(None);
                }
            }
        })
    }

    pub(super) fn reader(&self, path: &Path, timing: &Timeline, index: usize) -> Result<Reader> {
        self.open(path, timing.span(index).start, Some(self.video))
    }

    /// The picture that decoding has to start with to reach `tick`.
    pub(super) fn keyframe(&self, path: &Path, tick: u64) -> Result<u64> {
        // SAFETY: the cursor only walks the sample table of our own MP4.
        autoreleasepool(|_| unsafe {
            let (_asset, track) = load(path)?;
            let cursor = track
                .makeSampleCursorWithPresentationTimeStamp(timestamp(tick, self.video.fps))
                .context("Cannot find video samples")?;
            while !cursor.currentSampleSyncInfo().sampleIsFullSync.as_bool() {
                if cursor.stepInDecodeOrderByCount(-1) == 0 {
                    break;
                }
            }
            let at = cursor.presentationTimeStamp().seconds();
            Ok((at.max(0.) * f64::from(self.video.fps)).round() as u64)
        })
    }

    /// The decoder scales each picture before we copy it.
    pub(super) fn small_reader(&self, path: &Path, part: Range<u64>, width: u32) -> Result<Reader> {
        let (w, h) = self.video.size();
        let width = width.min(w).next_multiple_of(2);
        let height = (u64::from(h) * u64::from(width) / u64::from(w)) as u32;
        let small = Video {
            area: crate::capture::Area::full(width, height.max(2).next_multiple_of(2)),
            ..self.video
        };
        let limited = Self {
            frames: part.end,
            ..*self
        };
        limited.open(path, part.start, Some(small))
    }

    /// Without `decode` the samples stay compressed.
    fn open(&self, path: &Path, at: u64, decode: Option<Video>) -> Result<Reader> {
        // SAFETY: the asset is a private MP4 and the reader retains its track.
        autoreleasepool(|_| unsafe {
            let (asset, track) = load(path)?;
            let reader = AVAssetReader::assetReaderWithAsset_error(&asset)
                .map_err(|e| detail(Some(e), "Couldn’t read the MP4"))?;
            let bgra = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
            let attributes = decode.map(|video| {
                let (w, h) = video.size();
                let (w, h) = (
                    NSNumber::numberWithUnsignedInt(w),
                    NSNumber::numberWithUnsignedInt(h),
                );
                settings(&[
                    (kCVPixelBufferPixelFormatTypeKey.as_ref(), &bgra),
                    (kCVPixelBufferWidthKey.as_ref(), &w),
                    (kCVPixelBufferHeightKey.as_ref(), &h),
                ])
            });
            let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                &track,
                attributes.as_deref(),
            );
            output.setAlwaysCopiesSampleData(false);
            ensure!(
                reader.canAddOutput(&output),
                "Cannot decode this video format"
            );
            reader.addOutput(&output);
            if self.frames > 0 {
                reader.setTimeRange(CMTimeRange {
                    start: timestamp(at, self.video.fps),
                    duration: timestamp(self.frames - at, self.video.fps),
                });
            }
            if !reader.startReading() {
                return Err(detail(reader.error(), "Couldn’t start decoding video"));
            }
            Ok(Reader {
                reader,
                output,
                video: decode.unwrap_or(self.video),
            })
        })
    }
}

impl Reader {
    fn sample(&mut self) -> Result<Retained<CMSampleBuffer>> {
        // SAFETY: the reader has started and retains this output. Our
        // writer disables frame reordering, so sample order is frame order.
        autoreleasepool(|_| unsafe {
            // Compressed readers may deliver empty timing markers before
            // the first actual picture. They have no format or frame index.
            let sample = loop {
                let sample = self
                    .output
                    .copyNextSampleBuffer()
                    .ok_or_else(|| detail(self.reader.error(), "Missing video frame"))?;
                if sample.num_samples() > 0 {
                    break sample;
                }
            };
            Ok(sample)
        })
    }
    pub(super) fn skip(&mut self) -> Result<()> {
        self.sample().map(drop)
    }
    pub(super) fn read(&mut self, tick: u64) -> Result<Frame> {
        // SAFETY: the sample and its read lock outlive every source slice.
        autoreleasepool(|_| unsafe {
            let sample = self.sample()?;
            ensure!(
                sample
                    .presentation_time_stamp()
                    .compare(timestamp(tick, self.video.fps))
                    == 0,
                "Unexpected timestamp at frame {tick}"
            );
            let pixel = sample.image_buffer().context("Missing decoded image")?;
            let (w, h) = self.video.size();
            let lock = Locked::new(&pixel, w, h, true)?;
            let (w, h) = (self.video.area.w, self.video.area.h);
            let stride = w as usize * 4;
            let mut pixels = Vec::with_capacity(stride * h as usize);
            for y in 0..h as usize {
                pixels.extend_from_slice(std::slice::from_raw_parts(
                    lock.base.add(y * lock.pitch),
                    stride,
                ));
            }
            Ok(Frame {
                w,
                h,
                translucent: false,
                pixels: pixels.into(),
            })
        })
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            self.reader.cancelReading();
        })
    }
}
