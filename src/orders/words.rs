//! The words that orders are made of. The lists for politeness are the same as those of the eye
//! (`app/core/src/reflexes/words.rs`, `app/core/src/habits.rs`).

/// A word as it counts, and where the text has what it was read from. "Wi-Fi" is two words from the same place.
#[derive(Clone, Debug)]
pub struct Word {
    pub plain: String,
    pub from: usize,
    pub to: usize,
    /// A comma or the end of a sentence comes after it.
    pub ends: bool,
    pub ends_sentence: bool,
}

pub fn split(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    for raw in text.split_whitespace() {
        let from = raw.as_ptr() as usize - text.as_ptr() as usize;
        let bare = raw.trim_end_matches(['"', '\'', '”', '’', ')']);
        let (ends, ends_sentence) = (bare.ends_with([',', '.', '?', '!', ';', ':']), bare.ends_with(['.', '?', '!']));
        let all = plain(raw);
        let last = all.len().saturating_sub(1);
        words.extend(all.into_iter().enumerate().map(|(i, plain)| Word {
            plain,
            from,
            to: from + raw.len(),
            ends: ends && i == last,
            ends_sentence: ends_sentence && i == last,
        }));
    }
    words
}

/// Only letters and numbers, in small words.
pub fn plain(text: &str) -> Vec<String> {
    let bare = text.to_lowercase().replace(['\'', '’'], "").replace('&', " and ");
    bare.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// What stood in the text between these words, without the signs around it.
pub fn said<'a>(text: &'a str, words: &[Word]) -> &'a str {
    let (Some(first), Some(last)) = (words.first(), words.last()) else { return "" };
    text[first.from..last.to].trim_matches(['"', '“', '”', '\'', ',', '.', '?', '!', ';', ':', ' '])
}

pub fn has(list: &[&str], word: &str) -> bool {
    list.contains(&word)
}

/// How many words these phrases take at the beginning, the longest one first. In a phrase "a|the" is one of the two, and
/// "new?" can be missing.
pub fn begins(words: &[Word], phrases: &[&str]) -> Option<usize> {
    phrases.iter().filter_map(|phrase| takes(words, Some(phrase))).max()
}

/// One of these phrases begins like all of these words, and goes on.
pub fn could_be(words: &[Word], phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| goes_on(words, Some(phrase)))
}

/// The first word of a phrase, and what is left of it.
fn parted(phrase: &str) -> (&str, Option<&str>) {
    phrase.split_once(' ').map_or((phrase, None), |(own, rest)| (own, Some(rest)))
}

fn takes(words: &[Word], phrase: Option<&str>) -> Option<usize> {
    let Some((own, rest)) = phrase.map(parted) else { return Some(0) };
    let with = words.first().filter(|word| is_one(word, own)).and_then(|_| takes(&words[1..], rest));
    let without = if own.ends_with('?') { takes(words, rest) } else { None };
    with.map(|count| count + 1).max(without)
}

fn goes_on(words: &[Word], phrase: Option<&str>) -> bool {
    let (Some(word), Some((own, rest))) = (words.first(), phrase.map(parted)) else {
        return words.is_empty() && phrase.is_some();
    };
    (is_one(word, own) && goes_on(&words[1..], rest)) || (own.ends_with('?') && goes_on(words, rest))
}

fn is_one(word: &Word, own: &str) -> bool {
    own.trim_end_matches('?').split('|').any(|own| own == word.plain)
}

/// The same without "um" and "uh". The comma around one says nothing: "open, um, YouTube".
pub fn fluent(words: Vec<Word>) -> Vec<Word> {
    let mut said: Vec<Word> = Vec::with_capacity(words.len());
    for word in words {
        if !has(HESITATES, &word.plain) || word.ends_sentence {
            said.push(word);
        } else if let Some(before) = said.last_mut() {
            before.ends = before.ends_sentence;
        }
    }
    said
}

/// So many of the first words are only politeness, and whether they ask for something politely.
pub fn lead_in(words: &[Word]) -> (usize, bool) {
    let mut at = 0;
    while let Some(more) = begins(&words[at..], LEAD_INS) {
        at += more;
    }
    let asks = ["can", "could", "would", "will"];
    (at, words[..at].iter().any(|word| has(&asks, &word.plain)))
}

/// So many words after an order say nothing.
pub fn tail(words: &[Word]) -> usize {
    let mut at = 0;
    while let Some(more) = begins(&words[at..], TAILS) {
        at += more;
    }
    at
}

pub fn articles(words: &[Word]) -> usize {
    words.iter().take_while(|word| has(ARTICLES, &word.plain)).count()
}

/// So many words only lead on to the next order.
pub fn links(words: &[Word]) -> usize {
    words.iter().take_while(|word| has(LINKS, &word.plain)).count()
}

