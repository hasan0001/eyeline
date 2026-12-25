//! "Done." is said the moment it is done, and nobody waits for the last look of the AI. The same as `SettledTests.swift`.

use super::fakes::*;
use crate::{Deed, Mode, News};
use parts::Thought;

const SETTLED: Thought = Thought::Settled;

fn done() -> [Thought; 3] {
    [Thought::Doing(text("Clicking")), saying("Done."), SETTLED]
}

/// It has carried out the first order, says so, and looks whether all is well.
fn looking() -> Bar {
    let mut bar = Bar::new();
    bar.said("Archive the first mail.");
    bar.think(done());
    bar
}

#[test]
fn it_is_said_at_once_and_the_eye_is_free() {
    let mut bar = looking();
    assert_eq!(bar.outside().said, ["Done."], "without waiting for the end of the answer");
    assert_eq!((bar.talk.state().doing.as_str(), bar.talk.state().mode), ("", Mode::Speaking));
    bar.tell(News::Silence);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    bar.think([saying(" "), saying("(noth"), saying("ing)"), Thought::Done]);
    assert_eq!((bar.outside().said.len(), bar.talk.state().reply.trim()), (1, "Done."));
    assert_eq!(bar.outside().learned, ["Archive the first mail. true"], "it was for Eyeline");
}

#[test]
fn a_new_sentence_during_the_last_look_goes_out_at_once_and_alone() {
    let mut bar = looking();
    // The voice still says "Done."
    bar.said("Now open the second one.");
    assert_eq!(bar.outside().told_texts(), ["Archive the first mail.", "Now open the second one."]);
    assert_eq!((bar.outside().interrupts, bar.talk.state().mode), (0, Mode::Speaking));
    bar.tell(News::Silence);
    assert_eq!(bar.talk.state().mode, Mode::Thinking, "it is at the new one");
    bar.think([Thought::Doing(text("Clicking")), saying("Open. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Done.", "Open."]);
    assert!(bar.outside().learned.contains(&text("Now open the second one. true")));
}

/// The AI ends its look just as the next sentence goes out.
#[test]
fn the_end_of_the_last_look_does_not_end_the_new_answer() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.said("Now open the second one.");
    bar.think([Thought::Done]);
    assert_eq!(bar.talk.state().mode, Mode::Thinking);
    assert_eq!(bar.outside().learned, ["Archive the first mail. true"], "nobody knows yet whom the new one was for");
    bar.pass(ms(1500));
    bar.think([saying("(nothing)"), Thought::Done]);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert_eq!(bar.outside().learned[1..], ["Now open the second one. false"]);
}

#[test]
fn whoever_goes_on_with_the_new_sentence_is_let_finish() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.pass(ms(1500));
    bar.said("Open the second");
    bar.words("one with the red flag");
    bar.said("One with the red flag.");
    let last = "Open the second, one with the red flag.";
    assert_eq!(bar.outside().told_texts(), ["Archive the first mail.", "Open the second", last]);
}

/// The hands do the second sentence alone, and the third is a sentence of its own.
#[test]
fn what_the_hands_do_during_the_last_look_is_joined_to_nothing() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.pass(ms(1500));
    bar.said("Scroll down.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    bar.hear_said("who wrote this", "Who wrote this?");
    assert_eq!(bar.outside().interrupts, 0);
    assert!(bar.outside().told_texts()[1].starts_with("Who wrote this?\n"));
}

#[test]
fn stop_also_ends_the_last_look() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.words("stop");
    assert_eq!((bar.outside().interrupts, &bar.outside().order[1..]), (1, &[text("halt talk")][..]));
}

/// They see nothing else that goes on, so it is for the tasks. The AI hears of it, which ends its look.
#[test]
fn stop_is_for_the_tasks_when_only_the_last_look_goes_on() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.think([background(1)]);
    bar.hear_said("stop", "Stop.");
    assert_eq!(bar.outside().stopped, ["task-1"]);
    let told = bar.outside().told[1].0.clone();
    assert_eq!(told, "Stop.\n(All that went on in the background has just been stopped.)");
}

#[test]
fn a_question_ends_the_last_look() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.think([asks("a", "Delete the copy")]);
    assert_eq!((bar.question(), bar.talk.state().mode), (Some("a"), Mode::Asking));
    bar.look_at_the_question();
    bar.answer("a", true);
    bar.tell(News::Silence);
    assert_eq!(bar.talk.state().mode, Mode::Thinking, "it is at work again");
}

#[test]
fn looking_is_no_work_but_doing_and_saying_something_is() {
    let mut bar = looking();
    bar.tell(News::Silence);
    bar.think([Thought::Doing(text("Looking at the screen"))]);
    assert_eq!((bar.talk.state().doing.as_str(), bar.talk.state().mode), ("", Mode::Listening));
    bar.think([Thought::Doing(text("Clicking"))]);
    assert_eq!((bar.talk.state().doing.as_str(), bar.talk.state().mode), ("Clicking", Mode::Thinking));
    bar.think([saying("It had opened the wrong one. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Done.", "It had opened the wrong one."]);
}

/// Its last steps were still for the sentence before.
#[test]
fn the_end_of_an_older_order_is_not_the_end_of_the_new_one() {
    let mut bar = Bar::new();
    bar.said("Archive the first mail.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.said("And the second one.");
    bar.think([saying("Done."), SETTLED]);
    bar.tell(News::Silence);
    assert_eq!((bar.outside().told.len(), bar.outside().said.as_slice()), (2, &[text("Done.")][..]));
    assert_eq!(bar.talk.state().mode, Mode::Thinking, "it still works on the second one");
}

#[test]
fn it_waits_for_the_end_of_the_sentence_like_all_that_the_ai_does_early() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.pause("Archive the first mail");
    bar.think(done());
    assert!(bar.outside().said.is_empty());
    bar.said("Archive the first mail.");
    assert_eq!(bar.outside().said, ["Done."]);
    bar.tell(News::Silence);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
}

#[test]
fn nothing_of_it_comes_after_a_stop() {
    let mut bar = Bar::new();
    bar.set().mind_takes = ms(50);
    bar.said("Archive the first mail.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.said("Stop.");
    bar.think([saying("Done."), SETTLED]);
    assert!(bar.outside().said.is_empty());
}

/// The engine begins its record anew with the next question.
#[test]
fn it_is_learnt_before_the_engine_hears_of_the_next_sentence() {
    let mut bar = looking();
    bar.pause("Now open the second one");
    let learn = "learn: Archive the first mail. / Done.";
    assert_eq!(bar.outside().about_orders[1..], [learn, "order: Now open the second one"]);
    bar.think([Thought::Done]);
    assert_eq!(bar.outside().about_orders.len(), 3, "and only once");
    // A word against it comes after that, and the engine forgets it again.
    let mut bar = looking();
    bar.pause("No, not that one");
    bar.said("No, not that one.");
    assert_eq!(bar.outside().about_orders[1..], [learn, "order: No, not that one", "wrong"]);
}

#[test]
fn what_it_puts_right_afterwards_is_learnt_with_the_rest_or_not_at_all() {
    let mut bar = looking();
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.pause("And now the next one");
    assert_eq!(bar.outside().about_orders[1..], ["order: And now the next one"]);
}
