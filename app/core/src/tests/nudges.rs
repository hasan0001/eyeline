//! "Hello?" while it works. The same as `NudgeTests.swift`.

use super::fakes::*;
use crate::News;
use crate::words::{asks_whether_it_is_there, asks_whether_it_works, repeats};
use parts::{Heard, Thought};

const JOB: &str = "Please play the game and finish the first round as quickly as you can.";

fn doing_it() -> Thought {
    Thought::Doing(text("Clicking"))
}

fn at_work() -> Bar {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([Thought::Doing(text("Looking at the screen")), Thought::Doing(text("Thinking"))]);
    bar.pass(ms(7000));
    bar
}

#[test]
fn it_stays_on_it_and_says_so() {
    for nudge in [
        "Hello?",
        "Hello, hello?",
        "Are you there?",
        "Is it done?",
        "Hurry up!",
        "Could you play the game, please?",
        "You finished the round, it's been two minutes.",
        "Come on, come on!",
        "Come on, man, hurry up already!",
        "Can you hurry up, please?",
        "How about a little?",
        "I'm still waiting.",
        "How is it going?",
    ] {
        let mut bar = at_work();
        bar.words(nudge);
        bar.said(nudge);
        assert_eq!((bar.outside().told_texts(), bar.outside().interrupts), (vec![JOB], 0), "{nudge}: the AI goes on");
        assert_eq!(bar.outside().said, ["Still on it."], "{nudge}");
        bar.tell(crate::News::Silence);
        bar.think([Thought::Doing(text("Typing")), saying("Done."), Thought::Done]);
        assert_eq!(bar.outside().said, ["Still on it.", "Done."]);
    }
}

#[test]
fn whatever_is_new_reaches_the_ai() {
    for new in [
        "Stop the game and close it.",
        "Play the other game.",
        "No, not the game.",
        "Open my mail.",
        "Finish the letter to Kim.",
        // What it does is wrong.
        "This is the wrong game.",
        "That's not the game.",
        "The second game!",
        "Play this one.",
        "Play that.",
        "It didn't work.",
        "How about the other one?",
        "Come on, play the blue one.",
        "What does it cost?",
        "A bit more to the left.",
    ] {
        let mut bar = at_work();
        bar.words(new);
        bar.said(new);
        assert_eq!((bar.outside().told_texts().len(), bar.outside().said.len()), (2, 0), "{new}");
    }
}

/// Nothing has come of the order yet, and what they say now could belong to it. But this does not.
#[test]
fn it_stays_on_it_also_right_after_the_order() {
    for nudge in
        ["Hello?", "Come on!", "Hurry up.", "Is it done yet?", "Can you hear me?", "Do it now!", "Okay, come on!"]
    {
        let mut bar = Bar::new();
        bar.said(JOB);
        bar.pass(ms(1500));
        let words: Vec<&str> = nudge.split(' ').collect();
        (1..=words.len()).for_each(|count| bar.words(&words[..count].join(" ")));
        bar.hear([Heard::Pause(nudge.into())]);
        assert_eq!(bar.outside().hands_wait, [true], "{nudge}: nothing is clicked while they speak");
        bar.said(nudge);
        assert_eq!((bar.outside().told_texts(), bar.outside().interrupts), (vec![JOB], 0), "{nudge}");
        bar.pass(ms(1000));
        assert_eq!(
            (bar.outside().said.as_slice(), bar.outside().hands_wait.last()),
            (&[text("Still on it.")][..], Some(&false))
        );
        // They had not finished after all.
        bar.tell(News::Silence);
        bar.hear_said("and close it", "And close it.");
        assert_eq!(bar.outside().interrupts, 1);
        assert!(bar.outside().told_texts()[1].ends_with("as you can, and close it."), "{nudge}");
    }
}

/// The first word alone could be the name of the button.
#[test]
fn an_okay_that_goes_on_as_a_nudge_is_no_name() {
    let mut bar = Bar::new();
    bar.said("Press the button.");
    bar.pass(ms(1500));
    for words in ["Okay", "Okay come", "Okay come on"] {
        bar.words(words);
    }
    bar.said("Okay, come on!");
    assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0));
    assert_eq!(bar.outside().said, ["Still on it."]);
}

