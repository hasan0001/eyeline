//! "Stop" counts at once, and whoever speaks is let finish.

use super::fakes::*;
use crate::words::{means_stop, means_stop_all};
use crate::{Deed, Mode, News};
use parts::{Heard, Thought};

fn at_work() -> Bar {
    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.think([saying("On it. "), Thought::Doing(text("Clicking"))]);
    bar
}

#[test]
fn stops_as_soon_as_the_word_is_there() {
    for said in [
        "Stop, stop!",
        "stop stop stop",
        "Okay stop doing that.",
        "I said stop!",
        "Wait, wait.",
        "Stop what you're doing right now.",
        "Eyeline, stop stop.",
    ] {
        let mut bar = at_work();
        bar.words(said);
        assert_eq!(
            (bar.outside().interrupts, bar.outside().hushes),
            (1, 1),
            "{said}: not only when the sentence is over"
        );
        assert_eq!(bar.talk.state().doing, "");
        bar.said(said);
        assert_eq!(bar.outside().told.len(), 1, "{said}: the AI does not get it as an order");
        assert_eq!(bar.outside().interrupts, 1, "{said}: once is enough");
        assert_eq!(bar.outside().forgets, 1, "{said}: and nobody offers what was ready before");
    }
}

#[test]
fn does_not_stop_for_what_only_sounds_like_it() {
    for said in ["Don't stop.", "Stop the video", "Never stop doing that", "Go to the bus stop", "What does stop mean?"]
    {
        assert!(!means_stop(said), "{said}");
    }
    for (said, all) in [("Stop.", false), ("Stop, stop!", true), ("Stop everything", true), ("Stop all that", true)] {
        assert!(means_stop(said) && means_stop_all(said) == all, "{said}");
    }
}

/// Also a text that is just being typed. The next sentence lets the hands move again before anybody gets it.
#[test]
fn stop_ends_what_the_hands_are_doing() {
    let mut bar = at_work();
    assert_eq!(bar.outside().order, ["told"]);
    bar.tell(News::Heard(Heard::Words(text("stop"))));
    assert_eq!(bar.outside().order, ["told", "halt talk"], "in the same moment");
    bar.said("Stop.");
    assert_eq!(bar.outside().order, ["told", "halt talk"]);

    // It takes the engine a moment, and the sentence waits for that.
    bar.set().lift_takes = ms(50);
    bar.said("Make only the first one.");
    assert_eq!(bar.outside().order, ["told", "halt talk", "lift"]);
    bar.pass(ms(60));
    assert_eq!(bar.outside().order, ["told", "halt talk", "lift", "told"]);
    bar.think([Thought::Done]);
    bar.said("And the second one.");
    assert_eq!(bar.outside().order[4..], ["told"], "once is enough");
}

/// It may take the engine a moment to end what the eye itself was at.
#[test]
fn after_a_stop_nothing_is_said_to_go_on() {
    let mut bar = Bar::new();
    bar.set().act_takes = ms(12_000);
    bar.pause("Scroll down");
    bar.said("Scroll down.");
    bar.pass(ms(3000));
    bar.said("Stop.");
    bar.pass(ms(20_000));
    assert!(bar.outside().said.is_empty(), "{:?}", bar.outside().said);
}

#[test]
fn stop_said_twice_also_ends_the_tasks_in_the_background() {
    let mut bar = at_work();
    bar.think([background(2)]);
    bar.words("stop");
    assert!(bar.outside().stopped.is_empty(), "the tasks go on");
    // The recogniser writes one word after the other.
    bar.tell(News::Heard(Heard::Words(text("stop stop"))));
    assert_eq!(bar.outside().order[1..], ["halt talk", "halt everything", "halt task-1", "halt task-2"]);
    assert_eq!(bar.outside().stopped, ["task-1", "task-2"], "before the sentence is over");
    bar.said("Stop, stop!");
    assert_eq!((bar.outside().stopped.len(), bar.outside().told.len()), (2, 1));

    bar.set().lift_takes = ms(50);
    bar.pause("Scroll down");
    assert!(bar.outside().did.is_empty());
    bar.pass(ms(60));
    assert_eq!(bar.outside().order[5..], ["lift", "act"]);
}

#[test]
fn one_task_can_be_stopped_alone() {
    let mut bar = Bar::new();
    bar.think([background(2)]);
    bar.tell(News::StopTask("task-2".into()));
    assert_eq!(
        (&bar.outside().order[..], &bar.outside().stopped[..]),
        (&[text("halt task-2")][..], &[text("task-2")][..])
    );
    bar.said("What is this?");
    assert_eq!(bar.outside().order[1..], ["told"], "that one stays stopped, and nothing else was");
}

#[test]
fn an_engine_that_does_not_answer_holds_nobody_up() {
    let mut bar = at_work();
    bar.set().lifts = false;
    bar.said("Stop.");
    bar.said("Open the mail.");
    assert_eq!(bar.outside().order[1..], ["halt talk", "lift", "told"]);
    bar.set().lifts = true;
    bar.think([Thought::Done]);
    bar.said("And the next one.");
    assert_eq!(bar.outside().order[4..], ["lift", "told"], "the next sentence tries it again");
}

