//! One order that never comes to an end would use up the person's plan while nobody looks. After so many steps they are asked whether it
//! shall go on, and the AI is not asked anything for that. The eye on the Mac does the same for Claude and ChatGPT.

/// So many requests to the AI for one thing that they have said.
const MOST: usize = 40;

/// For the AI, before the words with which they answer. It has not heard the question, only that it was stopped.
pub(crate) const STOPPED: &str = "(Eyeline has stopped you here because this one order took so many steps, and has asked the user \
    whether you shall go on. If they say yes now, go on where you were, and do nothing twice.)\n\n";

/// For the AI, before the news of something that is ready while they have not answered yet.
pub(crate) const UNANSWERED: &str = "(Eyeline has stopped your work on the last order because it took so many steps, and the user has \
    not said yet whether you shall go on. Do only what depends on this.)\n\n";

/// Whether it shall go on.
#[derive(Clone, Copy, Default, PartialEq)]
enum Question {
    /// Nobody was asked, or the AI knows the answer.
    #[default]
    None,
    /// They have said nothing since.
    Open,
    /// They have, and the AI has not worked on that yet.
    Answered,
}

#[derive(Default)]
pub(crate) struct Brake {
    /// Since they have said something last.
    steps: usize,
    /// What Eyeline has watched for the AI is ready, and nobody has said anything. That may take as long as it takes.
    is_off: bool,
    question: Question,
}

impl Brake {
    /// They have said something, and it begins anew.
    pub fn heard(&mut self) {
        (self.steps, self.is_off) = (0, false);
        if self.question == Question::Open {
            self.question = Question::Answered;
        }
    }

    /// They have said yes or no to something that the AI wanted to do, so they are there.
    pub fn answered(&mut self) {
        self.steps = 0;
    }

    /// The person or the eye has stopped the AI. True when that was a "stop" to the question, which is a no: the eye does that by
    /// itself. After an answer it only takes back what was not their whole sentence, and the question is open again.
    pub fn interrupted(&mut self) -> bool {
        let before = self.question;
        self.steps = 0;
        self.question = if before == Question::Answered { Question::Open } else { Question::None };
        before == Question::Open
    }

    /// It goes on with something that was watched for it. But an order that was stopped must not go on for ever with that.
    pub fn lets_go(&mut self) {
        self.is_off = !self.is_asking();
    }

    /// The AI was asked once more.
    pub fn step(&mut self) {
        if !self.is_off {
            self.steps += 1;
        }
        self.told();
    }

    /// The AI has worked on what they said last.
    pub fn told(&mut self) {
        if self.question == Question::Answered {
            self.question = Question::None;
        }
    }

    /// Whether to ask them now, when a step is over. `is_settled`: they know already that it is done, and the AI only looks whether all
    /// is well. A question would be odd then, but it must not look for ever either.
    pub fn is_due(&self, is_settled: bool) -> bool {
        !self.is_off && self.steps >= if is_settled { 2 * MOST } else { MOST }
    }

    /// What they are asked.
    pub fn question(&mut self) -> String {
        self.question = Question::Open;
        format!("I have taken {} steps on this. Shall I go on?", std::mem::take(&mut self.steps))
    }

    /// They were asked, and the AI does not know their answer yet.
    pub fn is_asking(&self) -> bool {
        self.question != Question::None
    }

    /// What goes before their next words.
    pub fn before(&self) -> &'static str {
        if self.is_asking() { STOPPED } else { "" }
    }

    /// What goes before something that is ready, when nobody has said anything.
    pub fn before_news(&self) -> &'static str {
        if self.question == Question::Open { UNANSWERED } else { "" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(steps: usize) -> Brake {
        let mut brake = Brake::default();
        (0..steps).for_each(|_| brake.step());
        brake
    }

    #[test]
    fn asks_after_many_steps_and_then_again_after_as_many() {
        let mut brake = after(MOST - 1);
        assert!(!brake.is_due(false));
        brake.step();
        assert!(brake.is_due(false));
        assert_eq!(brake.question(), "I have taken 40 steps on this. Shall I go on?");
        assert!(!brake.is_due(false));
        brake.heard();
        (1..MOST).for_each(|_| brake.step());
        assert!(!brake.is_due(false));
        brake.step();
        assert!(brake.is_due(false));
    }

    #[test]
    fn whoever_says_something_is_there() {
        let mut brake = after(MOST - 1);
        brake.heard();
        brake.step();
        assert!(!brake.is_due(false));
        let mut brake = after(MOST - 1);
        brake.answered();
        brake.step();
        assert!(!brake.is_due(false));
    }

    #[test]
    fn what_was_watched_may_take_as_long_as_it_takes() {
        let mut brake = after(MOST - 1);
        brake.lets_go();
        (0..3 * MOST).for_each(|_| brake.step());
        // A yes to one thing of it is no new order.
        brake.answered();
        (0..3 * MOST).for_each(|_| brake.step());
        assert!(!brake.is_due(false));
        brake.heard();
        (0..MOST).for_each(|_| brake.step());
        assert!(brake.is_due(false));
    }

    #[test]
    fn a_last_look_is_no_reason_to_ask_but_a_hundred_are() {
        let mut brake = after(MOST);
        assert!(!brake.is_due(true));
        (0..MOST).for_each(|_| brake.step());
        assert!(brake.is_due(true));
    }

    /// They may go on speaking after the yes, and then it is told once more.
    #[test]
    fn the_ai_is_told_why_it_was_stopped_until_it_has_heard_that() {
        let mut brake = after(MOST);
        assert_eq!((brake.before(), brake.before_news()), ("", ""));
        brake.question();
        brake.lets_go();
        brake.step();
        assert_eq!(brake.before_news(), UNANSWERED);
        brake.heard();
        assert_eq!((brake.before(), brake.before_news()), (STOPPED, ""), "what was ready meanwhile did not tell it");
        brake.heard();
        assert_eq!(brake.before(), STOPPED);
        brake.step();
        assert_eq!((brake.before(), brake.before_news()), ("", ""));
    }

    #[test]
    fn an_order_that_was_stopped_does_not_go_on_for_ever_with_what_is_ready() {
        let mut brake = after(MOST);
        brake.question();
        brake.lets_go();
        (0..MOST).for_each(|_| brake.step());
        assert!(brake.is_due(false));
        brake.question();
        assert_eq!(brake.before(), STOPPED);
    }

    #[test]
    fn a_stop_is_a_no_but_not_when_they_only_go_on_speaking() {
        let mut brake = after(MOST);
        brake.question();
        brake.heard();
        assert!(!brake.interrupted());
        assert_eq!(brake.before(), STOPPED, "the yes was not all of it");
        assert!(brake.interrupted());
        assert_eq!(brake.before(), "");
        assert!(!brake.interrupted());
        let mut brake = after(MOST);
        brake.interrupted();
        assert!(!brake.is_due(false), "whoever stops it is not asked as well");
    }
}
