use crate::names::difference;
use eye_core::ending::Ending;
use eye_core::words::{is_of_a_word, means_stop};
use std::collections::VecDeque;

/// What the voice has said lately. A little of it can get through the microphone in spite of all, and these are no words of
/// the person.
#[derive(Default)]
pub struct OwnVoice {
    words: VecDeque<String>,
}

/// So many words of what it said before can still be on their way through the room.
const KEPT: usize = 30;
#[rustfmt::skip]
const NUMBERS: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "thirty", "forty", "fifty", "sixty",
    "seventy", "eighty", "ninety", "hundred", "thousand", "million", "first", "second", "third", "fourth", "fifth", "sixth",
    "seventh", "eighth", "ninth", "tenth",
];

const ANSWERS: [&str; 7] = ["yes", "yeah", "yep", "no", "nope", "okay", "ok"];

impl OwnVoice {
    /// `is_first`: it was silent before.
    pub fn say(&mut self, sentence: &str, is_first: bool) {
        if is_first {
            self.words.drain(..self.words.len().saturating_sub(KEPT));
        }
        self.words.extend(words(sentence).into_iter().map(|(word, _)| word));
    }

    /// What of these words is not its own: all, nothing, or what the person said after it. In doubt they are its own: also a
    /// single word that says nothing alone. But a stop is always the person's. `is_speaking`: it was audible when they began,
    /// and not only a moment before.
    pub fn leave_out<'a>(&self, heard: &'a str, is_speaking: bool) -> &'a str {
        let all = words(heard);
        // Many answers are one word of the question: "Now or later?" "Later."
        let is_answer = !is_speaking && all.len() < 3;
        if self.words.is_empty() || all.is_empty() || is_answer || means_stop(heard) {
            return heard;
        }
        let rest = match self.own_at_the_beginning(heard, &all) {
            0 => heard,
            own if own == all.len() => "",
            own => heard[all[own - 1].1..].trim_start_matches(|c: char| !is_of_a_word(c)),
        };
        let says_nothing = is_speaking && is_alone(rest);
        if says_nothing || self.sounds_like(rest) { "" } else { rest }
    }

    /// All of it together sounds like something that it has said. "Didn't work", "did not work" and "out work" do.
    fn sounds_like(&self, heard: &str) -> bool {
        let all = words(heard);
        // "Open the letter" sounds like "into the letter", and "yes, a copy" like "make a copy". But the voice has said
        // neither "open" nor "yes".
        let begins_alike = all.first().is_some_and(|(first, _)| self.words.iter().any(|said| is_alike(first, said)));
        let is_answer = all.first().is_some_and(|(first, _)| ANSWERS.contains(&first.as_str()));
        if (is_answer || Ending::of(heard) == Ending::Whole) && !begins_alike {
            return false;
        }
        let sound_of = sound(all.iter().map(|(word, _)| word.as_str()));
        let said = sound(self.words.iter().map(String::as_str));
        // How many sounds have to be changed to find it somewhere. An echo loses some or spoils them, but it adds none.
        let mut row = vec![0; said.len() + 1];
        for (i, letter) in sound_of.iter().enumerate() {
            let mut diagonal = std::mem::replace(&mut row[0], 2 * (i + 1));
            for (j, other) in said.iter().enumerate() {
                let cost = (row[j + 1] + 2).min(row[j] + 1).min(diagonal + usize::from(letter != other));
                diagonal = std::mem::replace(&mut row[j + 1], cost);
            }
        }
        let wrong = row.into_iter().min().unwrap_or(0);
        // Three or fewer sounds can be anything.
        sound_of.len() > 3 && wrong <= (sound_of.len() * 3 / 10).max(1)
    }

    /// So many of the first words are its own.
    fn own_at_the_beginning(&self, heard: &str, all: &[(String, usize)]) -> usize {
        // The same with whole words, for the first one, the first two and so on.
        let mut row = vec![0; self.words.len() + 1];
        let (mut own, mut last) = (0, 0);
        let begins_alike = self.words.iter().any(|said| is_alike(&all[0].0, said));
        for (i, (word, _)) in all.iter().enumerate() {
            let mut diagonal = std::mem::replace(&mut row[0], 2 * (i + 1));
            for (j, said) in self.words.iter().enumerate() {
                let cost = (row[j + 1] + 2).min(row[j] + 1).min(diagonal + usize::from(!is_alike(word, said)));
                diagonal = std::mem::replace(&mut row[j + 1], cost);
            }
            let wrong = row.iter().copied().min().unwrap_or(0);
            let count = i + 1;
            // One or two words can be the beginning of anything. "Open the letter" is not "into the letter".
            let is_whole = count == all.len();
            let ends_alike = wrong <= last && (is_whole || count > 2);
            // The last word is spoiled: "Move the site". But "Move the clip. Yes." is an answer.
            let is_spoiled = is_whole && i > 0 && heard[all[i - 1].1..].starts_with(' ');
            if wrong <= count / 3 && (ends_alike || is_spoiled) && (begins_alike || count > 4) {
                own = count;
            }
            last = wrong;
        }
        own
    }
}

