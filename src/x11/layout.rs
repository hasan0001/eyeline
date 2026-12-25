//! Which key gives a character on the owner's keyboard, as an X server describes it: for every key a row of numbers, one
//! for each character that it gives, alone and with Shift, in the first layout and then in the second.

/// The numbers that X has for keys that give no character.
pub const RETURN: u32 = 0xff0d;
pub const TAB: u32 = 0xff09;
pub const SHIFT: u32 = 0xffe1;
pub const CONTROL: u32 = 0xffe3;
pub const ALT: u32 = 0xffe9;
pub const SUPER: u32 = 0xffeb;
pub const PLAY: u32 = 0x1008_ff14;

/// The number of a character.
pub fn number(c: char) -> u32 {
    match c {
        '\n' | '\r' => RETURN,
        '\t' => TAB,
        ' '..='~' | '\u{a0}'..='\u{ff}' => c.into(),
        c => 0x0100_0000 | u32::from(c),
    }
}

/// The number of a key by its name, or of the one character that the name is.
pub fn named(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(number(c));
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=12).contains(&n).then(|| 0xffbd + n);
    }
    Some(match lower.as_str() {
        "enter" | "return" => RETURN,
        "tab" => TAB,
        "escape" | "esc" => 0xff1b,
        "backspace" => 0xff08,
        "delete" | "del" => 0xffff,
        "space" => ' '.into(),
        "up" => 0xff52,
        "down" => 0xff54,
        "left" => 0xff51,
        "right" => 0xff53,
        "home" => 0xff50,
        "end" => 0xff57,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "insert" => 0xff63,
        _ => return None,
    })
}

/// The keyboard as it is now.
#[derive(Clone, Default)]
pub struct Layout {
    /// The number of the first key.
    pub first: u8,
    /// How many characters are told for each key.
    pub each: usize,
    pub gives: Vec<u32>,
    /// Which of the owner's layouts is on.
    pub group: usize,
    pub caps_lock: bool,
}

impl Layout {
    /// The key that gives this now, and whether Shift has to be held for it.
    pub fn key(&self, number: u32) -> Option<(u8, bool)> {
        // A key that has nothing in the second layout gives what it has in the first.
        let of = |row: &[u32], shift: bool| {
            let at = |group: usize| row.get(group * 2 + usize::from(shift)).copied().filter(|n| *n != 0);
            let there =
                self.group < 2 && (at(self.group).is_some() || row.get(self.group * 2).is_some_and(|n| *n != 0));
            if there { at(self.group) } else { at(0) }
        };
        // More layouts than two are not told in a way that can be relied on.
        if self.group > 1 {
            return None;
        }
        [false, true].into_iter().find_map(|shift| {
            let i = self.gives.chunks(self.each.max(1)).position(|row| of(row, shift) == Some(number))?;
            let letter = char::from_u32(number).is_some_and(char::is_alphabetic);
            Some((self.first.checked_add(u8::try_from(i).ok()?)?, shift != (self.caps_lock && letter)))
        })
    }

    /// Keys that this keyboard does not have, which can be given a character for a moment.
    pub fn free(&self) -> Vec<u8> {
        let rows = self.gives.chunks(self.each.max(1)).enumerate();
        let empty = rows.filter(|(_, row)| row.iter().all(|n| *n == 0));
        empty.filter_map(|(i, _)| self.first.checked_add(u8::try_from(i).ok()?)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three keys: A, 1 and one that is not there. The second layout is a Greek one.
    fn layout() -> Layout {
        let (a, big) = (0x7e1, 0x7c1);
        let rows = [['a' as u32, 'A' as u32, a, big], ['1' as u32, '!' as u32, 0, 0], [0; 4]];
        Layout { first: 38, each: 4, gives: rows.concat(), ..Layout::default() }
    }

    #[test]
    fn a_character_is_a_key_and_perhaps_shift() {
        let keys = layout();
        assert_eq!((keys.key(number('a')), keys.key(number('A'))), (Some((38, false)), Some((38, true))));
        assert_eq!((keys.key(number('!')), keys.key(number('é'))), (Some((39, true)), None));
        let caps = Layout { caps_lock: true, ..layout() };
        assert_eq!((caps.key(number('a')), caps.key(number('A'))), (Some((38, true)), Some((38, false))));
        assert_eq!(caps.key(number('1')), Some((39, false)), "it changes letters only");
    }

    #[test]
    fn in_the_second_layout_a_key_gives_what_it_has_there() {
        let greek = Layout { group: 1, ..layout() };
        assert_eq!((greek.key(number('a')), greek.key(0x7e1)), (None, Some((38, false))));
        assert_eq!(greek.key(number('1')), Some((39, false)), "this one has nothing of its own there");
        assert_eq!(Layout { group: 2, ..layout() }.key(number('a')), None, "nobody can tell");
    }

    #[test]
    fn a_character_that_no_key_gives_gets_a_free_one() {
        assert_eq!(layout().free(), [40]);
        assert_eq!(number('é'), 0xe9);
        assert_eq!(number('€'), 0x0100_20ac);
        assert_eq!(number('\u{1F600}'), 0x0101_f600);
    }

    #[test]
    fn keys_have_the_names_that_they_have_on_the_mac() {
        assert_eq!((named("Enter"), named("f5"), named("F12")), (Some(RETURN), Some(0xffc2), Some(0xffc9)));
        assert_eq!((named("a"), named("A"), named("€")), (Some(0x61), Some(0x41), Some(0x0100_20ac)));
        assert_eq!((named("f13"), named("hyper"), named("")), (None, None, None));
    }
}
