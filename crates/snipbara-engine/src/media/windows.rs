//! Media Foundation MP4 writer and frame-accurate seek on a worker MTA.
use super::{Timeline, Video, timeline::Part, yuv};
use crate::capture::Frame;
use crate::errors::Note;
use anyhow::{Context, Result, ensure};
use std::{path::Path, ptr};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{
            COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, StructuredStorage::PROPVARIANT,
        },
    },
    core::{GUID, HSTRING, Interface},
};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SECOND: u64 = 10_000_000;
fn ticks(frame: u64, fps: u32) -> i64 {
    ((frame * SECOND + u64::from(fps) / 2) / u64::from(fps)) as i64
}
fn tick(time: i64, fps: u32) -> u64 {
    ((time.max(0) as u128 * u128::from(fps) + u128::from(SECOND / 2)) / u128::from(SECOND)) as u64
}
fn pair(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

struct Runtime;
impl Runtime {
    fn new() -> Result<Self> {
        // SAFETY: this thread exclusively owns its COM apartment. Each
        // successful startup is balanced after all COM interfaces are dropped.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            MFShutdown().or_note("Media Foundation goes on");
            CoUninitialize();
        }
    }
}

fn attributes() -> Result<IMFAttributes> {
    let mut attributes = None;
    unsafe {
        MFCreateAttributes(&mut attributes, 1)?;
        let attrs = attributes.context("Missing Media Foundation attributes")?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        Ok(attrs)
    }
}

fn format(video: Video, codec: GUID) -> Result<IMFMediaType> {
    let (w, h) = video.size();
    unsafe {
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media.SetGUID(&MF_MT_SUBTYPE, &codec)?;
        media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        media.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        media.SetUINT64(&MF_MT_FRAME_RATE, pair(video.fps, 1))?;
        media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        media.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
        if codec == MFVideoFormat_H264 {
            media.SetUINT32(&MF_MT_AVG_BITRATE, video.bitrate())?;
        } else {
            media.SetUINT32(&MF_MT_DEFAULT_STRIDE, w)?;
        }
        Ok(media)
    }
}

fn sound_format(aac: bool) -> Result<IMFMediaType> {
    use crate::audio::RATE;
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        ty.SetGUID(
            &MF_MT_SUBTYPE,
            if aac {
                &MFAudioFormat_AAC
            } else {
                &MFAudioFormat_PCM
            },
        )?;
        ty.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        ty.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if aac {
            ty.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 20_000)?;
            ty.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            ty.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        } else {
            ty.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            ty.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4)?;
        }
        Ok(ty)
    }
}

pub(super) struct Writer {
    sink: IMFSinkWriter,
    stream: u32,
    audio: Option<u32>,
    video: Video,
    _runtime: Runtime,
}

impl Writer {
    pub(super) fn new(path: &Path, video: Video, live: bool) -> Result<Self> {
        Self::start(path, video, None, live)
    }

