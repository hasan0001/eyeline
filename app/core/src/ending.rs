//! How a sentence stands when the person pauses.

use crate::words::{means_stop, words};
use parts::risky::is_risky;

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
        let said = plain(&said);
        let Some(last) = said.last() else { return Ending::Open };
        let mark = text.trim_end().chars().last();
        if matches!(mark, Some(',' | '-' | '…'))
            || text.ends_with("...")
            || LEAD_ON.contains(last)
            || is_counting(&said)
        {
            return Ending::Hanging;
        }
        let command = order_in(&said);
        let Some(first) = command.first() else {
            // "Can you", and then they think.
            let is_polite = |asks: &&str| said.ends_with(&[asks, "you"]);
            return if ["can", "could", "would", "will"].iter().any(is_polite) {
                Ending::Hanging
            } else {
                Ending::Open
            };
        };
        // "I need", "I want you".
        if LEADS.iter().any(|lead| lead[0].starts_with('i') && lead.len() > command.len() && lead.starts_with(command))
        {
            return Ending::Hanging;
        }
        // "Delete this" is worth a moment longer. The AI has it already, so nobody waits for that.
        let is_text = DICTATES.contains(first) || *first == "create" && gives_words(command);
        if is_text || (is_risky(&command.join(" ")) && !means_stop(text)) {
            return Ending::Open;
        }
        // "Two are left. Click on them." The last part can be the order as well as the first.
        let is_last_whole = || {
            let last = text.split(['.', '!', '?']).rev().map(words).find(|part| !order_in(&plain(part)).is_empty());
            needs_no_care(text) && last.is_some_and(|part| is_whole(order_in(&plain(&part))))
        };
        if is_whole(command) || is_last_whole() { Ending::Whole } else { Ending::Open }
    }
}

/// Nothing in it sends, buys or deletes anything, and nothing is typed for it word by word. Whoever has not finished yet loses nothing
/// when something is done for such words.
pub fn needs_no_care(text: &str) -> bool {
    let said = words(text);
    let said = plain(&said);
    let order = order_in(&said);
    !is_risky(&order.join(" ")) && !order.iter().any(|word| DICTATES.contains(word)) && !gives_words(order)
}

/// "Create a note that says milk", and they may think about what else it says.
fn gives_words(order: &[&str]) -> bool {
    order.iter().any(|word| ["says", "saying", "called", "named", "titled"].contains(word))
}

fn plain(said: &[String]) -> Vec<&str> {
    said.iter().map(String::as_str).collect()
}

fn is_whole(command: &[&str]) -> bool {
    let Some(first) = command.first() else { return false };
    COMMANDS.contains(first) && (command.len() > 1 || ALONE.contains(first))
        || QUESTIONS.contains(first) && command.len() > 2
}

/// Without what people say before a command: "All right, now I need you to open the mail."
fn order_in<'a, 'b>(mut said: &'a [&'b str]) -> &'a [&'b str] {
    while let [first, rest @ ..] = said {
        said = match LEADS.iter().find(|lead| said.starts_with(lead)) {
            Some(lead) => &said[lead.len()..],
            None if BEFORE.contains(first) => rest,
            None => break,
        };
    }
    said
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
    "would", "will", "you", "alright", "well", "yes", "yeah", "let's", "no", "right", "great", "nice",
];
#[rustfmt::skip]
const LEADS: &[&[&str]] = &[
    &["all", "right"], &["got", "it"], &["i", "need", "you", "to"], &["i", "want", "you", "to"], &["i'd", "like", "you", "to"], &["i", "need", "to"],
    &["i", "want", "to"], &["i'd", "like", "to"], &["go", "ahead", "and"], &["help", "me", "to"], &["help", "me"], &["try", "to"],
];
#[rustfmt::skip]
const COMMANDS: &[&str] = &[
    "open", "close", "click", "press", "tap", "hit", "scroll", "go", "switch", "show", "play", "pause", "send", "move", "copy", "paste",
    "undo", "redo", "select", "find", "search", "look", "start", "stop", "turn", "add", "mark", "put", "check", "post", "delete",
    "zoom", "launch", "bring", "take", "set", "save", "archive", "flag", "reload", "refresh", "keep", "continue", "create", "solve",
    "choose", "pick", "use", "download", "read", "run", "skip", "sort", "hide", "explain", "summarize", "view", "visit", "watch",
];
#[rustfmt::skip]
const ALONE: &[&str] = &["copy", "undo", "redo", "paste", "play", "pause", "stop", "continue", "save", "reload", "refresh"];
/// What follows these can be of any length.
const DICTATES: &[&str] =
    &["type", "write", "say", "tell", "answer", "reply", "dictate", "remember", "note", "translate"];
#[rustfmt::skip]
const QUESTIONS: &[&str] = &[
    "what", "what's", "who", "who's", "where", "where's", "when", "why", "how", "how's", "which", "whose", "is", "are", "was", "were",
    "do", "does", "did", "has", "have", "should", "can't", "isn't",
];
