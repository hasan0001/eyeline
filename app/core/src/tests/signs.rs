//! What they hear and see while they wait. The same as `SignsTests.swift`.

use super::fakes::*;
use crate::{Mode, News};
use parts::{Heard, Saving, Thought};

const JOB: &str = "Make a list of the invoices from May.";

fn doing(what: &str) -> Thought {
    Thought::Doing(text(what))
}

fn shown(bar: &Bar) -> (&str, Mode) {
    (bar.talk.state().doing.as_str(), bar.talk.state().mode)
}

/// The AI has got the sentence in a pause, before it was over.
fn early() -> Bar {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.pause(JOB);
    bar.pass(ms(450));
    bar.said(JOB);
    bar.think([doing("Looking for the right button")]);
    assert_eq!(bar.outside().told.len(), 1);
    bar
}

#[test]
fn an_early_order_says_that_it_takes_a_moment() {
    let mut bar = early();
    bar.pass(ms(12_000));
    assert_eq!(bar.outside().said, ["This takes me a moment."]);
}

#[test]
fn an_early_order_goes_on_when_they_say_hello() {
    let mut bar = early();
    bar.hear_said("Hello?", "Hello?");
    assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 0));
    assert_eq!(bar.outside().said, ["Still on it."]);
}

/// They were kept because somebody spoke.
#[test]
fn old_words_are_not_said_after_a_new_order() {
    for is_meant in [true, false] {
        let mut bar = Bar::new();
        bar.said("Open the letter to Kim.");
        bar.think([doing("Clicking")]);
        bar.words("We could");
        bar.think([saying("The letter is open. "), Thought::Done]);
        bar.said("We could take the other one.");
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (true, 0), "they wait");
        if is_meant {
            bar.think([doing("Looking at the screen")]);
        } else {
            bar.think([saying("(nothing)"), Thought::Done]);
        }
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, u32::from(is_meant)), "{is_meant}");
    }
}

/// The old answer is complete before they pause, so the new order goes to the AI in the pause already.
#[test]
fn nor_when_the_new_order_went_out_early() {
    let answered = || [saying("The one to Tom is open. "), Thought::Done];
    // The engine has answered before the sentence is over, or takes its time.
    for knowing_takes in [ms(0), ms(250), ms(900)] {
        let begun = || {
            let mut bar = Bar::new();
            bar.set().can_hold = true;
            bar.said("Open the letter to Kim.");
            bar.think([doing("Clicking")]);
            bar.words("open the one");
            bar.think([saying("The letter to Kim is open. "), Thought::Done]);
            bar.set().knowing_takes = knowing_takes;
            bar.pause("Open the one to Tom");
            bar.pass(ms(500));
            assert_eq!(bar.outside().told.len(), 2, "it went out early");
            bar
        };
        // It only thinks when the sentence is over.
        let mut bar = begun();
        bar.said("Open the one to Tom.");
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (true, 0), "they wait");
        bar.think([doing("Clicking")]);
        bar.pass(ms(500));
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 1));
        bar.think(answered());
        assert_eq!(bar.outside().said, ["The letter to Kim is open.", "The one to Tom is open."]);
        // It has done something with it already, or all.
        for thoughts in [vec![doing("Clicking")], answered().into()] {
            let is_answered = thoughts.len() > 1;
            let mut bar = begun();
            thoughts.into_iter().for_each(|thought| bar.think([thought]));
            assert_eq!(bar.outside().said.len(), 0, "they still speak");
            bar.said("Open the one to Tom.");
            bar.pass(ms(500));
            assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 1), "{is_answered}");
            assert_eq!(bar.outside().said.len(), 1 + usize::from(is_answered), "{:?}", bar.outside().said);
        }
        // It was not for Eyeline.
        for is_soon in [true, false] {
            let mut bar = begun();
            if is_soon {
                bar.think([saying("(nothing)"), Thought::Done]);
            }
            bar.said("Open the one to Tom.");
            if !is_soon {
                bar.think([saying("(nothing)"), Thought::Done]);
            }
            bar.pass(ms(500));
            assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 0));
            assert_eq!(bar.outside().said, ["The letter to Kim is open."]);
        }
    }
}