/// What they wait for has come while they said so.
#[test]
fn the_answer_that_comes_while_they_hurry_it_is_said() {
    for nudge in
        ["Come on.", "Is it done?", "Hurry up!", "How long will it take?", "Hello?", "Look up when the meeting begins!"]
    {
        for (since, can_hold) in [(2000, false), (7000, false), (7000, true)] {
            let mut bar = Bar::new();
            bar.set().can_hold = can_hold;
            bar.said("Look up when the meeting begins.");
            bar.think([Thought::Doing(text("Reading"))]);
            bar.pass(ms(since));
            bar.words(nudge);
            bar.think([saying("The meeting begins at three. "), Thought::Done]);
            // Twice within some seconds can mean it twice.
            if since < 5000 && nudge.starts_with("Look") {
                continue;
            }
            if can_hold {
                bar.hear([Heard::Pause(nudge.into())]);
                bar.pass(ms(200));
            }
            bar.said(nudge);
            assert_eq!(bar.outside().said, ["The meeting begins at three."], "{nudge}");
            assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 0), "{nudge}");
            assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0), "{nudge}: without the AI");
        }
    }
}

/// "This takes me a moment." "Okay." The AI would begin anew because of that too, and nothing is to be said to it.
#[test]
fn an_okay_while_it_works_is_for_nobody() {
    for okay in ["Okay.", "Yes, please.", "Thank you.", "Okay, great, thanks!", "Sure.", "Yeah."] {
        // It has done something already, or they say it right after the order.
        for since in [7000, 1500] {
            let mut bar = Bar::new();
            bar.said(JOB);
            if since > 5000 {
                bar.think([Thought::Doing(text("Clicking"))]);
            }
            bar.pass(ms(since));
            let words: Vec<&str> = okay.split(' ').collect();
            (1..=words.len()).for_each(|count| bar.words(&words[..count].join(" ")));
            bar.hear([Heard::Pause(okay.into())]);
            bar.said(okay);
            assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0), "{okay} {since}");
            bar.pass(ms(1000));
            assert_eq!(
                (bar.outside().said.len(), bar.outside().hands_wait.last()),
                (0, Some(&false)),
                "{okay} {since}"
            );
        }
    }
    // It has asked them something, nothing goes on, or it belongs to the order.
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([Thought::Doing(text("Clicking")), saying("Shall I play the second one too? ")]);
    bar.tell(News::Silence);
    bar.hear_said("yes", "Yes, please.");
    assert_eq!(bar.outside().told.len(), 2);
    // That one has been answered since.
    bar.think([doing_it(), Thought::Done]);
    bar.said("Open the letter.");
    bar.think([saying("Anything else? "), Thought::Done]);
    bar.tell(News::Silence);
    bar.said("Close the letter.");
    bar.think([doing_it()]);
    bar.hear_said("okay", "Okay.");
    assert_eq!(bar.outside().told.len(), 4);
    let mut bar = Bar::new();
    bar.said("Write to Kim.");
    bar.pass(ms(1500));
    bar.hear_said("okay", "Okay.");
    assert_eq!(bar.outside().told_texts().last(), Some(&"Write to Kim, okay."));
}

