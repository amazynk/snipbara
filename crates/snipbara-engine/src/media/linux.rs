//! Link the upstream OpenH264 codec on Linux. Snipbara writes the MP4
//! and uses the same sample offsets for editing and seeking.
#[path = "linux/mp4.rs"]
mod mp4;
use super::{Timeline, Video, timeline::Part, yuv};
use crate::capture::Frame;
use anyhow::{Context, Result, ensure};
use openh264_sys2::{self as avc, source::APILoader};
use std::{fs::File, path::Path, ptr, sync::Arc};

struct Encoder(*mut avc::ISVCEncoder);
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: WelsCreateSVCEncoder succeeded and we are the sole owner.
        unsafe {
            ((**self.0).Uninitialize.unwrap())(self.0);
            APILoader::WelsDestroySVCEncoder(self.0);
        }
    }
}

pub(super) struct Writer {
    encoder: Encoder,
    movie: mp4::Movie,
    video: Video,
    planes: Vec<u8>,
}
impl Writer {
    pub(super) fn new(path: &Path, video: Video, live: bool) -> Result<Self> {
        let (w, h) = video.size();
        ensure!(
            w >= 16 && h >= 16 && w.div_ceil(16) * h.div_ceil(16) <= 36864,
            "Choose an area between 16 × 16 and 4K for the Linux encoder"
        );
        let mut raw = ptr::null_mut();
        // SAFETY: all parameters point to local storage for synchronous calls.
        // The encoder owns the returned vtable until WelsDestroySVCEncoder.
        let encoder = unsafe {
            ensure!(
                APILoader::WelsCreateSVCEncoder(&mut raw) == 0 && !raw.is_null(),
                "H.264 encoder unavailable"
            );
            let encoder = Encoder(raw);
            let mut p = avc::SEncParamExt::default();
            ensure!(
                ((**raw).GetDefaultParams.unwrap())(raw, &mut p) == 0,
                "Missing H.264 configuration"
            );
            p.iUsageType = avc::SCREEN_CONTENT_REAL_TIME;
            p.iPicWidth = w as i32;
            p.iPicHeight = h as i32;
            p.iTargetBitrate = video.bitrate() as i32;
            // Keep text quality predictable. The recorder chooses which
            // pictures to send and accounts for their full duration.
            p.iRCMode = avc::RC_OFF_MODE;
            p.iSpatialLayerNum = 1;
            p.iTemporalLayerNum = 1;
            p.bEnableAdaptiveQuant = false;
            p.bEnableBackgroundDetection = false;
            p.bEnableFrameSkip = false;
            p.bEnableLongTermReference = false;
            p.fMaxFrameRate = video.fps as f32;
            p.uiIntraPeriod = video.fps;
            p.iComplexityMode = avc::LOW_COMPLEXITY;
            p.eSpsPpsIdStrategy = avc::CONSTANT_ID;
            let layer = &mut p.sSpatialLayers[0];
            layer.fFrameRate = p.fMaxFrameRate;
            layer.iVideoWidth = p.iPicWidth;
            layer.iVideoHeight = p.iPicHeight;
            layer.iSpatialBitrate = p.iTargetBitrate;
            layer.uiProfileIdc = avc::PRO_BASELINE;
            layer.iDLayerQp = if video.small { 26 } else { 20 };
            ensure!(
                ((**raw).InitializeExt.unwrap())(raw, &p) == 0,
                "OpenH264 rejected {w} × {h} pixels"
            );
            encoder
        };
        Ok(Self {
            encoder,
            movie: mp4::Movie::create(path, video.audio, live)?,
            video,
            planes: vec![0; yuv::len(video)],
        })
    }