/// That is nothing new, whatever the AI has to say to it.
#[test]
fn a_mere_okay_leaves_the_answer_its_voice() {
    for (said, is_early) in [("Okay.", false), ("Okay.", true), ("Yes.", false), ("Okay, thank you.", true)] {
        let mut bar = Bar::new();
        bar.set().can_hold = is_early;
        bar.said("Look up when the meeting begins.");
        bar.think([doing("Reading")]);
        bar.words("okay");
        bar.think([saying("The meeting begins at three. "), Thought::Done]);
        bar.pause(said);
        bar.pass(ms(400));
        bar.said(said);
        assert_eq!(bar.outside().told.len(), 2, "{said}");
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 0), "{said}");
        assert_eq!(bar.outside().said, ["The meeting begins at three."], "{said}");
    }
}

/// The end of a task in the background, and what they have missed, is no answer to the sentence before.
#[test]
fn what_is_new_to_them_is_said_in_any_case() {
    let mut bar = Bar::new();
    bar.words("open the");
    bar.think([saying("The export is ready. "), Thought::Done]);
    bar.said("Open the letter to Kim.");
    bar.think([doing("Clicking")]);
    assert_eq!((bar.outside().said.as_slice(), bar.outside().hushes), (&[text("The export is ready.")][..], 0));
    assert!(!bar.outside().is_paused);

    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.tell(News::Aside(true));
    bar.think([saying("They are ready. "), Thought::Done]);
    bar.hear_said("Eyeline I'm back", "Eyeline, I'm back, open the calendar.");
    bar.think([doing("Clicking")]);
    assert_eq!((bar.outside().said.as_slice(), bar.outside().hushes), (&[text("They are ready.")][..], 0));
    assert!(!bar.outside().is_paused);
}

/// Google has taken 14 seconds to begin.
#[test]
fn nor_when_the_ai_takes_long() {
    for (said, is_order) in [("Open the one to Tom.", true), ("The one to Tom was nicer.", false)] {
        let mut bar = Bar::new();
        bar.said("Open the letter to Kim.");
        bar.think([doing("Clicking")]);
        bar.words("the one");
        bar.think([saying("The letter is open. "), Thought::Done]);
        bar.said(said);
        bar.pass(ms(9_500));
        assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, u32::from(is_order)), "{said}");
        if is_order {
            assert_eq!(bar.outside().said.last(), Some(&text("This takes me a moment.")));
            bar.think([saying("It is open. "), Thought::Done]);
            assert_eq!(bar.outside().said.last(), Some(&text("It is open.")));
        }
    }
}

/// A film, long after the last order is done. Whoever corrects what goes on waits for it like for an order.
#[test]
fn nor_into_a_film() {
    let film = ["No, he never came back.", "Not yet.", "Don't open it!", "No, no, no!"];
    for (said, is_at_work) in film.map(|said| (said, false)).into_iter().chain([("No, the blue one.", true)]) {
        let mut bar = Bar::new();
        bar.said("Open the letter to Kim.");
        bar.think([doing("Clicking")]);
        if !is_at_work {
            bar.think([saying("The letter is open. "), Thought::Done]);
            bar.tell(News::Silence);
            bar.pass(ms(20_000));
        }
        let before = bar.outside().said.len();
        bar.hear_said(said, said);
        bar.pass(ms(10_000));
        let signs = bar.outside().said[before..].to_vec();
        assert_eq!(signs, if is_at_work { vec![text("This takes me a moment.")] } else { vec![] }, "{said}");
    }
}

// One step that takes long: a watch, a wait for a button, a place where the engine presses what appears.

const LONG: [&str; 4] = ["Watching the screen", "Clicking", "Waiting", "Running a command"];

/// When something was said, in milliseconds from now on.
fn said_at(bar: &mut Bar, time: u64) -> Vec<(u64, String)> {
    let (mut all, mut count) = (Vec::new(), bar.outside().said.len());
    for at in (0..time).step_by(100) {
        bar.pass(ms(100));
        let said = bar.outside().said[count..].to_vec();
        if !said.is_empty() {
            count += said.len();
            all.extend(said.into_iter().map(|said| (at + 100, said)));
            // It takes the voice about a second.
            bar.pass(ms(1000));
            bar.tell(News::Silence);
        }
    }
    all
}

