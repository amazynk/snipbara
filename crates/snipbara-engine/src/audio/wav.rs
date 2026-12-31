//! Optional, lossless export of the individual sources. Normal video saves
//! and clipboard copies contain just the audible stereo mix.
use super::{AudioMix, RATE, Sound, Source, Splice, Stretch};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

impl Source {
    pub fn wav_name(self) -> &'static str {
        match self {
            Self::Microphone => "Microphone.wav",
            Self::System => "System.wav",
        }
    }
}

impl Sound {
    pub(crate) fn export_tracks(
        &self,
        mix: AudioMix,
        parts: &[Stretch],
        parent: &Path,
    ) -> Result<PathBuf> {
        ensure!(mix.audible(self.sources()), "All audio tracks are silent");
        let mut builder = tempfile::Builder::new();
        builder.prefix("Snipbara Audio ");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        // A fresh directory avoids overwriting old takes and removes
        // incomplete files if either track cannot be written.
        let folder = builder.tempdir_in(parent)?;
        for track in &*self.0 {
            let gain = i32::from(mix.level(track.source).gain());
            if gain == 0 {
                continue;
            }
            let name = track.source.wav_name();
            let mut out = BufWriter::new(File::create_new(folder.path().join(name))?);
            let mut splice = Splice::new(self.clone(), parts.iter().cloned());
            let length = splice.len();
            header(&mut out, length)?;
            let mut cursor = 0;
            while cursor < length {
                let pcm = splice.read(cursor, 8192, &|at, count| track.read(at, count))?;
                for &sample in pcm.as_flattened() {
                    let v = super::tracks::clamp(i32::from(sample) * gain / 100);
                    out.write_all(&v.to_le_bytes())?;
                }
                cursor += pcm.len() as u64;
            }
            out.flush()?;
        }
        Ok(folder.keep())
    }
}

fn header(out: &mut impl Write, samples: u64) -> Result<()> {
    let size = u32::try_from(samples * 4 + 36).context("Trim to less than 4 GiB per WAV track")?;
    out.write_all(b"RIFF")?;
    out.write_all(&size.to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?; // linear PCM
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(RATE * 4).to_le_bytes())?;
    out.write_all(&4u16.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&(size - 36).to_le_bytes())?;
    Ok(())
}
