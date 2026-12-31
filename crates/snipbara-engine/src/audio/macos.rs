//! ScreenCaptureKit delivers system sound on the screen stream. A separate
//! Core Audio queue captures the microphone on macOS 13 and newer.
use super::{Input, Output, RATE, Stereo, sample_time};
use crate::errors::told;
use crate::jobs::Work;
use anyhow::{Context, Result, ensure};
use block2::RcBlock;
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::Bool,
};
use objc2_audio_toolbox::*;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio_types::*;
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::*;
use objc2_foundation::{NSBundle, NSString};
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(crate) fn format(channels: u32) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: f64::from(RATE),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 2 * channels,
        mFramesPerPacket: 1,
        mBytesPerFrame: 2 * channels,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 16,
        mReserved: 0,
    }
}

fn host_time(pts: CMTime, count: usize) -> Instant {
    // SAFETY: ScreenCaptureKit and Core Audio both timestamp in host time.
    let offset = unsafe { pts.subtract(CMClock::host_time_clock().time()).seconds() };
    let now = Instant::now();
    if !offset.is_finite() || offset.abs() > 10. {
        return now - sample_time(count as u64);
    }
    if offset >= 0. {
        now + Duration::from_secs_f64(offset)
    } else {
        now - Duration::from_secs_f64(-offset)
    }
}

pub(crate) fn system_packet(sample: &CMSampleBuffer, input: &Input) -> Result<()> {
    // SAFETY: the sample owns the format and audio bytes. Copy the data
    // before returning from the ScreenCaptureKit callback.
    unsafe {
        let count = usize::try_from(sample.num_samples())?;
        if count == 0 {
            return Ok(());
        }
        let pts = host_time(sample.presentation_time_stamp(), count);
        let desc = sample
            .format_description()
            .context("Missing system sound format")?;
        let fmt = CMAudioFormatDescriptionGetStreamBasicDescription(&desc)
            .as_ref()
            .context("Missing PCM format")?;
        let channels = fmt.mChannelsPerFrame as usize;
        ensure!(
            count <= RATE as usize
                && (1..=2).contains(&channels)
                && fmt.mFormatID == kAudioFormatLinearPCM
                && fmt.mFormatFlags & kAudioFormatFlagIsFloat != 0
                && fmt.mBitsPerChannel == 32
                && fmt.mSampleRate == f64::from(RATE),
            "Unexpected ScreenCaptureKit sound format"
        );
        // AudioBufferList ends in a flexible array. Allocate enough entries
        // for both planes so that Core Media can handle per-plane padding.
        #[repr(C)]
        struct StereoList {
            count: u32,
            buffers: [AudioBuffer; 2],
        }
        let planar = fmt.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0;
        let planes = if planar { channels } else { 1 };
        let stride = if planar { 1 } else { channels };
        let mut floats = vec![0f32; count * channels];
        let mut list = StereoList {
            count: planes as u32,
            buffers: std::array::from_fn(|n| AudioBuffer {
                mNumberChannels: stride as u32,
                mDataByteSize: (count * stride * 4) as u32,
                mData: if n < planes {
                    floats.as_mut_ptr().add(n * count).cast()
                } else {
                    ptr::null_mut()
                },
            }),
        };
        ensure!(
            sample.copy_pcm_data_into_audio_buffer_list(
                0,
                count as i32,
                NonNull::from(&mut list).cast()
            ) == 0,
            "Could not read system sound"
        );
        let pcm = (0..count)
            .map(|i| {
                std::array::from_fn(|c| {
                    let channel = c.min(channels - 1);
                    let at = if planar {
                        i + channel * count
                    } else {
                        i * channels + channel
                    };
                    (floats[at] * 32768.) as i16
                })
            })
            .collect();
        input.submit(pts, pcm);
    }
    Ok(())
}

/// Whether this app may use the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    Refused,
    /// Nobody has been asked yet.
    Open,
}

/// Look the decision up without asking for it.
pub fn access() -> Access {
    autoreleasepool(|_| unsafe {
        let Some(media) = AVMediaTypeAudio else {
            return Access::Refused;
        };
        match AVCaptureDevice::authorizationStatusForMediaType(media) {
            AVAuthorizationStatus::Authorized => Access::Granted,
            AVAuthorizationStatus::NotDetermined => Access::Open,
            _ => Access::Refused,
        }
    })
}

