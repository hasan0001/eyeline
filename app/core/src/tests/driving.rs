//! What drives on, asks about the work or is something new. The same as `DrivingTests.swift`, which reads `driving.txt` too.

use super::fakes::*;
use crate::News;
use crate::driving::nothing_new;
use crate::words::means_stop;
use parts::{Heard, Thought};

struct Said {
    order: &'static str,
    doing: &'static str,
    sign: char,
    text: &'static str,
}

impl Said {
    fn is_nothing_new(&self) -> bool {
        !means_stop(self.text) && nothing_new(self.text, self.order, self.doing, true).is_some()
    }
}

fn sentences() -> Vec<Said> {
    let ((mut order, mut doing), mut all) = (("", ""), Vec::new());
    for line in include_str!("driving.txt").lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
        match line.split_once(' ') {
            Some((sign @ ("+" | "?" | "-"), text)) => {
                all.push(Said { order, doing, sign: sign.chars().next().unwrap(), text });
            }
            _ => (order, doing) = line.split_once(" | ").unwrap_or((line, "")),
        }
    }
    all
}

/// Whoever wants something else must never hear "Still on it." for it. What is not known as a "hurry up" goes to the AI.
#[test]
fn no_order_is_taken_for_a_hurry_up_and_most_that_drive_on_are_known() {
    for (sign, least) in [('+', 85), ('?', 85), ('-', 0)] {
        let all: Vec<Said> = sentences().into_iter().filter(|said| said.sign == sign).collect();
        let (known, left): (Vec<&Said>, Vec<&Said>) = all.iter().partition(|said| said.is_nothing_new());
        let of = |some: &[&Said]| some.iter().map(|said| said.text).collect::<Vec<_>>().join(", ");
        println!("{sign} {} of {}", known.len(), all.len());
        assert!(sign != '-' || known.is_empty(), "{}", of(&known));
        assert!(known.len() * 100 >= all.len() * least, "{sign}: {}", of(&left));
    }
}

const JOB: &str = "Play the memory game and finish the first level.";

/// The AI has asked for its next step, and the person speaks.
fn at_work() -> Bar {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([Thought::Doing(text("Clicking"))]);
    bar.pass(ms(7000));
    bar
}

#[test]
fn what_drives_on_lets_the_step_that_waits_go_out() {
    for said in [
        "Three left, come on.",
        "Can you finish the level instead of thinking so much?",
        "Why do you take so long?",
        "Finish the game!",
        "Stop thinking so much and do it.",
        "Keep going.",
        "Take your time.",
    ] {
        let mut bar = at_work();
        let words: Vec<&str> = said.split(' ').collect();
        // Whoever begins with "stop" has stopped it.
        (2..=words.len()).for_each(|count| bar.words(&words[..count].join(" ")));
        bar.said(said);
        bar.pass(ms(1000));
        assert_eq!((bar.outside().told_texts(), bar.outside().interrupts), (vec![JOB], 0), "{said}");
        assert_eq!(bar.outside().hands_wait, [true, false], "{said}");
        assert_eq!(bar.outside().said, ["Still on it."], "{said}: they hear that they were heard");
    }
}

#[test]
fn whoever_hurries_it_again_hears_nothing_for_ten_seconds() {
    let mut bar = at_work();
    for (said, after, signs) in [("Come on!", 4000, 1), ("Faster, please.", 7000, 1), ("Hurry up!", 2000, 2)] {
        bar.hear_said(said, said);
        bar.tell(News::Silence);
        assert_eq!((bar.outside().said.len(), bar.outside().told.len()), (signs, 1), "{said}");
        bar.pass(ms(after));
    }
}

/// Its program can hang, and then "Still on it." would be all that they ever hear. A command may take long, and tells nothing meanwhile.
#[test]
fn whoever_hurries_an_ai_of_which_nothing_comes_any_more_reaches_it() {
    for (doing, said, times) in [
        ("Thinking\nWorking it out", "Come on!", 2),
        ("Thinking", "Are you stuck?", 2),
        ("Running a command", "Come on!", 1),
    ] {
        let mut bar = Bar::new();
        bar.said(JOB);
        bar.pass(ms(1000));
        bar.think([Thought::Doing(text(doing))]);
        for _ in 0..3 {
            bar.pass(ms(15_000));
            bar.tell(News::Silence);
            bar.hear_said(said, said);
        }
        assert_eq!(bar.outside().told.len(), 1, "{doing}: it can think for so long");
        bar.pass(ms(20_000));
        bar.tell(News::Silence);
        bar.hear_said(said, said);
        bar.pass(ms(1000));
        assert_eq!(bar.outside().told.len(), times, "{doing}");
    }
}

