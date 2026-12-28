//! A sentence that the AI has got although the person may go on with it.

use crate::words::{can_end, takes_name, words};
use parts::Thought;

/// What the AI makes of it waits here.
pub struct Draft {
    pub text: String,
    /// The AI has said that its hands wait. Before that it is told nothing.
    pub holds: bool,
    /// It has left. Before that, it waits for the picture.
    pub is_told: bool,
    /// The person has finished, but the engine still looks whether it knows the order. Its letter waits for that.
    pub is_over: bool,
    /// The AI has done something for it that does no harm.
    pub has_acted: bool,
    pub thoughts: Vec<Thought>,
}

impl Draft {
    pub fn new(text: &str) -> Draft {
        Draft {
            text: text.into(),
            holds: false,
            is_told: false,
            is_over: false,
            has_acted: false,
            thoughts: Vec::new(),
        }
    }

    /// The recogniser changes commas and capitals after the last word. And a "right?" or "please" behind it changes nothing: the AI need
    /// not begin anew, with one more picture.
    pub fn is_same(&self, said: &str) -> bool {
        self.adds(said).is_some_and(|added| added != "right" || said.trim_end().ends_with('?'))
    }

    /// It is, or can still become that with the next words or marks.
    pub fn may_be_same(&self, said: &str) -> bool {
        self.adds(said).is_some()
    }

    /// What stands behind it, when that says nothing. "Write to Kim." "Thank you." is a text, and "Press." "Okay." a button.
    fn adds(&self, said: &str) -> Option<String> {
        let added = words(said).strip_prefix(words(&self.text).as_slice())?.join(" ");
        let is_tag = TAGS.contains(&added.as_str()) && !can_end(&self.text, &added) && !takes_name(&self.text);
        (added.is_empty() || is_tag).then_some(added)
    }

    /// Gives back what has nothing to do with the sentence.
    pub fn keep(&mut self, thought: Thought) -> Option<Thought> {
        if !self.holds || !thought.is_of_answer() {
            return Some(thought);
        }
        self.thoughts.push(thought);
        None
    }
}

const TAGS: &[&str] = &["right", "okay", "ok", "alright", "please", "thanks", "thank", "thank you", "yeah", "huh"];
