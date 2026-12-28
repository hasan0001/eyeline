//! What somebody says while the AI works and that changes nothing about the work: "Come on, three left", "finish it instead of thinking
//! so much", "how long is it going to take?". The AI would begin anew because of it, and what it was about to do would be lost.
//!
//! A list of whole sentences would never be complete, and a list of words would take a new order for a "hurry up". So every word has to
//! be explained: it belongs to such a phrase, says nothing by itself, or stands in the order that goes on. One that is left over makes a
//! new message of the sentence. The same as `Driving.swift`.

use crate::aside::is_order;
use crate::words::{asks_whether_it_works, is_same, repeats, says_what, words};
use regex::{Captures, Regex};
use std::sync::LazyLock;

/// What they want with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driving {
    /// It is to go on, and sooner: "Hurry up."
    On,
    /// "How long will it take?"
    HowLong,
    /// "What are you doing?"
    What,
    /// "Are you still there?", "is it done?"
    Whether,
}

/// None: there is something new in what they say while the AI works, or there could be. `order`: all that it is at. `doing`: its step now,
/// as they read it. `is_late`: whoever says the same again so soon can mean it twice.
pub fn nothing_new(text: &str, order: &str, doing: &str, is_late: bool) -> Option<Driving> {
    if wants_other_speed(text, order) || wants_to_know(text, order) {
        return None;
    }
    let is_nudge = || asks_whether_it_works(text).then_some(Driving::Whether);
    let is_again = || (is_late && is_ordered_again(text, order, doing)).then_some(Driving::On);
    driving(text, order).or_else(is_nudge).or_else(is_again)
}

/// The AI has failed at this order, and they want nothing but that it does it after all: "Try again." "Come on."
pub fn wants_again(text: &str, order: &str) -> bool {
    let said = plain(text);
    let left: Vec<&str> = said.split_whitespace().filter(|word| !SAYS_NOTHING.contains(word)).collect();
    AGAIN.contains(&left.join(" ").as_str()) || nothing_new(text, order, "", true).is_some()
}

/// "Scroll down slowly." "Faster."
fn wants_other_speed(text: &str, order: &str) -> bool {
    SPEED.is_match(&plain(text)) && words(order).iter().any(|word| HAVE_SPEED.contains(&word.as_str()))
}

/// "Look up the train." "How long does it take?"
fn wants_to_know(text: &str, order: &str) -> bool {
    TAKES.is_match(&plain(text)) && words(order).iter().any(|word| LOOK_UP.contains(&word.as_str()))
}

