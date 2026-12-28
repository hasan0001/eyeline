//! What a name says, however it is written.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Letters and numbers of every script, with the marks that belong to them.
pub fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || is_combining_mark(c)
}

/// Only letters and numbers, in small words: "Reply All…" is ["reply", "all"], "Clip 2" is ["clip", "2"].
pub fn plain(text: &str) -> Vec<String> {
    let bare: String = text.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).nfc().collect();
    let bare = bare.to_lowercase().replace(['\'', '’'], "").replace('&', " and ");
    let words = bare.split(|c| !is_of_a_word(c)).filter(|word| !word.is_empty());
    words.map(|word| digit(word).unwrap_or(word).to_string()).collect()
}

fn digit(word: &str) -> Option<&'static str> {
    const NAMES: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
    NAMES.iter().position(|name| *name == word).map(|i| DIGITS[i])
}
