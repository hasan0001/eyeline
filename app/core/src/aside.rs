//! The person talks to somebody else for a while and has said so: "Eyeline, I'm talking to my friends, you do your job". From
//! then on only its name counts.

use crate::reflexes::wants_hands;
use crate::words::words;
use parts::{after_name, calls_by_name};
use regex::Regex;
use std::sync::LazyLock;

/// They turn away from Eyeline.
pub fn begins(text: &str) -> bool {
    let said = plain(text);
    // It is a message to somebody: "Tell Tom that I'm on a call".
    if order(&said).is_some_and(|verb| DICTATED.contains(&verb)) {
        return false;
    }
    NOT_YOU.is_match(&said)
        || DONTS.is_match(&said)
        || (is_with_others(&said) && (calls_by_name(text) || GO_ON.is_match(&said)))
}

/// They turn to it again: "Eyeline, I'm back", or only "Eyeline?".
pub fn ends(text: &str) -> bool {
    let said = plain(text);
    let is_called = |rest: Vec<String>| rest.iter().all(|word| is_filler(word)) || BACK.is_match(&said);
    YOU_AGAIN.is_match(&said) || after_name(text).is_some_and(is_called)
}

/// "Eyeline?" and nothing else.
pub fn is_only_its_name(text: &str) -> bool {
    after_name(text).is_some_and(|rest| rest.iter().all(|word| is_filler(word)))
}

/// There is more in the sentence that ends it: "Eyeline, I'm back, open the calendar".
pub fn has_more(text: &str) -> bool {
    let rest = after_name(text).map_or_else(|| text.to_string(), |rest| rest.join(" "));
    let mut said = plain(&rest);
    for part in [&YOU_AGAIN, &BACK] {
        said = part.replace_all(&said, " ").into_owned();
    }
    let words = said.split_whitespace().filter(|word| !is_filler(word)).count();
    words > 2 || (words > 0 && wants_hands(&said))
}

/// There is something to do in the sentence that begins it: "Make the thumbnails while I talk to Sam". Not "do your job".
pub fn has_order(text: &str) -> bool {
    let mut said = plain(text);
    for part in [&NOT_YOU, &DONTS, &BUSY, &TALKING, &GO_ON] {
        said = part.replace_all(&said, " ").into_owned();
    }
    let words: Vec<&str> = said.split_whitespace().collect();
    words.len() > 2 && (wants_hands(&said) || words.iter().any(|word| WORK.contains(word)))
}

fn is_with_others(said: &str) -> bool {
    // "I'm talking to you" is the contrary.
    BUSY.is_match(said) || TALKING.find_iter(said).any(|talking| !said[talking.end()..].starts_with("you "))
}

/// Small words with a space around each, and always the short form.
fn plain(text: &str) -> String {
    let said = format!(" {} ", words(text).join(" ").replace('\'', ""));
    let short = [(" i am ", " im "), (" do not ", " dont "), (" you are ", " youre "), (" until ", " till ")];
    short.into_iter().fold(said, |said, (long, short)| said.replace(long, short))
}

fn order(said: &str) -> Option<&str> {
    said.split_whitespace().find(|word| !is_filler(word) && !["can", "could"].contains(word))
}

fn is_filler(word: &str) -> bool {
    FILLERS.contains(&word)
}

const DICTATED: &[&str] =
    &["tell", "write", "type", "reply", "send", "say", "post", "answer", "message", "comment", "text", "email", "mail"];
#[rustfmt::skip]
const FILLERS: &[&str] = &[
    "hey", "hi", "hello", "okay", "ok", "yo", "please", "now", "um", "uh", "so", "and", "yes", "yeah", "there", "are", "you",
    "again", "eyeline",
];
#[rustfmt::skip]
const WORK: &[&str] = &[
    "start", "work", "working", "make", "create", "find", "research", "prepare", "finish", "build", "design", "edit", "render",
    "export", "organize", "summarize", "compare", "translate", "collect", "clean", "fix",
];

fn pattern(parts: &[&str]) -> Regex {
    Regex::new(&parts.join("|")).expect("a pattern that is right")
}

static NOT_YOU: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(im )?(not|wasnt|isnt|arent) (talking|speaking) (to|with) you",
        "(this|that|its|it is|it) (is |was )?not for you",
    ])
});
static DONTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(stop|dont) listen(ing)?( to (me|us|this|that|it|them|what))?",
        "dont (disturb|interrupt|bother) (me|us)",
        "dont (talk|speak|answer|reply|respond) to (me|us|this|that)",
        "dont (catch|hear|pay attention to|react to) (me|us|this|that|it|what|anything)",
        "dont get (stopped|disturbed|distracted|interrupted)",
        "ignore (me|us|this for|what im|what i|what we|everything i|everything we)",
        "(only|just) listen (when|if) i (say|call)",
        "wait till i (call|say your)",
    ])
});
static BUSY: LazyLock<Regex> =
    LazyLock::new(|| pattern(&["im (on|in) (a|the|my) (call|phone|meeting|video call|zoom call)"]));
/// Who it is that they talk to comes after it.
static TALKING: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "im (just |now |still )*(talking|speaking|chatting) (to|with|on) ",
        "let me (talk|speak) (to|with) ",
        "while i (talk|speak) (to|with) ",
    ])
});
static GO_ON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(you )?(just |can )*(do|keep doing|continue|go on with) (your|the) (own )?(job|work|thing|stuff)",
        "(just )?(keep|go on|carry on|continue) (working|going|with it)",
        "carry on",
        "go around and do",
    ])
});
static YOU_AGAIN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(im |now im |im now )talking (to|with) you",
        "you can (listen|hear me)( to me)?( again| now)",
        "start listening( again)?",
        "listen to me( again| now)",
    ])
});
static BACK: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        " im (back|done|finished|free|here)",
        "call is over",
        "im off the",
        "listen",
        "wake up",
        "come back",
        " back again",
    ])
});