/// There is nothing in it but such phrases.
fn driving(text: &str, order: &str) -> Option<Driving> {
    let (said, order) = (plain(text), plain(order));
    // "Click when I say go." "Let me do it." "Don't think so."
    let has_doubts = [" dont think so ", " dont think that "].iter().any(|doubt| said.ends_with(doubt));
    if CUE.is_match(&order) || THEMSELVES.is_match(&said) || tells_how_it_is(&said, &order) || has_doubts {
        return None;
    }
    let ordered = without_limits(&order);
    let of_order: Vec<&str> = ordered.split_whitespace().filter(|word| says_what(word)).collect();
    // "Come on, again!" can be one time more.
    let is_ordered = |word: &str| !ONCE_MORE.contains(&word) && of_order.iter().any(|other| is_same(word, other));
    let begun = ASKS.replace(&said, " ");
    for (asks, what) in [(&*HOW_LONG, Driving::HowLong), (&*WHAT, Driving::What), (&*WHETHER, Driving::Whether)] {
        let rest = asks.replace_all(&begun, " + ");
        // "How long is it?" is about the film.
        let is_of_thing = what == Driving::HowLong && THING_IS.is_match(&rest);
        // "I'm still working on it" is no question.
        let is_of_them = rest.split_whitespace().any(|word| ["i", "im"].contains(&word));
        if rest.contains('+') && !is_of_thing && !is_of_them && explains(&rest, &|_| false) {
            return Some(what);
        }
    }
    let is_ready = READY.replace_all(&begun, " $what$its + ");
    if is_ready.contains('+') && explains(&is_ready, &is_ordered) {
        return Some(Driving::Whether);
    }

    let has = |all: &[&str]| order.split_whitespace().any(|word| all.contains(&word));
    // "It takes an hour" can belong into the letter, and "I'm in a hurry" to the train that they look for. And whoever needs it now does
    // not want to have it deleted.
    let is_fact = |found: &str| {
        !OF_IT.is_match(found)
            && (has(TAKE_FACTS) || has(TAKE_AWAY) && (found.contains("need ") || found.contains("want ")))
    };
    let is_long = |long: &Captures| if is_fact(&long[0]) && !WHY.is_match(&said) { " " } else { " + " };
    let mut rest = LONG.replace_all(&said, is_long).into_owned();
    if rest.contains('+') {
        // "Why does one letter take so long?"
        rest = WHY.replace_all(&rest, " ").into_owned();
    }
    rest = NEEDED.replace_all(&rest, " $what + ").into_owned();
    rest = STATES.replace_all(&rest, |state: &Captures| if is_fact(&state[0]) { " " } else { " » " }).into_owned();
    rest = ALONE.replace_all(&rest, " » ").into_owned();
    rest = HASTE.replace_all(&rest, " + ").into_owned();
    // Not "let's go home".
    rest = rest.replace(" lets go", " »");
    // "Scroll slowly." "Faster." And "go on" is more than they had ordered.
    if !has(HAVE_SPEED) {
        rest = SPEED.replace_all(&rest, " » ").into_owned();
        if !has(LIMITS) && !has_to_wait(&order) {
            rest = DONT_STOP.replace_all(&rest, " » ").into_owned();
            rest = GO_ON.replace_all(&rest, " + ").into_owned();
        }
    }
    let ends = |word: &&str| ENDED_BY_PRESS.contains(word);
    // "Finish with the letter" is the end of it.
    if !has(LIMITS)
        && !has_to_wait(&order)
        && !said.split_whitespace().any(|word| ends(&word))
        && !said.contains(" finish with ")
    {
        rest = FINISH.replace_all(&rest, " + ").into_owned();
        if rest.contains('+') {
            rest = IN_TIME.replace_all(&rest, " ").into_owned();
        }
    }
    let drives = rest.contains(['+', '»']);
    rest = LEFT.replace_all(&rest, " ").into_owned();
    // "Make it quick, thirty minutes" says how long the meeting is.
    if !has(TAKE_FACTS) {
        rest = TIME.replace_all(&rest, " ").into_owned();
    }
    rest = BESIDE.replace_all(&rest, " ").into_owned();
    // "Come on, my photos!" is no reason to delete them sooner.
    if has(TAKE_AWAY) && !has(&["my"]) && rest.contains(" my ") {
        return None;
    }
    (drives && explains(&rest, &is_ordered) && !orders_otherwise(&rest, &order)).then_some(Driving::On)
}

/// With the next words it can still become that. `order` as above.
pub fn may_be_driving(text: &str, order: &str) -> bool {
    let (said, order) = (plain(text), plain(order));
    let is_ordered = |word: &str| order.split_whitespace().any(|other| says_what(other) && is_same(word, other));
    let is_one = |word: &str| SAYS_NOTHING.contains(&word) || BEGIN.contains(&word) || is_ordered(word);
    // "Open the folder." "With the red ones." That must not wait.
    let goes_on = said.split_whitespace().next().is_some_and(|first| NO_BEGIN.contains(&first) || FEW.contains(&first));
    !goes_on && said.split_whitespace().all(is_one)
}

/// No word is left that says something.
fn explains(rest: &str, is_ordered: &dyn Fn(&str) -> bool) -> bool {
    let said: Vec<&str> = rest.split_whitespace().collect();
    said.iter().enumerate().all(|(at, word)| {
        let before = at.checked_sub(1).map_or("", |at| said[at]);
        let next = said.get(at + 1).copied().unwrap_or_default();
        match *word {
            // "Say hurry up" is a text, and so is "write to Kim that it takes forever". Not "write the letter, come on".
            "+" | "»" => {
                let behind =
                    said[..at].iter().rposition(|word| TAKE_WORDS.contains(word)).map(|from| &said[from + 1..at]);
                behind.is_none_or(|behind| behind.iter().any(|word| HAVE_THING.contains(word)) && before != "that")
            }
            // "Come on, that" is something that they see now, and "this is" was cut off from what they say about it.
            "this" | "that" | "these" | "those" => {
                let about = said[at + 1..].iter().find(|word| !["is", "are", "just", "really", "all"].contains(word));
                is_ordered(next) || about.is_some_and(|about| ["+", "»"].contains(about))
            }
            // "Four more, come on!" But one more is one more.
            "more" => FEW.contains(&before) && ["", "+", "»"].contains(&next),
            word if FEW.contains(&word) => next == "more" || is_ordered(word),
            // "Finish all the levels" is more than the first one.
            "all" => before == "it" || next == "good" || is_ordered("all") || is_ordered("every"),
            // "Just the letter" is less than they had ordered.
            "just" => !["the", "my", "this", "that", "these", "those"].contains(&next),
            // Whoever still needs the photos does not want to have them deleted.
            "need" | "want" => ["you", "to", "+", "»", ""].contains(&next),
            // "I'm tired of the game."
            "of" => !["", "+", "»"].contains(&before),
            // "First the letter."
            "first" | "last" => is_ordered(word) && is_ordered(next),
            // "Fill it in!"
            "in" | "out" | "off" => ["it", "them"].contains(&before),
            // "Go on, then."
            "then" => next.is_empty() && ["+", "»"].contains(&before),
            // "Come on, go!"
            "go" => ["", "+", "»"].contains(&next) && ["+", "»"].contains(&before),
            // At the beginning it comes on top of the order: "And that I'm waiting."
            "and" => at > 0,
            word => SAYS_NOTHING.contains(&word) || is_ordered(word) && is_driven(&said, at),
        }
    })
}