/// Let macOS ask, and wait for the answer.
pub fn request(_: &Work) -> Result<bool> {
    ask()
}

fn ask() -> Result<bool> {
    autoreleasepool(|_| unsafe {
        let media = AVMediaTypeAudio.context("Audio permission is unavailable")?;
        ensure!(
            NSBundle::mainBundle()
                .objectForInfoDictionaryKey(&NSString::from_str("NSMicrophoneUsageDescription"))
                .is_some(),
            "Open Snipbara.app to request microphone access"
        );
        let (tx, rx) = mpsc::channel();
        let callback = RcBlock::new(move |ok: Bool| {
            told(tx.send(ok.as_bool()));
        });
        AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &callback);
        Ok(rx.recv_timeout(Duration::from_secs(85))?)
    })
}

/// A microphone that is connected.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Microphone {
    /// Stays the same when it is connected again.
    pub id: String,
    pub name: String,
}

/// Looking at the list doesn't open any of them.
pub fn list() -> Vec<Microphone> {
    autoreleasepool(|_| unsafe {
        let Some(media) = AVMediaTypeAudio else {
            return vec![];
        };
        #[expect(
            deprecated,
            reason = "The replacement needs macOS 14 to find all of them"
        )]
        let devices = AVCaptureDevice::devicesWithMediaType(media);
        let one = |d: Retained<AVCaptureDevice>| Microphone {
            id: d.uniqueID().to_string(),
            name: d.localizedName().to_string(),
        };
        devices.to_vec().into_iter().map(one).collect()
    })
}

fn connected(id: &str) -> bool {
    autoreleasepool(|_| unsafe {
        AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id))
            .is_some_and(|d| d.isConnected())
    })
}

fn authorize() -> Result<()> {
    let allowed = match access() {
        Access::Granted => true,
        Access::Refused => false,
        // Each input has a thread of its own.
        Access::Open => ask()?,
    };
    ensure!(
        allowed,
        "Allow Snipbara in Privacy & Security → Microphone or turn off the mic"
    );
    Ok(())
}

struct Queue(AudioQueueRef);
impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: synchronous disposal quiesces callbacks before their
        // borrowed context goes out of scope on the owning worker.
        unsafe {
            AudioQueueDispose(self.0, true);
        }
    }
}

impl Queue {
    fn buffer(&self, bytes: u32) -> Result<AudioQueueBufferRef> {
        let mut buf = ptr::null_mut();
        unsafe {
            check(AudioQueueAllocateBuffer(
                self.0,
                bytes,
                NonNull::from(&mut buf),
            ))?;
        }
        Ok(buf)
    }
    fn start(&self) -> Result<()> {
        unsafe { check(AudioQueueStart(self.0, ptr::null())) }
    }
}
fn check(code: i32) -> Result<()> {
    ensure!(code == 0, "Core Audio returned {code}");
    Ok(())
}

unsafe extern "C-unwind" fn microphone(
    ctx: *mut c_void,
    queue: AudioQueueRef,
    buffer: AudioQueueBufferRef,
    time: NonNull<AudioTimeStamp>,
    _: u32,
    _: *const AudioStreamPacketDescription,
) {
    // SAFETY: the input queue borrows the worker's Input until disposal.
    // Core Audio supplies packed signed mono i16 at the requested rate.
    unsafe {
        let input = &*ctx.cast::<Input>();
        if input.stopped() {
            return;
        }
        let b = &*buffer;
        let n = b.mAudioDataByteSize as usize / 2;
        let stamp = time.as_ref();
        let at = if stamp.mFlags.contains(AudioTimeStampFlags::HostTimeValid) {
            host_time(
                CMClock::make_host_time_from_system_units(stamp.mHostTime),
                n,
            )
        } else {
            Instant::now() - sample_time(n as u64)
        };
        let data = std::slice::from_raw_parts(b.mAudioData.cast::<i16>().as_ptr(), n);
        input.submit(at, data.iter().map(|&v| [v, v]).collect());
        if let Err(e) = check(AudioQueueEnqueueBuffer(queue, buffer, 0, ptr::null())) {
            input.fail(e);
        }
    }
}

