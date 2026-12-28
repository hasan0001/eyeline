//! Which messages bring a picture of the screen. The AI reads each one again with every step it takes, as much as two pages
//! of text, and many sentences need none: "thank you", or an order that comes with the list of what can be used.

use crate::briefing::is_question;
use crate::words::{CONTROLS, NO_PICTURE, VAULT};

#[derive(Default)]
pub(crate) struct Sight {
    /// The newest picture, if the AI has not got it.
    unseen: Option<String>,
    /// The last one that it has got.
    seen: Option<String>,
    /// It has changed the screen itself and got no picture of that.
    has_missed: bool,
}

const CHANGED: &str = "\n(The screen looks different now. Call look if you have to see it for this.)";

impl Sight {
    /// `picture`: none when the screen still looks the same. Gives the picture that goes along, and what to add to the words.
    pub fn with(&mut self, words: &str, picture: Option<&str>) -> (Option<String>, &'static str) {
        if let Some(picture) = picture {
            self.unseen = Some(picture.into());
        }
        if needs_picture(words) {
            return (self.newest(), "");
        }
        (None, if picture.is_some() { CHANGED } else { "" })
    }

    /// The same for an AI that needs several seconds to look by itself: whoever asks something, or wants a whole job done, gets the
    /// picture along.
    pub fn with_answers(&mut self, words: &str, picture: Option<&str>) -> (Option<String>, &'static str) {
        let (sent, note) = self.with(words, picture);
        let has_missed = self.has_missed && !is_polite(words) && !words.contains(VAULT);
        let needs = is_question(words) || is_job(words) || has_missed;
        let needs = needs && !words.contains(NO_PICTURE);
        if sent.is_none() && needs { (self.newest(), "") } else { (sent, note) }
    }

    /// The person was told at once that it is done, and the AI has got only words for that. Whatever they want next begins where that has
    /// ended, and to look there took it another step.
    pub fn has_missed(&mut self) {
        self.has_missed = true;
    }

    /// If the AI has not got it yet.
    fn newest(&mut self) -> Option<String> {
        let picture = self.unseen.take();
        if picture.is_some() {
            self.has_missed = false;
            self.seen.clone_from(&picture);
        }
        picture
    }

    /// The message with this picture does not reach the AI after all.
    pub fn is_held_back(&mut self, picture: String) {
        self.unseen = Some(picture);
    }

    /// The AI does not remember what it has seen.
    pub fn is_forgotten(&mut self) {
        self.unseen = self.unseen.take().or(self.seen.take());
    }
}

/// More than one press: "finish the game", "fill in the form". Whoever does that has to see what it is about.
fn is_job(message: &str) -> bool {
    let words = message.split_once(CONTROLS).map_or(message, |(words, _)| words).to_lowercase();
    words.split(|c: char| !c.is_alphanumeric()).any(|word| JOBS.contains(&word))
}

#[rustfmt::skip]
const JOBS: &[&str] = &[
    "play", "win", "solve", "finish", "complete", "fill", "game", "puzzle", "form", "design", "layout", "draw", "arrange", "align", "match",
    "compare", "check", "fix", "edit", "retouch", "level", "board", "quiz", "continue", "resume",
];

/// Nothing but "thank you" or "okay".
fn is_polite(message: &str) -> bool {
    let words = message.split_once("\n(").map_or(message, |(words, _)| words).to_lowercase();
    words.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).all(|word| POLITE.contains(&word))
}

/// When in doubt it does. Without one the AI can still look by itself, which takes it a second.
fn needs_picture(message: &str) -> bool {
    // An older one would only look like it.
    if message.contains(NO_PICTURE) {
        return false;
    }
    let (words, has_controls) = message.split_once(CONTROLS).map_or((message, false), |(words, _)| (words, true));
    let words = words.to_lowercase();
    let words: Vec<_> = words.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    if !has_controls {
        return !words.iter().all(|word| POLITE.contains(word));
    }
    // "Click that button", but not "tell him that it is ready".
    let points = |at: usize| POINTING.contains(&words[at]) || (words[at] == "that" && at + 2 >= words.len());
    (0..words.len()).any(points)
}

