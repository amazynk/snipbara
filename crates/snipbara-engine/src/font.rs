//! Outlines of the system font for drawing without a system text engine.
use ab_glyph::{FontArc, FontRef, VariableFont};
use anyhow::Result;

/// One cut of the interface font. Fonts without these axes ignore them.
#[derive(Clone, Copy)]
pub struct Cut {
    pub weight: f32,
    /// The point size the letters are drawn for. Small text needs wider ones.
    pub optical: f32,
}

/// The semibold interface font, for labels on a picture.
pub fn system() -> Result<FontArc> {
    let [bold] = cuts([Cut {
        weight: 620.,
        optical: 28.,
    }])?;
    Ok(bold)
}

pub fn cuts<const N: usize>(cuts: [Cut; N]) -> Result<[FontArc; N]> {
    let files = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        r"C:\Windows\Fonts\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    for file in files {
        if let Ok(bytes) = std::fs::read(file)
            && let Some(fonts) = open(bytes, cuts)
        {
            return Ok(fonts);
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(out) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "sans-serif"])
        .output()
        && let Ok(bytes) = std::fs::read(String::from_utf8_lossy(&out.stdout).trim())
        && let Some(fonts) = open(bytes, cuts)
    {
        return Ok(fonts);
    }
    anyhow::bail!("Missing system font")
}

fn open<const N: usize>(bytes: Vec<u8>, cuts: [Cut; N]) -> Option<[FontArc; N]> {
    FontRef::try_from_slice(&bytes).ok()?;
    // Every cut reads the same bytes, and they are needed until the end.
    let bytes: &'static [u8] = bytes.leak();
    Some(cuts.map(|cut| {
        let mut font = FontRef::try_from_slice(bytes).expect("checked above");
        font.set_variation(b"wght", cut.weight);
        font.set_variation(b"opsz", cut.optical);
        FontArc::new(font)
    }))
}
