//! An order of several steps, one after the other: "open Slack, click on the design channel and write see you at ten". The engine says
//! how the first is carried out, and the eye asks again for the rest when that is done, since then the screen is another one. So a whole
//! order needs no AI, except for what takes thought.

use super::builtin::opens_app;
use super::small::Kept;
use super::small::reader::{Kind, Step};
use super::words::{self, begins, has};
use super::{Known, READY, Reading, World, built_in, named, press};
use crate::quiet::elements::{Listed, Window};
use serde_json::json;

/// Whoever says this wants the words to reach somebody. Only typed they do not, and what sends is not pressed without an AI.
const SENDS: &[&str] =
    &["send", "tell", "text", "reply", "answer", "message", "respond", "ask", "post", "tweet", "email", "mail"];
/// What a field for a search is called. In it, Enter does no harm and is wanted.
const SEARCHES: &[&str] = &["search", "find", "address", "url", "filter", "look"];
/// So much more likely than all others a field has to be.
const FITS: f32 = 0.5;

#[rustfmt::skip]
pub const OPENS: &[&str] = &[
    "open up?", "go back|over? to", "go to", "switch back|over? to", "launch", "start up?", "run", "show me?", "bring up?", "pull up",
    "get me? to?", "take me back? to", "jump back|over? to", "fire up", "load",
];

/// With one of these somebody dictates.
const WRITES: &[&str] = &["type", "write", "enter", "put", "search", "look", "find", "google", "fill", "add", "note"];

pub enum First {
    /// How the first step is done.
    Done(Known),
    /// It takes an AI, or it is not certain what it means.
    Unknown,
    /// The sentence is one step, or cannot be cut with certainty, so it is taken as a whole.
    Whole,
}

/// Between two steps, these say that the one before was not meant.
const TAKES_BACK: &[&str] = &["no", "nope", "nah", "mean", "meant", "instead", "rather", "actually", "sorry"];

/// "Open Slack, no wait, open Notes." But not "open Slack, sorry, and Notes too".
fn is_taken_back(text: &str, step: &Step, next: &Step) -> bool {
    let between = words::split(text.get(step.said.end..next.said.start).unwrap_or_default());
    let says = |all: &[&str]| between.iter().any(|word| has(all, &word.plain));
    says(TAKES_BACK) && !says(&["and", "also", "too"])
}

/// The first step of a sentence that is over.
pub fn first(text: &str, world: &dyn World, look: &mut dyn FnMut() -> Option<Window>, small: &Kept) -> First {
    let Some(steps) = small.steps(text) else { return First::Whole };
    let taken_back = steps.windows(2).take_while(|pair| is_taken_back(text, &pair[0], &pair[1])).count();
    let steps = &steps[taken_back..];
    let Some(step) = steps.first().filter(|step| step.is_sure) else { return First::Whole };
    let said = &text[step.said.clone()];
    let own = words::fluent(words::split(said));
    let begins_with = |all: &[&str]| own.first().is_some_and(|word| has(all, &word.plain));
    // Talk that was cut wrongly begins with no word that orders something.
    let is_talk = match step.kind {
        Kind::Does => is_part(text, steps) && !begins_with(words::VERBS) && begins(&own, OPENS).is_none(),
        Kind::Types => !begins_with(WRITES),
        Kind::Asks => false,
    };
    let known = match step.kind {
        Kind::Asks => return First::Unknown,
        _ if is_talk => None,
        Kind::Types => types(text, step, look, small),
        Kind::Does => match built_in(said, &words::fluent(words::split(said)), true, world) {
            Reading::Known(known) if known.rest == said.len() => Some(known),
            // What is on the screen comes before an app of that name.
            _ => match press(said, true, &mut *look, small) {
                Some(Reading::Known(known)) => Some(known),
                _ => app(said, world),
            },
        },
    };
    let Some(mut known) = known else { return if steps.len() > 1 { First::Unknown } else { First::Whole } };
    known.rest = steps.get(1).map_or(text.len(), |next| next.said.start);
    if known.rest < text.len() {
        known.steps.push(json!({"type": "wait", "ms": READY}));
    }
    First::Done(known)
}

/// Whether more was said than this first step and the words that lead to it.
pub fn is_part(text: &str, steps: &[Step]) -> bool {
    let before = words::split(&text[..steps[0].said.start]).len();
    steps.len() > 1 || before > words::lead_in(&words::fluent(words::split(text))).0
}

/// Whether these words are several steps. In a pause the first of them may still be done without an AI once the sentence is over.
pub fn are_several(text: &str, small: &Kept) -> bool {
    small.steps(text).is_some_and(|steps| steps.len() > 1) && goes_on(text, small)
}

