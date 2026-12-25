//! A sentence that the AI has got although the person may go on with it.

use crate::words::words;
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
    pub thoughts: Vec<Thought>,
}

impl Draft {
    pub fn new(text: &str) -> Draft {
        Draft { text: text.into(), holds: false, is_told: false, is_over: false, thoughts: Vec::new() }
    }

    /// The recogniser changes commas and capitals after the last word.
    pub fn is_same(&self, said: &str) -> bool {
        words(said) == words(&self.text)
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
