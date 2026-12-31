//! On-device speech for explicit note transcription and recording searches.
//! The recording thread never depends on speech availability or permission.
use crate::{jobs::Work, speech::Heard};
use anyhow::{Context, Result, bail, ensure};
use block2::RcBlock;
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_foundation::{NSBundle, NSError, NSString, NSURL};
use objc2_speech::{
    SFSpeechRecognitionResult, SFSpeechRecognizer as Recognizer,
    SFSpeechRecognizerAuthorizationStatus as Permission, SFSpeechURLRecognitionRequest,
};
use snipbara_engine::errors::told;
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

fn wait<T>(rx: Receiver<T>, work: &Work, seconds: u64) -> Result<T> {
    let start = Instant::now();
    while work.wanted() {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(value) => return Ok(value),
            Err(RecvTimeoutError::Timeout) if start.elapsed().as_secs() < seconds => continue,
            _ => bail!("Speech recognition timed out"),
        }
    }
    bail!("Transcription cancelled")
}

fn authorize(work: &Work) -> Result<()> {
    // SAFETY: never ask TCC without a usage string (including cargo run).
    // Apple copies the callback, which owns only a thread-safe sender.
    unsafe {
        ensure!(
            NSBundle::mainBundle()
                .objectForInfoDictionaryKey(&NSString::from_str(
                    "NSSpeechRecognitionUsageDescription"
                ))
                .is_some(),
            "Open Snipbara.app to use on-device speech recognition"
        );
        let mut status = Recognizer::authorizationStatus();
        if status == Permission::NotDetermined {
            let (tx, rx) = mpsc::channel();
            let reply = RcBlock::new(move |permission: Permission| {
                told(tx.send(permission));
            });
            Recognizer::requestAuthorization(&reply);
            status = wait(rx, work, 120)?;
        }
        ensure!(
            status == Permission::Authorized,
            "Allow Snipbara under Privacy & Security → Speech Recognition"
        );
    }
    Ok(())
}

#[derive(Default)]
struct TranscriptData {
    text: String,
    timed: Vec<Heard>,
}

#[derive(Clone, Copy, PartialEq)]
enum Want {
    Text,
    /// Bare words to compare with a search.
    Words,
    /// Words the way people write them.
    Sentences,
}

fn recognize(
    recognizer: &Recognizer,
    file: &Path,
    work: &Work,
    want: Want,
) -> Result<TranscriptData> {
    let timed = want != Want::Text;
    let url = NSURL::from_file_path(file).context("Invalid audio segment")?;
    let (tx, rx) = mpsc::channel();
    // SAFETY: keep the input and task alive through the final callback.
    // The callback reads borrowed result objects only during invocation.
    unsafe {
        let request = SFSpeechURLRecognitionRequest::initWithURL(
            SFSpeechURLRecognitionRequest::alloc(),
            &url,
        );
        ensure!(
            recognizer.supportsOnDeviceRecognition(),
            "On-device speech unavailable for this language"
        );
        request.setRequiresOnDeviceRecognition(true);
        request.setShouldReportPartialResults(false);
        request.setAddsPunctuation(want == Want::Sentences);
        let reply = RcBlock::new(
            move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                if let Some(r) = result.as_ref().filter(|r| r.isFinal()) {
                    let best = r.bestTranscription();
                    let mut data = TranscriptData::default();
                    if timed {
                        let whole = best.formattedString();
                        let parts = best.segments().to_vec();
                        let starts = parts.iter().skip(1).map(|s| s.substringRange().location);
                        let ends = starts.chain([whole.length()]);
                        data.timed = parts
                            .iter()
                            .zip(ends)
                            .map(|(s, end)| {
                                let start = s.substringRange().location;
                                let text = if want == Want::Sentences && start < end {
                                    // Up to the next word, to keep the
                                    // punctuation and the space.
                                    whole.substringWithRange((start..end).into())
                                } else {
                                    s.substring()
                                };
                                Heard {
                                    text: text.to_string(),
                                    from: s.timestamp(),
                                    until: s.timestamp() + s.duration(),
                                }
                            })
                            .collect();
                    } else {
                        data.text = best.formattedString().to_string();
                    }
                    told(tx.send(Ok(data)));
                } else if let Some(e) = error.as_ref() {
                    // A silent interval is normal during recording search.
                    if timed
                        && e.code() == 1110
                        && e.domain().to_string() == "kAFAssistantErrorDomain"
                    {
                        told(tx.send(Ok(TranscriptData::default())));
                        return;
                    }
                    told(tx.send(Err(anyhow::anyhow!("{}", e.localizedDescription()))));
                }
            },
        );
        let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &reply);
        let result = wait(rx, work, 45);
        if result.is_err() {
            task.cancel();
        }
        result?
    }
}

fn recognizer(work: &Work) -> Result<objc2::rc::Retained<Recognizer>> {
    authorize(work)?;
    // SAFETY: the default recognizer and its requests stay on this worker.
    let recognizer = unsafe { Recognizer::init(Recognizer::alloc()) }
        .context("Speech unavailable for this language")?;
    ensure!(
        unsafe { recognizer.isAvailable() && recognizer.supportsOnDeviceRecognition() },
        "On-device speech unavailable for this language"
    );
    Ok(recognizer)
}

pub struct Search(objc2::rc::Retained<Recognizer>);
impl Search {
    pub fn start(work: &Work) -> Result<Self> {
        autoreleasepool(|_| recognizer(work).map(Self))
    }
    pub fn words(&self, file: &Path, work: &Work) -> Result<Vec<Heard>> {
        autoreleasepool(|_| Ok(recognize(&self.0, file, work, Want::Words)?.timed))
    }
    pub fn sentences(&self, file: &Path, work: &Work) -> Result<Vec<Heard>> {
        autoreleasepool(|_| Ok(recognize(&self.0, file, work, Want::Sentences)?.timed))
    }
    pub fn text(&self, file: &Path, work: &Work) -> Result<String> {
        autoreleasepool(|_| Ok(recognize(&self.0, file, work, Want::Text)?.text))
    }
}
