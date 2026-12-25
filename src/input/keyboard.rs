//! Which key of a Windows keyboard gives a character.

/// The number of the key that gives `c`, and whether Shift goes with it. None if it takes AltGr or no key has it.
#[cfg(windows)]
pub fn press_for(c: char, shortcut: bool) -> Option<(u8, bool)> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, VkKeyScanExW};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let c = if shortcut { c.to_lowercase().next()? } else { c };
    let unit = u16::try_from(c as u32).ok()?;
    // Every program can have a keyboard of its own, and the one in front gets the key.
    let found = unsafe { VkKeyScanExW(unit, GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None))) };
    reading(found, c, shortcut)
}

/// What Windows says about a character: the key in the lower half, what has to be held in the upper one, or -1.
fn reading(found: i16, c: char, shortcut: bool) -> Option<(u8, bool)> {
    let [key, held] = found.to_le_bytes();
    if found != -1 && held & !1 == 0 {
        return Some((key, held == 1));
    }
    // On a keyboard for another alphabet, shortcuts are where the Latin letters would be.
    (shortcut && c.is_ascii_alphanumeric()).then(|| (c.to_ascii_uppercase() as u8, false))
}

#[cfg(test)]
mod tests {
    use super::reading;

    #[test]
    fn a_character_is_pressed_on_the_key_that_has_it() {
        assert_eq!(reading(0x0041, 'a', false), Some((0x41, false)));
        assert_eq!(reading(0x01BF, '?', false), Some((0xBF, true)));
        // With AltGr, as @ on many keyboards, it is typed as text instead.
        assert_eq!(reading(0x0651, '@', false), None);
        assert_eq!(reading(-1, 'c', false), None);
    }

    #[test]
    fn a_shortcut_works_on_a_keyboard_for_another_alphabet_too() {
        assert_eq!(reading(-1, 'c', true), Some((0x43, false)));
        assert_eq!(reading(-1, 'ж', true), None);
    }
}
