//! A question or an error on top of everything else.
use super::{sound::lines, *};

impl Controls {
    pub fn confirm(
        &mut self,
        c: &mut Canvas,
        recovery: bool,
        unsaved_notes: bool,
        preserve_take: bool,
        kept: bool,
    ) {
        self.clear(c);
        let t = c.theme;
        let (w, h) = c.size();
        c.fill(rect(0., 0., w, h), 0., 0x00000073);
        let card = rect(w / 2. - 190., h / 2. - 74., 380., 148.);
        c.shadow(card, 14., 30., 10., t.shadow);
        c.fill(card, 14., if t.dark { 0x2a2b2fff } else { t.raised });
        c.border(card, 14., 1., t.line);
        let title = if preserve_take {
            "Close this recording?"
        } else if kept {
            "Discard your edits?"
        } else if recovery {
            "Delete this recording?"
        } else {
            "Discard this capture?"
        };
        let room = card.w - 44.;
        c.text(
            title,
            line((card.x + 22., card.y + 32.), room),
            bold(17.),
            t.ink,
        );
        let detail = if preserve_take {
            "The original recording and its marks stay."
        } else if kept {
            "The original stays in Recent Captures."
        } else if recovery {
            "This deletes its video, sound and marks for good."
        } else if unsaved_notes {
            "Your review has marks you haven’t saved."
        } else {
            "You haven’t saved it yet."
        };
        c.text(
            detail,
            line((card.x + 22., card.y + 59.), room),
            BODY,
            t.sub,
        );
        let y = card.bottom() - 50.;
        let label = (None, if preserve_take { "Close" } else { "Discard" });
        let wide = Self::wide(c, label).max(84.);
        let last = rect(card.right() - 20. - wide, y, wide, 32.);
        self.button(c, last, Discard, label, Tone::Danger, true);
        let label = if recovery {
            "Keep for Later"
        } else {
            "Keep Editing"
        };
        let label = (None, label);
        let wide = Self::wide(c, label);
        let r = rect(last.x - 8. - wide, y, wide, 32.);
        self.button(c, r, Keep, label, Tone::Plain, true);
    }

    pub fn error(&mut self, c: &mut Canvas, msg: &str) {
        let t = c.theme;
        let (w, h) = c.size();
        let message = msg.split_whitespace().collect::<Vec<_>>().join(" ");
        let space = w - 90.;
        let rows = lines(c, &message, space, BODY, 2);
        let banner = rect(12., h - 62., w - 24., 50.);
        c.shadow(banner, 10., 16., 4., t.shadow);
        c.fill(banner, 10., t.raised);
        c.fill(banner, 10., t.alarm_tint);
        c.icon(
            Icon::Warning,
            rect(banner.x + 12., banner.y, 18., banner.h),
            18.,
            t.alarm,
        );
        let y = banner.mid().1 - 9. * (rows.len() as f32 - 1.);
        for (i, part) in rows.into_iter().enumerate() {
            let at = (banner.x + 42., y + 18. * i as f32);
            c.cut(&message[part], line(at, space), BODY, t.ink);
        }
        c.icon(
            Icon::Close,
            rect(banner.right() - 30., banner.y, 18., banner.h),
            14.,
            t.sub,
        );
    }
}
