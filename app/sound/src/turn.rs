use crate::pace::Pace;
use eye_core::ending::{Ending, needs_no_care};

/// Follows one person speaking, by how loud it is and by the words so far, and decides when they have finished. A turn can
/// have pauses in it. Time is counted in seconds of sound.
pub struct Turn {
    words: String,
    /// All words before the breath are known.
    pub is_settled: bool,
    state: State,
    /// The loudness of the room without speech, in decibels. Falls at once and rises slowly.
    floor: f32,
    loud_for: f64,
    quiet_for: f64,
    /// How long the last silence was.
    last_quiet: f64,
    same_words: f64,
    /// How long it had been quiet when the turn before this one was over, if more words could have come.
    quiet_before: Option<f64>,
    /// How long this person pauses in the middle of a sentence.
    pace: Pace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Nobody speaks.
    Quiet,
    /// Somebody begins.
    Begin,
    Speech,
    /// A short silence. `is_settled` has to become true when all words before it are known.
    Breath,
    /// The person has paused, and all their words are known.
    Pause,
    /// They go on after a breath or a pause.
    Resume,
    /// They have finished.
    Over,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Idle,
    Speaking,
    Still,
    Paused,
}

impl Default for Turn {
    fn default() -> Self {
        Self {
            words: String::new(),
            is_settled: false,
            state: State::Idle,
            floor: -70.0,
            loud_for: 0.0,
            quiet_for: 0.0,
            last_quiet: 0.0,
            same_words: 0.0,
            quiet_before: None,
            pace: Pace::default(),
        }
    }
}

