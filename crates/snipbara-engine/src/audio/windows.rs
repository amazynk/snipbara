//! Shared-mode WASAPI endpoints. Windows converts each endpoint's native
//! sample format to the same PCM layout before the recording thread sees it.
use super::{Input, Output, RATE, Source, Stereo, sample_time};
use anyhow::{Context, Result, ensure};
use std::{
    ptr,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Media::Audio::*,
    System::{
        Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
};

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn default_endpoint(endpoint: EDataFlow) -> Result<(IMMDevice, Vec<u16>)> {
    // SAFETY: GetId transfers a NUL-terminated string allocated by COM.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(endpoint, eConsole)?;
        let raw = device.GetId()?;
        let id = raw.as_wide().to_owned();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok((device, id))
    }
}

fn open(device: &IMMDevice, loopback: bool) -> Result<IAudioClient> {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if loopback {
        flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
    }
    // SAFETY: the calling worker owns its apartment, all interfaces and the
    // stack format for the duration of the synchronous initialization.
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 500_000, 0, &format, None)?;
        Ok(client)
    }
}

struct Counter {
    origin: Instant,
    ticks: i128,
}
impl Counter {
    fn new() -> Result<Self> {
        let (mut freq, mut now) = (0, 0);
        unsafe {
            QueryPerformanceFrequency(&mut freq)?;
            QueryPerformanceCounter(&mut now)?;
        }
        let origin = Instant::now();
        ensure!(freq > 0, "No performance counter");
        Ok(Self {
            origin,
            ticks: i128::from(now) * 10_000_000 / i128::from(freq),
        })
    }
    // WASAPI returns the first sample's QPC position in 100 ns units.
    fn time(&self, position: u64) -> Option<Instant> {
        let delta = i128::from(position) - self.ticks;
        let dt = Duration::from_nanos(u64::try_from(delta.abs() * 100).ok()?);
        if delta >= 0 {
            self.origin.checked_add(dt)
        } else {
            self.origin.checked_sub(dt)
        }
    }
}

pub(super) fn capture(input: &Input, ready: &mpsc::Sender<Result<()>>) -> Result<()> {
    let _apartment = Apartment::new()?;
    let (flow, reason) = match input.source {
        Source::Microphone => (
            eCapture,
            "Check Windows microphone access and the default input",
        ),
        Source::System => (eRender, "Cannot open Windows system audio"),
    };
    let (device, id) = default_endpoint(flow).context(reason)?;
    let client = open(&device, flow == eRender).context(reason)?;
    let clock = Counter::new()?;
    // SAFETY: consume each buffer on its acquiring thread, copying only the
    // advertised samples before ReleaseBuffer. Silent packets may be null.
    unsafe {
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        input.connected(ready);
        let mut next_check = Instant::now();
        while !input.stopped() {
            if Instant::now() >= next_check {
                ensure!(
                    default_endpoint(flow)?.1 == id,
                    "Default audio device changed"
                );
                next_check = Instant::now() + Duration::from_millis(250);
            }
            if capture.GetNextPacketSize()? == 0 {
                thread::sleep(Duration::from_millis(3));
                continue;
            }
            let (mut data, mut frames, mut flags, mut position) = (ptr::null_mut(), 0, 0, 0);
            capture.GetBuffer(
                &mut data,
                &mut frames,
                &mut flags,
                None,
                Some(&mut position),
            )?;
            let at =
                if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0 && position != 0 {
                    clock.time(position).filter(|&t| {
                        let now = Instant::now();
                        t <= now + Duration::from_millis(100)
                            && now.saturating_duration_since(t) < Duration::from_secs(2)
                    })
                } else {
                    None
                }
                .unwrap_or_else(|| Instant::now() - sample_time(u64::from(frames)));
            let mut pcm = vec![[0i16; 2]; frames as usize];
            if !data.is_null() && flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                ptr::copy_nonoverlapping(data, pcm.as_mut_ptr().cast(), frames as usize * 4);
            }
            capture.ReleaseBuffer(frames)?;
            input.submit(at, pcm);
        }
        client.Stop()?;
    }
    Ok(())
}

pub(super) fn play(output: &mut Output) -> Result<()> {
    let _apartment = Apartment::new()?;
    let client = open(&default_endpoint(eRender)?.0, false)?;
    let mut offset = 0;
    // SAFETY: write at most the free frames in the requested stereo layout.
    unsafe {
        let render: IAudioRenderClient = client.GetService()?;
        let capacity = client.GetBufferSize()?;
        while !output.stopped() {
            let free = capacity.saturating_sub(client.GetCurrentPadding()?);
            if free != 0 {
                let pcm: Vec<Stereo> = output.read(offset, free as usize)?;
                if !pcm.is_empty() {
                    let count = pcm.len() as u32;
                    let dst = render.GetBuffer(count)?;
                    ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), dst, pcm.len() * 4);
                    render.ReleaseBuffer(count, 0)?;
                    if offset == 0 {
                        client.Start()?;
                        output.start();
                    }
                    offset += u64::from(count);
                }
            }
            thread::sleep(Duration::from_millis(3));
        }
        client.Stop()?;
    }
    Ok(())
}
