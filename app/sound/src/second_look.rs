use crate::own_voice::sound;
use parts::calls_by_name;
use std::collections::HashMap;

/// A name that may be said, and that the model may not know: an app, or Eyeline itself. When something has been heard that sounds
/// like it, the model is asked how well the name fits to the same moment. A bonus for each piece, as in `Hints`, is not enough
/// for names, because the first piece is often wrong already: "from Eyeline" is heard as "from my line".
pub struct Known {
    pub text: String,
    /// What the model writes it with.
    pub pieces: Vec<usize>,
    sound: Vec<char>,
    words: usize,
    /// It is Eyeline's own.
    is_own: bool,
}

/// A word that has been heard: where it is in the text, and in the pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Word {
    pub begin: usize,
    pub end: usize,
    pub first: usize,
    pub last: usize,
}

/// A part of the text that could be a name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guess {
    pub name: usize,
    pub from: usize,
    pub to: usize,
    /// The word before it is one after which people say a name.
    pub is_expected: bool,
    /// How many of its sounds are other ones.
    wrong: usize,
}

/// After these a name is likely.
const CALLS: [&str; 9] = ["open", "close", "start", "launch", "quit", "hey", "ask", "use", "in"];
/// Fewer sounds than these can be anything.
const SHORTEST: usize = 4;
/// So many guesses are looked at. Each costs some milliseconds.
const MOST: usize = 4;

impl Known {
    /// Nothing, when it is too short or has letters that the model cannot write.
    pub fn new(text: &str, vocabulary: &HashMap<&str, usize>) -> Option<Self> {
        let text = text.trim();
        let sound = heard_as(text);
        let pieces = spelled(&format!(" {text}"), vocabulary)?;
        (sound.len() >= SHORTEST).then(|| Self {
            text: text.to_owned(),
            pieces,
            sound,
            words: text.split_whitespace().count(),
            is_own: calls_by_name(text),
        })
    }
}

/// So much worse than what was heard a name may fit to the sound, also where a name is likely or not. Measured with 540
/// recordings of computer voices and 88 names: of 1,224 words that only sound like one of them, one is this near.
const WORSE: f32 = 6.0;
const WORSE_WHERE_EXPECTED: f32 = 10.0;
const WORSE_AT_THE_BEGINNING: f32 = 3.0;

impl Guess {
    /// So much worse than what was heard this name may fit there.
    pub fn may_be_worse(&self, name: &Known) -> f32 {
        match self {
            Self { is_expected: true, .. } => WORSE_WHERE_EXPECTED,
            // "Render the video" is no name. But who calls Eyeline begins with it, and "Eyeline, what time is it?" is often heard
            // as "Eileen". Its name fits 4 to 5 worse then, and 10 to 22 when somebody has said "Eileen".
            Self { from: 0, .. } if !name.is_own => WORSE_AT_THE_BEGINNING,
            _ => WORSE,
        }
    }
}

/// Written with the pieces that the model has learned to write it with: letters grow together, and those that come first in the
/// vocabulary do it first.
fn spelled(text: &str, vocabulary: &HashMap<&str, usize>) -> Option<Vec<usize>> {
    let mut parts: Vec<String> = text.chars().map(String::from).collect();
    loop {
        let pairs = parts.windows(2).enumerate();
        let known = pairs.filter_map(|(at, pair)| Some((*vocabulary.get(pair.concat().as_str())?, at)));
        let Some((_, at)) = known.min() else { break };
        let second = parts.remove(at + 1);
        parts[at] += &second;
    }
    parts.iter().map(|part| vocabulary.get(part.as_str()).copied()).collect()
}

/// Parts of the text that sound like one of the names, but are not written like it, the likeliest first.
pub fn guesses(text: &str, words: &[Word], names: &[Known]) -> Vec<Guess> {
    let mut all = Vec::new();
    let is_calling = |word: &Word| CALLS.iter().any(|call| text[word.begin..word.end].eq_ignore_ascii_case(call));
    for (name, known) in names.iter().enumerate() {
        for from in 0..words.len() {
            for to in from..words.len().min(from + known.words + 2) {
                let part = &text[words[from].begin..words[to].end];
                if letters(part).eq(letters(&known.text)) {
                    continue;
                }
                let wrong = crate::names::difference(&heard_as(part), &known.sound);
                if wrong <= known.sound.len() / 3 {
                    let is_expected = from > 0 && is_calling(&words[from - 1]);
                    all.push(Guess { name, from, to, is_expected, wrong });
                }
            }
        }
    }
    all.sort_by_key(|guess| (guess.wrong, guess.to - guess.from));
    all.truncate(MOST);
    all
}

fn letters(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase)
}

fn heard_as(text: &str) -> Vec<char> {
    let words: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    sound(words.split_whitespace())
}

/// How well these pieces fit to the sound: the best way through it that writes them all. `scores` holds the numbers of the model
/// for each step of the sound and each number of pieces that were written before it, `width` for each of them.
pub fn fit(scores: &[f32], width: usize, blank: usize, pieces: &[usize]) -> f32 {
    let depth = pieces.len() + 1;
    let steps = scores.len() / width / depth;
    let mut best = vec![f32::NEG_INFINITY; (steps + 1) * depth];
    best[0] = 0.0;
    for at in 0..steps {
        for written in 0..depth {
            let so_far = best[at * depth + written];
            if so_far == f32::NEG_INFINITY {
                continue;
            }
            let here = &scores[(at * depth + written) * width..][..width];
            let (letters, lengths) = here.split_at(blank + 1);
            let (all, all_lengths) = (sum(letters), sum(lengths));
            for (length, chance) in lengths.iter().enumerate() {
                let mut go = |piece: usize, written: usize, length: usize| {
                    let to = &mut best[(at + length).min(steps) * depth + written];
                    *to = to.max(so_far + letters[piece] - all + chance - all_lengths);
                };
                go(blank, written, length.max(1));
                if written < pieces.len() {
                    go(pieces[written], written + 1, length);
                }
            }
        }
    }
    best[steps * depth + pieces.len()]
}