#[test]
fn nobody_waits_in_silence_for_a_long_step() {
    for what in LONG {
        let mut bar = Bar::new();
        bar.said(JOB);
        bar.pass(ms(3000));
        bar.think([doing("Clicking"), saying("Here we go. "), doing(what)]);
        bar.tell(News::Silence);
        let signs = said_at(&mut bar, 30_000);
        assert_eq!(signs.len(), 3, "{what}: {signs:?}");
        assert!(signs.iter().all(|(_, said)| said == "Still on it."), "{signs:?}");
        assert!(signs[0].0 <= 9000 && signs.windows(2).all(|two| two[1].0 - two[0].0 <= 9000), "{signs:?}");
        assert_eq!(shown(&bar), (what, Mode::Thinking), "it is still at it");
        // It is over, and whatever comes next is another step.
        bar.think([doing("Typing")]);
        bar.pass(ms(8900));
        bar.think([doing("Clicking")]);
        bar.pass(ms(8900));
        assert_eq!(bar.outside().said.len(), 4, "{what}");
    }
}

/// A command can take an hour.
#[test]
fn after_the_first_signs_there_is_one_a_minute() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Running a command")]);
    let signs = said_at(&mut bar, 270_000);
    assert!((6..=8).contains(&signs.len()), "{signs:?}");
}

#[test]
fn a_sign_comes_only_for_what_they_wait_for() {
    // It is over, it only thinks, it looks once more in silence, or nobody has ordered it.
    for thoughts in [
        vec![doing("Clicking"), Thought::Done],
        vec![doing("Clicking"), doing("Thinking")],
        vec![doing("Clicking"), saying("Done. "), Thought::Settled, doing("Watching the screen")],
    ] {
        let mut bar = Bar::new();
        bar.said(JOB);
        thoughts.into_iter().for_each(|thought| bar.think([thought]));
        bar.tell(News::Silence);
        bar.pass(ms(30_000));
        assert!(!bar.outside().said.contains(&text("Still on it.")), "{:?}", bar.outside().said);
    }
    let mut bar = Bar::new();
    bar.think([doing("Watching the screen")]);
    bar.pass(ms(30_000));
    assert!(bar.outside().said.is_empty(), "something in the background has ended");
    // Not into their words, nor when they have only typed.
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Clicking")]);
    bar.words("well we could");
    bar.pass(ms(20_000));
    assert!(bar.outside().said.is_empty());
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::Send(text(JOB)));
    bar.rest();
    bar.think([doing("Clicking")]);
    bar.pass(ms(20_000));
    assert!(bar.outside().said.is_empty());
}

/// They have begun to speak, and the ear knows no word of it yet.
#[test]
fn no_sign_is_given_into_their_first_word() {
    // The one for a long step, and the one for an AI that takes long to begin.
    for thoughts in [vec![doing("Clicking")], vec![]] {
        let mut bar = Bar::new();
        bar.said(JOB);
        let is_long = !thoughts.is_empty();
        thoughts.into_iter().for_each(|thought| bar.think([thought]));
        bar.pass(ms(if is_long { 8900 } else { 7900 }));
        bar.tell(News::Heard(Heard::Begins));
        bar.pass(ms(700));
        assert!(bar.outside().said.is_empty(), "{:?}", bar.outside().said);
        // It was only a noise.
        bar.pass(ms(400));
        assert_eq!(bar.outside().said.len(), 1);
    }
}

/// The answer has come while they ask whether it is there, and that is the better sign.
#[test]
fn whoever_asks_whether_it_is_there_gets_the_answer_that_has_come() {
    let mut bar = Bar::new();
    bar.said("What time is it?");
    bar.words("hello");
    bar.think([saying("Ten past nine. "), Thought::Done]);
    bar.pause("Hello?");
    bar.pass(ms(500));
    assert!(bar.outside().said.is_empty(), "they may still speak");
    bar.said("Hello?");
    assert_eq!((bar.outside().said.as_slice(), bar.outside().told.len()), (&[text("Ten past nine.")][..], 1));
}