/// It has asked them something. They think aloud, look at it once more, or a film says something, and only then comes the yes.
#[test]
fn a_yes_reaches_the_ai_as_long_as_its_question_is_open() {
    let asked = |says: &str| {
        let mut bar = Bar::new();
        bar.said("Write a letter to Kim.");
        bar.think([doing_it(), saying(says)]);
        bar.tell(News::Silence);
        bar.pass(ms(2000));
        bar
    };
    let last = |bar: &Bar| bar.outside().told_texts().last().unwrap().to_lowercase();
    for between in ["Let me see.", "Hmm, one moment.", "What does it say?", "He never came back.", "Scroll down."] {
        for (yes, after) in [("Yes, please.", 1000), ("Yes, please.", 5000), ("Okay.", 5000)] {
            let mut bar = asked("It is written. Shall I send it? ");
            bar.think([Thought::Done]);
            bar.pause(between);
            bar.said(between);
            bar.pass(ms(after));
            let told = bar.outside().told.len();
            bar.hear_said(yes, yes);
            bar.pass(ms(100));
            assert_eq!(bar.outside().told.len(), told + 1, "{between} {yes} {after}");
            assert!(last(&bar).contains(&yes.to_lowercase()), "{between} {after}: {}", last(&bar));
        }
    }
    // It says more behind its question, or has asked in other words. And nobody knows yet that this was all of the answer.
    for (says, yes) in [
        ("Shall I send it? It goes to three people. ", "Okay."),
        ("Shall I send it? It goes to three people. ", "Yes."),
        ("Say yes and I send it. ", "Yes."),
    ] {
        let mut bar = asked(says);
        bar.hear_said(yes, yes);
        assert_eq!(bar.outside().told.len(), 2, "{says} {yes}");
        // They have answered now, and it does what they said.
        bar.pass(ms(5000));
        bar.hear_said("okay", "Okay.");
        assert_eq!(bar.outside().told.len(), 2, "{says} {yes}");
    }
    // That was no question.
    for (says, okay) in [("I open the letter. ", "Okay."), ("I have pressed “Save changes?” and go on. ", "Okay.")]
    {
        let mut bar = asked(says);
        bar.hear_said(okay, okay);
        assert_eq!(bar.outside().told.len(), 1, "{says}");
        bar.think([doing_it()]);
        bar.hear_said("Yes", "Yes.");
        assert_eq!(bar.outside().told.len(), 1, "{says} It works on.");
    }
}

/// So does the end of a task in the background.
#[test]
fn whoever_asks_for_a_task_as_it_ends_hears_of_it() {
    let mut bar = Bar::new();
    bar.said("Export the film.");
    bar.think([Thought::Doing(text("Exporting")), background(1), Thought::Done]);
    bar.words("is it");
    bar.think([background(0), saying("The film is ready. "), Thought::Done]);
    bar.said("Is it done?");
    assert_eq!((bar.outside().said.as_slice(), bar.outside().told.len()), (&[text("The film is ready.")][..], 1));
}

/// It has said one part, and works on.
#[test]
fn the_first_words_of_an_answer_are_said_too() {
    let mut bar = at_work();
    bar.words("come on");
    bar.think([saying("The first round is over. ")]);
    bar.said("Come on!");
    assert_eq!((bar.outside().said.as_slice(), bar.outside().told.len()), (&[text("The first round is over.")][..], 1));
}

