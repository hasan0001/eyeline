//! The owner wants no questions.

use super::fakes::*;
use crate::{Mode, News};
use parts::{Heard, Thought};

#[test]
fn every_question_is_answered_without_being_shown() {
    let mut bar = Bar::new();
    bar.tell(News::WorksAlone(true));
    assert!(bar.talk.state().works_alone && bar.outside().mind_works_alone);
    bar.said("Tidy up.");
    bar.think([asks("a", "Delete a file")]);
    assert_eq!(bar.outside().answers, ["a true"]);
    assert_eq!((bar.question(), bar.talk.state().mode), (None, Mode::Thinking));
    assert!(bar.outside().said.is_empty());
    bar.tell(News::WorksAlone(false));
    bar.think([asks("b", "Run a command")]);
    assert_eq!(bar.outside().answers, ["a true"]);
    assert_eq!(bar.question(), Some("b"));
    // The question that is open is the reason to switch it on.
    bar.tell(News::WorksAlone(true));
    assert_eq!(bar.outside().answers, ["a true", "b true"]);
    assert_eq!(bar.question(), None);
}

#[test]
fn nothing_is_allowed_while_the_person_speaks() {
    let mut bar = Bar::new();
    bar.tell(News::WorksAlone(true));
    bar.said("Tidy up.");
    bar.tell(News::Heard(Heard::Begins));
    bar.think([asks("a", "Delete a file")]);
    assert!(bar.outside().answers.is_empty());
    bar.words("stop");
    assert_eq!(bar.outside().answers, ["a false"], "at once");
    bar.said("Stop.");
    assert_eq!(bar.outside().answers, ["a false"]);

    bar.hear([Heard::Said(text("Tidy up.")), Heard::Words(text("no don't"))]);
    bar.think([asks("b", "Delete a file")]);
    bar.said("No, don't.");
    assert_eq!(bar.outside().answers, ["a false", "b false"]);
    assert_eq!(bar.outside().told_texts().last(), Some(&"No, don't."));
}

#[test]
fn a_noise_holds_it_up_only_for_a_moment() {
    let mut bar = Bar::new();
    bar.tell(News::WorksAlone(true));
    bar.tell(News::Heard(Heard::Begins));
    bar.think([asks("a", "Run a command")]);
    assert!(bar.outside().answers.is_empty());
    bar.pass(ms(1150));
    assert_eq!(bar.outside().answers, ["a true"]);
}

#[test]
fn a_spoken_yes_is_for_the_ai() {
    let mut bar = Bar::new();
    bar.tell(News::WorksAlone(true));
    bar.think([saying("Shall I post it? "), Thought::Done]);
    bar.tell(News::Silence);
    bar.said("Yes.");
    assert_eq!(bar.outside().told_texts(), ["Yes."]);
}
