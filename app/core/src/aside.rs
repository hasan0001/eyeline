//! The person talks to somebody else for a while and has said so: "Eyeline, I'm chatting with a neighbour, keep doing your work".
//! From then on only its name counts.

use crate::reflexes::{begins_order, wants_hands};
use crate::words::{agreement, means_stop, words};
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

/// It sounds as if it was said to Eyeline, though other people talk too: an order, a request, or a question about what is on the
/// screen. The words are English, so nobody can say that of another language, and it counts.
pub fn is_meant(text: &str) -> bool {
    if calls_by_name(text) || means_stop(text) || is_foreign(text) {
        return true;
    }
    let all = words(text);
    let said: Vec<&str> = all.iter().map(String::as_str).skip_while(|word| LEADS.contains(word)).collect();
    let Some(first) = said.first() else { return false };
    let is_question = ASKING.contains(&first.trim_end_matches("'s"));
    is_order(first)
        || REQUESTS.iter().any(|request| said.starts_with(request))
        || (is_question && said.iter().any(|word| ON_SCREEN.contains(word)))
}

/// An order can begin with this word.
pub fn is_order(word: &str) -> bool {
    begins_order(word) || WORK.contains(&word)
}

/// It is meant for it, see `is_meant`, or an order stands behind a second thought: "Actually, open my mail."
pub fn orders(text: &str) -> bool {
    is_meant(text) || Beginning::of(text).rest.first().is_some_and(|word| is_order(word))
}

/// It takes the place of what the AI is at: another order, or a no. Not a question, an "okay" or a "go on", nor what comes on top of
/// that work: "And then close it." Work that is ended by mistake is lost, so it has to be clear: "No, he never came back" was said to
/// somebody else. For another language see `is_meant`.
pub fn replaces(text: &str) -> bool {
    let Beginning { rest, is_no, turns, is_content, is_on_top } = Beginning::of(text);
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let Some((first, behind)) = rest.split_first().filter(|_| !is_on_top) else {
        // "No." But not "no, thanks".
        return is_no && !is_content && !is_on_top;
    };
    let next = behind.first().copied().unwrap_or_default();
    match *first {
        "continue" => false,
        // They want to hear something, and the work can go on meanwhile.
        "tell" | "say" | "give" => is_no,
        "look" => ["for", "up"].contains(&next) || is_no && next == "at",
        "go" | "make" if ["on", "ahead", "sure"].contains(&next) => false,
        // "Let's go", "work faster", "take your time": with the same work.
        "go" | "start" | "finish" | "make" | "take" | "work" | "working" => {
            !behind.iter().all(|word| SPURS.contains(word))
        }
        "not" => names_thing(behind),
        // "Don't stop." And "don't say that" is for a friend.
        "don't" | "dont" => {
            behind.is_empty() || ["do", "touch"].contains(&next) || is_order(next) && !NOT_AGAINST.contains(&next)
        }
        word => is_order(word) || is_foreign(text) || (is_no || turns) && names_thing(&rest),
    }
}

/// "The blue one", and nothing that is told about it: "The blue one was nicer."
fn names_thing(said: &[&str]) -> bool {
    let tells = |word: &&str| word.contains('\'') || TELLS.contains(word);
    said.first().is_some_and(|first| POINTING.contains(first)) && !said.iter().any(tells)
}

/// How a sentence begins before it says what is to be done: "No, wait, could you please".
struct Beginning {
    /// What comes behind that.
    rest: Vec<String>,
    is_no: bool,
    /// "Actually": what goes on is not what they meant.
    turns: bool,
    /// They are content with what was done, or only cry out.
    is_content: bool,
    /// It comes on top of what goes on: "And then".
    is_on_top: bool,
}

impl Beginning {
    fn of(text: &str) -> Beginning {
        let said = after_name(text).unwrap_or_else(|| words(text)).join(" ");
        let said = format!(" {said} ").replace(" do not ", " don't ");
        let all: Vec<&str> = said.split_whitespace().collect();
        let (mut rest, mut last) = (&all[..], "");
        let (mut is_no, mut turns, mut is_content, mut is_on_top) = (false, false, false, false);
        while let Some(first) = rest.first() {
            let begins = |all: &[&[&str]]| all.iter().find(|one| rest.starts_with(one)).map(|one| one.len());
            // "Show me" is an order.
            let asks = begins(REQUESTS).filter(|_| !["show", "tell"].contains(first));
            let (no, turn, content) = (begins(NOES), begins(TURNS), begins(CONTENT));
            let lead = LEADS.contains(first).then_some(1);
            let Some(count) = no.or(turn).or(content).or(asks).or(begins(PAUSES)).or(lead) else { break };
            is_no |= no.is_some();
            turns |= turn.is_some();
            is_content |= content.is_some();
            is_on_top |= ["and", "then", "also"].contains(first);
            (last, rest) = (rest[count - 1], &rest[count..]);
        }
        // "No answer yet", "good work": that is a thing and no order, unless a mark stands between them or it has an object. The ear
        // leaves out many a comma: "No open my mail."
        let is_apart = [',', '.', '!', ';'].iter().any(|mark| text.to_lowercase().contains(&format!("{last}{mark}")));
        let has_object = rest.get(1).is_some_and(|next| OBJECTS.contains(next));
        let can_be_thing = rest.first().is_some_and(|first| *first != "go" && is_order(first));
        if can_be_thing && QUALIFY.contains(&last) && !is_apart && !has_object {
            (rest, is_no) = (&[], false);
        }
        Beginning { rest: rest.iter().map(ToString::to_string).collect(), is_no, turns, is_content, is_on_top }
    }
}

