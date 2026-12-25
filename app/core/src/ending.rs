//! How a sentence stands when the person pauses.

use crate::risky::is_risky;
use crate::words::{means_stop, words};

/// How a sentence stands when the person pauses after these words. It goes by the words alone: the recogniser puts a full
/// stop at every pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// A command or a question that lacks nothing.
    Whole,
    /// It could be all, or not.
    Open,
    /// More has to come: "and", "to", a number, a name that is being spelled.
    Hanging,
}

impl Ending {
    pub fn of(text: &str) -> Ending {
        let said = words(text);
        let said: Vec<&str> = said.iter().map(String::as_str).collect();
        let Some(last) = said.last() else { return Ending::Open };
        let mark = text.trim_end().chars().last();
        if matches!(mark, Some(',' | '-' | '…'))
            || text.ends_with("...")
            || LEAD_ON.contains(last)
            || is_counting(&said)
        {
            return Ending::Hanging;
        }
        let begins = said.iter().position(|word| !BEFORE.contains(word)).unwrap_or(said.len());
        let command = &said[begins..];
        let Some(first) = command.first() else { return Ending::Open };
        // "Delete this" is worth a moment longer. The AI has it already, so nobody waits for that.
        if DICTATES.contains(first) || (is_risky(&command.join(" ")) && !means_stop(text)) {
            return Ending::Open;
        }
        let is_command = COMMANDS.contains(first) && (command.len() > 1 || ALONE.contains(first));
        let is_question = QUESTIONS.contains(first) && command.len() > 2;
        if is_command || is_question { Ending::Whole } else { Ending::Open }
    }
}

/// A number, or letters one by one: "seven", "K A".
fn is_counting(said: &[&str]) -> bool {
    let [before @ .., last] = said else { return false };
    let is_letter = |word: &&str| word.chars().count() == 1;
    if last.chars().all(char::is_numeric) || NUMBERS.contains(last) {
        return true;
    }
    is_letter(last) && *last != "i" && *last != "a" && before.last().is_some_and(is_letter)
}

/// Words that hardly anybody ends a thought with.
#[rustfmt::skip]
const LEAD_ON: &[&str] = &[
    "a", "about", "after", "also", "an", "and", "are", "as", "at", "because", "before", "but", "by", "called", "does", "for", "from",
    "hey", "his", "her", "i", "if", "into", "is", "its", "like", "maybe", "my", "named", "of", "onto", "or", "our", "saying", "so",
    "than", "that's", "the", "their", "then", "these", "those", "to", "uh", "um", "was", "were", "when", "which", "while", "with",
    "without", "your", "very", "every", "each", "first", "second", "third",
];
#[rustfmt::skip]
const NUMBERS: &[&str] = &[
    "zero", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty", "thirty",
    "forty", "fifty", "hundred", "thousand",
];
/// What people say before a command.
#[rustfmt::skip]
const BEFORE: &[&str] = &[
    "okay", "ok", "hey", "please", "eyeline", "claude", "codex", "now", "just", "um", "uh", "so", "and", "then", "can", "could",
    "would", "will", "you", "alright", "well", "yes", "yeah", "let's",
];
#[rustfmt::skip]
const COMMANDS: &[&str] = &[
    "open", "close", "click", "press", "tap", "hit", "scroll", "go", "switch", "show", "play", "pause", "send", "move", "copy", "paste",
    "undo", "redo", "select", "find", "search", "look", "start", "stop", "turn", "add", "mark", "put", "check", "post", "delete",
    "zoom", "launch", "bring", "take", "set", "save", "archive", "flag", "reload", "refresh", "keep", "continue",
];
#[rustfmt::skip]
const ALONE: &[&str] = &["copy", "undo", "redo", "paste", "play", "pause", "stop", "continue", "save", "reload", "refresh"];
/// What follows these can be of any length.
const DICTATES: &[&str] = &["type", "write", "say", "tell", "answer", "reply", "dictate", "remember", "note"];
#[rustfmt::skip]
const QUESTIONS: &[&str] = &[
    "what", "what's", "who", "who's", "where", "where's", "when", "why", "how", "how's", "which", "whose", "is", "are", "was", "were",
    "do", "does", "did", "has", "have", "should", "can't", "isn't",
];
