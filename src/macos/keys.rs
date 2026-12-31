//! Key names in the current keyboard layout, and the shortcuts macOS keeps
//! for itself.
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_graphics::{CGEvent, CGEventFlags};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use winit::{keyboard::PhysicalKey, platform::scancode::PhysicalKeyExtScancode};

fn code(scancode: u16) -> Option<Code> {
    let PhysicalKey::Code(key) = PhysicalKey::from_scancode(u32::from(scancode)) else {
        return None;
    };
    // Both libraries use the names from the web's KeyboardEvent.
    let key: Code = format!("{key:?}").parse().ok()?;
    // Leave out keys that the settings file could not bring back.
    key.to_string().parse::<HotKey>().is_ok().then_some(key)
}

/// The combination in a key press. None for a key that can't be a shortcut.
pub fn pressed(event: &NSEvent) -> Option<HotKey> {
    Some(HotKey::new(
        Some(modifiers(event.modifierFlags())),
        code(event.keyCode())?,
    ))
}

pub fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
    [
        (NSEventModifierFlags::Control, Modifiers::CONTROL),
        (NSEventModifierFlags::Option, Modifiers::ALT),
        (NSEventModifierFlags::Shift, Modifiers::SHIFT),
        (NSEventModifierFlags::Command, Modifiers::META),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .fold(Modifiers::empty(), |all, (_, m)| all | m)
}

/// What the key types in the current layout. The same key is M on one
/// keyboard and a comma on another.
fn typed(key: Code) -> Option<String> {
    let scancode = (0..128).find(|&s| code(s) == Some(key))?;
    let event = CGEvent::new_keyboard_event(None, scancode, true)?;
    CGEvent::set_flags(Some(&event), CGEventFlags(0));
    let text = NSEvent::eventWithCGEvent(&event)?.charactersIgnoringModifiers()?;
    let text = text.to_string().to_uppercase();
    // Shortcuts use Latin letters even while another script is active.
    let latin = |c: char| c.is_ascii_graphic() || ('\u{a1}'..'\u{250}').contains(&c);
    (!text.is_empty() && text.chars().all(latin)).then_some(text)
}

pub fn name(key: Code) -> String {
    match key {
        Code::Enter => "Return",
        Code::NumpadEnter => "Enter",
        Code::Space => "Space",
        Code::Tab => "Tab",
        Code::Escape => "Esc",
        Code::Backspace => "Delete",
        Code::Delete => "Forward Delete",
        Code::ArrowLeft => "←",
        Code::ArrowRight => "→",
        Code::ArrowUp => "↑",
        Code::ArrowDown => "↓",
        Code::PageUp => "Page Up",
        Code::PageDown => "Page Down",
        _ => {
            let word = key.to_string();
            if let Some(digit) = word.strip_prefix("Numpad") {
                return format!("Keypad {digit}");
            }
            let plain = word.strip_prefix("Key").or(word.strip_prefix("Digit"));
            // Function keys type private characters, so they keep their name.
            return typed(key).unwrap_or_else(|| plain.unwrap_or(&word).to_owned());
        }
    }
    .to_owned()
}

/// What a menu item has to know to show the same keys. A name with more than
/// one letter has no symbol there.
pub fn menu(key: HotKey) -> Option<(String, NSEventModifierFlags)> {
    let letter = match key.key {
        Code::Enter => "\r".into(),
        code => name(code).to_lowercase(),
    };
    let mut mods = NSEventModifierFlags::empty();
    for (from, to) in [
        (Modifiers::META, NSEventModifierFlags::Command),
        (Modifiers::SHIFT, NSEventModifierFlags::Shift),
        (Modifiers::ALT, NSEventModifierFlags::Option),
        (Modifiers::CONTROL, NSEventModifierFlags::Control),
    ] {
        if key.mods.contains(from) {
            mods |= to;
        }
    }
    (letter.chars().count() == 1).then_some((letter, mods))
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn CopySymbolicHotKeys(out: *mut *mut NSArray<NSDictionary<NSString, AnyObject>>) -> i32;
}

/// Whether macOS itself uses the combination, for example for its own
/// screenshots. Registering one of these reports success and never fires.
pub fn reserved(key: HotKey) -> bool {
    let mut list = std::ptr::null_mut();
    // SAFETY: the call returns an array of dictionaries that the caller owns.
    // CFArray and NSArray are the same object.
    let list = unsafe {
        if CopySymbolicHotKeys(&mut list) != 0 {
            return false;
        }
        Retained::from_raw(list)
    };
    let Some(list) = list else {
        return false;
    };
    let mut carbon = 0;
    for (modifier, bit) in [
        (Modifiers::META, 1 << 8),
        (Modifiers::SHIFT, 1 << 9),
        (Modifiers::ALT, 1 << 11),
        (Modifiers::CONTROL, 1 << 12),
    ] {
        if key.mods.contains(modifier) {
            carbon |= bit;
        }
    }
    list.iter().any(|entry| {
        let number = |name| {
            entry
                .objectForKey(&NSString::from_str(name))
                .and_then(|v| v.downcast::<NSNumber>().ok())
                .map(|n| n.as_i64())
        };
        number("kHISymbolicHotKeyEnabled").is_some_and(|on| on != 0)
            && number("kHISymbolicHotKeyModifiers") == Some(carbon)
            && number("kHISymbolicHotKeyCode")
                .and_then(|c| u16::try_from(c).ok())
                .is_some_and(|c| code(c) == Some(key.key))
    })
}