/// So many words of the next step show that the one before it is over.
const BEGUN: usize = 2;

/// The first step of a sentence that goes on, if nothing that comes can change it. Words that are typed can always go on.
pub fn clear(text: &str, world: &dyn World, look: &mut dyn FnMut() -> Option<Window>, small: &Kept) -> Option<Known> {
    let steps = small.steps(text)?;
    let [step, next, ..] = &steps[..] else { return None };
    // Whoever has just taken something back may do it again.
    if words::split(text).iter().any(|word| has(TAKES_BACK, &word.plain) || word.plain == "wait") {
        return None;
    }
    let has_begun = words::split(&text[next.said.start..]).len() >= BEGUN;
    if step.kind != Kind::Does || !has_begun {
        return None;
    }
    match first(text, world, look, small) {
        First::Done(known) => Some(known),
        _ => None,
    }
}

/// "Open Slack." The eye knows that by itself, but only where a sentence begins with it.
fn app(said: &str, world: &dyn World) -> Option<Known> {
    let words = words::fluent(words::split(said));
    let from = begins(&words, OPENS)?;
    let from = from + words::articles(&words[from..]);
    let is_named_so = |word: &words::Word| has(&["app", "application", "program"], &word.plain);
    let to = words.len() - words.iter().rev().take_while(|word| is_named_so(word)).count();
    let name = &said[words.get(from).filter(|_| from < to)?.from..words[to - 1].to];
    let name = name.trim_end_matches(['.', ',', '!']);
    if !world.is_app(name) {
        return None;
    }
    let (step, doing, done) = opens_app(name);
    Some(Known { steps: vec![step], doing, done, ..Known::default() })
}

/// Whether the eye should ask again for these words before an AI gets them.
pub fn goes_on(rest: &str, small: &Kept) -> bool {
    let steps = small.steps(rest).unwrap_or_default();
    steps.first().is_some_and(|step| step.is_sure && step.kind != Kind::Asks)
}

/// Their own words go into the field that they mean.
fn types(text: &str, step: &Step, look: &mut dyn FnMut() -> Option<Window>, small: &Kept) -> Option<Known> {
    let typed = step.typed.clone()?;
    let (before, behind) = (&text[step.said.start..typed.start], &text[typed.end..step.said.end]);
    // "Tell her", but not "in the message field".
    if words::split(before).iter().any(|word| has(SENDS, &word.plain)) {
        return None;
    }
    let around = format!("{before} {behind}");
    let words = words::split(&around);
    // "Tobias in the first field and lunch in the subject" is more than one thing to write.
    if text[typed.clone()].to_lowercase().contains(" in the ") {
        return None;
    }
    let window = look()?;
    let at = field(&around, &words, &window, small)?;
    let one = &window.elements[at];
    let is_search = is_for_searches(one) && words.iter().any(|word| has(SEARCHES, &word.plain));
    let typed = if is_search { text[typed].trim_end_matches(['.', ',']) } else { &text[typed] };
    let mut steps = vec![json!({"type": "type", "text": typed, "element": one.id})];
    if is_search {
        steps.push(json!({"type": "key", "key": "enter", "app": window.app}));
    }
    let done = format!("typed “{typed}” into {}", named::shown(&one.label));
    Some(Known { steps, doing: "Typing".into(), done, ..Known::default() })
}

/// The field that is named, the only one, or the one that has the keyboard.
fn field(around: &str, words: &[words::Word], window: &Window, small: &Kept) -> Option<usize> {
    let all = &window.elements;
    let searches = words.iter().any(|word| has(SEARCHES, &word.plain));
    // The name of an event does not belong into a search, even when that is the only field that is there.
    let is_field = |one: &Listed| {
        one.enabled && ["field", "combobox"].contains(&one.role) && (searches || one.focused || !is_for_searches(one))
    };
    let fields: Vec<usize> = (0..all.len()).filter(|&at| is_field(&all[at])).collect();
    let focused = fields.iter().copied().find(|&at| all[at].focused);
    // "Type hello" names none.
    let is_named = searches || words.iter().filter(|word| !has(words::VERBS, &word.plain)).count() > 1;
    if !is_named {
        return focused.or(fields.first().copied().filter(|_| fields.len() == 1));
    }
    let sure = small.among(around, window, &fields)?;
    let sum: f32 = sure.iter().sum();
    let (best, most) = sure.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if most >= FITS * sum { fields.get(best).copied() } else { focused }
}

fn is_for_searches(one: &Listed) -> bool {
    words::plain(&one.label).iter().any(|word| has(SEARCHES, word))
}
