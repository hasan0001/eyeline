//! What the eye shows. Only the conversation changes it.

use parts::{Saving, SignIn, Task};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The AI is being started.
    #[default]
    Waking,
    /// The microphone is off.
    Muted,
    Listening,
    Thinking,
    Speaking,
    /// It waits for the person's yes or no to `question`.
    Asking,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub text: String,
}

/// The same as `BarState` in `bar/Sources/BarCore`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarState {
    pub mode: Mode,
    /// The microphone is on. It can be on in every mode but `Muted`.
    pub hears: bool,
    /// 0 to 1.
    pub level: f32,
    /// What the person says or said last.
    pub heard: String,
    /// What the AI says or said last.
    pub reply: String,
    /// What the AI does now, or empty.
    pub doing: String,
    /// For so many seconds it has been thinking about the same, as soon as that is worth telling. Else 0.
    pub thinks_for: u64,
    pub question: Option<Question>,
    /// The question has only just appeared. A click now was meant for what was there before.
    pub question_is_new: bool,
    /// The owner's switch "Work without asking": every question of the AI is answered with yes.
    pub works_alone: bool,
    /// How much they have used it, and how full their plan is, in lines.
    pub usage: Vec<String>,
    /// How full the week is, in few words, or empty.
    pub week: String,
    /// When the small model does the talk. None when Eyeline knows no small one of this AI.
    pub saving: Option<Saving>,
    /// The ears know the voice of the person.
    pub knows_owner: bool,
    /// The person talks to somebody else, and only what is said to its name counts.
    pub is_aside: bool,
    /// And that is because another program has the microphone too, as in a call.
    pub is_in_call: bool,
    /// Something was just said that did not sound as if it was for Eyeline. They can say its name.
    pub is_unsure: bool,
    /// What goes on in the background.
    pub tasks: Vec<Task>,
    /// It knows how some of the person's own words were carried out, and does it without the AI.
    pub has_learnt: bool,
    /// What went wrong, for the person to read.
    pub problem: Option<String>,
    /// Whether the problem is that they are signed out of their AI.
    pub sign_in: SignIn,
    /// The AI that answers: "Claude" or "Codex".
    pub mind: String,
}
