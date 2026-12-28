//! What happens at once, without the AI.

use super::fakes::*;
use crate::{Deed, Mode, News, Outcome, Thing};
use parts::{Heard, Thought};

#[test]
fn nothing_is_done_while_the_person_still_speaks() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    for said in ["Open Notes and write", "Scroll down and then", "Click archive and open", "Go back and open Slack"] {
        bar.hear([Heard::Words(said.into()), Heard::Breath(said.into())]);
    }
    assert!(bar.outside().did.is_empty() && bar.outside().told.is_empty());
    assert_eq!(bar.talk.state().doing, "");
    bar.pause("Scroll down");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)], "but at once when they pause");
}

#[test]
fn an_app_opens_as_soon_as_the_person_pauses() {
    let mut bar = Bar::new();
    bar.hear([Heard::Words(text("Open")), Heard::Words(text("Open Notes"))]);
    assert!(bar.outside().did.is_empty(), "it can become another name");
    bar.hear([Heard::Breath(text("Open Notes"))]);
    assert!(bar.outside().did.is_empty(), "they may only be breathing");
    bar.hear([Heard::Pause(text("Open Notes"))]);
    assert_eq!(bar.outside().did, [open_app("Notes")]);
    assert_eq!(bar.talk.state().doing, "Opening Notes");
    bar.said("Open notes.");
    assert!(bar.outside().told.is_empty() && bar.outside().said.is_empty());
    assert_eq!(bar.talk.state().mode, Mode::Listening);

    bar.hear_said("What is this", "What is this?");
    assert_eq!(bar.outside().told.len(), 1);
    assert!(bar.outside().told[0].0.starts_with("What is this?\n"));
    assert!(bar.outside().told[0].0.contains("opened the app Notes"));
    bar.think([Thought::Done]);
    bar.said("And this?");
    assert_eq!(bar.outside().told_texts().last(), Some(&"And this?"));
}

#[test]
fn the_rest_of_a_sentence_goes_to_the_ai_with_what_is_done() {
    let mut bar = Bar::new();
    let words = ["Open Notes and", "Open Notes and right", "Open Notes and write hello"];
    bar.hear(words.map(|words| Heard::Words(words.into())));
    assert!(bar.outside().did.is_empty(), "they still speak");
    // Heard once more, with another comma.
    bar.said("Open Notes, and write hello.");
    assert_eq!(bar.outside().did, [open_app("Notes")]);
    let told = ["Open Notes, and write hello.\n(Already done of this: opened the app Notes.)"];
    assert_eq!(bar.outside().told_texts(), told);
}

#[test]
fn a_typed_command_is_just_as_quick() {
    let mut bar = Bar::new();
    bar.tell(News::Send(text("scroll down")));
    bar.rest();
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    assert!(bar.outside().told.is_empty());
}

#[test]
fn what_is_not_allowed_is_said_in_one_sentence() {
    let mut bar = Bar::new();
    bar.set().outcome = Outcome::Refused(text("Clicking is switched off."));
    bar.pause("Scroll down");
    assert!(bar.outside().said.is_empty(), "not while they speak");
    bar.said("Scroll down.");
    assert_eq!(bar.outside().said, ["Clicking is switched off."]);
    assert_eq!(bar.talk.state().reply, "Clicking is switched off.");
    assert!(bar.outside().told.is_empty());
}

#[test]
fn the_ai_takes_over_what_did_not_work() {
    let mut bar = Bar::new();
    bar.set().outcome = Outcome::Failed(text("no such app"));
    bar.pause("Open Slack");
    bar.said("Open Slack.");
    assert_eq!((bar.outside().did.len(), bar.outside().told.len()), (1, 1));
    assert!(bar.outside().told[0].0.contains("did not work: no such app"));
}

#[test]
fn nobody_looks_at_the_screen_before_somebody_speaks_of_it() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    bar.hear([Heard::Level(0.1), Heard::Level(0.0), Heard::Begins]);
    bar.pause("I think the archive is full");
    bar.said("I think the archive is full.");
    assert_eq!(bar.outside().looks, 0);
    assert!(bar.outside().did.is_empty());
    bar.pause("Click on archive");
    assert_eq!((bar.outside().looks, bar.outside().did.len()), (1, 1));
}

