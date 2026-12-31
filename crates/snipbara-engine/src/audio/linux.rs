//! Native PipeWire streams. The sink monitor and microphone use separate
//! input nodes. The session manager performs conversion to 48 kHz stereo.
use super::{Input, Output, RATE, Source, sample_time};
use anyhow::{Context, Result, bail, ensure};
use pipewire::{
    self as pw,
    properties::properties,
    spa::{
        self,
        buffer::meta::MetaHeader,
        pod::{self, Pod},
        utils::Direction,
    },
    stream::{Stream, StreamFlags, StreamState},
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) fn capture(input: &Input, ready: &mpsc::Sender<Result<()>>) -> Result<()> {
    run(Endpoint::Capture(input.clone()), Some(ready))
}

pub(super) fn play(output: &mut Output) -> Result<()> {
    run(Endpoint::Playback(output.clone()), None)
}

#[derive(Clone)]
enum Endpoint {
    Capture(Input),
    Playback(Output),
}

impl Endpoint {
    fn stopped(&self) -> bool {
        match self {
            Self::Capture(i) => i.stopped(),
            Self::Playback(o) => o.stopped(),
        }
    }

    fn process(&self, stream: &Stream, offset: &mut u64) -> Result<()> {
        let Some(mut buffer) = stream.dequeue_buffer() else {
            return Ok(());
        };
        let pts = buffer.find_meta::<MetaHeader>().map(MetaHeader::pts);
        let requested = buffer.requested() as usize;
        let data = buffer
            .datas_mut()
            .first_mut()
            .context("Missing PipeWire audio buffer")?;
        match self {
            Self::Capture(input) => {
                let start = data.chunk().offset() as usize;
                let len = data.chunk().size() as usize;
                if len == 0 {
                    return Ok(());
                }
                ensure!(len.is_multiple_of(4), "Invalid PipeWire PCM size");
                let at = timestamp(stream, pts, len / 4);
                let bytes = data
                    .data()
                    .and_then(|b| b.get(start..start.saturating_add(len)))
                    .context("Invalid PipeWire audio layout")?;
                let pcm = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
                    .collect();
                input.submit(at, pcm);
            }
            Self::Playback(output) => {
                let dst = data.data().context("Missing PipeWire playback buffer")?;
                let count = (dst.len() / 4).min(if requested == 0 { 480 } else { requested });
                let frames = output.read(*offset, count)?;
                dst[..count * 4].fill(0);
                for (bytes, sample) in dst
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(frames.as_flattened())
                {
                    bytes.copy_from_slice(&sample.to_le_bytes());
                }
                *offset += frames.len() as u64;
                let chunk = data.chunk_mut();
                *chunk.offset_mut() = 0;
                *chunk.stride_mut() = 4;
                *chunk.size_mut() = (count * 4) as u32;
                output.start();
            }
        }
        Ok(())
    }
}

// PipeWire header PTS and graph time use Linux CLOCK_MONOTONIC. If a
// driver omits the header, derive the start from the graph's last cycle.
fn timestamp(stream: &Stream, pts: Option<i64>, count: usize) -> Instant {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let valid = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) == 0 };
    let now = Instant::now();
    let wall = ts.tv_sec * 1_000_000_000 + ts.tv_nsec;
    let map = |n: i64| {
        let age = wall.saturating_sub(n);
        (valid && (0..1_000_000_000).contains(&age)).then(|| now - Duration::from_nanos(age as u64))
    };
    if let Some(at) = pts.and_then(map) {
        return at;
    }
    let cycle = stream.time().ok().and_then(|t| map(t.now())).unwrap_or(now);
    cycle - sample_time(count as u64)
}

fn run(endpoint: Endpoint, ready: Option<&mpsc::Sender<Result<()>>>) -> Result<()> {
    pw::init();
    let event_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&event_loop, None)?;
    let core = context.connect_rc(None)?;
    let capture = matches!(endpoint, Endpoint::Capture(_));
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE=>"Audio",
        *pw::keys::MEDIA_CATEGORY=>if capture {"Capture"}else{"Playback"},
        *pw::keys::MEDIA_ROLE=>"Production",
        *pw::keys::NODE_LATENCY=>"480/48000",
    };
    if matches!(&endpoint,Endpoint::Capture(i) if i.source==Source::System) {
        props.insert(*pw::keys::STREAM_CAPTURE_SINK, "true");
    }
    if capture {
        // Keep the stream on the session manager's default route when
        // a headset is connected, removed, or changed during a take.
        props.insert("node.dont-reconnect", "false");
        props.insert("stream.follow-default-target", "true");
    }
    let stream = pw::stream::StreamBox::new(&core, "Snipbara audio", props)?;
    let process = endpoint.clone();
    let error = Rc::new(RefCell::new(None));
    let failed = error.clone();
    let _listener = stream
        .add_local_listener_with_user_data(0u64)
        .process(move |stream, offset| {
            if let Err(e) = process.process(stream, offset) {
                *failed.borrow_mut() = Some(e);
            }
        })
        .register()?;
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::S16LE);
    info.set_rate(RATE);
    info.set_channels(2);
    let mut position = info.position();
    position[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(position);
    let format = pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    let bytes = pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &pod::Value::Object(format),
    )?
    .0
    .into_inner();
    stream.connect(
        if capture {
            Direction::Input
        } else {
            Direction::Output
        },
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
        &mut [Pod::from_bytes(&bytes).context("Invalid PipeWire audio format")?],
    )?;
    let mut connected = false;
    let mut last_active = Instant::now();
    while !endpoint.stopped() {
        ensure!(
            event_loop
                .loop_()
                .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(10)))
                >= 0,
            "PipeWire audio disconnected"
        );
        if let Some(e) = error.borrow_mut().take() {
            return Err(e);
        }
        match stream.state() {
            StreamState::Streaming => {
                last_active = Instant::now();
                if !connected && let (Endpoint::Capture(input), Some(ready)) = (&endpoint, ready) {
                    input.connected(ready);
                }
                connected = true;
            }
            StreamState::Error(e) => bail!("PipeWire audio failed ({e})"),
            StreamState::Unconnected if connected => bail!("PipeWire audio disconnected"),
            _ => ensure!(
                last_active.elapsed() < Duration::from_secs(if connected { 1 } else { 5 }),
                "No PipeWire audio device is available"
            ),
        }
    }
    Ok(())
}