/// The ear has called the order over too soon, and what sounds like a nudge is the rest of it.
#[test]
fn the_end_of_an_order_is_no_nudge() {
    for (first, rest, whole) in [
        ("Write to Kim.", "Hello.", "Write to Kim, hello."),
        ("Write to Kim.", "I'm still waiting.", "Write to Kim, I'm still waiting."),
        ("Can you ask Kim?", "How long does it take?", "Can you ask Kim, how long does it take?"),
        ("Ask Kim,", "Are you there?", "Ask Kim, are you there?"),
        ("Open the chat and tell Tom.", "Hurry up.", "Open the chat and tell Tom, hurry up."),
        ("Send a message to Tom.", "Are you there?", "Send a message to Tom, are you there?"),
        ("Tell Tom and", "Hurry up.", "Tell Tom and, hurry up."),
        (
            "Look up the train to the sea.",
            "How long does it take?",
            "Look up the train to the sea, how long does it take?",
        ),
        ("Search for", "What is happening.", "Search for, what is happening."),
        ("Reply with", "I'm still waiting.", "Reply with, I'm still waiting."),
        ("Type", "Is it ready?", "Type, is it ready?"),
        ("Open the page called", "Are you there?", "Open the page called, are you there?"),
        ("Make the video.", "Faster.", "Make the video, faster."),
        // Many a button is called so.
        ("Press.", "Okay.", "Press, okay."),
        ("Click the button.", "Yes.", "Click the button, yes."),
        ("Open the page and tap.", "Done.", "Open the page and tap, done."),
        ("Select the option.", "Sure.", "Select the option, sure."),
        ("Choose the answer.", "Yes.", "Choose the answer, yes."),
        ("Make the title.", "Thank you.", "Make the title, thank you."),
    ] {
        let mut bar = Bar::new();
        bar.said(first);
        bar.pass(ms(1500));
        bar.hear_said(rest.trim_end_matches(['.', '?']), rest);
        let told = bar.outside().told_texts().last().map(|told| told.lines().next().unwrap_or_default().to_string());
        assert_eq!((told.as_deref(), bar.outside().interrupts), (Some(whole), 1));
        assert!(bar.outside().said.is_empty(), "{whole}");
    }
    // These lack nothing.
    for first in
        ["Open the letter.", "Play the last message.", "Tell me what the text says.", "Make a list of the invoices."]
    {
        let mut bar = Bar::new();
        bar.said(first);
        bar.pass(ms(1500));
        bar.hear_said("Come on", "Come on!");
        assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0), "{first}");
        assert_eq!(bar.outside().said, ["Still on it."], "{first}");
    }
}

/// Later, or when the AI has begun to do it, nobody finishes it any more.
#[test]
fn a_message_that_is_being_written_is_not_begun_anew() {
    for acts in [true, false] {
        let mut bar = Bar::new();
        bar.said("Write to Kim that the train is late.");
        if acts {
            bar.think([Thought::Doing(text("Typing"))]);
        }
        bar.pass(ms(if acts { 1500 } else { 5000 }));
        bar.hear_said("Come on", "Come on!");
        assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0), "{acts}");
        assert_eq!(bar.outside().said, ["Still on it."], "{acts}");
    }
}

/// It began like that and became something else.
#[test]
fn what_only_begins_like_a_nudge_belongs_to_the_order() {
    for (first, said) in [("Come", "Come back to the start."), ("How", "How it was before."), ("Can", "Can.")] {
        let mut bar = Bar::new();
        bar.said("Open the letter.");
        bar.pass(ms(1500));
        bar.words(first);
        assert_eq!(bar.outside().interrupts, 0, "{first}: nobody knows yet");
        bar.said(said);
        assert_eq!(bar.outside().interrupts, 1);
        let whole = format!("Open the letter, {}{}", said[..1].to_lowercase(), &said[1..]);
        assert!(bar.outside().told_texts()[1].starts_with(&whole), "{:?}", bar.outside().told_texts());
        assert_eq!(bar.outside().said.len(), 0);
    }
}

/// Nobody waits for more words then.
#[test]
fn a_no_takes_the_order_back_at_once() {
    let mut bar = Bar::new();
    bar.said("Open the letter.");
    bar.words("no");
    assert_eq!(bar.outside().interrupts, 1);
}

#[test]
fn it_stays_on_it_when_it_works_alone() {
    let mut bar = Bar::new();
    bar.tell(News::WorksAlone(true));
    bar.said(JOB);
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.tell(News::Heard(Heard::Words("Hurry up".into())));
    bar.think([asks("a", "Run a command")]);
    bar.said("Hurry up!");
    assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0));
    assert_eq!(
        (bar.outside().said.as_slice(), bar.outside().answers.as_slice()),
        (&[text("Still on it.")][..], &[text("a true")][..])
    );
}

/// It is not at it: it waits for them.
#[test]
fn whoever_asks_while_it_waits_for_their_yes_hears_that() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([asks("a", "Run a command")]);
    bar.tell(News::Silence);
    bar.hear_said("Hello", "Hello?");
    assert_eq!(bar.outside().said, ["I need your OK for this."; 2]);
    assert_eq!((bar.outside().told.len(), bar.outside().interrupts, bar.question()), (1, 0, Some("a")));
}

