//! Record two seconds of synthetic motion and tones without opening any devices.
use anyhow::{Context, Result, bail};
use snipbara_engine::errors::told;
use snipbara_engine::{
    AudioSources, FrameRate,
    capture::{Session, Source},
    media::{Control, Recording, RecordingEvent},
    note,
};
use std::{
    env, path,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

fn main() -> Result<()> {
    let destination = env::args_os().nth(1).context("Pass a new .mp4 file name")?;
    let destination = path::absolute(destination)?;
    let session = Session::start(Source::Sample, FrameRate::Fps60)?;
    let (tx, rx) = mpsc::channel();
    let ready = tx.clone();
    session.on_ready(move || {
        told(ready.send(()));
    });
    rx.recv_timeout(Duration::from_secs(5))?;
    let area = session.latest()?.context("No sample frame")?.rect();

    let wake = Arc::new(move || {
        told(tx.send(()));
    });
    let sources = AudioSources {
        microphone: true,
        system: true,
    };
    let file = destination.clone();
    let mut recording = Recording::start_with_audio(session, area, file, sources, wake)?;
    loop {
        rx.recv_timeout(Duration::from_secs(65))?;
        while let Some(event) = recording.poll() {
            match event {
                RecordingEvent::Started(_) => {
                    thread::sleep(Duration::from_secs(2));
                    recording.command(Control::Stop);
                }
                RecordingEvent::AudioOffline(_) | RecordingEvent::Preview(_) => {}
                RecordingEvent::Finished(result) => {
                    let clip = result?;
                    if let Some(warning) = clip.warning() {
                        note!("{warning}");
                    }
                    println!(
                        "Saved {} frames to {}",
                        clip.frames(),
                        destination.display()
                    );
                    return Ok(());
                }
                RecordingEvent::Cancelled => bail!("Recording cancelled"),
            }
        }
    }
}