/// "No time for the letter" and "let's go with the letter" say something else about it, "the film is too slow" too, and "faster trains" are
/// trains. But "finish the letter faster" and "play it faster" drive on.
fn is_driven(said: &[&str], at: usize) -> bool {
    let mark = |word: &&&str| ["+", "»"].contains(*word);
    match said[..at].iter().rfind(mark) {
        Some(before) => *before == "+",
        None => said[at..].iter().find(mark) != Some(&"»") || said[..=at].iter().any(|word| is_order(word)),
    }
}

/// "It's open already": then it has not to be opened. And of "come on, it's perfect" nothing more has to be done, but "it's good, keep going"
/// drives on.
fn tells_how_it_is(said: &str, order: &str) -> bool {
    let said: Vec<&str> = said.split_whitespace().collect();
    let is_verb = |word: &str| order.split_whitespace().any(|other| is_order(other) && is_same(word, other));
    let tells = |at: usize| {
        let mut behind = said[at + 1..].iter().skip_while(|word| ["already", "still", "now"].contains(word));
        ["its", "thats", "theyre"].contains(&said[at]) && behind.next().is_some_and(|word| is_verb(word))
    };
    let is_enough = |at: usize| {
        let beside = ["already", "still", "now", "all", "really", "so"];
        let mut behind = said[at + 1..].iter().filter(|word| !beside.contains(word));
        said[at] == "its" && behind.next().is_some_and(|word| PRAISES.contains(word)) && behind.next().is_none()
    };
    // "I deleted them already."
    let have_done = |at: usize| {
        let done = said[at + 1..].iter().find(|word| !["already", "have", "just"].contains(word));
        ["i", "we"].contains(&said[at]) && done.is_some_and(|word| word.ends_with("ed") && is_verb(word))
    };
    (0..said.len()).any(|at| tells(at) || is_enough(at) || have_done(at))
}

/// They say something else about it than the order did: "Open the letter and close the window." "Come on, close the letter."
fn orders_otherwise(rest: &str, order: &str) -> bool {
    let verb_before = |said: &[&str]| said.iter().rfind(|word| is_order(word)).map(ToString::to_string);
    let (said, order): (Vec<&str>, Vec<&str>) = (rest.split_whitespace().collect(), order.split_whitespace().collect());
    let is_thing = |word: &str| says_what(word) && !is_order(word) && !["+", "»"].contains(&word);
    (0..said.len()).filter(|at| is_thing(said[*at])).any(|at| {
        let phrase = said[..at].rsplit(|word| ["+", "»"].contains(word)).next().unwrap_or_default();
        let Some(verb) = verb_before(phrase) else { return false };
        let mut places = (0..order.len()).filter(|place| is_same(said[at], order[*place]));
        let first = order.iter().find(|word| says_what(word)).map(ToString::to_string);
        !places.any(|place| verb_before(&order[..place]).or(first.clone()).is_none_or(|ordered| ordered == verb))
    })
}

/// "Order a pizza and stop before you pay": to pay is not ordered. And of "close the window when it rains" nothing is ordered yet.
fn without_limits(order: &str) -> String {
    let words: Vec<&str> = order.split_whitespace().collect();
    let steps = words.split(|word| ["and", "then"].contains(word)).filter(|step| !waits_for_something(step));
    steps.flat_map(|step| step.iter().take_while(|word| !LIMITS.contains(word))).copied().collect::<Vec<_>>().join(" ")
}

/// But "look up when it begins" and "tell me when it is full" can begin at once.
fn waits_for_something(step: &[&str]) -> bool {
    let is_asked = |at: usize| at > 0 && BEFORE_QUESTION.contains(&step[at - 1]);
    step.iter().enumerate().any(|(at, word)| CONDITIONS.contains(word) && !is_asked(at))
}

/// "Do it now" says something new then.
fn has_to_wait(order: &str) -> bool {
    let words: Vec<&str> = order.split_whitespace().collect();
    words.split(|word| ["and", "then"].contains(word)).any(waits_for_something)
}

