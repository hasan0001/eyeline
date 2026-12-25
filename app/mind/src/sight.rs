//! Which messages bring a picture of the screen. The AI reads each one again with every step it takes, as much as two pages
//! of text, and many sentences need none: "thank you", or an order that comes with the list of what can be used.

use crate::words::CONTROLS;

#[derive(Default)]
pub(crate) struct Sight {
    /// The newest picture, if the AI has not got it.
    unseen: Option<String>,
    /// The last one that it has got.
    seen: Option<String>,
}

const CHANGED: &str = "\n(The screen looks different now. Call look if you have to see it for this.)";

impl Sight {
    /// `picture`: none when the screen still looks the same. Gives the picture that goes along, and what to add to the words.
    pub fn with(&mut self, words: &str, picture: Option<&str>) -> (Option<String>, &'static str) {
        if let Some(picture) = picture {
            self.unseen = Some(picture.into());
        }
        if !needs_picture(words) {
            return (None, if picture.is_some() { CHANGED } else { "" });
        }
        let picture = self.unseen.take();
        if picture.is_some() {
            self.seen.clone_from(&picture);
        }
        (picture, "")
    }

    /// The AI does not remember what it has seen.
    pub fn is_forgotten(&mut self) {
        self.unseen = self.unseen.take().or(self.seen.take());
    }
}

/// When in doubt it does. Without one the AI can still look by itself, which takes it a second.
fn needs_picture(message: &str) -> bool {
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
}