/// Core Audio's default endpoint ID changes even when the old device
/// remains connected and continues producing packets.
pub(crate) fn default_device(microphone: bool) -> Option<u32> {
    use objc2_core_audio::*;
    let mut property = AudioObjectPropertyAddress {
        mSelector: if microphone {
            kAudioHardwarePropertyDefaultInputDevice
        } else {
            kAudioHardwarePropertyDefaultOutputDevice
        },
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut id = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both properties return one AudioDeviceID (UInt32).
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as u32,
            NonNull::from(&mut property),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut id).cast(),
        )
    };
    (status == 0 && id != 0).then_some(id)
}

pub(super) fn capture(input: &Input, ready: &mpsc::Sender<Result<()>>) -> Result<()> {
    authorize()?;
    if input.stopped() {
        return Ok(());
    }
    let chosen = input.chosen.as_deref().filter(|id| connected(id));
    let usual = default_device(true);
    ensure!(
        chosen.is_some() || usual.is_some(),
        "No default microphone available"
    );
    let mut raw = ptr::null_mut();
    // SAFETY: input outlives the scoped queue and its default callback thread.
    let queue = unsafe {
        check(AudioQueueNewInput(
            NonNull::from(&mut format(1)),
            Some(microphone),
            ptr::from_ref(input).cast_mut().cast(),
            None,
            None,
            0,
            NonNull::from(&mut raw),
        ))?;
        let q = Queue(raw);
        if let Some(id) = chosen {
            let id = CFString::from_str(id);
            let name = CFRetained::as_ptr(&id);
            check(AudioQueueSetProperty(
                raw,
                kAudioQueueProperty_CurrentDevice,
                NonNull::from(&name).cast(),
                size_of_val(&name) as u32,
            ))?;
        }
        for _ in 0..4 {
            check(AudioQueueEnqueueBuffer(
                raw,
                q.buffer(480 * 2)?,
                0,
                ptr::null(),
            ))?;
        }
        q
    };
    queue.start()?;
    input.connected(ready);
    let mut check_at = Instant::now();
    while !input.stopped() {
        if Instant::now() >= check_at {
            match chosen {
                Some(id) => ensure!(connected(id), "The microphone was disconnected"),
                None => ensure!(default_device(true) == usual, "Default microphone changed"),
            }
            check_at = Instant::now() + Duration::from_millis(250);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

unsafe extern "C-unwind" fn returned(
    ctx: *mut c_void,
    _: AudioQueueRef,
    buffer: AudioQueueBufferRef,
) {
    // SAFETY: only the worker dereferences returned queue buffers, after the
    // callback transfers ownership and before disposing of the queue.
    let tx = unsafe { &*ctx.cast::<mpsc::Sender<usize>>() };
    told(tx.send(buffer.expose_provenance()));
}

pub(super) fn play(output: &mut Output) -> Result<()> {
    let (tx, rx) = mpsc::channel::<usize>();
    let mut raw = ptr::null_mut();
    unsafe {
        check(AudioQueueNewOutput(
            NonNull::from(&mut format(2)),
            Some(returned),
            ptr::from_ref(&tx).cast_mut().cast(),
            None,
            None,
            0,
            NonNull::from(&mut raw),
        ))?;
    }
    let queue = Queue(raw);
    for _ in 0..4 {
        tx.send(queue.buffer(480 * 4)?.expose_provenance())?;
    }
    let mut offset = 0;
    while !output.stopped() {
        let Ok(address) = rx.recv_timeout(Duration::from_millis(10)) else {
            continue;
        };
        let buffer = ptr::with_exposed_provenance_mut::<AudioQueueBuffer>(address);
        let frames = output.read(offset, 480)?;
        if frames.is_empty() {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        // SAFETY: the queue returned this buffer, which holds up to 480 frames.
        unsafe {
            ptr::copy_nonoverlapping(
                frames.as_ptr(),
                (*buffer).mAudioData.cast::<Stereo>().as_ptr(),
                frames.len(),
            );
            (*buffer).mAudioDataByteSize = (frames.len() * 4) as u32;
            check(AudioQueueEnqueueBuffer(raw, buffer, 0, ptr::null()))?;
        }
        if offset == 0 {
            queue.start()?;
            output.start();
        }
        offset += frames.len() as u64;
    }
    Ok(())
}