/// The same order once more: "Open the letter!" With `doing` also while it opens that and the ear had not understood the word: "Append
/// the letter." "I need you to open the letter."
fn is_ordered_again(text: &str, order: &str, doing: &str) -> bool {
    let (said, order) = (plain(text), plain(order));
    if CUE.is_match(&order) || THEMSELVES.is_match(&said) || tells_how_it_is(&said, &order) {
        return false;
    }
    let of = |all: &str, left_out: &[&str]| {
        all.split_whitespace().filter(|word| !left_out.contains(word)).collect::<Vec<_>>().join(" ")
    };
    let ordered = without_limits(&order);
    let said = BESIDE.replace_all(&said, " ").replace(" yet ", " ").replace(" them ", " it ");
    let is_place = |word: &str| ["first", "last"].contains(&word);
    let wanted: Vec<&str> = said.split_whitespace().filter(|word| says_what(word)).collect();
    if !wanted.is_empty() && wanted.iter().all(|word| is_place(word))
        || wanted.iter().any(|word| ONCE_MORE.contains(word))
    {
        return false;
    }
    // Whoever has it compare two pages means one of them.
    let is_heard = !ordered.split_whitespace().any(|word| is_order(word) && !["go", "open"].contains(&word));
    let opens = is_heard && doing.to_lowercase().contains("opening") && said.contains(" open ");
    // "The old ones" can be another wish, however often the order names them.
    let verbs: Vec<&str> = ordered.split_whitespace().filter(|word| says_what(word)).collect();
    let is_verb =
        |(at, word): (usize, &&str)| (at == 0 || is_order(word)) && wanted.iter().any(|said| is_same(said, word));
    if !opens && !verbs.iter().enumerate().any(is_verb) {
        return false;
    }
    let what = of(&said, &["open", "game", "page", "site", "website"]);
    // "Close the folder" is not "put it into the folder and close the window".
    !orders_otherwise(&said, &order) && repeats(&said, &ordered) || opens && repeats(&what, &ordered)
}

/// Small words with a space around each, and always the short form.
fn plain(text: &str) -> String {
    let said = format!(" {} ", words(text).join(" ").replace('\'', ""));
    let short = [
        (" i am ", " im "),
        (" do not ", " dont "),
        (" you are ", " youre "),
        (" it is ", " its "),
        (" that is ", " thats "),
        (" what is ", " whats "),
        (" there is ", " theres "),
        (" it has been ", " its been "),
        (" gonna ", " going to "),
        (" gotta ", " got to "),
        (" whys ", " why is "),
        (" whens ", " when is "),
        (" hows ", " how is "),
        (" youve ", " you have "),
        (" ive ", " i have "),
        (" cmon ", " come on "),
        (" comon ", " come on "),
        (" hurryup ", " hurry up "),
    ];
    short.into_iter().fold(said, |said, (long, short)| said.replace(long, short))
}