/// The microphone hears it, and that must not end the watch.
#[test]
fn a_sign_does_not_disturb_what_it_is_about() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Clicking"), doing("Watching the screen")]);
    bar.pass(ms(9100));
    assert_eq!(bar.outside().said, ["Still on it."]);
    for words in ["Still", "Still on", "Still on it"] {
        bar.words(words);
    }
    bar.tell(News::Silence);
    bar.said("Still on it.");
    let outside = bar.outside();
    assert_eq!((outside.speaks.len(), outside.hands_wait.len(), outside.interrupts, outside.told.len()), (0, 0, 0, 1));
}

// "Hello?" when nothing goes on.

const CALLS: [&str; 7] = [
    "Hello?",
    "Hey, hello!",
    "Can you hear me?",
    "Hello, can you hear me?",
    "Are you there?",
    "Eyeline, are you still there?",
    "Hi Eyeline.",
];

#[test]
fn whoever_calls_it_hears_that_it_is_there() {
    for call in CALLS {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.words(call);
        bar.tell(News::Heard(Heard::Said(text(call))));
        assert_eq!(bar.outside().said, ["I'm here."], "{call}: at once");
        assert_eq!(bar.talk.state().reply, "I'm here.");
        bar.tell(News::Silence);
        bar.pass(ms(12_000));
        assert_eq!((bar.outside().told.len(), bar.outside().said.len()), (0, 1), "{call}: without any AI");
        assert_eq!(bar.talk.state().mode, Mode::Listening);
    }
}

/// The ear waits up to two seconds before it calls a sentence over.
#[test]
fn they_hear_it_in_their_pause_already_and_once() {
    for call in CALLS {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.pause(call);
        assert!(bar.outside().said.is_empty(), "{call}: they may go on");
        bar.pass(ms(350));
        assert_eq!(bar.outside().said, ["I'm here."], "{call}");
        bar.pause(call);
        bar.pass(ms(800));
        bar.said(call);
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (1, 0), "{call}");
        assert_eq!((bar.outside().interrupts, bar.outside().is_holding), (0, false), "the AI knows nothing of it");
        // They say it again.
        bar.tell(News::Silence);
        bar.pass(ms(3000));
        bar.hear_said(call, call);
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (2, 0), "{call}");
    }
}

/// The sentence was not over for the ear, and the microphone has heard the eye.
#[test]
fn its_own_answer_behind_their_call_is_no_order() {
    let mut bar = Bar::new();
    bar.pause("Hello");
    bar.pass(ms(350));
    bar.words("Hello I'm");
    bar.hear_said("Hello I'm here", "Hello, I'm here.");
    assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (1, 0));
}

/// The ear listens to a sentence once more when it is over.
#[test]
fn a_call_that_reads_differently_at_the_end_is_answered_once() {
    for said in ["Hi.", "Hey, hello?", "Hey, are you there?", "Hi, I'm here."] {
        let mut bar = Bar::new();
        bar.pause("Hey");
        bar.pass(ms(350));
        bar.said(said);
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (1, 0), "{said}");
    }
}

#[test]
fn whoever_presses_stop_hears_no_answer_to_their_call() {
    let mut bar = Bar::new();
    bar.pause("Hello");
    bar.tell(News::Stop);
    bar.pass(ms(500));
    assert!(bar.outside().said.is_empty());
    bar.said("Hello?");
    assert!(bar.outside().said.is_empty() && bar.outside().told.is_empty());
    // The next one is a new one.
    bar.hear_said("Hello", "Hello?");
    assert_eq!(bar.outside().said, ["I'm here."]);
}

/// They say hello to it, and then answer what it has asked.
#[test]
fn its_question_stays_when_it_says_that_it_is_there() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Always)));
    bar.said("Open the letter.");
    bar.think([saying("Which one do you mean, the red or the blue one? "), Thought::Done]);
    bar.tell(News::Silence);
    bar.pass(ms(130_000));
    bar.hear_said("Hello", "Hello?");
    assert_eq!(bar.outside().said.last(), Some(&text("I'm here.")));
    assert_eq!(bar.talk.state().reply.trim(), "Which one do you mean, the red or the blue one?");
    bar.tell(News::Silence);
    bar.said("The small one.");
    assert_eq!(bar.outside().told_texts(), ["Open the letter.", "The small one."], "without any doubt");
}