/// The logarithm of the sum of what these are the logarithms of.
fn sum(scores: &[f32]) -> f32 {
    let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    top + scores.iter().map(|score| (score - top).exp()).sum::<f32>().ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(names: &[&str]) -> Vec<Known> {
        let known = |name: &&str| Known {
            text: (*name).to_owned(),
            pieces: Vec::new(),
            sound: heard_as(name),
            words: name.split_whitespace().count(),
            is_own: calls_by_name(name),
        };
        names.iter().map(known).collect()
    }

    /// What could be meant in this text: the name, and what was heard instead.
    fn guessed(text: &str, names: &[&str]) -> Vec<(String, String)> {
        let mut words = Vec::new();
        for word in text.split_whitespace() {
            let begin = word.as_ptr() as usize - text.as_ptr() as usize;
            words.push(Word { begin, end: begin + bare_length(word), first: 0, last: 0 });
        }
        let known = known(names);
        let part = |guess: &Guess| text[words[guess.from].begin..words[guess.to].end].to_owned();
        guesses(text, &words, &known).iter().map(|guess| (known[guess.name].text.clone(), part(guess))).collect()
    }

    fn bare_length(word: &str) -> usize {
        word.trim_end_matches(|c: char| !c.is_alphanumeric()).len()
    }

    #[test]
    fn guesses_names_by_their_sound() {
        for (text, name, heard) in [
            ("Write hello from my line.", "Eyeline", "my line"),
            ("Is iLine still running?", "Eyeline", "iLine"),
            ("Open Tuner.", "Thunar", "Tuner"),
            ("Open Davin Tresolve.", "DaVinci Resolve", "Davin Tresolve"),
            ("Open October Effects.", "After Effects", "October Effects"),
        ] {
            let all = guessed(text, &["Eyeline", "Thunar", "DaVinci Resolve", "After Effects"]);
            assert!(all.contains(&(name.into(), heard.into())), "{text}: {all:?}");
        }
    }

    #[test]
    fn leaves_what_is_right_or_sounds_different() {
        assert!(guessed("Open Thunar.", &["Thunar"]).is_empty());
        assert!(guessed("Open the thunar window.", &["Thunar"]).iter().all(|(_, heard)| heard != "thunar"));
        assert!(guessed("Scroll down to the prices.", &["Eyeline", "Thunar", "Blender"]).is_empty());
    }

    #[test]
    fn a_name_is_likely_after_open() {
        let (text, known) = ("Open Tuner or tuner", known(&["Thunar"]));
        let word = |begin, end| Word { begin, end, first: 0, last: 0 };
        let words = [word(0, 4), word(5, 10), word(11, 13), word(14, 19)];
        let likely: Vec<(usize, bool)> =
            guesses(text, &words, &known).iter().map(|it| (it.from, it.is_expected)).collect();
        assert!(likely.contains(&(1, true)) && likely.contains(&(3, false)), "{likely:?}");
    }

    #[test]
    fn only_its_own_name_is_likely_at_the_beginning() {
        let known = known(&["Eyeline", "Blender"]);
        let worse = |text: &str, name: usize| {
            let word = Word { begin: 0, end: text.len(), first: 0, last: 0 };
            let all = guesses(text, &[word], &known);
            all.iter().find(|guess| guess.name == name).expect("it sounds like it").may_be_worse(&known[name])
        };
        assert!(worse("Eileen", 0) > 5.1, "that is how far it was when Eyeline had been called");
        assert!(worse("Eileen", 0) < 10.0, "that is how near it was when Eileen had been called");
        assert!(worse("Blinder", 1) < 5.0);
    }

    #[test]
    fn is_spelled_as_the_model_has_learned_it() {
        let pieces = [" T", "hu", "ar", "nar", " Th", "un", "unar", " ", "T", "h", "u", "n", "a", "r"];
        let vocabulary: HashMap<&str, usize> = pieces.iter().enumerate().map(|(i, piece)| (*piece, i)).collect();
        // " Th" and "unar" would be fewer, but "hu" has grown together before them.
        let spelled = |text| spelled(text, &vocabulary).map(|all| all.iter().map(|i| pieces[*i]).collect::<Vec<_>>());
        assert_eq!(spelled(" Thunar"), Some(vec![" T", "hu", "nar"]));
        assert_eq!(spelled(" Krita"), None);
    }

    #[test]
    fn what_was_said_fits_best() {
        // Two steps of sound, four pieces of which the last is none, and two lengths: none and one.
        let row = |piece: usize| {
            let mut scores = vec![0.0; 6];
            scores[piece] = 8.0;
            scores[5] = 4.0;
            scores
        };
        let says = |first: usize, second: usize, depth: usize| -> Vec<f32> {
            let step =
                |piece: usize| std::iter::repeat_with(move || row(piece)).take(depth).flatten().collect::<Vec<f32>>();
            [step(first), step(second)].concat()
        };
        let right = fit(&says(0, 1, 3), 6, 3, &[0, 1]);
        let wrong = fit(&says(0, 1, 3), 6, 3, &[0, 2]);
        assert!(right > -0.2 && wrong < right - 5.0, "{right} {wrong}");
        assert!(fit(&says(0, 3, 2), 6, 3, &[0]) > -0.2);
    }
}