    pub(super) fn write(&mut self, frame: &Frame, span: std::ops::Range<u64>) -> Result<()> {
        let n = span.start;
        yuv::encode::<false>(frame, self.video, &mut self.planes)?;
        let (w, h) = self.video.size();
        let luma = w as usize * h as usize;
        let (y, chroma) = self.planes.split_at_mut(luma);
        let (u, v) = chroma.split_at_mut(luma / 4);
        let picture = avc::SSourcePicture {
            iColorFormat: avc::videoFormatI420,
            iStride: [w as i32, w as i32 / 2, w as i32 / 2, 0],
            pData: [
                y.as_mut_ptr(),
                u.as_mut_ptr(),
                v.as_mut_ptr(),
                ptr::null_mut(),
            ],
            iPicWidth: w as i32,
            iPicHeight: h as i32,
            uiTimeStamp: (n * 1000 / u64::from(self.video.fps)) as i64,
            ..Default::default()
        };
        let mut result = avc::SFrameBSInfo::default();
        let raw = self.encoder.0;
        // SAFETY: EncodeFrame borrows I420 planes for this call. All layer
        // pointers are consumed before the next call can invalidate them.
        unsafe {
            ensure!(
                ((**raw).EncodeFrame.unwrap())(raw, &picture, &mut result) == 0
                    && result.eFrameType != avc::videoFrameTypeSkip,
                "OpenH264 couldn’t encode frame {n}"
            );
            let layers = result
                .sLayerInfo
                .get(..result.iLayerNum as usize)
                .context("Invalid AVC layer count")?;
            let mut remaining = usize::try_from(result.iFrameSizeInBytes)?;
            for layer in layers {
                if layer.iNalCount == 0 {
                    continue;
                }
                ensure!(
                    !layer.pNalLengthInByte.is_null()
                        && !layer.pBsBuf.is_null()
                        && (layer.iNalCount as usize) <= remaining / 4,
                    "Invalid AVC layer"
                );
                let lengths =
                    std::slice::from_raw_parts(layer.pNalLengthInByte, layer.iNalCount as usize);
                let mut data = layer.pBsBuf;
                for &len in lengths {
                    let size = usize::try_from(len)?;
                    remaining = remaining
                        .checked_sub(size)
                        .context("Invalid AVC payload size")?;
                    self.movie.nal(std::slice::from_raw_parts(data, size))?;
                    data = data.add(size);
                }
            }
        }
        self.movie.end_sample(
            result.eFrameType == avc::videoFrameTypeIDR,
            (span.end - n).try_into()?,
        )
    }
    pub(super) fn write_audio(&mut self, offset: u64, pcm: &[crate::audio::Stereo]) -> Result<()> {
        self.movie.write_audio(offset, pcm)
    }
    pub(super) fn finish(self, frames: u64) -> Result<Track> {
        Ok(Track {
            index: Arc::new(self.movie.finish(self.video, frames)?),
            video: self.video,
        })
    }
}

#[derive(Clone)]
pub(super) struct Track {
    index: Arc<mp4::Index>,
    video: Video,
}
pub(super) struct Reader {
    decoder: *mut avc::ISVCDecoder,
    file: File,
    track: Track,
    next: usize,
    packet: Vec<u8>,
}
impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: Reader owns one decoder for exactly its lifetime.
        unsafe {
            ((**self.decoder).Uninitialize.unwrap())(self.decoder);
            APILoader::WelsDestroyDecoder(self.decoder);
        }
    }
}
impl Track {
    pub(super) fn recover(
        path: &Path,
        video: Video,
        active: impl Fn() -> bool,
    ) -> Result<(Self, Timeline)> {
        let (index, timing) = mp4::Index::recover(path, active)?;
        Ok((
            Self {
                index: Arc::new(index),
                video,
            },
            timing,
        ))
    }

    /// Whether one movie can have pictures of both.
    pub(super) fn fit((a, _): (&Self, &Path), (b, _): (&Self, &Path)) -> Result<bool> {
        Ok(a.index.fits(&b.index))
    }