/// The voice still says it.
#[test]
fn whoever_calls_twice_hears_it_twice() {
    let mut bar = Bar::new();
    bar.hear_said("Hello", "Hello?");
    bar.hear_said("Can you hear me", "Can you hear me?");
    assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (2, 0));
}

#[test]
fn whoever_goes_on_after_it_is_let_finish() {
    for waits in [ms(100), ms(600)] {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.pause("Hello");
        bar.pass(waits);
        bar.tell(News::Heard(Heard::Begins));
        bar.pass(ms(400));
        assert_eq!(bar.outside().said.len(), usize::from(waits > ms(300)));
        bar.words("Hello can you open the letter");
        bar.said("Hello, can you open the letter?");
        assert_eq!(bar.outside().told_texts(), ["Hello, can you open the letter?"]);
    }
}

#[test]
fn whoever_asks_for_something_else_gets_the_ai() {
    for said in ["Is it done?", "Come on.", "Why is it so slow?", "Hello Kim, how are you?", "Can you hear the bell?"] {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.pause(said);
        bar.pass(ms(500));
        bar.said(said);
        assert_eq!((bar.outside().told.len(), bar.outside().said.len()), (1, 0), "{said}");
    }
}

#[test]
fn it_answers_no_hello_that_is_for_somebody_else() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.pause("Hello?");
    bar.pass(ms(500));
    bar.said("Hello?");
    bar.hear_said("Can you hear me", "Can you hear me?");
    assert!(bar.outside().said.is_empty() && bar.outside().told.is_empty());

    // A film has just spoken over its answer.
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. "), Thought::Done]);
    bar.hear_said("he never came back", "He never came back.");
    bar.think([saying("(nothing)"), Thought::Done]);
    bar.tell(News::Silence);
    bar.pause("Hello?");
    bar.pass(ms(500));
    bar.said("Hello?");
    assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (1, 2), "the AI decides, as before");
}

/// The AI has just had nothing to say to what it heard. On a large plan too, where nothing is counted.
#[test]
fn nor_one_from_a_film() {
    let nothing = || [saying("(nothing)"), Thought::Done];
    for goes_early in [false, true] {
        let mut bar = Bar::new();
        bar.set().can_hold = goes_early;
        for _ in 0..3 {
            bar.pause("He never came back");
            bar.pass(ms(400));
            assert_eq!(bar.outside().is_holding, goes_early);
            bar.said("He never came back.");
            bar.think(nothing());
            bar.pause("Hello?");
            bar.pass(ms(500));
            bar.said("Hello?");
            bar.think(nothing());
        }
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (0, 6), "the AI decides");
        // Whoever says it once more, or says the name, means it.
        bar.said("Hello?");
        bar.said("He never came back.");
        bar.think(nothing());
        bar.said("Hello, Eyeline?");
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (2, 7));
    }

    // It has answered since, or the film is over.
    for is_answer in [true, false] {
        let mut bar = Bar::new();
        bar.said("He never came back.");
        bar.think(nothing());
        if is_answer {
            bar.said("What time is it?");
            bar.think([saying("Three. "), Thought::Done]);
            bar.tell(News::Silence);
        } else {
            bar.pass(ms(50_000));
        }
        bar.said("Hello?");
        assert_eq!(bar.outside().said.last(), Some(&text("I'm here.")), "{is_answer}");
    }
}

// The label.

#[test]
fn a_step_that_is_over_is_not_shown_any_more() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Clicking")]);
    assert_eq!(shown(&bar), ("Clicking", Mode::Thinking));
    // `eyeline-mind` says this when the last step is over.
    bar.think([doing("Thinking")]);
    assert_eq!(shown(&bar), ("Thinking", Mode::Thinking));
    // Others say nothing until it speaks.
    bar.think([doing("Typing"), saying("The list is "), saying("ready. ")]);
    assert_eq!(shown(&bar), ("", Mode::Speaking));
    bar.tell(News::Silence);
    assert_eq!(shown(&bar), ("", Mode::Thinking));
    bar.think([doing("Clicking")]);
    assert_eq!(shown(&bar), ("Clicking", Mode::Thinking));
}

