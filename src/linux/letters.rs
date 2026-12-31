//! What someone types, on the keyboard they have. The window gets that from
//! winit. Whatever floats has only the numbers of the keys and the layout.
use anyhow::{Context, Result, ensure};
use std::{
    ffi::CString,
    fs::File,
    os::{fd::OwnedFd, unix::fs::FileExt},
};
use xkbcommon_dl::{
    XkbCommon, XkbCommonCompose, xkb_compose_compile_flags, xkb_compose_feed_result,
    xkb_compose_state, xkb_compose_state_flags, xkb_compose_status, xkb_context, xkb_context_flags,
    xkb_keymap_compile_flags, xkb_keymap_format, xkb_state, xkbcommon_compose_option,
    xkbcommon_option,
};

/// The layout, and which keys are held to change it.
pub struct Letters {
    lib: &'static XkbCommon,
    state: *mut xkb_state,
    accents: Option<Accents>,
}

/// An accent and then its letter, one key after the other.
struct Accents {
    lib: &'static XkbCommonCompose,
    state: *mut xkb_compose_state,
}

impl Accents {
    /// Every language has a list of them.
    fn new(context: *mut xkb_context) -> Option<Self> {
        let lib = xkbcommon_compose_option()?;
        let named = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(named);
        let locale = CString::new(locale.unwrap_or_else(|| "C".into())).ok()?;
        // SAFETY: the name ends with a zero, and the context is alive. The
        // state keeps the list.
        let state = unsafe {
            let list = (lib.xkb_compose_table_new_from_locale)(
                context,
                locale.as_ptr(),
                xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS,
            );
            if list.is_null() {
                return None;
            }
            let state = (lib.xkb_compose_state_new)(
                list,
                xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS,
            );
            (lib.xkb_compose_table_unref)(list);
            state
        };
        (!state.is_null()).then_some(Self { lib, state })
    }

    /// Whether this key is part of one, and the letter if it was the last.
    fn follow(&mut self, sign: u32) -> Option<Option<char>> {
        // SAFETY: the state is ours, and the text has as much room as it says.
        unsafe {
            let fed = (self.lib.xkb_compose_state_feed)(self.state, sign);
            if fed == xkb_compose_feed_result::XKB_COMPOSE_FEED_IGNORED {
                return Some(None);
            }
            match (self.lib.xkb_compose_state_get_status)(self.state) {
                xkb_compose_status::XKB_COMPOSE_NOTHING => None,
                xkb_compose_status::XKB_COMPOSE_COMPOSING => Some(None),
                xkb_compose_status::XKB_COMPOSE_CANCELLED => {
                    (self.lib.xkb_compose_state_reset)(self.state);
                    Some(None)
                }
                xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                    let mut text = [0_u8; 16];
                    let at = text.as_mut_ptr().cast();
                    let long = (self.lib.xkb_compose_state_get_utf8)(self.state, at, text.len());
                    (self.lib.xkb_compose_state_reset)(self.state);
                    let text = text.get(..usize::try_from(long).unwrap_or(0));
                    let text = text.and_then(|text| str::from_utf8(text).ok());
                    Some(text.and_then(|text| text.chars().next()))
                }
            }
        }
    }
}

impl Drop for Accents {
    fn drop(&mut self) {
        // SAFETY: nobody uses it any more.
        unsafe { (self.lib.xkb_compose_state_unref)(self.state) };
    }
}

impl Letters {
    /// The desktop sends the layout as a file.
    pub fn new(layout: OwnedFd, size: u32) -> Result<Self> {
        let mut text = vec![0; size as usize];
        // Every app gets the same file, and it remembers how far the last one
        // has read.
        File::from(layout).read_exact_at(&mut text, 0)?;
        ensure!(text.ends_with(&[0]), "The layout has no end");
        let lib = xkbcommon_option().context("No libxkbcommon")?;
        // SAFETY: the text ends with a zero. Every object here is either
        // checked or passed to a function that refuses null, and each one is
        // released once. The state keeps the layout, which keeps the context.
        let (state, accents) = unsafe {
            let context = (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            ensure!(!context.is_null(), "No keyboard");
            let layout = (lib.xkb_keymap_new_from_string)(
                context,
                text.as_ptr().cast(),
                xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            let accents = Accents::new(context);
            (lib.xkb_context_unref)(context);
            ensure!(!layout.is_null(), "A layout nobody can read");
            let state = (lib.xkb_state_new)(layout);
            (lib.xkb_keymap_unref)(layout);
            (state, accents)
        };
        ensure!(!state.is_null(), "No keyboard");
        Ok(Self {
            lib,
            state,
            accents,
        })
    }

    /// Which keys are held. With Control a letter would become a command from
    /// the time of teletypes, so that one is left out.
    pub fn hold(&mut self, pressed: u32, latched: u32, locked: u32, group: u32) {
        const CONTROL: u32 = 1 << 2;
        let pressed = pressed & !CONTROL;
        // SAFETY: the state is ours.
        unsafe {
            (self.lib.xkb_state_update_mask)(self.state, pressed, latched, locked, 0, 0, group)
        };
    }

    /// What this key writes now. Ask once for every press, because the one
    /// before can be an accent.
    pub fn letter(&mut self, key: u32) -> Option<char> {
        // SAFETY: the state is ours. Its numbers begin 8 later.
        let (letter, sign) = unsafe {
            (
                (self.lib.xkb_state_key_get_utf32)(self.state, key + 8),
                (self.lib.xkb_state_key_get_one_sym)(self.state, key + 8),
            )
        };
        if let Some(accents) = &mut self.accents
            && let Some(letter) = accents.follow(sign)
        {
            return letter;
        }
        char::from_u32(letter).filter(|letter| !letter.is_control())
    }
}

impl Drop for Letters {
    fn drop(&mut self) {
        // SAFETY: nobody uses it any more.
        unsafe { (self.lib.xkb_state_unref)(self.state) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Every app gets the same file. The first one had read it to its end, so
    /// the others saw an empty layout and no letter worked.
    #[test]
    fn a_layout_that_someone_has_read_still_works() {
        let layout = br#"xkb_keymap {
            xkb_keycodes "x" { minimum = 8; maximum = 255; <A> = 38; };
            xkb_types "x" {
                type "ONE_LEVEL" { modifiers = none; level_name[Level1] = "Any"; };
            };
            xkb_compatibility "x" { };
            xkb_symbols "x" { key <A> { [ adiaeresis ] }; };
        };"#;
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(layout).unwrap();
        file.write_all(&[0]).unwrap();
        let mut letters = Letters::new(file.into(), layout.len() as u32 + 1).unwrap();
        assert_eq!(letters.letter(30), Some('ä'));
        assert_eq!(letters.letter(31), None);
    }
}