#[test]
fn only_some_words_say_nothing_new() {
    for call in ["Hello", "hey hello", "Eyeline, can you hear me?", "Hello, are you there?"] {
        assert!(asks_whether_it_is_there(call) && asks_whether_it_works(call), "{call}");
    }
    assert!(!asks_whether_it_is_there("Hey man."), "that is for a friend");
    for nudge in ["Is it done?", "Come on.", "Hello? Come on, hurry up!", "What about a bit?", "So, how much longer?"] {
        assert!(!asks_whether_it_is_there(nudge) && asks_whether_it_works(nudge), "{nudge}");
    }
    for other in [
        "",
        "Okay.",
        "No.",
        "Come on in",
        "How about",
        "How about this one?",
        "What about a few more?",
        "Up a bit",
        "A few",
        "How long is the film?",
        "What are you doing tomorrow?",
        "It is waiting",
        "Hurry up the video",
    ] {
        assert!(!asks_whether_it_works(other), "{other}");
    }
    let order = "Open the letter and play the game.";
    for same in [
        "Open the letter",
        "I said open the letter!",
        "It's been two minutes, open it",
        "it's been one second, play the game",
    ] {
        assert!(repeats(same, order), "{same}");
    }
    for other in [
        "the second letter",
        "open a second letter",
        "open letter two",
        "open one",
        "open these",
        "open that",
        "the wrong letter",
        "do that",
    ] {
        assert!(!repeats(other, order), "{other}");
    }
    assert!(repeats("Open that", "Open that, please."), "the same words are the same");
}

#[test]
fn it_says_once_that_it_takes_a_moment() {
    let mut bar = at_work();
    bar.pass(ms(1500));
    assert_eq!(bar.outside().said, ["This takes me a moment."]);
    bar.tell(crate::News::Silence);
    bar.pass(ms(30_000));
    assert_eq!(bar.outside().said.len(), 1);
}

#[test]
fn it_says_so_for_what_they_want_instead_too() {
    let mut bar = Bar::new();
    bar.said("No, open my mail.");
    bar.pass(ms(8500));
    assert_eq!(bar.outside().said, ["This takes me a moment."]);
}

/// They have asked, and heard that it is at it.
#[test]
fn it_does_not_say_so_twice_in_a_row() {
    let mut bar = at_work();
    bar.hear_said("hello", "Hello?");
    assert_eq!(bar.outside().said, ["Still on it."]);
    bar.pass(ms(1000));
    bar.tell(News::Silence);
    bar.pass(ms(6000));
    assert_eq!(bar.outside().said.len(), 1);
    bar.pass(ms(2000));
    assert_eq!(bar.outside().said, ["Still on it.", "This takes me a moment."]);
}

/// What the eye does itself meanwhile is not what the AI is at.
#[test]
fn an_order_that_needs_no_ai_changes_nothing_about_the_work() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing_it(), Thought::Doing(text("Thinking"))]);
    let scrolls = |bar: &mut Bar| {
        bar.pause("Scroll down");
        bar.said("Scroll down.");
    };
    scrolls(&mut bar);
    bar.pass(ms(9000));
    assert!(bar.outside().said.is_empty(), "they have seen it done: {:?}", bar.outside().said);
    // Once more is once more.
    scrolls(&mut bar);
    assert_eq!((bar.outside().did.len(), bar.outside().said.len()), (2, 0));
    // And this is the work.
    bar.hear_said("play the game", "Play the game!");
    assert_eq!((bar.outside().told.len(), bar.outside().said.as_slice()), (1, &[text("Still on it.")][..]));
}

#[test]
fn not_when_it_has_begun_or_nobody_meant_it() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([Thought::Doing(text("Typing"))]);
    // Only one step that takes longer than this needs a sign of its own, see `signs.rs`.
    bar.pass(ms(8900));
    assert!(bar.outside().said.is_empty());
    let mut bar = Bar::new();
    bar.said("My brother was at the game yesterday.");
    bar.pass(ms(12_000));
    assert!(bar.outside().said.is_empty());
}