/// One word that is no answer and no command.
fn is_alone(heard: &str) -> bool {
    let all = words(heard);
    all.len() == 1 && !ANSWERS.contains(&all[0].0.as_str()) && Ending::of(heard) != Ending::Whole
}

/// Every word, and where it ends. "forty two" and "42" are both one number, and "didn't" is "did not".
fn words(text: &str) -> Vec<(String, usize)> {
    let mut words: Vec<(String, usize)> = Vec::new();
    let mut begin = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if is_of_a_word(c) || (matches!(c, '\'' | '’') && begin.is_some()) {
            begin.get_or_insert(at);
        } else if let Some(begin) = begin.take() {
            let word = text[begin..at].to_lowercase().replace('’', "'");
            for word in in_full(&word) {
                let is_number = word.starts_with(|c: char| c.is_ascii_digit()) || NUMBERS.contains(&word.as_str());
                match words.last_mut().filter(|last| is_number && last.0 == "#") {
                    Some(last) => last.1 = at,
                    None => words.push((if is_number { "#".into() } else { word }, at)),
                }
            }
        }
    }
    words
}

/// "didn't" is ["did", "not"], and "it's" is ["it", "is"].
fn in_full(word: &str) -> Vec<String> {
    let two = |first: &str, second: &str| vec![first.to_owned(), second.to_owned()];
    match word {
        "can't" | "cannot" => two("can", "not"),
        "won't" => two("will", "not"),
        "let's" => two("let", "us"),
        _ => SHORT
            .iter()
            .find_map(|(end, full)| word.strip_suffix(end).map(|first| two(first, full)))
            .unwrap_or_else(|| vec![word.to_owned()]),
    }
}

const SHORT: [(&str, &str); 7] =
    [("n't", "not"), ("'s", "is"), ("'re", "are"), ("'ll", "will"), ("'ve", "have"), ("'m", "am"), ("'d", "would")];

/// Small words as one sound, without the borders between them: all vowels are the same, and so are letters that sound alike.
pub fn sound<'a>(words: impl Iterator<Item = &'a str>) -> Vec<char> {
    let mut all: Vec<char> = Vec::new();
    for word in words {
        let word = word.replace("th", "t").replace("ph", "f").replace("gh", "").replace('x', "ks");
        for letter in word.chars().filter(|c| *c != 'h' && *c != '\'') {
            let heard = match letter {
                'c' | 'q' => 'k',
                'z' => 's',
                'e' | 'i' | 'o' | 'u' | 'y' | 'w' => 'a',
                other => other,
            };
            if all.last() != Some(&heard) {
                all.push(heard);
            }
        }
    }
    all
}

