//! What is said, reduced to its words, and the few things that the eye understands from them alone.

use unicode_normalization::char::is_combining_mark;

/// Letters and numbers of every script, with the marks that belong to them.
pub fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || is_combining_mark(c)
}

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