#[test]
fn a_step_for_the_sentence_before_is_not_shown_any_more() {
    let mut bar = Bar::new();
    bar.said("Open the letter to Kim.");
    bar.think([doing("Clicking")]);
    bar.hear_said("no the one", "No, the one to Tom.");
    assert_eq!(bar.outside().told.len(), 2);
    assert_eq!(shown(&bar), ("", Mode::Thinking), "the eye says that it thinks");
    bar.think([doing("Typing")]);
    assert_eq!(shown(&bar), ("Typing", Mode::Thinking));
}

#[test]
fn what_its_own_hands_have_done_is_not_shown_for_longer_than_half_a_second() {
    let mut bar = Bar::new();
    bar.set().act_takes = ms(700);
    bar.pause("Open Notes");
    bar.pass(ms(600));
    assert_eq!(bar.talk.state().doing, "Opening Notes", "it is still at it");
    bar.pass(ms(200));
    assert_eq!(bar.talk.state().doing, "Opening Notes", "long enough to read");
    bar.pass(ms(400));
    assert_eq!(bar.talk.state().doing, "");
}

/// "Thinking" stood there for half a minute, and nobody knew whether it still did anything.
#[test]
fn what_it_is_thinking_about_is_shown_and_for_how_long() {
    let mut bar = Bar::new();
    bar.said(JOB);
    let seen = |bar: &Bar| (bar.talk.state().doing.clone(), bar.talk.state().thinks_for);
    assert_eq!(seen(&bar), (String::new(), 0));
    bar.pass(ms(2900));
    assert_eq!(seen(&bar), (String::new(), 0), "it is quick most of the time");
    bar.pass(ms(1200));
    assert_eq!((seen(&bar), shown(&bar).1), ((String::new(), 4), Mode::Thinking));
    bar.think([doing("Thinking\nChecking the board")]);
    bar.pass(ms(2000));
    assert_eq!(seen(&bar), ("Checking the board".into(), 6), "it has been at it all the time");
    // A step is what it always was, with the AI's own words for it.
    bar.think([doing("Typing\nFill in all rows")]);
    bar.pass(ms(5000));
    assert_eq!(seen(&bar), ("Fill in all rows".into(), 0));
    bar.think([doing("Thinking")]);
    assert_eq!(seen(&bar), ("Thinking".into(), 0), "it counts anew, and what it thought before is over");
    bar.pass(ms(3100));
    assert_eq!(seen(&bar), ("Thinking".into(), 3));
    bar.think([saying("Done."), Thought::Done]);
    assert_eq!(seen(&bar), (String::new(), 0));
}

/// They would read what it thought about the order before, and for how long.
#[test]
fn what_it_thought_about_the_order_before_is_not_shown_for_the_next_one() {
    let seen = |bar: &Bar| (bar.talk.state().doing.clone(), bar.talk.state().thinks_for);
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Thinking\nChecking the board"), Thought::Done]);
    bar.pass(ms(3000));
    bar.said("Open the calendar and look for a free day.");
    assert_eq!((seen(&bar), bar.talk.state().mode), ((String::new(), 0), Mode::Thinking));
    // This one is not over yet when the next one comes.
    bar.think([doing("Thinking\nLooking for a day")]);
    bar.pass(ms(4000));
    assert!(seen(&bar).1 >= 4, "{:?}", seen(&bar));
    bar.said("Write a letter to the garden shop instead.");
    assert_eq!(seen(&bar).0, "");
    assert!(seen(&bar).1 < 4, "{:?}", seen(&bar));
}

/// Two people talk, and the AI thinks about it before it answers nothing.
#[test]
fn a_thought_does_not_say_that_the_sentence_was_meant_for_it() {
    let told = |thoughts: &[Thought]| {
        let mut bar = Bar::new();
        bar.said("And then we went to the lake with all of them.");
        thoughts.iter().for_each(|thought| bar.think([thought.clone()]));
        bar.think([saying("(nothing)"), Thought::Done]);
        bar.said("It was so cold there that nobody wanted to swim.");
        (bar.outside().told.len(), bar.outside().said.len(), bar.talk.state().is_unsure)
    };
    assert_eq!(told(&[doing("Thinking\nWorking it out")]), told(&[]));
}