#[test]
fn a_stop_during_the_lift_counts() {
    let mut bar = at_work();
    bar.said("Stop.");
    bar.set().lift_takes = ms(50);
    bar.said("Open the mail.");
    bar.words("stop");
    bar.said("Stop.");
    bar.pass(ms(100));
    assert_eq!(bar.outside().order[1..], ["halt talk", "lift", "halt talk"], "the sentence is for nobody any more");
    bar.said("Open the first one.");
    bar.pass(ms(60));
    assert_eq!(bar.outside().order[4..], ["lift", "told"]);
}

/// Somebody pauses in the middle, and has not finished.
#[test]
fn whoever_goes_on_after_a_pause_had_not_finished() {
    let whole = "Open the calendar, and show me tomorrow";
    // An AI that can wait has the sentence already when it ends, so it has no full stop.
    for (can_hold, told) in [(false, format!("{whole}.")), (true, whole.into())] {
        let mut bar = Bar::new();
        bar.set().can_hold = can_hold;
        bar.pause("Open the calendar");
        bar.said("Open the calendar.");
        assert_eq!(bar.outside().told.len(), 1);
        bar.words("and show me");
        assert_eq!(bar.outside().interrupts, 1, "nothing has come of the first part yet");
        assert_eq!(bar.outside().forgets, 0, "what was ready is told with the whole of it");
        assert_eq!(bar.talk.state().heard, "Open the calendar, and show me");
        bar.pause("And show me tomorrow");
        bar.said("And show me tomorrow.");
        assert_eq!(bar.outside().told_texts().last(), Some(&told.as_str()));
        bar.think([saying("Here it is. "), Thought::Done]);
        assert_eq!(bar.outside().said, ["Here it is."]);
    }
}

/// It must not wait for the AI, which is still busy with the sentence before.
#[test]
fn a_simple_order_soon_after_a_sentence_is_done_at_once() {
    let mut bar = Bar::new();
    bar.said("What does this mean?");
    bar.pause("Scroll down");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    assert_eq!(bar.talk.state().heard, "Scroll down");
    bar.said("Scroll down.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    assert_eq!(
        bar.outside().told_texts(),
        ["What does this mean?", "What does this mean?"],
        "the AI gets that one again"
    );
    assert_eq!(bar.talk.state().mode, Mode::Thinking);
    bar.think([saying("It is a price. "), Thought::Done]);
    assert_eq!((bar.outside().said.len(), bar.talk.state().mode), (1, Mode::Speaking));

    // Also when no pause was told, and when it takes a look at the screen.
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    bar.said("What does this mean?");
    bar.hear_said("click on", "Click on archive.");
    assert_eq!(bar.outside().did.len(), 1);
    assert_eq!(bar.outside().told_texts(), ["What does this mean?", "What does this mean?"]);
}

#[test]
fn what_was_left_hanging_goes_on_with_a_simple_order() {
    let mut bar = Bar::new();
    bar.said("I want you to");
    bar.pause("open Notes");
    bar.said("Open Notes.");
    assert_eq!((&bar.outside().did[..], bar.outside().told.len()), (&[open_app("Notes")][..], 1), "one order");
    assert_eq!(bar.talk.state().mode, Mode::Listening);

    let mut bar = Bar::new();
    bar.said("Tell me what is in the");
    bar.pause("open Notes");
    bar.said("Open notes.");
    let last = bar.outside().told.last().map(|(text, _)| text.clone()).unwrap_or_default();
    assert!(last.starts_with("Tell me what is in the, open") && bar.outside().did.is_empty(), "{last}");
}

/// A guess is no order, however simple it sounds.
#[test]
fn a_guess_is_not_parted_from_the_first() {
    let mut bar = Bar::new();
    bar.said("What does this mean?");
    bar.hear([Heard::Words(text("scroll down")), Heard::Guess(text("Scroll down."))]);
    assert!(bar.outside().did.is_empty());
    assert_eq!(bar.outside().told_texts().last(), Some(&"What does this mean, scroll down."));
}

#[test]
fn a_new_sentence_is_not_joined_to_an_old_one() {
    let told = |wait: u64, thoughts: &[Thought]| {
        let mut bar = Bar::new();
        bar.said("Open the calendar.");
        thoughts.iter().for_each(|thought| bar.think([thought.clone()]));
        bar.pass(ms(wait));
        bar.hear_said("and show me", "And show me tomorrow.");
        (bar.outside().told.len(), bar.outside().told[1].0.clone())
    };
    assert_eq!(told(1000, &[]).1, "Open the calendar, and show me tomorrow.");
    assert_eq!(told(4500, &[]), (2, text("And show me tomorrow.")), "that was long ago");
    let begun = Thought::Doing(text("Clicking"));
    assert_eq!(told(1000, &[begun]).1, "And show me tomorrow.", "it is at work already");
    assert_eq!(told(1000, &[saying("Here it is. "), Thought::Done]).1, "And show me tomorrow.", "it has answered");
}

