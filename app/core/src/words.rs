//! What is said, reduced to its words, and the few things that the eye understands from them alone.

use crate::ending::Ending;
pub use parts::is_of_a_word;

/// "Stop, please!" is ["stop", "please"].
pub fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('’', "'");
    let words = text.split(|c| !is_of_a_word(c) && c != '\'').filter(|word| !word.is_empty());
    words.map(str::to_string).collect()
}

#[rustfmt::skip]
const STOPS: &[&str] = &[
    "stop", "stop it", "stop that", "stop talking", "cancel", "cancel that", "never mind", "nevermind", "be quiet",
    "quiet", "shut up", "wait", "hold on", "enough", "that's enough",
];
#[rustfmt::skip]
const FILLERS: &[&str] = &["okay", "ok", "hey", "please", "eyeline", "no", "now", "just", "claude", "codex", "um", "uh"];

/// What people say around "stop" without meaning anything else.
#[rustfmt::skip]
const BESIDE_STOP: &[&str] = &[
    "stop", "it", "that", "this", "talking", "doing", "everything", "all", "right", "there", "here", "immediately", "working",
    "on", "what", "whatever", "you're", "youre", "you", "are", "i", "said", "told", "to", "do", "don't", "dont", "anymore",
    "already", "at", "once", "clicking", "typing",
];
const NOT: &[&str] = &["don't", "dont", "not", "never"];

/// The person wants it to stop, and nothing else: "Okay, stop." but not "stop the video".
pub fn means_stop(text: &str) -> bool {
    let said: Vec<String> = words(text).into_iter().filter(|word| !FILLERS.contains(&word.as_str())).collect();
    // People say it again and again: "Stop, stop!", "wait wait", "I said stop doing that".
    let mut once = said.clone();
    once.dedup();
    if [&said, &once].iter().any(|said| STOPS.contains(&said.join(" ").as_str())) {
        return true;
    }
    let is_beside = |word: &String| BESIDE_STOP.contains(&word.as_str());
    let Some(at) = said.iter().position(|word| word == "stop").filter(|_| said.len() <= 9) else { return false };
    said.iter().all(is_beside) && (at == 0 || !NOT.contains(&said[at - 1].as_str()))
}

/// Not only what it does now, but also what goes on in the background: "Stop, stop!", "stop everything".
pub fn means_stop_all(text: &str) -> bool {
    let said = words(text);
    let times = said.iter().filter(|word| *word == "stop").count();
    means_stop(text) && (times > 1 || said.iter().any(|word| word == "everything" || word == "all"))
}

#[rustfmt::skip]
const YES: &[&str] = &[
    "yes", "yeah", "yep", "yup", "sure", "okay", "ok", "allow", "it", "that", "go", "ahead", "do", "please", "fine", "alright",
];
const NO: &[&str] = &["no", "nope", "nah", "don't", "not", "deny"];
/// Say nothing either way.
const NEITHER: &[&str] = &["eyeline", "claude", "codex", "thanks", "um", "uh"];

/// A yes or a no and nothing else, or none.
pub fn agreement(text: &str) -> Option<bool> {
    let said = words(text);
    let said: Vec<&str> = said.iter().map(String::as_str).filter(|word| !NEITHER.contains(word)).collect();
    let is_answer = !said.is_empty() && said.iter().all(|word| YES.contains(word) || NO.contains(word));
    is_answer.then(|| !said.iter().any(|word| NO.contains(word)))
}

/// The microphone has heard the voice of the eye itself, which said these sentences.
pub fn is_echo(heard: &str, sentences: &[String]) -> bool {
    let heard = words(heard);
    let said: Vec<Vec<String>> = sentences.iter().map(|sentence| words(sentence)).collect();
    // Many answers are one word of the question: "Now or later?" "Later."
    if heard.len() < 2 {
        return said.contains(&heard);
    }
    said.concat().windows(heard.len()).any(|part| part == heard)
}

/// They only want to know whether it is there: "Hello?", "can you hear me?"
pub fn asks_whether_it_is_there(text: &str) -> bool {
    let said = words(text);
    let rest = without(&said, &[GREETS, FILLERS]);
    if rest.is_empty() { greets(&said) } else { is_made_of(&|phrase| CALLS.contains(&phrase), &rest) }
}

/// They only want to know whether it is still at it: "Hello?", "how long will it take?", "come on, hurry up".
pub fn asks_whether_it_works(text: &str) -> bool {
    let said = words(text);
    let rest = without(&said, &[GREETS, FILLERS, PADDING]);
    if rest.is_empty() { greets(&said) } else { is_made_of(&is_nudge, &rest) }
}