#[rustfmt::skip]
const LEAD_INS: &[&str] = &[
    "okay", "ok", "hey", "please", "eyeline", "claude", "codex", "now", "just", "um", "uh", "so", "alright", "well", "yes", "yeah",
    "and", "then", "also", "first", "quickly", "can you", "could you", "would you", "will you", "i want you to", "i need you to",
    "i would like you to", "id like you to", "go ahead and", "lets", "go ahead", "go and", "can we", "could we", "kindly", "oh", "hi",
    "hello", "all right", "yo", "i needed to", "i needed you to",
];
#[rustfmt::skip]
const TAILS: &[&str] = &[
    "please", "now", "for me", "thanks", "thank you", "quickly", "okay", "right now", "ok", "alright", "real quick", "right away",
    "straight away", "thanks a lot", "thank you very much", "thank you so much", "if you can", "if you could", "if possible",
    "if you dont mind", "will you", "would you", "can you", "could you", "um", "uh", "eyeline", "claude", "codex",
];
/// Somebody thinks, and says nothing.
pub const HESITATES: &[&str] = &["um", "uh", "uhm", "umm", "uhh", "erm", "ehm", "hmm"];
pub const LINKS: &[&str] = &["and", "then", "also"];
pub const ARTICLES: &[&str] = &["the", "my", "a", "an", "our"];

/// The first word of a question.
#[rustfmt::skip]
pub const ASKS: &[&str] = &[
    "what", "whats", "why", "how", "hows", "when", "whens", "who", "whos", "whose", "which", "where", "wheres", "is", "are", "was",
    "were", "am", "do", "does", "did", "has", "have", "should", "shall", "can", "could", "would", "will", "whether",
];
/// After these the sentence turns against what came before, or says when.
#[rustfmt::skip]
pub const TURNS: &[&str] = &[
    "or", "but", "no", "not", "dont", "unless", "if", "instead", "wait", "actually", "sorry", "never", "only", "when", "once",
    "after", "until", "before", "while", "because", "except", "rather", "without", "nope", "nah", "cancel", "stop",
];
/// These always turn it, also in a question that somebody wants to have looked up.
pub const TAKES_BACK: &[&str] = &["instead", "actually", "sorry", "wait", "nope", "nah", "rather"];
/// What they mean only the picture or the talk shows.
#[rustfmt::skip]
pub const REFERS: &[&str] = &[
    "it", "its", "this", "that", "thats", "these", "those", "here", "there", "them", "him", "her", "hers", "his", "he", "she", "hes",
    "shes", "they", "theyre", "their", "theirs", "same", "above", "below",
];
/// Something else each time.
#[rustfmt::skip]
pub const MOMENT: &[&str] = &[
    "last", "latest", "newest", "recent", "next", "previous", "first", "1st", "second", "2nd", "third", "3rd", "fourth", "4th",
    "fifth", "5th", "again", "other", "others", "another", "current", "today", "todays", "tonight", "tomorrow", "yesterday",
    "yesterdays", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "weekend", "new", "old", "oldest",
    "one", "ones", "right", "left", "top", "bottom",
];
pub const VAGUE: &[&str] = &[
    "something",
    "anything",
    "someone",
    "anyone",
    "somebody",
    "anybody",
    "everything",
    "everyone",
    "nothing",
    "some",
    "any",
    "all",
    "more",
    "stuff",
    "whatever",
    "another",
    "me",
    "us",
    "you",
    "your",
    "yours",
    "mine",
    "i",
    "im",
    "ive",
    "we",
    "were",
    "youre",
];
/// They begin a part that belongs to what came before.
#[rustfmt::skip]
pub const SMALL: &[&str] = &[
    "in", "on", "at", "of", "from", "with", "by", "to", "for", "into", "onto", "about", "as", "than", "and", "or", "under", "over",
    "near", "inside", "through", "around", "up", "down", "out", "off", "back", "away",
];
/// A sentence that ends with one of these is not over.
pub const DANGLES: &[&str] =
    &["the", "a", "an", "my", "our", "of", "for", "with", "and", "or", "to", "from", "by", "about"];

/// Something is to be done, whatever it is.
#[rustfmt::skip]
pub const VERBS: &[&str] = &[
    "open", "launch", "switch", "go", "click", "press", "tap", "hit", "scroll", "type", "write", "copy", "paste", "cut", "undo",
    "redo", "select", "zoom", "play", "pause", "close", "send", "delete", "move", "search", "find", "tell", "show", "read", "make",
    "create", "add", "turn", "start", "stop", "submit", "post", "save", "reply", "answer", "look", "check", "say", "give", "put",
    "set", "use", "bring", "take", "enter", "comment", "message", "fill", "choose", "pick", "tick", "uncheck", "rename", "drag",
    "drop", "upload", "attach", "download", "share", "change", "edit", "remove", "clear", "mark", "book", "sign", "enable",
    "disable", "expand", "accept", "approve", "decline", "export", "import", "google", "visit", "minimise", "minimize", "maximise",
    "maximize", "reload", "refresh", "print", "list", "compare", "summarise", "summarize", "translate", "explain", "watch", "wait",
    "log", "install", "buy", "order", "call", "mail", "email", "draft", "schedule", "remind", "hide", "quit", "exit", "leave",
    "get", "see", "keep", "let", "help", "describe", "count", "sort", "filter", "resize", "pull", "press", "follow", "like",
];
/// After a verb these make it an order beyond doubt: "open the", but not "copy and paste" or "play music".
#[rustfmt::skip]
pub const POINTS: &[&str] = &[
    "the", "a", "an", "my", "our", "it", "this", "that", "these", "those", "them", "me", "us", "to", "every", "each", "both",
    "whatever", "which", "what", "how", "whether", "if",
];