    fn start(
        path: &Path,
        video: Video,
        compressed: Option<&IMFMediaType>,
        live: bool,
    ) -> Result<Self> {
        let runtime = Runtime::new()?;
        let url = HSTRING::from(path.as_os_str());
        // SAFETY: the path and media types are valid for the duration of each
        // synchronous call. The writer retains its own interface references.
        unsafe {
            let attrs = attributes()?;
            if live {
                // The explicit container overrides the .mp4 extension. A
                // process crash can leave the final fragment incomplete.
                attrs.SetGUID(
                    &MF_TRANSCODE_CONTAINERTYPE,
                    &MFTranscodeContainerType_FMPEG4,
                )?;
            }
            let sink = MFCreateSinkWriterFromURL(&url, None, &attrs)?;
            let stream = if let Some(h264) = compressed {
                sink.AddStream(h264)?
            } else {
                let h264 = format(video, MFVideoFormat_H264)?;
                if live {
                    h264.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, video.fps)?;
                }
                sink.AddStream(&h264)?
            };
            let audio = if video.audio {
                let index = sink.AddStream(&sound_format(true)?)?;
                sink.SetInputMediaType(index, &sound_format(false)?, None)
                    .context("Windows could not start an AAC encoder")?;
                Some(index)
            } else {
                None
            };
            if let Some(h264) = compressed {
                sink.SetInputMediaType(stream, h264, None)?;
            } else {
                sink.SetInputMediaType(stream, &format(video, MFVideoFormat_NV12)?, None)
                    .context("Windows could not start an H.264 encoder for this area")?;
            }
            sink.BeginWriting()?;
            Ok(Self {
                sink,
                stream,
                audio,
                video,
                _runtime: runtime,
            })
        }
    }
    pub(super) fn write(&mut self, frame: &Frame, span: std::ops::Range<u64>) -> Result<()> {
        let len = yuv::len(self.video);
        // SAFETY: this fresh allocation has exactly len writable bytes. No
        // slice survives Unlock and the sample retains the buffer while in use.
        unsafe {
            let buffer = MFCreateMemoryBuffer(len.try_into()?)?;
            let mut ptr = ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            let encoded =
                yuv::encode::<true>(frame, self.video, std::slice::from_raw_parts_mut(ptr, len));
            buffer.Unlock()?;
            encoded?;
            buffer.SetCurrentLength(len as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let t = ticks(span.start, self.video.fps);
            sample.SetSampleTime(t)?;
            sample.SetSampleDuration(ticks(span.end, self.video.fps) - t)?;
            self.sink.WriteSample(self.stream, &sample)?;
        }
        Ok(())
    }
    pub(super) fn write_audio(&mut self, offset: u64, pcm: &[crate::audio::Stereo]) -> Result<()> {
        use crate::audio::RATE;
        let stream = self.audio.context("Missing audio stream")?;
        let len = std::mem::size_of_val(pcm);
        // SAFETY: the sample owns a new IMFMediaBuffer. PCM is contiguous
        // little-endian stereo and the mapping is released before submission.
        unsafe {
            let buffer = MFCreateMemoryBuffer(len.try_into()?)?;
            let mut dst = ptr::null_mut();
            buffer.Lock(&mut dst, None, None)?;
            ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), dst, len);
            buffer.Unlock()?;
            buffer.SetCurrentLength(len as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let t = ticks(offset, RATE);
            sample.SetSampleTime(t)?;
            sample.SetSampleDuration(ticks(offset + pcm.len() as u64, RATE) - t)?;
            self.sink.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    pub(super) fn finish(self, _frames: u64) -> Result<Track> {
        unsafe {
            self.sink.Finalize()?;
        }
        Ok(Track(self.video))
    }
}

#[derive(Clone)]
pub(super) struct Track(Video);
pub(super) struct Reader {
    source: IMFSourceReader,
    video: Video,
    scratch: Vec<u8>,
    _runtime: Runtime,
}

fn video_source(path: &Path) -> Result<IMFSourceReader> {
    // SAFETY: the caller owns a Media Foundation runtime. Select only
    // the video stream, even when replacing audio with complete silence.
    let url = HSTRING::from(path.as_os_str());
    unsafe {
        let source = MFCreateSourceReaderFromURL(&url, &attributes()?)?;
        source.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        source.SetStreamSelection(STREAM, true)?;
        Ok(source)
    }
}

impl Track {
    pub(super) fn recover(
        path: &Path,
        video: Video,
        active: impl Fn() -> bool,
    ) -> Result<(Self, Timeline)> {
        let _runtime = Runtime::new()?;
        let source = video_source(path)?;
        // SAFETY: the synchronous reader retains its native compressed type.
        unsafe {
            let native = source.GetNativeMediaType(STREAM, 0)?;
            source.SetCurrentMediaType(STREAM, None, &native)?;
        }
        let timing = Timeline::scan(
            || {
                let (sample, time) = next_sample(&source)?;
                // SAFETY: the reader owns a valid compressed sample on this thread.
                ensure!(
                    unsafe { sample.GetTotalLength()? } > 0,
                    "Incomplete video sample"
                );
                let duration = unsafe { sample.GetSampleDuration() }.unwrap_or(0);
                Ok((tick(time, video.fps), tick(duration, video.fps)))
            },
            active,
        )?;
        Ok((Self(video), timing))
    }

    /// Only whole recordings are copied here, so there is one part.
    pub(super) fn join(
        parts: &[Part],
        dest: &Path,
        video: Video,
        frames: u64,
        audio_at: impl Fn(u64) -> Result<Option<Vec<crate::audio::Stereo>>>,
    ) -> Result<Option<Track>> {
        let [Part { path, spans, .. }] = parts else {
            return Ok(None);
        };
        let _runtime = Runtime::new()?;
        let source = video_source(path)?;
        // SAFETY: matching compressed media types keep the sequence header,
        // timestamps and keyframe information on our original H.264 samples.
        unsafe {
            let native = source.GetNativeMediaType(STREAM, 0)?;
            ensure!(
                native.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_H264,
                "Expected H.264"
            );
            source.SetCurrentMediaType(STREAM, None, &native)?;
            let mut writer = Writer::start(dest, video, Some(&native), false)?;
            for span in spans {
                let (sample, time) = next_sample(&source)?;
                ensure!(
                    tick(time, video.fps) == span.start,
                    "Unexpected video timestamp"
                );
                sample
                    .SetSampleDuration(ticks(span.end, video.fps) - ticks(span.start, video.fps))?;
                writer.sink.WriteSample(writer.stream, &sample)?;
                for n in span.clone() {
                    if let Some(pcm) = audio_at(n)? {
                        writer.write_audio(video.sample_at(n), &pcm)?;
                    }
                }
            }
            writer.finish(frames).map(Some)
        }
    }

    pub(super) fn reader(&self, path: &Path, timing: &Timeline, index: usize) -> Result<Reader> {
        let at = timing.span(index).start;
        let runtime = Runtime::new()?;
        let source = video_source(path)?;
        unsafe {
            let raw = MFCreateMediaType()?;
            raw.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            raw.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            source.SetCurrentMediaType(STREAM, None, &raw)?;
            if at != 0 {
                // Seek slightly earlier so timestamp rounding cannot land on
                // the following keyframe. Discard preroll by presentation time.
                let position = PROPVARIANT::from(ticks(at, self.0.fps) - 1);
                source.SetCurrentPosition(&GUID::zeroed(), &position)?;
            }
            Ok(Reader {
                source,
                video: self.0,
                scratch: vec![],
                _runtime: runtime,
            })
        }
    }
}

fn next_sample(source: &IMFSourceReader) -> Result<(IMFSample, i64)> {
    // SAFETY: this synchronous source only borrows local out parameters.
    loop {
        let (mut flags, mut time, mut sample) = (0, 0, None);
        unsafe {
            source.ReadSample(
                STREAM,
                0,
                None,
                Some(&mut flags),
                Some(&mut time),
                Some(&mut sample),
            )?;
        }
        ensure!(
            flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0,
            "Video read failed"
        );
        if let Some(sample) = sample {
            return Ok((sample, time));
        }
        ensure!(
            flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0,
            "Unexpected end of video"
        );
    }
}

impl Reader {
    /// Reading passes over everything before the expected picture.
    pub(super) fn skip(&mut self) -> Result<()> {
        Ok(())
    }
    pub(super) fn read(&mut self, expected: u64) -> Result<Frame> {
        // SAFETY: synchronous mode uses local out parameters and the worker
        // owns both the sample and its CPU mapping until copying completes.
        unsafe {
            loop {
                let (sample, time) = next_sample(&self.source)?;
                let index = tick(time, self.video.fps);
                if index < expected {
                    continue;
                }
                ensure!(index == expected, "Decoder skipped a selected frame");
                let buffer = sample.ConvertToContiguousBuffer()?;
                if let Ok(surface) = buffer.cast::<IMF2DBuffer>() {
                    let length = surface.GetContiguousLength()? as usize;
                    self.scratch.resize(length, 0);
                    surface.ContiguousCopyTo(&mut self.scratch)?;
                } else {
                    let (mut ptr, mut size) = (ptr::null_mut(), 0);
                    buffer.Lock(&mut ptr, None, Some(&mut size))?;
                    self.scratch.clear();
                    self.scratch
                        .extend_from_slice(std::slice::from_raw_parts(ptr, size as usize));
                    buffer.Unlock()?;
                }
                // The decoder works in blocks of 16. A video with 1080 rows
                // comes with 1088, and the colors begin after the last of them.
                let now = self.source.GetCurrentMediaType(STREAM)?;
                let wide = (now.GetUINT64(&MF_MT_FRAME_SIZE)? >> 32) as usize;
                let rows = self.scratch.len() * 2 / (wide * 3).max(1);
                ensure!(
                    rows * wide * 3 / 2 == self.scratch.len(),
                    "Unexpected NV12 layout"
                );
                let (luma, uv) = self.scratch.split_at(rows * wide);
                return yuv::decode::<true>(self.video, [luma, uv, &[]], [wide, wide, 0]);
            }
        }
    }
}