/// The same word, one with a small mistake, or one with other vowels: "moved" and "move", "done" and "down".
fn is_alike(heard: &str, said: &str) -> bool {
    let letters = |word: &str| word.chars().collect::<Vec<char>>();
    let bones = |word: &str| word.chars().filter(|c| !"aeiouyhw'".contains(*c)).collect::<String>();
    heard == said
        || difference(&letters(heard), &letters(said)) <= heard.len().min(said.len()) / 4
        || (bones(heard).len() > 1 && heard.get(..1) == said.get(..1) && bones(heard) == bones(said))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(heard: &str) -> String {
        let mut voice = OwnVoice::default();
        voice.say("The folder is open now. I found forty two pictures of last summer.", true);
        voice.say("Do you want me to make a copy of it, or shall I stop?", false);
        voice.leave_out(heard, true).to_owned()
    }

    #[test]
    fn its_own_words_are_left_out() {
        let whole = ["The folder is open now.", "I found 42", "Open now, I found 42 picture", "Copy", "or shall I"];
        let spoiled = [
            "The folder's open now.",
            "Found the pictures of last summer",
            "Do you want",
            "Capy.",
            "make a cop",
            "to make a coffee",
        ];
        for heard in whole.into_iter().chain(spoiled) {
            assert_eq!(left(heard), "", "{heard}");
        }
    }

    #[test]
    fn what_the_person_says_stays() {
        for heard in [
            "Wait, open the second one instead.",
            "Stop!",
            "Yes.",
            "Make it louder.",
            "The other folder",
            "Close the folder",
            "Yes, make a copy",
        ] {
            assert_eq!(left(heard), heard);
        }
    }

    #[test]
    fn what_the_person_says_after_it_stays() {
        assert_eq!(left("Make a copy of it. Yes, please."), "Yes, please.");
        assert_eq!(left("Make a copy of it. Yes."), "Yes.");
        assert_eq!(left("The folder is open now, wait, not this one."), "wait, not this one.");
    }

    #[test]
    fn a_silent_voice_has_no_words() {
        assert_eq!(OwnVoice::default().leave_out("Open the folder.", true), "Open the folder.");
    }

    fn left_of(said: &str, heard: &str, is_speaking: bool) -> String {
        let mut voice = OwnVoice::default();
        voice.say(said, true);
        voice.leave_out(heard, is_speaking).to_owned()
    }

    #[test]
    fn the_same_words_can_be_written_in_other_ways_or_be_heard_in_pieces() {
        for (said, heard) in [
            ("That did not work.", "That didn't"),
            ("That didn't work.", "That did not work"),
            ("That did not work.", "out work."),
            ("It's open. What's next?", "It is open"),
            ("I cannot open that folder.", "not open that"),
            ("I can't open that folder.", "I cannot"),
            ("There are twenty five new messages.", "There are 25"),
            ("The meeting is on the 3rd of March.", "on the third."),
            ("The meeting is at half past ten.", "that half past"),
            ("Eyeline can see the screen.", "I like"),
            ("Now or later?", "hour later."),
            ("The meeting is on the 3rd of March.", "Understand."),
            ("I have moved the video's title.", "moved the video title"),
        ] {
            assert_eq!(left_of(said, heard, true), "", "{said}: {heard}");
        }
    }

    #[test]
    fn commands_and_answers_are_the_persons() {
        for (said, heard) in [
            ("That did not work.", "Try it again."),
            ("I put it into the letter.", "Open the letter."),
            ("Do you want me to make a copy of the video?", "Yes, please."),
            ("Do you want me to make a copy of the video?", "No, not now."),
            ("The folder is open now.", "Close the folder."),
            ("There are three new messages.", "Read the first one."),
            ("Here is the weather for tomorrow.", "What about Sunday?"),
            ("I have moved the second clip.", "Undo."),
            ("I have moved the second clip.", "Okay."),
        ] {
            assert_eq!(left_of(said, heard, true), heard, "{said}");
        }
        // A moment after the voice.
        assert_eq!(left_of("Now or later?", "Later.", false), "Later.");
        assert_eq!(left_of("Now or later?", "Now or later", false), "");
    }
}