#[test]
fn it_clicks_only_what_is_still_there() {
    let mut bar = Bar::new();
    let archive = thing(1, "button", "Archive");
    bar.set().things = in_front([archive.clone()]);
    bar.words("Click on");
    bar.pass(ms(600));
    bar.set().things = in_front([thing(1, "button", "Delete")]);
    bar.pause("Click on archive");
    assert!(bar.outside().did.is_empty());
    bar.said("Click on archive.");
    assert!(bar.outside().did.is_empty());
    assert_eq!(bar.outside().told.len(), 1);

    bar.think([Thought::Done]);
    let moved = Thing { x: 50.0, ..archive.clone() };
    bar.set().things = in_front([archive]);
    bar.words("Click on");
    bar.pass(ms(600));
    bar.set().things = in_front([moved.clone()]);
    bar.pause("Click on archive");
    assert_eq!(bar.outside().did, [Deed::Click(moved)]);
}

#[test]
fn it_types_and_sends_without_the_ai() {
    let send = thing(20, "button", "Send");
    let chat = |text: &str| {
        let message = Thing { focused: true, value: Some(text.into()), ..thing(16, "textarea", "Message") };
        in_front([message, send.clone()])
    };
    let mut bar = Bar::new();
    bar.set().things = chat("");
    bar.set().things_once_typed = chat("I am late");
    bar.pause("Type I am late and send it");
    assert!(bar.outside().did.is_empty());
    bar.said("Type I am late and send it.");
    assert_eq!(bar.outside().did, [Deed::Type(text("I am late")), Deed::Click(send.clone())]);
    assert!(bar.outside().told.is_empty());

    // It was not written there after all.
    bar.set().did.clear();
    bar.set().things = chat("");
    bar.set().things_once_typed = None;
    bar.said("Type I am late and send it.");
    assert_eq!(bar.outside().did, [Deed::Type(text("I am late"))]);
    assert_eq!(bar.outside().told.len(), 1);
    assert!(bar.outside().told[0].0.contains("Already done of this: typed “I am late”"));
}

/// It pauses before it says anything.
#[test]
fn silence_is_never_sent() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.hear([Heard::Begins, Heard::Pause(String::new()), Heard::Pause(text(" "))]);
    assert!(bar.outside().told.is_empty() && !bar.outside().is_holding);
}

#[test]
fn it_keeps_scrolling_until_somebody_speaks() {
    let mut bar = Bar::new();
    bar.pause("Keep scrolling");
    bar.said("Keep scrolling.");
    bar.pass(ms(1100));
    assert_eq!(bar.outside().did, vec![Deed::Scroll(5); 3]);
    bar.tell(News::Heard(Heard::Begins));
    bar.pass(ms(600));
    assert_eq!(bar.outside().did.len(), 3);
    // This was for the scrolling, and a task in the background goes on.
    bar.think([background(1)]);
    bar.hear_said("stop", "Stop.");
    assert!(bar.outside().told.is_empty());
}

#[test]
fn an_answer_to_a_question_is_no_command() {
    let mut bar = Bar::new();
    bar.think([asks("a", "Run a command")]);
    bar.tell(News::Silence);
    bar.pause("Scroll down");
    assert!(bar.outside().did.is_empty());
}

#[test]
fn its_own_voice_is_no_command() {
    let mut bar = Bar::new();
    bar.think([saying("You can say open Notes. "), Thought::Done]);
    bar.pause("open Notes");
    bar.tell(News::Silence);
    bar.said("Open Notes.");
    assert!(bar.outside().did.is_empty() && bar.outside().told.is_empty());
}

#[test]
fn a_password_app_is_left_to_the_person() {
    // Also one that is called otherwise in their language.
    for front in ["com.1password.1password", "Passwörter"] {
        let mut bar = Bar::new();
        bar.set().front = Some(text(front));
        bar.pause("Copy that");
        assert!(bar.outside().did.is_empty(), "{front}");
        bar.said("Copy that.");
        bar.pause("Open Notes");
        assert_eq!(bar.outside().did, [open_app("Notes")], "{front}");
    }
}

#[test]
fn a_retry_does_nothing_twice() {
    let mut bar = Bar::new();
    bar.hear_said("Open Notes and write hello", "Open Notes and write hello.");
    bar.think([Thought::Failed(text("No connection."))]);
    bar.tell(News::Retry);
    bar.rest();
    bar.think([Thought::Ready]);
    assert_eq!(bar.outside().did, [open_app("Notes")]);
    assert_eq!(bar.outside().told.len(), 2);
    assert!(bar.outside().told[1].0.contains("opened the app Notes"));
}
