//! An answer that arrives in pieces, cut into sentences, so that the first one is spoken before the last one is written.

use crate::words::is_of_a_word;

/// When the first sentence is a long one, its beginning goes out as a clause: nobody has to wait for the end. A short one
/// stays whole, because a voice that does not know how a sentence goes on cannot speak it well.
pub struct Sentences {
    waiting: String,
    is_first: bool,
}

impl Default for Sentences {
    fn default() -> Sentences {
        Sentences { waiting: String::new(), is_first: true }
    }
}

impl Sentences {
    /// The sentences that are complete now.
    pub fn add(&mut self, piece: &str) -> Vec<String> {
        let mut complete = Vec::new();
        for c in piece.chars() {
            if c.is_whitespace() && (is_new_line(c) || is_end(&self.waiting)) {
                complete.extend(self.take());
            } else if c.is_whitespace()
                && self.is_first
                && let Some(clause) = self.clause()
            {
                complete.push(clause);
            } else {
                self.waiting.push(c);
            }
        }
        complete
    }

    /// The first clause, when one is complete. The words after it go on waiting.
    fn clause(&mut self) -> Option<String> {
        let spoken = spoken(&self.waiting);
        let words: Vec<&str> = spoken.split(' ').filter(|word| !word.is_empty()).collect();
        let (last, before) = words.split_last()?;
        let (clause, rest) = if last.chars().all(|c| "-–—".contains(c)) {
            (before.len() > 3).then_some((before, String::new()))?
        } else if last.ends_with([',', ';', '—']) {
            // Too few words to be said by themselves, or the first names of several: "Ana, Tom and Lee".
            (words.len() > 3).then_some((&words[..], String::new()))?
        } else if words.len() > 8 && BREATHS.contains(&last.to_lowercase().as_str()) {
            (before, format!("{last} "))
        } else {
            return None;
        };
        if !clause.iter().any(|word| word.contains(char::is_alphabetic)) {
            return None;
        }
        // With a comma the voice stays up: there is more to come.
        let clause = clause.join(" ").trim_matches(['-', '–', '—', ',', ';']).to_string() + ",";
        (self.waiting, self.is_first) = (rest, false);
        Some(clause)
    }

    /// What is left, as the last sentence. What comes next begins anew.
    pub fn rest(&mut self) -> Option<String> {
        let last = self.take();
        self.is_first = true;
        last
    }

    fn take(&mut self) -> Option<String> {
        let sentence = spoken(&std::mem::take(&mut self.waiting));
        let is_speech = sentence.contains(is_of_a_word);
        if is_speech {
            self.is_first = false;
        }
        is_speech.then_some(sentence)
    }
}

/// A speaker can draw breath before these.
#[rustfmt::skip]
const BREATHS: &[&str] = &[
    "and", "but", "because", "so", "or", "if", "when", "while", "that", "which", "who", "where", "with", "without", "for", "from", "about",
    "into", "after", "before", "until", "since", "though", "then", "as",
];
const SHORT_FORMS: &[&str] = &["mr.", "mrs.", "ms.", "dr.", "st.", "vs.", "e.g.", "i.e.", "etc.", "no."];

fn is_new_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_end(text: &str) -> bool {
    let text = text.trim_start().trim_end_matches(['"', '\'', ')', ']', '*', '”', '’']);
    if !text.ends_with(['.', '!', '?', '…', ':']) {
        return false;
    }
    let word = text.split(char::is_whitespace).next_back().unwrap_or_default().to_lowercase();
    let mut before = word.chars();
    before.next_back();
    // "1." begins a list, it ends no sentence.
    !SHORT_FORMS.contains(&word.as_str()) && !before.all(char::is_numeric)
}

/// Without the marks that are for the eye only.
fn spoken(text: &str) -> String {
    let text: String = text.chars().filter(|c| !"*`#_".contains(*c)).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