    pub(super) fn join(
        parts: &[Part],
        dest: &Path,
        video: Video,
        frames: u64,
        audio_at: impl Fn(u64) -> Result<Option<Vec<crate::audio::Stereo>>>,
    ) -> Result<Option<Track>> {
        if parts
            .array_windows()
            .any(|[a, b]| !a.track.index.fits(&b.track.index))
        {
            return Ok(None);
        }
        let mut movie = mp4::Movie::create(dest, video.audio, false)?;
        let mut packet = Vec::new();
        for part in parts {
            let index = &part.track.index;
            let mut source = File::open(&part.path)?;
            for (n, span) in (part.first..).zip(&part.spans) {
                let ticks = (span.end - span.start).try_into()?;
                movie.copy_video(index, &mut source, n, ticks, &mut packet)?;
                for n in span.clone() {
                    if let Some(pcm) = audio_at(n)? {
                        movie.write_audio(video.sample_at(n), &pcm)?;
                    }
                }
            }
        }
        Ok(Some(Track {
            index: Arc::new(movie.finish(video, frames)?),
            video,
        }))
    }

    pub(super) fn video(&self) -> Video {
        self.video
    }

    /// The first picture from there on that needs no other.
    pub(super) fn next_keyframe(&self, from: usize) -> Option<usize> {
        self.index.next_key(from)
    }

    pub(super) fn reader(&self, path: &Path, _timing: &Timeline, target: usize) -> Result<Reader> {
        let file = File::open(path)?;
        let mut decoder = ptr::null_mut();
        let next = self.index.preceding_key(target);
        // SAFETY: the decoder is local to the requesting worker. Its default
        // single-threaded mode returns each baseline picture in decoding order.
        let mut reader = unsafe {
            ensure!(
                APILoader::WelsCreateDecoder(&mut decoder) == 0 && !decoder.is_null(),
                "H.264 decoder unavailable"
            );
            let reader = Reader {
                decoder,
                file,
                track: self.clone(),
                next,
                packet: vec![],
            };
            let mut opts = avc::SDecodingParam::default();
            opts.sVideoProperty.eVideoBsType = avc::VIDEO_BITSTREAM_AVC;
            ensure!(
                ((**decoder).Initialize.unwrap())(decoder, &opts) == 0,
                "H.264 decoder initialization failed"
            );
            reader
        };
        while reader.next < target {
            reader.decode(false)?;
        }
        Ok(reader)
    }
}
impl Reader {
    pub(super) fn skip(&mut self) -> Result<()> {
        self.decode(false).map(drop)
    }
    pub(super) fn read(&mut self, _tick: u64) -> Result<Frame> {
        self.decode(true)?.context("Missing decoded frame")
    }
    fn decode(&mut self, keep: bool) -> Result<Option<Frame>> {
        self.track
            .index
            .read(&mut self.file, self.next, &mut self.packet)?;
        let mut output = avc::SBufferInfo::default();
        let mut planes = [ptr::null_mut(); 3];
        // SAFETY: all slices are bounded by the returned plane geometry and
        // consumed while this decoder exclusively owns the current picture.
        unsafe {
            let status = ((**self.decoder).DecodeFrameNoDelay.unwrap())(
                self.decoder,
                self.packet.as_ptr(),
                self.packet.len().try_into()?,
                planes.as_mut_ptr(),
                &mut output,
            );
            ensure!(
                status == 0 && output.iBufferStatus == 1,
                "Invalid video frame {} ({status})",
                self.next
            );
            self.next += 1;
            if !keep {
                return Ok(None);
            }
            let info = output.UsrData.sSystemBuffer;
            let (w, h) = self.track.video.size();
            ensure!(
                info.iWidth == w as i32
                    && info.iHeight == h as i32
                    && info.iFormat == avc::videoFormatI420,
                "Decoded format changed"
            );
            let (y, uv) = (
                usize::try_from(info.iStride[0])?,
                usize::try_from(info.iStride[1])?,
            );
            ensure!(
                planes.iter().all(|p| !p.is_null()) && y >= w as usize && uv >= w as usize / 2,
                "Invalid decoded plane"
            );
            let height = h as usize;
            let data = [
                std::slice::from_raw_parts(planes[0], y * height),
                std::slice::from_raw_parts(planes[1], uv * (height / 2)),
                std::slice::from_raw_parts(planes[2], uv * (height / 2)),
            ];
            yuv::decode::<false>(self.track.video, data, [y, uv, uv]).map(Some)
        }
    }
}
