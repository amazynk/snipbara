//! Speech to text with [whisper.cpp](https://github.com/ggml-org/whisper.cpp),
//! for whoever has it. It is a program of its own that runs on this computer.
//! It gets a sound file and leaves the words beside it, so there is nothing to
//! link and nothing to download. What it hears never goes to its output, which
//! could end up in a log.
use super::Heard;
use crate::jobs::Work;
use anyhow::{Context, Result, ensure};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// The most accurate one first.
const MODELS: [&str; 6] = ["large-v3-turbo", "large", "medium", "small", "base", "tiny"];

#[derive(Clone, Debug, PartialEq)]
pub struct Whisper {
    program: PathBuf,
    model: PathBuf,
}

/// Ends with whoever waits for it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // It may be over already.
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

impl Whisper {
    /// Look where Homebrew, Linux packages and whisper.cpp itself put things.
    pub fn find() -> Option<Self> {
        let home = std::env::home_dir();
        let path = std::env::var_os("PATH").unwrap_or_default();
        // An app that wasn't started from a terminal knows a shorter path.
        let programs = std::env::split_paths(&path)
            .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
            .chain(home.iter().flat_map(|home| {
                [".local/bin", "whisper.cpp/build/bin"].map(|dir| home.join(dir))
            }));
        let models = home.iter().flat_map(|home| {
            [
                ".cache/whisper",
                ".cache/whisper.cpp",
                ".local/share/whisper.cpp",
                "whisper.cpp/models",
            ]
            .map(|dir| home.join(dir))
        });
        Self::among(programs, models)
    }

    fn among(
        mut programs: impl Iterator<Item = PathBuf>,
        models: impl Iterator<Item = PathBuf>,
    ) -> Option<Self> {
        let name = format!("whisper-cli{}", std::env::consts::EXE_SUFFIX);
        let program = programs.find_map(|dir| {
            let file = dir.join(&name);
            (dir.is_absolute() && file.is_file()).then_some(file)
        })?;
        let beside = program.parent().and_then(Path::parent);
        let beside = beside.map(|dir| dir.join("share/whisper-cpp"));
        let model = models
            .chain(beside)
            .filter_map(|dir| dir.read_dir().ok())
            .flat_map(|dir| dir.flatten().map(|entry| entry.path()))
            .filter_map(|path| Some((rank(&path)?, path)))
            .min_by(|(a, _), (b, _)| a.cmp(b))?
            .1;
        Some(Self { program, model })
    }