/// They mean something by themselves only together with others.
#[rustfmt::skip]
const SAYS_NOTHING: &[&str] = &[
    "okay", "ok", "hey", "hi", "hello", "yo", "please", "eyeline", "claude", "codex", "now", "just", "um", "uh", "so", "well", "oh", "ah",
    "alright", "already", "man", "dude", "bro", "buddy", "mate", "god", "jesus", "jeez", "gosh", "ugh", "wow", "seriously", "honestly", "literally", "like", "even",
    "finally", "today", "i", "im", "you", "lets", "them", "youre", "we", "it", "its", "is", "are", "be", "been", "can", "could", "would", "will",
    "do", "does", "to", "the", "a", "an", "of", "for", "with", "my", "your", "all", "really", "actually", "still", "need", "want", "got",
    "have", "yes", "yeah", "said", "and", "good", "nice", "great", "perfect", "cool", "+", "»",
];
/// What is left then of "please try it again now".
#[rustfmt::skip]
const AGAIN: &[&str] = &[
    "try again", "try that again", "try this again", "try once more", "try one more time", "again", "once more", "one more time", "retry",
];
/// Such a phrase can begin with these, besides.
#[rustfmt::skip]
const BEGIN: &[&str] = &[
    "come", "one", "hurry", "harry", "app", "go", "lets", "quick", "quickly", "faster", "quicker", "speed", "little", "bit", "too", "slow",
    "why", "what", "whats", "how", "long", "longer", "much", "many", "when", "taking", "take", "takes", "time", "waiting", "dont", "stop",
    "instead", "thinking", "think", "enough", "less", "keep", "going", "continue", "carry", "on", "get", "finish", "complete", "done",
    "finished", "ready", "almost", "nearly", "there", "left", "remaining", "two", "three", "four", "five", "ten", "minutes", "seconds", "this",
    "that", "did", "stuck", "working", "doing", "happening", "any", "nothing", "far", "at", "or", "something", "hear", "me",
];
/// With one of these they go on with the sentence before.
#[rustfmt::skip]
const NO_BEGIN: &[&str] = &[
    "and", "with", "for", "of", "to", "the", "a", "an", "or", "at", "like", "all", "one", "left", "me", "something", "minutes", "seconds", "my",
    "your", "this", "that", "there", "them",
];
const PRAISES: &[&str] = &["good", "nice", "great", "perfect", "cool"];
const FEW: &[&str] = &["two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
/// They take any words behind them as a text.
#[rustfmt::skip]
const TAKE_WORDS: &[&str] = &[
    "say", "tell", "type", "write", "reply", "answer", "post", "text", "ask", "message", "translate", "spell", "google", "search", "note",
    "comment", "dictate", "remember",
];
/// Then what comes behind that is no text: "Write the letter, come on."
const HAVE_THING: &[&str] = &["the", "a", "an", "my", "your", "this", "that", "it", "them"];
/// What they say of themselves and of the time can belong to such an order.
#[rustfmt::skip]
const TAKE_FACTS: &[&str] = &[
    "say", "tell", "type", "write", "reply", "answer", "post", "text", "ask", "message", "email", "mail", "send", "note", "remind", "invite",
    "comment", "find", "look", "search", "check", "book", "plan", "schedule", "compare", "choose", "buy", "order", "reserve", "calculate", "timer",
    "alarm", "reminder", "calendar",
];
const TAKE_AWAY: &[&str] = &[
    "delete",
    "remove",
    "trash",
    "empty",
    "close",
    "quit",
    "archive",
    "uninstall",
    "clear",
    "erase",
    "cancel",
    "throw",
    "replace",
];
const LOOK_UP: &[&str] = &["find", "look", "search", "check", "compare", "calculate", "plan"];
/// Also when the order has the same word, that is one more, or something else.
const ONCE_MORE: &[&str] = &["again", "another", "other", "next", "more", "back", "undo", "later"];
/// Work with one of these goes on and on, or at a speed.
#[rustfmt::skip]
const HAVE_SPEED: &[&str] = &[
    "scroll", "scrolling", "zoom", "volume", "louder", "quieter", "brighter", "darker", "brightness", "video", "film", "movie", "music", "song",
    "track", "clip", "audio", "sound", "voice", "speed", "playback", "animation", "slow", "slowly", "slower", "faster", "drag", "move", "swipe",
    "skip", "turn", "walk", "drive", "read", "reading", "reel", "gif", "podcast", "playlist", "timelapse", "footage", "shot", "scene",
    "timeline", "intro", "outro", "transition", "slideshow", "slides", "presentation", "recording", "record", "animate", "tempo", "mouse",
    "cursor", "pointer", "scrolls", "videos", "clips", "reels", "shorts",
];
/// It was not to go beyond something.
const LIMITS: &[&str] = &[
    "before", "until", "till", "unless", "dont", "not", "never", "but", "except", "only", "stop", "wait", "ask",
    "without",
];
/// It was not to begin before that.
const CONDITIONS: &[&str] = &["when", "if", "once", "after", "whenever"];
const BEFORE_QUESTION: &[&str] = &["me", "us", "him", "her", "them", "up", "out", "see", "check", "ask", "know"];
/// Whoever finishes one of these presses a last button, or hangs up.
#[rustfmt::skip]
const ENDED_BY_PRESS: &[&str] = &[
    "order", "purchase", "payment", "checkout", "booking", "call", "meeting", "recording", "stream", "chat", "session", "form", "registration",
    "signup", "subscription", "trial", "transaction", "transfer", "timer", "auction", "exam", "test", "quiz", "survey",
];

const NUMBER: &str = "(\\d+|a|an|one|two|three|four|five|six|seven|eight|nine|ten|twelve|fifteen|twenty|thirty|forty|fifty|sixty|hundred|\
                      thousand|half an|a few|few|a couple of|the whole|a whole|one whole|whole|all)";
const SPAN: &str =
    "(seconds?|secs?|minutes?|mins?|hours?|days?|weeks?|months?|years?|night|morning|evening|century|eternity)";

/// Whole words, however they stand together. N is a number and S a time.
fn pattern(parts: &[&str]) -> Regex {
    let all = parts.join("|").replace("{N}", NUMBER).replace("{S}", SPAN);
    Regex::new(&format!("\\b({all})\\b")).expect("a pattern that is right")
}

static CUE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(when|until|till|if|once|as soon as|whenever) i (say|tell|shout|give|ask|nod|clap)",
        "on my (mark|signal|command|word)",
    ])
});
static THEMSELVES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "let me (do|finish|play|try|have|go)",
        "(can|may|should|could) i",
        "i (can|will|want to|would like to)",
        "ill",
        "myself",
        "yourself",
        "i (do|finish|get) (it|them|this|that)",
        "im (doing|finishing)",
        // They have it already, or have not made up their mind.
        "(i|we) (already |still )*(have |got )*(have|got) (it|them|one|this|that)",
        "(i|we) dont think",
        "im (still |just |only |always |already )*thinking",
        "i have been thinking",
    ])
});
static HASTE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "come (on|one)",
        "(hurry|harry|curry) (it |the (hell|heck|fuck) )?(up|app)( (a|some) (little|bit|more))?",
        "hurry",
        "be quick( about it)?",
        "quick(ly)?",
        "chop chop",
        "(lets )?go( go)+",
        "(lets |just )?go already",
        "go for it",
        "(get a|lets|lets get a) move( on)?",
        "step on it",
        "pick up the pace",
        "fast( fast)*( please)",
        "fast( fast)+",
        "(a bit |a little |some )?more speed",
        "what are you waiting for",
        "(dont )?(keep|keeping|let|letting|make|making) me wait(ing)?( so long| this long| forever)?",
        "any (day|time|moment|minute) now",
        "taking your (sweet |own )?time",
        "(make it|be) (quick|fast)",
        "(work )+work",
        // It thinks.
        "(instead of|stop|no|no more|without|enough|enough with|less|quit|with|done|still|keep|always|only|just) (just |only |all |the |this |that |your |of |like )*(over ?)?thinking( about it)?( so| too| that)?( much| long| hard)?( all (day|night|the time))?",
        "dont (over ?)?think( about it)?( so| too| that| this)?( much| long| hard)?",
        "((why|how come) (do|are) )?(you|youre|you have been) (just |only |still |always |keep )*(over ?)?thinking( so| too| that| way too)?( much| long)?",
        "you (just |only |still |always )*think (so|too|that|way too) (much|long)",
        "you (just |only |still |always )*think (for|like) (for |a |like )*(whole )?({N} )?({S}|ages|ever|forever)",
        "(thinking )+thinking",
        "(too much|so much|all this|all the) thinking",
        "((why|how come) (do|are) (you|we) )?(have to |need to |must |all this |so much )?think(ing)? (so|too|that|way too|this) (much|long|hard)",
        "(you have |youre )?been thinking",
        "think (less|faster|quicker)",
        "(youre |its )?(almost|nearly) there",
        "youre (almost|nearly|so close|close|half ?way)( there| done| finished| through| to it)?",
        "you dont (need|have) to think( about it)?( so much)?",
    ])
});
/// With something that they have ordered behind it, that is to be left out, or has time: "Stop wasting time with the letter."
static ALONE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(stop |dont |youre )?(waste|wasting) (my |our |any |so much )?time",
        // It has time. That changes nothing either.
        "take (your|you|youre) time",
        "(theres |im in |in )?no (rush|hurry|stress|pressure)",
        "(theres )?no need to (rush|hurry|think)",
        "dont (rush|hurry|stress)( it| yourself)?",
    ])
});
/// They say something of themselves and of the time. See `TAKE_FACTS`.
static STATES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        // How long they have waited. But whoever has not to wait orders something.
        "(im|i have been|we have been|been|still|were) (still |just |been )*waiting( here| for (you|it|this|so long|too long|that long|ages))*",
        "i have to wait( so long| this long| forever)?",
        "we have to wait (so long|this long|forever)",
        "its been (like |almost |already |over |more than |about )*({N} )?({S}|ages|forever)( now| already)*",
        "(its|it has) been (a|quite a|such a)? ?(while|long time|long enough)",
        "(cant|i dont|we dont) wait( (all (day|night)|any longer|any more|forever|that long))?",
        // There is no time.
        "(dont|havent|havent got|aint got|not) (have |got )?(all (day|night|morning)|the whole (day|night)|(any |the |much |that much )?time|forever)( for (this|that|it))?",
        "(have |got |theres )?no time( for (this|that|it))?",
        "(the |our |my )?time is running( out)?",
        "running out of time",
        "(the )?clock is ticking",
        "in a (hurry|rush)",
        "(needs|has|have) to be (done|finished|ready) (right |by )?(now|today|soon|fast)",
        "(need|want) (it|this|that|this thing) (right |very |really )*(now|fast|quickly|quick|asap|soon|today|immediately|done|finished|ready)",
    ])
});
/// It takes long.
static LONG: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(it |you |this |that |dont )?(always |just |still |even )*(take|takes|taking|took|need|needs)( you| it| me| this)*( (so|too|way too|that|this|really|such) (damn |fucking |freaking |very )?(long|much time)| (like |literally |about )*(forever|ages|years|hours|days|all (day|night)|a long time|an eternity|an age))( (to|for) (think|do it|do this|do that|finish|finish it|answer|respond|react|start|get going|this|that|it))?( to| for)?",
        // "It takes ten minutes" is something that has to be known, and "I need a minute" is a wait.
        "(it |you |this |that |dont )?(always |just |still |even )*(taking|took|(take|takes)( you)? (like|literally))( you| it| me| this)*( like| literally| about)* {N} {S}( (to|for) (think|do it|do this|do that|finish|finish it|answer|respond|react|start|get going|this|that|it))?( to| for)?",
        "(whats taking|what takes)( you| it| this)*( so| that| this)?( damn)?( long)?",
    ])
});
/// The AI takes it, and nothing else.
static OF_IT: LazyLock<Regex> =
    LazyLock::new(|| pattern(&["you|think|answer|respond|react|taking|whats?|all (day|night)"]));
