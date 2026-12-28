//! A press in the first short pause, and not a second later when the sentence is over. Whoever pauses may still go on, so it has to be
//! right whatever comes: only what opens or shows something, by its own name, and only if nothing else on the screen could be meant yet.

use super::small::reader::Kind;
use super::small::{CLEAR, Kept};
use super::steps::{self, OPENS};
use super::words::{self, Word, begins, has};
use super::{named, without_lead_in};
use crate::quiet::elements::Window;
use std::time::{Duration, Instant};

/// So long at most the sentence can go on after the press. The end of it is asked about long before.
const GOES_ON: Duration = Duration::from_secs(10);

/// What was pressed before they had finished. The eye gets the name back as what is left of the sentence, and asks about it again when
/// the sentence is over, since the ear hears all of it once more then: "open the chats" can turn out to be "open the charts".
pub struct Pressed {
    /// The name of the control.
    pub name: String,
    /// What they said before that: "Okay, go to".
    pub before: String,
    /// All that says something: "go to chats".
    said: Vec<String>,
    at: Instant,
    /// The eye has asked about the rest of the sentence, so it was really pressed.
    is_done: bool,
}

/// How a sentence goes on after a press.
pub enum Left {
    /// It is another one, or the eye has not carried out the press.
    Another,
    /// Nothing is left to do.
    Nothing,
    /// From this byte on they order something else.
    Order(usize),
    /// Another name, or a longer one. What they mean only the whole sentence says.
    Name,
}

impl Pressed {
    /// `from`: the byte where the name begins.
    pub fn new(name: String, text: &str, from: usize) -> Pressed {
        let words = words::fluent(words::split(text));
        let said = telling(named::trimmed(&words).unwrap_or_default());
        let said = said.into_iter().map(|word| word.plain.clone()).collect();
        Pressed { name, before: text[..from].into(), said, at: Instant::now(), is_done: false }
    }

    /// What these words are, of which the eye says that they are left.
    pub fn left(&mut self, text: &str, is_over: bool) -> Left {
        if self.at.elapsed() > GOES_ON {
            return Left::Another;
        }
        let words = words::fluent(words::split(text));
        let words = &words[words::lead_in(&words).0..];
        let own = telling(words);
        let begins_so = |at: &usize| {
            let said = &self.said[*at..];
            own.len() >= said.len() && own.iter().zip(said).all(|(one, other)| one.plain == *other)
        };
        // With a word more in front the ear moves what is left, and then the words before the name are heard again.
        let Some(at) = (0..self.said.len()).find(begins_so) else {
            let asks = words.first().is_some_and(|word| has(words::ASKS, &word.plain));
            if asks || is_order(words) || own.is_empty() {
                return Left::Another;
            }
            self.is_done = true;
            return Left::Name;
        };
        // All of it: they say it again, and then a pause comes first.
        if at == 0 && !(is_over && self.is_done) {
            return Left::Another;
        }
        self.is_done = true;
        let from = own[self.said.len() - at - 1].to;
        let more = &words[words.iter().take_while(|word| word.from < from).count()..];
        let is_polite = words::tail(more) == more.len() || words::lead_in(more).0 == more.len();
        match is_order(&more[words::lead_in(more).0..]) {
            _ if is_polite || named::ends(more, &self.name) => Left::Nothing,
            true => Left::Order(from),
            false => Left::Name,
        }
    }
}

fn is_order(words: &[Word]) -> bool {
    let is_verb = words.first().is_some_and(|word| has(words::VERBS, &word.plain));
    is_verb || begins(words, OPENS).max(begins(words, PRESSES)).is_some()
}

/// Without articles, which the ear often changes.
fn telling(words: &[Word]) -> Vec<&Word> {
    words.iter().filter(|word| !has(words::ARTICLES, &word.plain)).collect()
}

/// What people say to press something, besides `OPENS`.
const PRESSES: &[&str] =
    &["click on?", "press on?", "tap on?", "hit", "select", "choose", "pick", "visit", "view", "play", "watch"];

/// The byte where they say the name of this control, if it is pressed before they have finished. `sure`: what the model has said about
/// it, if it was asked.
pub fn clear(text: &str, window: &Window, at: usize, sure: Option<f32>, small: &Kept) -> Option<usize> {
    let words = words::split(text);
    // They think.
    if words.last().is_some_and(|word| has(words::HESITATES, &word.plain)) {
        return None;
    }
    let words = words::fluent(words);
    let words = named::trimmed(&words)?;
    let thing = begins(words, OPENS).max(begins(words, PRESSES)).map(|verb| &words[verb..])?;
    let is_clear = !window.is_partial
        && !waits(thing)
        && !is_an_order(thing)
        && named::only_shows(&window.elements[at])
        && named::is_called(thing, &window.elements, at)
        && is_one_step(text, small)
        && sure.or_else(|| is_likeliest(text, window, at, small)).is_some_and(|sure| sure >= CLEAR);
    is_clear.then(|| thing[0].from)
}

/// The eye gets the name back, and "next page" or "play" are orders that it knows by itself.
fn is_an_order(thing: &[Word]) -> bool {
    [words::VERBS, words::MOMENT].iter().any(|all| has(all, &thing[0].plain)) || begins(thing, OPENS).is_some()
}

/// "Open the", "show me the next" and "open part 5" can go on.
fn waits(thing: &[Word]) -> bool {
    let Some(last) = thing.last() else { return true };
    let last = last.plain.as_str();
    let all = [words::DANGLES, words::SMALL, words::REFERS, words::TURNS, words::ASKS, words::MOMENT, words::VAGUE];
    all.iter().any(|all| has(all, last)) || last.chars().count() == 1 || last.chars().all(|c| c.is_ascii_digit())
}

fn is_one_step(text: &str, small: &Kept) -> bool {
    let steps = small.steps(text).unwrap_or_default();
    matches!(&steps[..], [step] if step.is_sure && step.kind == Kind::Does) && !steps::is_part(text, &steps)
}

fn is_likeliest(text: &str, window: &Window, at: usize, small: &Kept) -> Option<f32> {
    small.guess(without_lead_in(text), window)?.first().filter(|best| best.0 == at).map(|best| best.1)
}