/// It can be a cough that sounded a little like that.
#[test]
fn a_guess_starts_no_simple_command() {
    let mut bar = Bar::new();
    bar.hear([Heard::Words(text("Scroll down")), Heard::Guess(text("Scroll down."))]);
    assert!(bar.outside().did.is_empty());
    assert_eq!(bar.outside().told_texts(), ["Scroll down."], "the AI hears it like anything else");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.hear([Heard::Guess(text("Stop."))]);
    assert_eq!((bar.outside().interrupts, bar.outside().told.len()), (1, 1), "but a stop always counts");
    bar.said("Scroll down.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
}

#[test]
fn a_film_does_not_become_one_long_sentence() {
    let mut bar = Bar::new();
    for number in 1..=9 {
        bar.hear_said(&format!("sentence {number} of it"), &format!("Sentence {number} of it."));
        bar.pass(ms(700));
    }
    let longest = "Sentence 1 of it, sentence 2 of it, sentence 3 of it, sentence 4 of it.";
    let told = bar.outside().told.iter().map(|(text, _)| text.clone()).collect::<Vec<_>>();
    assert_eq!((told[3].as_str(), told[4].as_str(), told.len()), (longest, "Sentence 5 of it.", 9));
    assert_eq!(bar.outside().interrupts, 3, "the AI can say now that it is a film");
    bar.think([saying("(nothing)"), Thought::Done]);
    bar.said("Open the calendar.");
    bar.hear_said("and show me", "And show me tomorrow.");
    assert_eq!(bar.outside().told_texts().last(), Some(&"Open the calendar, and show me tomorrow."));
}

/// "No, don't" takes the order back, and is no part of it.
#[test]
fn an_order_can_be_taken_back_at_once() {
    let mut bar = Bar::new();
    bar.said("Open Notes and delete the first one.");
    assert_eq!(bar.outside().did, [open_app("Notes")]);
    bar.hear_said("no don't", "No, don't.");
    assert_eq!(bar.outside().interrupts, 1);
    let last = bar.outside().told.last().map(|(text, _)| text.clone()).unwrap_or_default();
    assert!(
        last.starts_with("No, don't.\n") && last.contains("done for me without you: opened the app Notes"),
        "{last}"
    );
    // It was a "no" to only a part of it.
    bar.think([Thought::Done]);
    bar.said("Write to Tom.");
    bar.hear_said("no to", "No, to Ana.");
    assert_eq!(bar.outside().told_texts().last(), Some(&"Write to Tom, no, to Ana."));
}

#[test]
fn what_was_done_for_the_first_part_is_not_done_again() {
    let mut bar = Bar::new();
    bar.said("Scroll down and read it to me.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    bar.pause("and then go back");
    bar.said("And then go back.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    let last = "Scroll down and read it to me, and then go back.\n(Already done of this: scrolled down.)";
    assert_eq!(bar.outside().told_texts().last(), Some(&last));
}

/// The work that goes on is not for the sentence that was said into it, so it must not end with that.
#[test]
fn what_is_added_to_work_that_goes_on_does_not_end_it() {
    let mut bar = at_work();
    bar.said("Also one for Tom.");
    bar.hear_said("and for Ana", "And for Ana.");
    assert_eq!(bar.outside().interrupts, 0);
    assert_eq!(bar.outside().told_texts()[1..], ["Also one for Tom.", "And for Ana."]);
}

#[test]
fn the_first_part_is_not_lost_when_nothing_follows() {
    let mut bar = Bar::new();
    bar.said("Open the calendar.");
    bar.words("and");
    assert_eq!(bar.outside().interrupts, 1);
    bar.tell(News::ToggleMicrophone);
    bar.rest();
    assert_eq!(bar.outside().told_texts(), ["Open the calendar.", "Open the calendar."]);
    assert_eq!(bar.talk.state().mode, Mode::Thinking);

    // They turn to somebody else, and it goes on with that.
    let mut bar = Bar::new();
    bar.said("Open the calendar.");
    bar.hear_said("Eyeline I'm chatting", "Eyeline, I'm chatting with a neighbour, keep doing your work.");
    assert!(bar.talk.state().is_aside);
    assert_eq!(bar.outside().told_texts(), ["Open the calendar.", "Open the calendar."]);
}

#[test]
fn its_hands_wait_while_somebody_speaks() {
    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.words("no the second");
    assert_eq!((&bar.outside().hands_wait[..], bar.outside().interrupts), (&[true][..], 0));
    // They go on only when the AI has heard the sentence.
    bar.set().look_takes = ms(100);
    bar.said("No, the second one first.");
    assert_eq!(bar.outside().hands_wait, [true]);
    bar.pass(ms(1000));
    assert_eq!((bar.outside().told.len(), &bar.outside().hands_wait[..]), (2, &[true, false][..]));
}