static THING_IS: LazyLock<Regex> = LazyLock::new(|| pattern(&["is|was|be|last"]));
static TAKES: LazyLock<Regex> = LazyLock::new(|| pattern(&["how long does (it|this|that) take"]));
static WHY: LazyLock<Regex> = LazyLock::new(|| pattern(&["(why|how|how come) (is|does|do|are|can|could|did)"]));
/// "I need that letter done."
static NEEDED: LazyLock<Regex> =
    LazyLock::new(|| pattern(&["(need|want) (?<what>((the|my|this|that|these|those) )?[a-z]+) (done|finished|ready)"]));
static SPEED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(go |do it |work |be |think )?(a |just a )?(little |bit |lot |much |little bit )?(faster|quicker)( than (this|that))?",
        "speed( it| this)? up( a)?( little| bit| lot)?( bit)?",
        "youre slow",
        "(could|can) you be any slower",
        "((why|how) (is|are|can) (it |you |this |that |everything )?(be )?)?(always |just )?(so|too|way too|very|really|such|super|damn|fucking|freaking|painfully|extremely)( damn| fucking| freaking| very)? slow( today)?",
        "why (is|are) (it|you|this|that|everything) (being )?(so )?slow",
    ])
});
static GO_ON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "keep (on )?(going|working|at it|it up|pushing|doing it)( on it| with it)?",
        "(go|carry) on( with (it|this|that))?",
        "continue( with (it|this|that))?",
        "go ahead( and)?",
    ])
});
/// But "don't stop the clock" is about the clock.
static DONT_STOP: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&["dont (you )?(stop|give up)( now| here| yet)?( (until|till) (youre|its) (done|finished|over|ready))?"])
});
static FINISH: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "do it",
        "do (your|the) (job|work|thing)",
        "get (it|this|that|the (job|work|thing)) (done|over with|finished|going)",
        "get (going|moving|to work)",
        "get on with (it|this|that|your work|the work|the job)",
        "get (it|this|that|the (job|work|thing)) over with",
        "(finish|finishing|complete|wrap)( (it|this|that))?( up| off)?( (the|your) (job|work|task|rest|whole thing))?",
    ])
});
/// Where something is to be finished, that is how soon. "Do it in ten minutes" can mean later.
static IN_TIME: LazyLock<Regex> =
    LazyLock::new(|| pattern(&["(within|in under|in less than|under) (like |about )?{N} (more )?{S}"]));
