//! What can go wrong because every answer comes from another thread, after something else has happened.

use super::fakes::*;
use crate::{Deed, Mode, News, Outcome, Things};
use parts::{Heard, Thought};

fn archive() -> Option<Things> {
    in_front([thing(1, "button", "Archive")])
}

#[test]
fn nothing_is_clicked_after_stop_while_it_still_looks() {
    let mut bar = Bar::new();
    bar.set().things = archive();
    bar.set().things_take = ms(100);
    bar.hear_said("Click archive", "Click archive.");
    assert_eq!(bar.outside().looks, 1);
    bar.said("Stop.");
    bar.pass(ms(500));
    assert!(bar.outside().did.is_empty() && bar.outside().told.is_empty());
}

#[test]
fn nothing_is_clicked_after_stop_while_it_makes_sure() {
    let mut bar = Bar::new();
    bar.set().things = archive();
    // What was seen first is too old when the name is complete.
    bar.words("Click on");
    bar.pass(ms(600));
    bar.set().things_take = ms(100);
    bar.pause("Click on archive");
    assert_eq!(bar.outside().looks, 2);
    bar.tell(News::Stop);
    bar.pass(ms(500));
    assert!(bar.outside().did.is_empty());
}

#[test]
fn what_an_interrupted_answer_still_says_is_for_nobody() {
    let mut bar = Bar::new();
    bar.set().mind_takes = ms(50);
    bar.said("Tell me a story.");
    bar.think([saying("Once upon a time. ")]);
    bar.said("Stop.");
    bar.think([saying("There was a king. "), Thought::Doing(text("Clicking")), asks("a", "Run a command")]);
    assert_eq!(bar.outside().said, ["Once upon a time."]);
    assert_eq!((bar.talk.state().doing.as_str(), bar.question()), ("", None));
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert_eq!(bar.outside().answers, ["a false"], "it does not wait for ever");
    // The next message is on its way before the old answer has ended.
    bar.said("What time is it?");
    assert_eq!(bar.talk.state().mode, Mode::Thinking);
    bar.pass(ms(100));
    assert_eq!(bar.talk.state().mode, Mode::Thinking, "the end of the old answer is not the end of this one");
    bar.think([saying("Ten. "), Thought::Done]);
    assert_eq!(bar.outside().said.last(), Some(&text("Ten.")));
}

#[test]
fn an_ai_that_never_confirms_its_end_is_heard_again() {
    let mut bar = Bar::new();
    bar.set().mind_takes = ms(60_000);
    bar.tell(News::Stop);
    bar.pass(ms(2100));
    bar.think([saying("Your search is done. ")]);
    assert_eq!(bar.outside().said, ["Your search is done."]);
}

#[test]
fn a_sentence_waits_until_the_hands_of_the_ai_wait() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().mind_takes = ms(50);
    bar.pause("Delete this");
    assert!(bar.outside().told.is_empty());
    bar.pass(ms(50));
    assert_eq!(bar.outside().told_texts(), ["Delete this"]);
}

#[test]
fn an_ai_that_cannot_wait_hears_a_sentence_only_at_its_end() {
    let mut bar = Bar::new();
    bar.pause("Delete this");
    assert!(bar.outside().told.is_empty());
    // What it says in the meantime has nothing to do with the sentence.
    bar.think([Thought::Doing(text("Searching the web"))]);
    assert_eq!(bar.talk.state().doing, "Searching the web");
    bar.said("Delete this.");
    assert_eq!(bar.outside().told_texts(), ["Delete this."]);
}

#[test]
fn a_sentence_that_ends_before_the_ai_has_answered_goes_out_at_once() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().mind_takes = ms(500);
    bar.pause("Delete this");
    bar.said("Delete this.");
    assert_eq!(bar.outside().told_texts(), ["Delete this"]);
    assert!(!bar.outside().is_holding);
    bar.pass(ms(1000));
    bar.think([saying("Deleted. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Deleted."]);
    assert_eq!(bar.talk.state().mode, Mode::Speaking);
}