/// What people say about something that they see and that has no name.
#[rustfmt::skip]
const POINTING: &[&str] = &[
    "this", "these", "those", "here", "there", "one", "ones", "first", "second", "third", "fourth", "last", "next", "previous",
    "other", "top", "bottom", "left", "right", "upper", "lower", "middle", "above", "below", "beside", "under", "corner", "red", "green",
    "blue", "yellow", "orange", "black", "white", "grey", "gray", "pink", "purple", "big", "bigger", "biggest", "small", "smaller", "smallest",
    "picture", "image", "photo", "icon", "thumbnail", "video", "logo", "arrow", "circle", "colour", "color", "drag", "crop",
];
#[rustfmt::skip]
const POLITE: &[&str] = &[
    "thanks", "thank", "you", "okay", "ok", "good", "great", "fine", "nice", "perfect", "cool", "super", "awesome", "bye", "goodbye", "hello",
    "hi", "hey", "yes", "yeah", "yep", "no", "nope", "sure", "please", "alright", "eyeline", "very", "much", "so", "well", "job", "morning",
    "evening", "night", "never", "mind",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn order(words: &str) -> String {
        format!("{words}{CONTROLS} in the app in front: 1 button \"Back\".)")
    }

    #[test]
    fn only_what_needs_it_brings_a_picture() {
        for words in ["Thank you.", "Okay, good.", &order("Click on Settings"), &order("Write to Kim that it is ready")]
        {
            assert!(!needs_picture(words), "{words}");
        }
        for words in
            ["What do you think?", "What is this?", "eta ki", &order("Click that"), &order("Open the second link")]
        {
            assert!(needs_picture(words), "{words}");
        }
    }

    #[test]
    fn a_whole_job_brings_it_to_an_ai_that_looks_slowly() {
        for (words, comes) in [
            ("Play this round and win it before the music stops", true),
            ("Fill in the form", true),
            ("Open the settings", false),
        ] {
            let mut sight = Sight::default();
            assert_eq!(sight.with_answers(&order(words), Some("a")).0.is_some(), comes, "{words}");
        }
        let game = format!("Open YouTube{CONTROLS} in the app in front: 1 button \"Game\".)");
        assert_eq!(Sight::default().with_answers(&game, Some("a")).0, None, "only their own words count");
    }

    #[test]
    fn what_was_held_back_comes_with_the_next_that_needs_it() {
        let mut sight = Sight::default();
        assert_eq!(sight.with("What is this?", Some("a")), (Some("a".into()), ""));
        assert_eq!(sight.with("Thank you", Some("b")), (None, CHANGED));
        assert_eq!(sight.with("Thank you", None), (None, ""));
        assert_eq!(sight.with("And now?", None), (Some("b".into()), ""), "the screen has changed since a");
        assert_eq!(sight.with("And now?", None), (None, ""), "it looks as in b");
    }

    #[test]
    fn a_new_beginning_brings_it_again() {
        let mut sight = Sight::default();
        sight.with("What is this?", Some("a"));
        sight.is_forgotten();
        assert_eq!(sight.with("And who made it?", None).0, Some("a".into()));
        sight.with("Thanks", Some("b"));
        sight.is_forgotten();
        assert_eq!(sight.with("And who made it?", None).0, Some("b".into()), "never an older one");
    }

    /// "Start the trainer" came without one, after an act that had opened it, and so the AI had to open the picture of that act first.
    #[test]
    fn what_follows_an_act_that_was_only_told_in_words_brings_one() {
        let mut sight = Sight::default();
        sight.has_missed();
        assert_eq!(sight.with_answers(&order("Okay, thank you."), Some("one")), (None, CHANGED));
        assert_eq!(sight.with_answers(&order("Okay, start the trainer"), None), (Some("one".into()), ""));
        assert_eq!(
            sight.with_answers(&order("Open the settings"), Some("two")),
            (None, CHANGED),
            "it knows the place now"
        );
    }

    /// The eye leaves out what can be used there, and says so in place of the list.
    #[test]
    fn what_follows_the_opening_of_an_app_that_keeps_passwords_brings_no_picture_of_it() {
        let mut sight = Sight::default();
        sight.has_missed();
        let note = format!("{CONTROLS} in the app in front is left out: that app keeps passwords.)");
        assert_eq!(sight.with_answers(&format!("Lock it{note}"), Some("one")), (None, CHANGED));
        assert_eq!(sight.with_answers(&order("Okay, open the settings"), Some("two")), (Some("two".into()), ""));
    }

    #[test]
    fn a_question_brings_one_for_whoever_is_slow_to_look() {
        let mut sight = Sight::default();
        let asks = order("How many contacts do I have now?");
        assert_eq!(sight.with(&asks, Some("one")), (None, CHANGED));
        assert_eq!(sight.with_answers(&asks, None), (Some("one".into()), ""));
        assert_eq!(sight.with_answers(&asks, None), (None, ""), "it has got that one");
        assert_eq!(sight.with_answers(&order("Click on Settings"), Some("two")), (None, CHANGED));
    }
}