/// It is over with this what the AI has asked them: a yes, a no, or another order.
pub fn answers(text: &str) -> bool {
    agreement(text).is_some() || replaces(text)
}

/// "Okay, great, thank you."
pub fn is_thanks(text: &str) -> bool {
    let said = after_name(text).unwrap_or_else(|| words(text));
    let is_of = |all: &[&str]| said.iter().all(|word| all.contains(&word.as_str()));
    // These say nothing alone: "So, very well, you." And "done" is what they have done.
    !said.is_empty() && said != ["done"] && is_of(THANKS) && !is_of(&["you", "so", "it", "very", "that's", "well"])
}

/// "Okay.", "yes, please", "thanks": where nobody has asked anything, that orders nothing. "Do it" can be the end of an order.
pub fn only_agrees(text: &str) -> bool {
    is_thanks(text) || says_yes(text)
}

/// "Yes", "sure", and not only "okay".
pub fn says_yes(text: &str) -> bool {
    let is_yes = |word: &String| ["yes", "yeah", "yep", "yup", "sure", "please"].contains(&word.as_str());
    agreement(text) == Some(true) && words(text).iter().any(is_yes)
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

fn is_foreign(text: &str) -> bool {
    text.contains(|letter: char| letter.is_alphabetic() && letter > '\u{24f}')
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
/// What an order can begin with. Unlike in `FILLERS`, "you" and "are" are no part of these: "You look tired" is for a friend.
#[rustfmt::skip]
const LEADS: &[&str] = &[
    "hey", "hi", "hello", "okay", "ok", "yo", "please", "now", "um", "uh", "so", "and", "yes", "yeah", "well", "alright", "right",
    "then", "just", "also", "first", "next",
];
#[rustfmt::skip]
const REQUESTS: &[&[&str]] = &[
    &["can", "you"], &["could", "you"], &["would", "you"], &["will", "you"], &["i", "want", "you", "to"], &["i", "need", "you", "to"],
    &["i'd", "like", "you", "to"], &["i", "would", "like", "you", "to"], &["let's"], &["help", "me"], &["show", "me"], &["tell", "me"],
];
#[rustfmt::skip]
const THANKS: &[&str] = &[
    "thanks", "thank", "you", "okay", "ok", "nice", "cool", "great", "good", "perfect", "awesome", "wonderful", "super", "fine",
    "alright", "so", "very", "much", "that's", "it", "job", "well", "done", "lovely", "excellent", "hey", "a", "lot",
];
/// What is going on is not what they want, whatever comes behind that.
#[rustfmt::skip]
const NOES: &[&[&str]] = &[
    &["no"], &["nope"], &["nah"], &["never", "mind", "that"], &["never", "mind"], &["nevermind"], &["forget", "about", "it"],
    &["forget", "about", "that"], &["forget", "about"], &["forget", "it"], &["forget", "that"], &["forget"], &["cancel", "it"],
    &["cancel", "that"], &["cancel"],
];
const TURNS: &[&[&str]] = &[&["actually"], &["instead"], &["sorry"], &["i", "meant"]];
#[rustfmt::skip]
const CONTENT: &[&[&str]] = &[
    &["thank", "you"], &["thanks"], &["good", "job"], &["well", "done"], &["good"], &["great"], &["nice"], &["perfect"], &["cool"],
    &["fine"], &["that's", "fine"], &["that's", "good"], &["that's", "great"], &["that's", "it"], &["that's", "enough"], &["oh"],
];
/// They say nothing about it either way.
#[rustfmt::skip]
const PAUSES: &[&[&str]] = &[
    &["wait", "a", "second"], &["wait", "a", "minute"], &["wait"], &["hold", "on"], &["hang", "on"], &["all", "right"], &["but"], &["i", "said"],
    &["i", "mean"],
];
/// With a word like "answer" or "work" behind them that is a thing.
const QUALIFY: &[&str] = &["no", "good", "great", "nice", "perfect", "cool", "fine"];
const OBJECTS: &[&str] = &["the", "my", "me", "it", "this", "that", "these", "those", "them", "back", "down", "up"];
/// Behind "make" or "go" these want the same, or want it sooner.
#[rustfmt::skip]
const SPURS: &[&str] = &[
    "it", "this", "that", "up", "on", "now", "already", "first", "please", "quick", "quickly", "fast", "faster", "harder", "sooner", "go",
    "for", "your", "time", "easy", "care",
];
/// Behind "don't": it is to go on, or that was said to somebody else.
const NOT_AGAINST: &[&str] = &["stop", "pause", "give", "tell", "say", "look"];
/// With these it is something in particular: "not that one", "no, the blue one".
const POINTING: &[&str] = &["that", "this", "these", "those", "the", "there", "here", "now", "like"];
#[rustfmt::skip]
const TELLS: &[&str] = &[
    "i", "you", "he", "she", "we", "they", "is", "are", "was", "were", "be", "has", "have", "had", "will", "would", "can", "could", "did",
    "does", "never",
];
const ASKING: &[&str] = &["what", "where", "which", "who", "how", "when", "why", "is", "are", "does", "do"];
const ON_SCREEN: &[&str] = &["this", "that", "here", "screen", "page", "window", "app"];
#[rustfmt::skip]
const WORK: &[&str] = &[
    "start", "work", "working", "make", "create", "find", "research", "prepare", "finish", "build", "design", "edit", "render",
    "export", "organize", "summarize", "compare", "translate", "collect", "clean", "fix", "explain", "remind", "print", "reload",
    "google", "calculate", "order", "sort", "log", "continue", "define", "list", "count", "schedule", "hide", "skip",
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