/// With the next words it can still become that: "how", "come".
pub fn may_ask_whether_it_works(text: &str) -> bool {
    let said = words(text);
    let rest = without(&said, &[GREETS, FILLERS, PADDING]);
    let begins_one = |at: usize| begins_nudge(&rest[at..].join(" ")) && is_made_of(&is_nudge, &rest[..at]);
    // "No" can take the order back.
    !said.iter().any(|word| word == "no") && (rest.is_empty() || (0..rest.len()).any(begins_one))
}

/// They can belong to the order that was just given, though they sound like "hurry up": "Write to Kim." "Hello."
pub fn can_end(order: &str, text: &str) -> bool {
    let (order_said, said) = (words(order), words(text));
    let is = |at: usize, all: &[&str]| order_said.get(at).is_some_and(|word| all.contains(&word.as_str()));
    let begins_step = |at: usize| at == 0 || [BEFORE_STEP, FILLERS, GREETS, PADDING].iter().any(|all| is(at - 1, all));
    // "Tell me" is a question.
    let takes_words = (0..order_said.len()).any(|at| is(at, TAKE_WORDS) && begins_step(at) && !is(at + 1, &["me"]));
    // "Make the video." "Faster."
    let is_how = matches!(without(&said, &[FILLERS, PADDING])[..], ["faster" | "quicker"]);
    takes_words || is_how || Ending::of(order) == Ending::Hanging
}

/// An "okay" or a "yes" can still belong to this order: many a button is called so, and a short order may lack its name. "Make the
/// title." Whatever lacks nothing is not begun anew because of that.
pub fn takes_name(order: &str) -> bool {
    let said = words(order);
    let is_short = said.len() < 5 && Ending::of(order) != Ending::Whole;
    is_short || said.iter().any(|word| PRESSES.contains(&word.as_str()))
}

fn greets(said: &[String]) -> bool {
    said.iter().any(|word| GREETS.contains(&word.as_str()))
}

fn without<'a>(said: &'a [String], left_out: &[&[&str]]) -> Vec<&'a str> {
    said.iter().map(String::as_str).filter(|word| !left_out.iter().any(|all| all.contains(word))).collect()
}

/// "How about a little?" names nothing that could be done.
fn is_nudge(phrase: &str) -> bool {
    let amount = SUGGESTS.iter().find_map(|begins| phrase.strip_prefix(begins));
    CALLS.contains(&phrase) || NUDGES.contains(&phrase) || amount.is_some_and(|amount| AMOUNTS.contains(&amount.trim()))
}

fn begins_nudge(words: &str) -> bool {
    let is_begun = |phrase: &&str| phrase.starts_with(words);
    let amount = SUGGESTS.iter().find_map(|begins| words.strip_prefix(begins)).map(str::trim);
    CALLS.iter().chain(NUDGES).chain(SUGGESTS).any(is_begun)
        || amount.is_some_and(|begun| AMOUNTS.iter().any(|amount| amount.starts_with(begun)))
}

/// Only such phrases, one after the other.
fn is_made_of(is_one: &dyn Fn(&str) -> bool, said: &[&str]) -> bool {
    said.is_empty() || (1..=said.len()).any(|to| is_one(&said[..to].join(" ")) && is_made_of(is_one, &said[to..]))
}

/// Whether they say nothing that is not in the order it works on: "Can you open the letter?", "you opened the letter?".
pub fn repeats(text: &str, order: &str) -> bool {
    let (said, order) = (words(text), words(order));
    // "Open that" means something that they see now.
    if said.last().is_some_and(|last| POINTING.contains(&last.as_str()) && !order.contains(last)) {
        return false;
    }
    // "Turn the lights on" is not "turn them off".
    let has = |all: &[String], word: &str| all.iter().any(|one| one == word);
    let is_other = |one: &str, other: &str| has(&said, one) && !has(&order, one) && has(&order, other);
    if OPPOSITES.iter().any(|(one, other)| is_other(one, other)) {
        return false;
    }
    let (own, all) = (own(&said), own(&order));
    let is_in_order = |word: &&str| all.iter().any(|other| is_same(word, other));
    !own.is_empty() && own.iter().all(is_in_order) && !said.iter().any(|word| OTHERS.contains(&word.as_str()))
}

/// "Open" and "opened".
pub fn is_same(a: &str, b: &str) -> bool {
    let is_long = |word: &str| word.chars().count() > 3;
    a == b || (is_long(a) && is_long(b) && (a.starts_with(b) || b.starts_with(a)))
}