    /// What is said in a WAV file.
    pub fn listen(&self, sound: &Path, work: &Work) -> Result<Vec<Heard>> {
        let folder = tempfile::tempdir()?;
        let words = folder.path().join("words");
        let mut command = Command::new(&self.program);
        command
            // One word at a time, without names for noises.
            .args(["-np", "-oj", "-sow", "-sns", "-ml", "1"])
            .args(["-l", if english(&self.model) { "en" } else { "auto" }])
            .arg("-m")
            .arg(&self.model)
            .arg("-of")
            .arg(&words)
            .arg("-f")
            .arg(sound)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut running = Running(command.spawn().context("Could not start Whisper")?);
        let status = loop {
            work.check()?;
            if let Some(status) = running.0.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        ensure!(status.success(), "Whisper stopped with {status}");
        let text = std::fs::read(words.with_extension("json"))
            .context("Whisper wrote nothing down. Its version may be too old")?;
        // It can split a letter between two words.
        read(&String::from_utf8_lossy(&text))
    }
}

/// Which model to take, the lowest first. Nothing for other files.
fn rank(path: &Path) -> Option<(usize, bool, Reverse<u64>)> {
    let name = path.file_name()?.to_str()?;
    let name = name.strip_prefix("ggml-")?.strip_suffix(".bin")?;
    let at = MODELS.iter().position(|model| name.starts_with(model))?;
    let info = path.metadata().ok()?;
    // One that knows every language is right for whoever speaks.
    info.is_file()
        .then(|| (at, english(path), Reverse(info.len())))
}

/// Some models only know English and say so in their name.
fn english(model: &Path) -> bool {
    let name = model.file_name().unwrap_or_default().to_string_lossy();
    name.split(['.', '-']).any(|part| part == "en")
}

fn read(json: &str) -> Result<Vec<Heard>> {
    #[derive(serde::Deserialize)]
    struct Answer {
        transcription: Vec<Part>,
    }
    #[derive(serde::Deserialize)]
    struct Part {
        offsets: Offsets,
        text: String,
    }
    #[derive(serde::Deserialize)]
    struct Offsets {
        from: f64,
        to: f64,
    }
    let answer: Answer = serde_json::from_str(json).context("Whisper wrote something else")?;
    let mut words: Vec<Heard> = vec![];
    let mut noise = false;
    for Part { offsets, text } in answer.transcription {
        // A space belongs to the word before it.
        if text.starts_with(char::is_whitespace)
            && let Some(last) = words.last_mut()
            && !last.text.ends_with(' ')
        {
            last.text.push(' ');
        }
        let text = text.trim();
        // [BLANK_AUDIO] and (soft music) are not words.
        noise |= text.starts_with(['[', '(']);
        let skip = noise || text.is_empty();
        noise &= !text.ends_with([']', ')']);
        if !skip {
            words.push(Heard {
                text: text.to_owned(),
                from: offsets.from / 1000.,
                until: offsets.to / 1000.,
            });
        }
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_model_beside_the_program_is_taken() {
        let root = tempfile::tempdir().unwrap();
        let [bin, models] = ["bin", "models"].map(|name| root.path().join(name));
        let find = || {
            let dirs = [root.path().join("missing"), bin.clone()];
            Whisper::among(dirs.into_iter(), [models.clone()].into_iter())
        };
        std::fs::create_dir(&bin).unwrap();
        std::fs::create_dir(&models).unwrap();
        let program = bin.join(format!("whisper-cli{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&program, "").unwrap();
        // Python has its own files in the same place, and tests come along.
        for name in [
            "base.en.pt",
            "for-tests-ggml-tiny.bin",
            "ggml-silero-v5.bin",
        ] {
            std::fs::write(models.join(name), "").unwrap();
        }
        assert_eq!(find(), None);
        for (name, only_english) in [
            ("ggml-tiny.en.bin", true),
            ("ggml-base.en.bin", true),
            ("ggml-base.bin", false),
            ("ggml-large-v3-turbo-q5_0.bin", false),
        ] {
            let model = models.join(name);
            std::fs::write(&model, "").unwrap();
            assert_eq!(english(&model), only_english);
            let program = program.clone();
            assert_eq!(find(), Some(Whisper { program, model }));
        }
    }

    #[test]
    fn noises_are_not_words_and_every_word_keeps_its_time() {
        let part = |from, to, text: &str| {
            format!(
                r#"{{"timestamps":{{}},"offsets":{{"from":{from},"to":{to}}},"text":"{text}"}}"#
            )
        };
        let parts = [
            part(0, 0, ""),
            part(0, 900, " [BLANK_AUDIO]"),
            part(1000, 1300, " It"),
            part(1300, 1500, "’s"),
            part(1500, 1900, " here."),
            part(2000, 2100, " (soft"),
            part(2100, 2400, " music)"),
            part(2500, 2800, " Look!"),
        ];
        let json = format!(r#"{{"model":{{}},"transcription":[{}]}}"#, parts.join(","));
        let words = read(&json).unwrap();
        let words: Vec<_> = words.iter().map(|w| (&*w.text, w.from, w.until)).collect();
        assert_eq!(
            words,
            [
                ("It", 1., 1.3),
                ("’s ", 1.3, 1.5),
                ("here. ", 1.5, 1.9),
                ("Look!", 2.5, 2.8),
            ]
        );
        assert!(read("{}").is_err());
    }
}