impl Turn {
    /// The next one in the same room.
    pub fn after(last: &Turn) -> Self {
        let could_go_on = !last.words.is_empty() && Ending::of(&last.words) != Ending::Whole;
        let quiet_before = could_go_on.then_some(last.quiet_for);
        Self { floor: last.floor, pace: last.pace.clone(), quiet_before, ..Self::default() }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    pub fn set_words(&mut self, words: String) {
        // The recogniser goes on to change commas after the last word.
        if !letters(&words).eq(letters(&self.words)) {
            self.same_words = 0.0;
        }
        self.words = words;
    }

    pub fn is_still(&self) -> bool {
        matches!(self.state, State::Still | State::Paused)
    }

    pub fn is_idle(&self) -> bool {
        self.state == State::Idle
    }

    pub fn is_paused(&self) -> bool {
        self.state == State::Paused
    }

    /// Louder than the room. Somebody who leans back is only 15 decibels louder.
    pub fn is_loud(&self, loudness: f32) -> bool {
        loudness > (self.floor + 8.0).max(-62.0)
    }

    /// `is_other`: this is somebody else, who counts as silence.
    pub fn hear(&mut self, loudness: f32, seconds: f64, is_other: bool) -> Step {
        let is_loud = !is_other && self.is_loud(loudness);
        self.floor = (self.floor + 3.0 * seconds as f32).min(loudness.max(-75.0));
        // After the last word a single loud piece is a key, a chair or a breath, and the silence goes on under it.
        let click = if self.loud_for <= CLICK && self.state != State::Speaking { self.loud_for } else { 0.0 };
        self.loud_for = if is_loud { self.loud_for + seconds } else { 0.0 };
        if !is_loud {
            self.quiet_for += click + seconds;
            self.last_quiet = self.quiet_for;
        } else if self.state == State::Speaking || self.loud_for > CLICK {
            self.quiet_for = 0.0;
        }
        self.same_words += seconds;

        if self.state == State::Idle {
            if self.loud_for <= CLICK {
                return Step::Quiet;
            }
            if let Some(quiet) = self.quiet_before.map(|before| before + self.last_quiet).filter(|quiet| *quiet < SOON)
            {
                // It was cut off, and they go on. Next time it waits longer.
                self.pace.goes_on_after(quiet);
            }
            self.state = State::Speaking;
            self.same_words = 0.0;
            return Step::Begin;
        }
        // Music or a fan can go on being loud after the last word, or without any.
        if self.same_words >= if self.words.is_empty() { 10.0 } else { 2.5 } {
            return Step::Over;
        }
        if self.state == State::Speaking {
            if self.quiet_for <= 0.14 {
                return Step::Speech;
            }
            self.state = State::Still;
            self.is_settled = false;
            return Step::Breath;
        }
        if self.loud_for > CLICK {
            self.state = State::Speaking;
            self.pace.goes_on_after(self.last_quiet);
            return Step::Resume;
        }
        // The next piece tells whether they go on.
        if is_loud {
            return Step::Quiet;
        }
        // The words can take longer than anybody wants to wait.
        if !self.is_settled && self.quiet_for <= 0.99 {
            return Step::Quiet;
        }
        if self.quiet_for > self.pace.patience(patience(&self.words), most(&self.words)) - 0.01 {
            return Step::Over;
        }
        if self.state != State::Still || self.quiet_for <= 0.24 {
            return Step::Quiet;
        }
        self.state = State::Paused;
        Step::Pause
    }
}

/// Nobody says anything in so few seconds.
const CLICK: f64 = 0.07;

/// Whoever speaks again after so many seconds has begun something new.
const SOON: f64 = 2.5;

fn letters(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(|c| c.is_alphabetic())
}

/// How many seconds of silence after these words mean that the person has finished. Somebody who reads or looks for a word is
/// easily quiet for 0.7 to 0.9 seconds, so only words that lack nothing get a short time.
fn patience(words: &str) -> f64 {
    match Ending::of(words) {
        Ending::Whole => 0.6,
        Ending::Open if words.is_empty() => 0.8,
        Ending::Open => 1.2,
        Ending::Hanging => 2.2,
    }
}

/// So many times as long at most for somebody who pauses long. Nothing goes wrong for half a sentence that could be all: what they say
/// then still belongs to it. But not where something could be sent, deleted or typed for it.
fn most(words: &str) -> f64 {
    if !words.is_empty() && Ending::of(words) == Ending::Open && needs_no_care(words) { 1.35 } else { 1.7 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds a turn pieces of 50 ms and collects what it decides, with the second at which it does.
    #[derive(Default)]
    struct Person {
        turn: Turn,
        now: f64,
        steps: Vec<(Step, f64)>,
    }

    impl Person {
        fn hear(&mut self, loudness: f32, seconds: f64) {
            for _ in 0..(seconds * 20.0).round() as usize {
                self.now += 0.05;
                let step = self.turn.hear(loudness, 0.05, false);
                if step != Step::Quiet && step != Step::Speech {
                    self.steps.push((step, self.now));
                }
                if step == Step::Breath {
                    self.turn.is_settled = true;
                }
                if step == Step::Over {
                    self.turn = Turn::after(&self.turn);
                }
            }
        }

        fn speak(&mut self, words: &str, seconds: f64) {
            self.hear(-20.0, seconds);
            self.turn.set_words(words.to_owned());
        }

        fn steps(&self) -> Vec<Step> {
            self.steps.iter().map(|(step, _)| *step).collect()
        }

        /// How long after `end` the turn was over.
        fn waited(&self, end: f64) -> f64 {
            self.steps.iter().find(|(step, _)| *step == Step::Over).expect("it was never over").1 - end
        }
    }

    fn is_near(a: f64, b: f64, within: f64) -> bool {
        (a - b).abs() < within
    }

    #[test]
    fn waits_longer_when_more_has_to_come() {
        for (words, patience) in [
            // Nothing is missing.
            ("Open the second clip.", 0.6),
            ("What is this?", 0.6),
            ("Stop!", 0.6),
            ("Go back", 0.6),
            // It could be all.
            ("The second one", 1.2),
            ("Tell Ana that I am late.", 1.2),
            // More has to come.
            ("I think the second clip is too long, and", 2.2),
            ("Take the.", 2.2),
            ("It fails because...", 2.2),
            ("So, um,", 2.2),
            ("Open Notes and then", 2.2),
            ("Scroll down to", 2.2),
            ("Move it by twenty", 2.2),
            ("Write to K A", 2.2),
        ] {
            let mut person = Person::default();
            person.hear(-60.0, 1.0);
            person.speak(words, 1.0);
            let end = person.now;
            person.hear(-60.0, 3.0);
            assert!(is_near(person.waited(end), patience, 0.06), "{words}: {}", person.waited(end));
        }
    }

    /// A key, a chair or a breath after the last word: one piece that is loud, and nobody goes on.
    #[test]
    fn a_click_after_the_last_word_does_not_make_them_wait_again() {
        for (words, patience) in [("Open the second clip.", 0.6), ("The second one", 1.2)] {
            for click in [0.2, 0.4, 0.5] {
                let mut person = Person::default();
                person.hear(-60.0, 1.0);
                person.speak(words, 1.0);
                let end = person.now;
                person.steps.clear();
                person.hear(-60.0, click);
                person.hear(-20.0, 0.05);
                person.hear(-60.0, 3.0);
                let waited = person.waited(end);
                assert!(is_near(waited, patience, 0.06), "{words} with a click after {click}: {waited}");
                assert_eq!(person.steps(), [Step::Breath, Step::Pause, Step::Over]);
            }
        }
    }

    #[test]
    fn whoever_goes_on_in_the_last_moment_is_not_cut_off() {
        let mut person = Person::default();
        person.speak("Open the second clip.", 1.0);
        person.hear(-60.0, 0.55);
        person.speak("Open the second clip and close it.", 0.1);
        assert_eq!(person.steps(), [Step::Begin, Step::Breath, Step::Pause, Step::Resume]);
    }

    #[test]
    fn a_pause_to_think_does_not_end_the_turn() {
        let mut person = Person::default();
        person.speak("Move the", 1.0);
        person.hear(-60.0, 1.4);
        person.speak("Move the second clip.", 1.0);
        person.hear(-60.0, 2.0);
        assert_eq!(
            person.steps(),
            [Step::Begin, Step::Breath, Step::Pause, Step::Resume, Step::Breath, Step::Pause, Step::Over]
        );
    }

    /// It also counts for their next sentences.
    #[test]
    fn learns_how_long_somebody_pauses() {
        let mut person = Person::default();
        for count in 1..=7 {
            person.speak(&format!("Open it {}", "and ".repeat(count)), 1.0);
            person.hear(-60.0, 0.9);
        }
        person.hear(-60.0, 3.0);
        person.steps.clear();
        person.speak("Open the second clip.", 1.0);
        let end = person.now;
        person.hear(-60.0, 3.0);
        assert!(is_near(person.waited(end), 1.02, 0.06), "{}", person.waited(end));
    }

    /// Somebody who thinks while they speak. Each sentence waited two seconds then, also one for which nothing could go wrong.
    #[test]
    fn whoever_pauses_long_waits_only_where_it_matters() {
        for (words, patience) in [
            ("I need you to open the garden page.", 1.02),
            ("The second garden is nicer.", 1.62),
            ("The second one, and delete the others.", 2.04),
            ("Delete the album.", 2.04),
            ("I want to see the", 2.2),
        ] {
            let mut person = Person::default();
            for _ in 0..8 {
                person.speak("Take the", 1.0);
                person.hear(-60.0, 2.0);
            }
            person.speak("Take the first garden.", 1.0);
            person.hear(-60.0, 4.0);
            person.steps.clear();
            person.speak(words, 1.0);
            let end = person.now;
            person.hear(-60.0, 4.0);
            assert!(is_near(person.waited(end), patience, 0.06), "{words}: {}", person.waited(end));
        }
    }

    #[test]
    fn learns_from_having_cut_somebody_off() {
        let mut person = Person::default();
        person.hear(-60.0, 1.0);
        for _ in 0..6 {
            person.speak("The second one", 1.0);
            person.hear(-60.0, 1.6);
            person.speak("Go back", 1.0);
            person.hear(-60.0, 5.0);
        }
        person.steps.clear();
        person.speak("The second one", 1.0);
        let end = person.now;
        person.hear(-60.0, 3.0);
        let waited = person.waited(end);
        assert!(is_near(waited, 1.75, 0.11), "the pause of 1.6 seconds does not end it any more: {waited}");
        // Those were sentences of their own.
        let mut other = Person::default();
        for _ in 0..7 {
            other.speak("Go back", 1.0);
            other.hear(-60.0, 1.6);
        }
        other.steps.clear();
        other.speak("Go back", 1.0);
        let end = other.now;
        other.hear(-60.0, 3.0);
        assert!(is_near(other.waited(end), 0.6, 0.06));
        // And so are those that come after three seconds.
        for _ in 0..7 {
            other.speak("The second one", 1.0);
            other.hear(-60.0, 3.0);
        }
        other.steps.clear();
        other.speak("The second one", 1.0);
        let end = other.now;
        other.hear(-60.0, 3.0);
        assert!(is_near(other.waited(end), 1.2, 0.06));
    }

    #[test]
    fn a_breath_and_a_pause_come_early() {
        let mut person = Person::default();
        person.speak("Tell Ana that I am late", 1.0);
        let end = person.now;
        person.hear(-60.0, 0.3);
        assert_eq!(person.steps(), [Step::Begin, Step::Breath, Step::Pause]);
        assert!(is_near(person.steps[1].1 - end, 0.15, 0.01) && is_near(person.steps[2].1 - end, 0.25, 0.01));
    }

    #[test]
    fn waits_for_the_last_words_of_a_slow_recogniser() {
        let mut turn = Turn::default();
        for _ in 0..20 {
            turn.hear(-20.0, 0.05, false);
        }
        turn.set_words("Go".into());
        let steps: Vec<Step> = (0..17).map(|_| turn.hear(-60.0, 0.05, false)).collect();
        assert!(steps.contains(&Step::Breath) && !steps.contains(&Step::Pause) && !steps.contains(&Step::Over));
        turn.set_words("Go back.".into());
        turn.is_settled = true;
        assert_eq!(turn.hear(-60.0, 0.05, false), Step::Over);
    }

    #[test]
    fn ends_when_only_the_music_goes_on() {
        let mut person = Person::default();
        person.speak("Make it louder.", 1.0);
        let end = person.now;
        person.hear(-20.0, 4.0);
        assert!(is_near(person.waited(end), 2.5, 0.11));
    }

    #[test]
    fn gives_up_on_music_without_words() {
        let mut person = Person::default();
        // A beat, so loud and quiet that it never becomes the sound of the person.
        for _ in 0..60 {
            person.hear(-20.0, 0.2);
            person.hear(-60.0, 0.3);
        }
        assert!(person.waited(0.0) < 12.0);
    }

    #[test]
    fn gets_used_to_a_fan_and_ignores_a_click() {
        let mut person = Person::default();
        person.hear(-42.0, 12.0);
        person.steps.clear();
        person.hear(-42.0, 5.0);
        person.hear(-15.0, 0.05);
        person.hear(-42.0, 2.0);
        assert!(person.steps.is_empty());
        person.hear(-20.0, 0.2);
        assert_eq!(person.steps(), [Step::Begin]);
    }
}