/// "Thinking 158 s", and nobody says anything. A command may take long, and it goes on by itself only once.
#[test]
fn an_ai_of_which_nothing_comes_any_more_goes_on_by_itself() {
    for (doing, hangs) in [("Thinking\nWorking it out", true), ("Thinking", true), ("Running a command", false)] {
        let mut bar = Bar::new();
        bar.said(JOB);
        bar.pass(ms(1000));
        bar.think([Thought::Doing(text(doing))]);
        bar.pass(ms(80_000));
        assert_eq!(bar.outside().told.len(), 1, "{doing}: it can think for so long");
        bar.tell(News::Silence);
        bar.think([Thought::Doing(text(doing))]);
        bar.pass(ms(80_000));
        assert_eq!(bar.outside().told.len(), 1, "{doing}: something has come from it");
        bar.pass(ms(15_000));
        assert_eq!(bar.outside().told_texts(), if hangs { vec![JOB, "Go on."] } else { vec![JOB] }, "{doing}");
        assert_eq!(bar.outside().said.iter().any(|said| said.starts_with("That took too long.")), hangs, "{doing}");
        bar.pass(ms(200_000));
        assert_eq!(bar.outside().told.len(), 1 + usize::from(hangs), "{doing}: once is enough");
        if hangs {
            bar.think([Thought::Failed(text("Antigravity does not answer. Try again."))]);
            bar.hear_said("Try again.", "Try again.");
            bar.think([Thought::Ready]);
            bar.rest();
            assert_eq!(bar.outside().told_texts(), [JOB, "Go on.", JOB]);
        }
    }
}

/// All of that sounds like a "hurry up", or names what they had ordered. But it says something else, and a "Still on it." would be the
/// contrary of what they want.
#[test]
fn what_only_sounds_like_a_hurry_up_reaches_the_ai() {
    for (order, said) in [
        ("Delete the old photos.", "Come on, I need the photos!"),
        ("Upload the film and wait for it, then write to Kim.", "You don't have to wait."),
        ("Close all windows and quit the calculator.", "Don't quit the calculator."),
        ("Write to Kim that the train is late.", "Write to Kim that it takes an hour."),
        ("Close the window when it rains.", "Close the window now."),
        ("Open the letter and the invoice.", "Just the letter, hurry."),
        ("Turn off the lights.", "Turn on the lights."),
        ("Set a timer for the eggs.", "It takes ten minutes."),
        ("Delete the old photos.", "I don't think so."),
        ("Buy two tickets for the concert.", "Come on, I already have them!"),
    ] {
        let mut bar = Bar::new();
        bar.said(order);
        bar.think([Thought::Doing(text("Clicking"))]);
        bar.pass(ms(7000));
        bar.hear_said(said, said);
        bar.pass(ms(1000));
        assert_eq!(bar.outside().told_texts(), [order, said]);
        assert!(!bar.outside().said.contains(&text("Still on it.")), "{said}");
    }
}

/// The eye knows that itself, and the AI goes on.
#[test]
fn a_question_about_the_work_is_answered_at_once() {
    for (said, step, answer) in [
        ("What are you doing?", "Typing", "I'm typing."),
        ("What are you doing right now?", "Opening Mail, clicking", "I'm opening Mail, clicking."),
        ("What are you doing?", "Thinking", "I'm working out the next step."),
        ("What are you doing?", "Typing\nFill in all rows", "I'm typing."),
        ("How long is it going to take?", "Typing", "I can't say how long. I'm typing."),
        ("Are you stuck?", "Typing", "Still on it."),
    ] {
        let mut bar = at_work();
        bar.think([Thought::Doing(text(step))]);
        bar.hear_said(said, said);
        bar.pass(ms(1000));
        assert_eq!((bar.outside().said.as_slice(), bar.outside().told.len()), (&[text(answer)][..], 1), "{said}");
        assert_eq!((bar.outside().interrupts, bar.outside().hands_wait.last()), (0, Some(&false)), "{said}");
    }
}