/// Of a sentence that went on, and before the AI has said that it cannot wait this time.
#[test]
fn an_old_picture_is_not_taken_for_the_new_one() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().views = [picture("old"), picture("new")].into();
    bar.set().look_takes = ms(200);
    bar.pause("What is this");
    bar.set().can_hold = false;
    bar.set().look_takes = ms(300);
    bar.pause("What is this man");
    bar.said("What is this man doing?");
    bar.pass(ms(600));
    assert_eq!(bar.outside().told, [(text("What is this man doing?"), Some(text("new")))]);
}

/// The person goes on and pauses again before the AI has answered to the first pause.
#[test]
fn the_answer_to_an_old_pause_does_not_send_a_new_one() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().mind_takes = ms(100);
    bar.pause("I want");
    bar.pause("I want this mail");
    bar.pass(ms(70));
    assert!(bar.outside().told.is_empty(), "the hands were let go in between");
    bar.pass(ms(50));
    assert_eq!(bar.outside().told_texts(), ["I want this mail"]);
}

#[test]
fn what_was_done_is_told_even_if_the_sentence_ends_while_the_picture_is_taken() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.said("Open Notes.");
    bar.set().look_takes = ms(60);
    bar.pause("What is this");
    bar.said("What is this?");
    bar.pass(ms(80));
    assert!(bar.outside().told[0].0.contains("opened the app Notes"), "{:?}", bar.outside().told);
}

#[test]
fn an_action_that_waits_behind_a_refused_one_is_not_shown_for_ever() {
    let mut bar = Bar::new();
    bar.set().act_takes = ms(50);
    bar.set().outcome = Outcome::Refused(text("Eyeline is paused."));
    bar.said("Open Notes and scroll down.");
    assert_eq!(bar.talk.state().doing, "Scrolling down");
    bar.pass(ms(3000));
    assert_eq!(bar.outside().did, [open_app("Notes")]);
    assert_eq!(bar.talk.state().doing, "");
}

#[test]
fn somebody_who_speaks_ends_the_scroll_that_is_under_way() {
    let mut bar = Bar::new();
    bar.said("Keep scrolling.");
    bar.set().act_takes = ms(5000);
    bar.pass(ms(600));
    assert_eq!(bar.outside().did, vec![Deed::Scroll(5); 2]);
    bar.tell(News::Heard(Heard::Begins));
    assert_eq!(bar.outside().left.len(), 1);
    bar.pass(ms(6000));
    assert_eq!(bar.outside().did.len(), 2);
}

#[test]
fn scrolling_ends_by_itself() {
    let mut bar = Bar::new();
    bar.said("Keep scrolling.");
    bar.pass(ms(60_000));
    assert_eq!(bar.outside().did.len(), 61);
    assert_eq!(bar.talk.next_wake(), None);
}

#[test]
fn what_was_heard_before_the_microphone_was_closed_is_forgotten() {
    let mut bar = Bar::new();
    bar.words("Delete");
    bar.tell(News::ToggleMicrophone);
    bar.hear_said("Delete this", "Delete this.");
    assert!(bar.outside().told.is_empty());
    assert_eq!(bar.talk.state().mode, Mode::Muted);
}

#[test]
fn it_sleeps_when_nothing_goes_on() {
    let mut bar = Bar::new();
    assert_eq!(bar.talk.next_wake(), None);
    bar.hear([Heard::Begins]);
    bar.hear_said("Open Notes", "Open Notes.");
    assert!(bar.talk.next_wake().is_some(), "to take “Opening Notes” away");
    bar.pass(ms(3000));
    assert_eq!(bar.talk.next_wake(), None);
    assert_eq!(bar.talk.state().doing, "");
}

#[test]
fn whoever_draws_can_ask_cheaply_whether_anything_changed() {
    let mut bar = Bar::new();
    let before = bar.talk.changes();
    bar.hear([Heard::Level(0.5), Heard::Level(0.7)]);
    assert_eq!((bar.talk.changes(), bar.talk.state().level), (before, 0.7));
    bar.words("What");
    assert!(bar.talk.changes() > before);
    let before = bar.talk.changes();
    bar.pass(ms(100));
    bar.tell(News::Clock);
    assert_eq!(bar.talk.changes(), before);
}