static LEFT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(theres |there are |you have |only |just |still )*({N}|a couple)( of them| more)?( [a-z]+)? (left|remaining|to go|missing)( to go| now)?",
        "(youre |its )?(almost|nearly|half ?way|so close|close)( there| done| finished| ready| over| through)",
    ])
});
static TIME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(for |since |like |about |just )*{N} (more )?{S}( now| already)?",
        "(for )?(forever|ages|years|hours|all (day|night)|the whole (day|time))",
    ])
});
static BESIDE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "oh my god|for gods sake|for (fucks|fuck|christs) sake|what the (hell|heck|fuck)|right now|at once|as (fast|quick|quickly|soon) as (you can|possible)",
        "damn|dammit|omg|asap|immediately|on it|by now|wake up|lazy",
        "you (have )?got this|you can do (it|this)|(are )?you (kidding|serious)( me)?|are you kidding me",
        "relax|christ|yep|yup|mhm|for everything|over there|and (act|work)|(way |much )?too long|what you (have )?started",
        // Why it has to be soon.
        "im (so |really |very |getting |already )*(late|tired|bored|hungry|getting old here|impatient|annoyed|dying here|losing patience)",
        "i (need to|have to|must|got to|have got to) (go|leave|run|sleep)( soon| now)?( in {N} {S})?",
    ])
});
/// "Can you tell me how long". But "wait, what are you doing?" is a stop.
static ASKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^ ((hey|so|but|okay|please|and|now|just|eyeline) )*((can|could|will|would) you )?((please|just) )*((tell|let) me (know )?)?")
        .expect("a pattern that is right")
});
static HOW_LONG: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(for )?how (much )?(long|longer|more time|time)( (more|will|does|do|is|are|did|would|itll|usually|normally|exactly|about|it|this|that|you|we|i|going to|have to|need to|still|even|really|need|needs|think|thinking))* (more|you|take|takes|taking|wait|think|thinking|need)( (you|this|that|it|to|now))*( (for|until) (it|this|that|youre done|its done))?",
        "(for )?how (much )?(long|longer|more time)( (more|now|still|exactly))*( until (youre|its) done)?",
        "how many (more )?(minutes|seconds|hours)( (more|will|do|does|it|you|this|that|need|still|take))*",
        "how long( more| you need)?",
        "do you need (much |any |a lot of |some )*(more|much|longer)( more)?( time)?",
        "(will|does|is|would|are) (it|this|that|you) (still )?(going to )?(be |take |need )(you |much |very |so |too |that |still )*(long|longer|a while|forever|ages)",
        "when (will|are|do|would) (you|it|this|that) (going to )?(be |get )?(done|finished|ready|finish)( with (it|this|that))?",
        "when is (it|this|that) (done|finished)",
    ])
});
static WHAT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(what|whats) (the (hell|heck|fuck) |on earth |exactly )?(are |is )?(you |youre |eyeline )(actually |even |still |just )*(doing|up to|working on)( right now| now| over there| there| here| at the moment| all (this|the) time)?",
        "(what|whats) (the (hell|heck|fuck) )?(is )?(going on|happening)( there| here| now| right now| over there)*",
        "whats (the|your) (status|progress|hold ?up|delay)",
    ])
});
static WHETHER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(are )?(you|we) (still |even |actually |really |just |already )*(working|working on (it|this|that)|at it|on it|doing (it|something|anything)|there|alive|awake|asleep|sleeping|frozen|stuck|dead|busy|thinking|listening to me|listening|loading|okay|ok|alright|with me|broken|(almost |nearly )?(done|finished|ready|there|through))( or (something|what|not|sleeping|thinking))?( yet| now| already)?( with (it|this|that))?",
        "youre (still )?(stuck|frozen|sleeping|asleep)( or (something|what))?",
        "did you (get stuck|freeze|crash|die|fall asleep|hang|hear me|(already )?finish|(even |already )*start|(even |already )*begin)( it| this| that| or something)?( yet| already)?",
        "did you (hear|get|understand|catch) (me|that|it)",
        "(finished|ready) yet",
        "will (it|this|that|you) be (done|finished|ready)( soon| today| now)?",
        "have you (already |even )*(finished|started|done it)( it| this| that)?( yet| already)?",
        "is (it|this|that|everything) (still |even |all |almost |nearly )*(done|finished|ready|working|stuck)( or (something|what|not))?( yet| now| already)?",
        "(still working|done yet|almost done|nearly done|almost finished|almost ready)( on it)?",
        "how (is|are) (it|this|that|everything|things) (going|coming along|coming|looking)( over there| there| so far)?",
        "how are (we|you) (doing|coming along|getting on)( with (it|this|that))?( so far| there)?",
        "why (are|arent) you (not )?doing (anything|nothing)",
        "why (are you|arent you) (not )?moving",
        "(is )?everything (ok|okay|alright|fine|good)( there)?",
        "(status|progress)( report| update)?",
        "how far (are you|along (are you|is it))( now| already| with (it|this|that))*",
        "how far (have you|did you) (come|got|gotten|get)",
        "where are (we|you) at( now| with (it|this|that))?",
        "(is there )?any (progress|news|updates?|luck)( yet)?",
        "(is )?(anything|something) (even )?happening( at all| yet)?",
        "((why is|i see|theres|there) )?nothing( is|s)? happening( here| there| at all)?",
        "(can|do|did) you (even |still )?hear me",
        "(is )?(anybody|anyone|somebody) (there|here|home)",
    ])
});
/// Whether that is ready which they have ordered: "Is the letter done?"
static READY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&[
        "(is|are) (?<what>((the|my|your|all) )+[a-z]+) (done|finished|ready|complete)( yet| now| already)?",
        // Not "how is the weather looking?"
        "how (is|are) (?<its>((the|my|your) )+[a-z]+) coming( along)?( so far)?",
    ])
});
