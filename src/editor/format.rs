//! Choose the file type, size and quality. Each choice is one undo step.
use super::{Editor, Tool};
use snipbara_engine::media::Size;

/// A comfortable width for reading a GIF in a chat.
pub const GIF: Size = Size::Within(1280);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Show or hide the options.
    Open,
    Gif(bool),
    Jpg(bool),
    Size(Size),
    Small,
}

impl Editor {
    /// Sizes that differ from the picture as it is.
    pub fn sizes(&self) -> impl Iterator<Item = (Size, &'static str)> {
        let (w, h) = self.edit.natural();
        let fixed = [
            (Size::Within(1920), "1920"),
            (Size::Within(1280), "1280"),
            (Size::Within(800), "800"),
        ];
        let video = self.fps > 0;
        [(Size::Full, "Full")]
            .into_iter()
            .chain((!video).then_some((Size::ThreeQuarters, "¾")))
            .chain((!video).then_some((Size::Half, "Half")))
            .chain(
                fixed.into_iter().filter(move |(size, _)| {
                    video && matches!(size, Size::Within(n) if *n < w.max(h))
                }),
            )
    }

    pub fn format(&mut self, pick: Pick) {
        self.finish_typing();
        let before = self.edit.clone();
        let format = &mut self.edit.format;
        match pick {
            Pick::Open => {
                let open = self.tool == Tool::Format;
                self.clear_tools();
                if !open {
                    self.tool = Tool::Format;
                }
                return;
            }
            Pick::Gif(gif) => {
                if format.gif != gif {
                    format.size = match (gif, format.size) {
                        (true, Size::Full) => GIF,
                        (false, size) if size == GIF => Size::Full,
                        (_, size) => size,
                    };
                }
                format.gif = gif;
            }
            Pick::Jpg(jpg) => format.jpg = jpg,
            Pick::Size(size) => format.size = size,
            Pick::Small => format.small = !format.small,
        }
        self.remember(before);
    }
}