/// It is no small word, such as "the" or "please".
pub fn says_what(word: &str) -> bool {
    !SMALL.contains(&word) && !NUMBERS.contains(&word)
}

/// The words that say what is wanted. A number is one of them, "the second game" too, but not "it's been one minute".
fn own(said: &[String]) -> Vec<&str> {
    let is = |at: usize, all: &[&str]| said.get(at).is_some_and(|word| all.contains(&word.as_str()));
    let is_time = |at: usize| match said[at].as_str() {
        "second" => at > 0 && is(at - 1, NUMBERS),
        _ => is(at, NUMBERS) && is(at + 1, TIMES),
    };
    let own = (0..said.len()).filter(|at| !is(*at, SMALL) && !is_time(*at));
    own.map(|at| said[at].as_str()).collect()
}

const GREETS: &[&str] = &["hello", "hi", "hey", "yo"];
#[rustfmt::skip]
const CALLS: &[&str] = &[
    "are you there", "you there", "are you still there", "still there", "anybody there", "is anybody there", "anyone there",
    "is anyone there", "can you hear me", "do you hear me",
];
#[rustfmt::skip]
const NUDGES: &[&str] = &[
    "are you working", "are you still working", "are you working on it", "are you still working on it", "are you doing it", "is it working",
    "still working", "what are you doing", "what you are doing", "what is taking so long", "what's taking so long",
    "what is taking you so long", "what's taking you so long", "why so slow", "why is it so slow", "why are you so slow",
    "why is it taking so long", "why are you taking so long", "why does it take so long", "how long", "how long will it take",
    "how long does it take", "how much longer", "how is it going", "how's it going", "are you done", "are you done yet", "are you finished",
    "is it done", "is it done yet", "is it finished", "is it ready", "done yet", "hurry", "hurry up", "can you hurry", "can you hurry up",
    "could you hurry", "could you hurry up", "faster", "be faster", "do it faster", "quicker", "quick", "come on", "i'm waiting",
    "i am waiting", "i'm still waiting", "i am still waiting", "still waiting", "are you stuck", "did you get stuck", "is it stuck",
    "what is going on", "what's going on", "what's happening", "what is happening",
];
const SUGGESTS: &[&str] = &["how about", "what about"];
const AMOUNTS: &[&str] = &["a few", "a little", "a bit", "some"];
/// What people add to it.
const PADDING: &[&str] = &["so", "well", "oh", "alright", "already", "man", "dude", "bro", "buddy"];
/// Any words can follow these and belong to them.
#[rustfmt::skip]
const TAKE_WORDS: &[&str] = &[
    "type", "write", "say", "tell", "ask", "answer", "reply", "dictate", "remember", "note", "message", "text", "email", "post", "comment",
    "search", "google", "look",
];
const PRESSES: &[&str] = &["press", "click", "tap", "hit", "push", "select", "choose", "pick", "tick"];
/// What a step of an order begins behind. "Send Tom a message" too, but not "open the message".
const BEFORE_STEP: &[&str] = &["and", "then", "also", "to", "you", "let's", "a", "an"];
/// With one of these it is something else.
#[rustfmt::skip]
const OTHERS: &[&str] = &[
    "not", "don't", "dont", "no", "never", "stop", "wait", "instead", "but", "cancel", "undo", "back", "again", "another", "other", "new",
    "next", "more",
];
#[rustfmt::skip]
const SMALL: &[&str] = &[
    "a", "an", "the", "to", "of", "in", "on", "at", "and", "or", "so", "i", "you", "we", "he", "she", "it", "its", "it's", "i'm", "you're",
    "this", "that", "these", "those", "my", "your", "me", "us", "can", "could", "would", "will", "do", "did", "does", "need", "want", "please",
    "say", "said", "saying", "tell", "told", "now", "just", "okay", "ok", "alright", "well", "be", "been", "is", "are", "was", "as", "fast",
    "quick", "quickly", "soon", "have", "has", "had", "got", "let's", "for", "with", "from", "eyeline", "um", "uh", "hello", "hey", "hi",
    "minute", "minutes", "seconds", "already", "still", "what", "about", "how",
];
const NUMBERS: &[&str] = &["one", "two", "three", "five", "ten"];
const TIMES: &[&str] = &["minute", "minutes", "second", "seconds"];
/// The first one is a small word that `own` leaves out.
const OPPOSITES: &[(&str, &str)] = &[("on", "off"), ("in", "out"), ("with", "without")];
const POINTING: &[&str] = &["this", "that", "these", "those"];