/// The voice says no answer then, but a sign of the eye itself, and the AI has not said a word yet.
#[test]
fn a_new_order_need_not_wait_for_its_own_still_on_it() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.pass(ms(5000));
    bar.hear_said("come on", "Come on!");
    assert_eq!((bar.outside().said.as_slice(), bar.outside().told.len()), (&[text("Still on it.")][..], 1));
    bar.pass(ms(300));
    bar.hear_said("open my mail", "Open my mail instead.");
    bar.pass(ms(200));
    assert_eq!(bar.outside().told_texts(), [JOB, "Open my mail instead."], "it waited for the end of an old answer");
}

#[test]
fn asked_while_it_thinks_it_says_about_what() {
    let mut bar = at_work();
    bar.think([Thought::Doing(text("Thinking")), Thought::Doing(text("Thinking\nParsing the puzzle grid"))]);
    bar.hear_said("what are you doing", "What are you doing?");
    bar.pass(ms(1000));
    assert_eq!(
        (bar.outside().said.as_slice(), bar.outside().told.len()),
        (&[text("I'm parsing the puzzle grid.")][..], 1)
    );
}

/// The game goes on, whatever they have asked meanwhile. But not when they have ordered something else.
#[test]
fn it_knows_what_it_is_at_also_after_a_question() {
    let mut bar = at_work();
    bar.hear_said("what does the red card mean", "What does the red card mean?");
    bar.think([saying("It takes a turn from you. "), Thought::Doing(text("Clicking"))]);
    bar.tell(News::Silence);
    bar.pass(ms(6000));
    bar.hear_said("finish the game", "Finish the game!");
    assert_eq!((bar.outside().told.len(), bar.outside().said.last().unwrap().as_str()), (2, "Still on it."));
    bar.said("Open my mail.");
    bar.think([Thought::Doing(text("Opening Mail"))]);
    bar.pass(ms(6000));
    bar.hear_said("finish the game", "Finish the game!");
    assert_eq!(bar.outside().told_texts().last(), Some(&"Finish the game!"));
}

/// It has asked them something, and this is the answer.
#[test]
fn a_go_on_reaches_the_ai_that_has_asked_for_it() {
    for said in ["Go on.", "Do it now.", "Yes, keep going."] {
        let mut bar = at_work();
        bar.think([saying("The first level is done. Shall I play the second one too? ")]);
        bar.tell(News::Silence);
        bar.hear_said(said, said);
        assert_eq!(bar.outside().told_texts().last(), Some(&said));
    }
}

/// It had not opened yet what it was to open, since the ear had not understood that word.
#[test]
fn the_same_order_said_better_changes_nothing() {
    let mut bar = Bar::new();
    bar.said("Okay, now I need to appen the weather.");
    bar.think([Thought::Doing(text("Opening a page"))]);
    bar.pass(ms(7000));
    bar.hear_said("I need you to open the weather", "I need you to open the weather. Weather page.");
    assert_eq!((bar.outside().told.len(), bar.outside().said.as_slice()), (1, &[text("Still on it.")][..]));
    bar.hear_said("open the weather for Sunday", "Open the weather for Sunday.");
    assert_eq!(bar.outside().told.len(), 2);
}

/// The sentence is with the AI already when a "right?" comes behind it. That is no reason to begin anew, with one more picture.
#[test]
fn a_right_behind_the_sentence_sends_nothing_again() {
    let first = "Can you play it once more and finish sooner";
    for (tag, times) in [("Right?", 1), ("Please.", 1), ("Thank you.", 1), ("Right now.", 2), ("On the right.", 2)] {
        let mut bar = Bar::new();
        bar.set().can_hold = true;
        bar.words(first);
        bar.hear([Heard::Pause(format!("{first}?"))]);
        bar.pass(ms(300));
        assert_eq!(bar.outside().told.len(), 1);
        let words: Vec<&str> = tag.split(' ').collect();
        (1..=words.len()).for_each(|count| bar.words(&format!("{first}? {}", words[..count].join(" "))));
        bar.said(&format!("{first}? {tag}"));
        assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (times, times as u32 - 1), "{tag}");
        assert_eq!(bar.outside().releases > 0, times == 1, "{tag}");
    }
}

/// Mostly the order comes behind it.
#[test]
fn a_great_thanks_is_not_sent_before_they_have_finished() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.pause("Great, thanks.");
    bar.pass(ms(300));
    assert!(bar.outside().told.is_empty());
    bar.pause("Great, thanks, now open the letter.");
    assert_eq!(bar.outside().told_texts(), ["Great, thanks, now open the letter."]);
}
