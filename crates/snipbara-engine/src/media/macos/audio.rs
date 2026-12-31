use super::{detail, settings, timestamp};
use crate::audio::{RATE, Stereo, macos::format};
use anyhow::{Context, Result, ensure};
use objc2::rc::Retained;
use objc2_av_foundation::{AVAssetWriter, AVAssetWriterInput, AVMediaTypeAudio};
use objc2_avf_audio::{AVEncoderBitRateKey, AVFormatIDKey, AVNumberOfChannelsKey, AVSampleRateKey};
use objc2_core_audio_types::kAudioFormatMPEG4AAC;
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionCreate, CMAudioSampleBufferCreateReadyWithPacketDescriptions,
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer,
};
use objc2_foundation::NSNumber;
use std::ptr::{self, NonNull};

pub(super) struct Audio {
    pub(super) input: Retained<AVAssetWriterInput>,
    pcm: CFRetained<CMFormatDescription>,
}

impl Audio {
    pub(super) fn attach(writer: &AVAssetWriter, live: bool) -> Result<Self> {
        // SAFETY: the writer is still unstarted. Its AAC input receives
        // 16-bit interleaved stereo as described by the retained format.
        unsafe {
            let codec = NSNumber::numberWithUnsignedInt(kAudioFormatMPEG4AAC);
            let rate = NSNumber::numberWithUnsignedInt(RATE);
            let channels = NSNumber::numberWithUnsignedInt(2);
            let bits = NSNumber::numberWithUnsignedInt(160000);
            let config = settings(&[
                (AVFormatIDKey.unwrap(), &codec),
                (AVSampleRateKey.unwrap(), &rate),
                (AVNumberOfChannelsKey.unwrap(), &channels),
                (AVEncoderBitRateKey.unwrap(), &bits),
            ]);
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(
                AVMediaTypeAudio.unwrap(),
                Some(&config),
            );
            input.setExpectsMediaDataInRealTime(live);
            ensure!(writer.canAddInput(&input), "AAC is unavailable");
            writer.addInput(&input);
            let mut raw = ptr::null();
            let status = CMAudioFormatDescriptionCreate(
                None,
                NonNull::from(&mut format(2)),
                0,
                ptr::null(),
                0,
                ptr::null(),
                None,
                NonNull::from(&mut raw),
            );
            ensure!(status == 0, "Invalid PCM description ({status})");
            let pcm =
                CFRetained::from_raw(NonNull::new(raw.cast_mut()).context("No PCM description")?);
            Ok(Self { input, pcm })
        }
    }

    pub(super) fn append(&self, writer: &AVAssetWriter, offset: u64, pcm: &[Stereo]) -> Result<()> {
        let bytes = std::mem::size_of_val(pcm);
        // SAFETY: Core Media allocates storage and copies the borrowed PCM
        // into it. AVFoundation can retain the sample after this call.
        unsafe {
            let mut raw = ptr::null_mut();
            let status = CMBlockBuffer::create_with_memory_block(
                None,
                ptr::null_mut(),
                bytes,
                None,
                ptr::null(),
                0,
                bytes,
                0,
                NonNull::from(&mut raw),
            );
            ensure!(
                status == 0,
                "Could not allocate the audio packet ({status})"
            );
            let data = CFRetained::from_raw(NonNull::new(raw).context("Empty audio packet")?);
            ensure!(
                CMBlockBuffer::replace_data_bytes(NonNull::from(pcm).cast(), &data, 0, bytes) == 0,
                "Could not copy the PCM packet"
            );
            let mut sample = ptr::null_mut();
            let status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(
                None,
                &data,
                &self.pcm,
                pcm.len() as isize,
                timestamp(offset, RATE),
                ptr::null(),
                NonNull::from(&mut sample),
            );
            ensure!(
                status == 0,
                "Could not timestamp the audio packet ({status})"
            );
            let sample = CFRetained::<CMSampleBuffer>::from_raw(
                NonNull::new(sample).context("Empty audio sample")?,
            );
            if !self.input.appendSampleBuffer(&sample) {
                return Err(detail(writer.error(), "Couldn’t encode audio"));
            }
        }
        Ok(())
    }
}
