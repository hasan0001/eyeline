//! What goes on for the sentence before when they say something else: a watch, a wait for a button, a step in which the engine presses
//! what appears. The same as `InsteadTests.swift`.

use super::fakes::*;
use crate::News;
use crate::aside::replaces;
use parts::{Heard, Saving, Thought};

const JOB: &str = "Open the video and skip the ad when it comes.";

fn doing(what: &str) -> Thought {
    Thought::Doing(text(what))
}

/// The AI has pressed something, and now it waits for the next thing to come.
fn at_work() -> Bar {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Clicking")]);
    bar.pass(ms(6000));
    assert_eq!(bar.outside().order, ["told"]);
    bar
}

// They begin to speak.

#[test]
fn with_their_first_word_the_engine_hears_that_they_speak_and_twice_a_second_while_they_do() {
    let mut bar = at_work();
    let began = bar.outside().now;
    // One word after the other, every 200 ms.
    for count in 1..=8 {
        let words: Vec<&str> = "now open the other one with the blue door".split(' ').take(count).collect();
        bar.tell(News::Heard(Heard::Words(words.join(" "))));
        bar.pass(ms(200));
    }
    let since: Vec<u128> = bar.outside().speaks.iter().map(|at| at.duration_since(began).as_millis()).collect();
    assert_eq!(since, [0, 600, 1200]);
    assert_eq!(bar.outside().hands_wait, [true], "and its hands wait since then");
    // The next sentence is a new one.
    bar.pass(ms(600));
    bar.said("Now open the other one with the blue door.");
    bar.think([doing("Clicking")]);
    bar.words("and");
    assert_eq!(bar.outside().speaks.len(), 4);
}

/// The engine takes them to speak for a second after it has heard so, and "come on" is over sooner. The next watch would end with that.
#[test]
fn its_hands_go_on_only_when_the_engine_knows_that_they_have_finished() {
    let mut bar = at_work();
    bar.tell(News::Heard(Heard::Words(text("come on"))));
    bar.pass(ms(700));
    bar.said("Come on!");
    assert_eq!(
        (bar.outside().said.as_slice(), bar.outside().hands_wait.as_slice()),
        (&[text("Still on it.")][..], &[true][..])
    );
    bar.pass(ms(270));
    assert_eq!(bar.outside().hands_wait, [true]);
    bar.pass(ms(20));
    assert_eq!(bar.outside().hands_wait, [true, false]);
    // They speak again before that.
    bar.words("hurry");
    bar.said("Hurry up!");
    bar.words("please hurry");
    bar.pass(ms(3000));
    assert_eq!(bar.outside().hands_wait, [true, false, true]);
}

#[test]
fn it_hears_nothing_of_that_when_nothing_goes_on_or_somebody_else_is_meant() {
    let mut bar = Bar::new();
    bar.hear_said("open the letter", "Open the letter.");
    bar.think([doing("Clicking"), Thought::Done]);
    bar.words("thanks a lot");
    assert_eq!(bar.outside().speaks.len(), 0, "nothing goes on");

    let mut bar = at_work();
    bar.tell(News::Aside(true));
    bar.hear_said("did you see the match", "Did you see the match?");
    assert_eq!(bar.outside().speaks.len(), 0, "they talk to a friend");
    bar.words("Eyeline open the mail");
    assert_eq!(bar.outside().speaks.len(), 1);
}

/// "Still on it." must not end what it is still on. The ear gives the words one by one, and the first of them says little.
#[test]
fn its_own_voice_ends_nothing() {
    let mut bar = at_work();
    bar.hear_said("is it done", "Is it done?");
    assert_eq!((bar.outside().said.as_slice(), bar.outside().speaks.len()), (&[text("Still on it.")][..], 1));
    for words in ["Still", "Still on", "Still on it"] {
        bar.words(words);
    }
    bar.said("Still on it.");
    bar.pass(ms(1000));
    assert_eq!((bar.outside().speaks.len(), bar.outside().hands_wait.as_slice()), (1, &[true, false][..]));
    // They say something themselves meanwhile.
    bar.words("Still");
    bar.words("Still no");
    assert_eq!(bar.outside().speaks.len(), 2);
    // A stop counts whatever it says.
    let mut bar = at_work();
    bar.think([saying("Stop is the red button. ")]);
    bar.words("Stop");
    assert_eq!(bar.outside().interrupts, 1);
}

// They have said something else.

#[test]
fn a_new_order_ends_the_old_work_before_the_ai_hears_it() {
    let mut bar = at_work();
    // It takes the engine a moment, and the picture too.
    (bar.set().look_takes, bar.set().lift_takes) = (ms(100), ms(60));
    bar.words("open my mail");
    bar.said("Open my mail instead.");
    assert_eq!(bar.outside().order, ["told"], "not before it can be told, or the AI goes on alone");
    bar.pass(ms(100));
    assert_eq!(bar.outside().order, ["told", "break off"]);
    assert_eq!(bar.outside().hands_wait, [true], "nothing of the old work begins meanwhile");
    bar.pass(ms(60));
    assert_eq!(bar.outside().order, ["told", "break off", "told"]);
    bar.pass(ms(1000));
    assert_eq!(bar.outside().hands_wait, [true, false]);
    // One that is typed counts like any other.
    bar.think([doing("Clicking")]);
    bar.tell(News::Send(text("Close it")));
    bar.pass(ms(200));
    assert_eq!(bar.outside().order[3..], ["break off", "told"]);
}

/// The AI goes on with what it does, and nobody has said that it shall not.
#[test]
fn what_is_no_other_order_ends_nothing() {
    for said in [
        "Come on.",
        "Hello?",
        "Is it done?",
        "Okay.",
        "Thank you.",
        "What does it cost?",
        "And then close it.",
        "Go on.",
        "Tell me what it costs.",
        "He never came back.",
        "Don't stop.",
        "No, keep going.",
        "Take your time.",
        "Not yet.",
        "No, thanks.",
        "Let's go!",
        "Work faster!",
    ] {
        let mut bar = at_work();
        bar.hear_said(said, said);
        bar.pass(ms(100));
        assert!(!bar.outside().order.contains(&text("break off")), "{said}");
    }
}

#[test]
fn a_no_ends_it_like_another_order() {
    for said in [
        "No, the blue one.",
        "Don't open it.",
        "Not that one.",
        "Eyeline, open the mail.",
        "Can you close it?",
        "Actually, open my mail.",
        "No open my mail.",
        "Never mind, open my mail.",
        "Good, now open my mail.",
    ] {
        let mut bar = at_work();
        bar.hear_said(said, said);
        assert_eq!(bar.outside().order, ["told", "break off", "told"], "{said}");
    }
    // While nobody is asked, this one goes another way.
    let mut bar = at_work();
    bar.tell(News::WorksAlone(true));
    bar.hear_said("No", "No.");
    assert_eq!(bar.outside().order, ["told", "break off", "told"]);
}

/// Perhaps it was said in a film. And who turns to a friend wants the work to go on.
#[test]
fn a_sentence_for_somebody_else_ends_nothing() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Always)));
    // The AI had nothing to say to the last two, so the next one is doubted.
    for said in ["She waited all night.", "And then it rained."] {
        bar.said(said);
        bar.think([saying("(nothing)"), Thought::Done]);
    }
    bar.said(JOB);
    bar.think([saying("On it. ")]);
    bar.hear_said("don't open", "Don't open it!");
    bar.pass(ms(2500));
    let last = bar.outside().told.last().unwrap().0.clone();
    assert!(last.contains("does not sound like an order"), "{last}");
    assert!(!bar.outside().order.contains(&text("break off")));

    // Nothing doubts the first one while the AI is at work.
    for saving in [None, Some(Saving::Always)] {
        for said in ["No, he never came back.", "No, that's not true.", "Not yet.", "But they said it was over."] {
            let mut bar = Bar::new();
            bar.tell(News::Saving(saving));
            bar.said(JOB);
            bar.think([doing("Watching the screen")]);
            bar.pass(ms(7000));
            bar.hear_said(said, said);
            assert_eq!(bar.outside().order, ["told", "told"], "{said} {saving:?}");
        }
    }

    let mut bar = at_work();
    let said = "Make the thumbnails while I talk to Sam, don't listen to us.";
    bar.hear_said(said, said);
    assert!(bar.talk.state().is_aside);
    assert_eq!(bar.outside().order, ["told", "told"]);
}

#[test]
fn nothing_is_ended_where_nothing_goes_on() {
    let mut bar = Bar::new();
    bar.said(JOB);
    bar.think([doing("Clicking"), saying("It is gone. "), Thought::Done]);
    bar.tell(News::Silence);
    bar.pass(ms(5000));
    bar.hear_said("open my mail", "Open my mail.");
    assert_eq!(bar.outside().order, ["told", "told"]);
    // What they order themselves while the AI works leaves that alone.
    let mut bar = at_work();
    bar.pause("Scroll down");
    bar.said("Scroll down.");
    assert_eq!(bar.outside().order, ["told", "act"]);
}

/// The eye's own steps end with the work of the AI, so none of them may be under way.
#[test]
fn it_never_ends_what_belongs_to_the_new_sentence() {
    let mut bar = at_work();
    (bar.set().act_takes, bar.set().lift_takes) = (ms(300), ms(60));
    bar.said("Scroll down and write to Kim.");
    bar.pass(ms(200));
    assert_eq!(bar.outside().order, ["told", "act"]);
    bar.pass(ms(120));
    assert_eq!(bar.outside().order, ["told", "act", "break off"]);
    // What they order meanwhile waits until the end of the old work has arrived.
    bar.pause("Scroll up");
    assert_eq!(bar.outside().order, ["told", "act", "break off"]);
    bar.pass(ms(60));
    assert_eq!(bar.outside().order[3..].iter().filter(|step| *step == "act").count(), 1);

    // It is under way when the picture for the sentence before has come.
    let mut bar = at_work();
    (bar.set().look_takes, bar.set().act_takes) = (ms(400), ms(900));
    bar.said("Write to Kim.");
    bar.pass(ms(100));
    bar.pause("Scroll down");
    bar.pass(ms(400));
    assert_eq!(bar.outside().order.iter().filter(|step| *step == "break off").count(), 0);
}

#[test]
fn a_stop_meanwhile_stays_a_stop() {
    let mut bar = at_work();
    bar.set().lift_takes = ms(60);
    bar.said("Open my mail.");
    bar.words("stop");
    bar.said("Stop.");
    bar.pass(ms(200));
    assert_eq!(bar.outside().order, ["told", "break off", "halt talk"], "and the AI hears of neither");
    bar.said("Open the letter.");
    bar.pass(ms(100));
    assert_eq!(bar.outside().order[3..], ["lift", "told"]);
}

#[test]
fn an_engine_that_says_nothing_holds_nobody_up() {
    let mut bar = at_work();
    bar.set().lifts = false;
    bar.said("Open my mail.");
    assert_eq!(bar.outside().order, ["told", "break off", "told"]);
    // The next sentence makes sure that the hands may move.
    bar.set().lifts = true;
    bar.think([doing("Clicking"), Thought::Done]);
    bar.said("Close it.");
    assert_eq!(bar.outside().order[3..], ["lift", "told"]);
}

#[test]
fn knows_what_takes_the_place_of_the_work() {
    for said in [
        "Open my mail.",
        "Now open the mail instead.",
        "Okay, close it.",
        "Could you please turn it off?",
        "I want you to write to Kim.",
        "Let's play the other one.",
        "Show me the calendar.",
        "No, no, the other one!",
        "Don't send it.",
        "Do not send it.",
        "No, don't.",
        "Hey Eyeline, search for cats.",
        "এটা খোলো",
        "Go back.",
        "Make it bigger.",
        "Start the second one.",
        "Take that one.",
        // They change their mind.
        "Actually, open my mail.",
        "Wait, open my mail.",
        "Wait a second, open my mail first.",
        "No open my mail",
        "No I said open the mail",
        "I said open the mail.",
        "Oh, open the mail.",
        "Never mind, open my mail.",
        "Never mind that, open my mail.",
        "Forget it, open the mail.",
        "Forget the game.",
        "Cancel that, open the mail.",
        "Hold on, open the mail.",
        "Sorry, the blue one.",
        "I meant the other one.",
        "No, look at the left one.",
        "No, tell me the time.",
        "Forget it.",
        "No.",
        "Actually, no.",
        // They are content, and now they want something else.
        "Good, now open my mail.",
        "Great. Open my mail.",
        "Thank you, now close it.",
        "All right, now close it.",
        "That's enough, go back.",
    ] {
        assert!(replaces(said), "{said}");
    }
    for said in [
        "And open the mail.",
        "Then close it.",
        "Also write to Kim.",
        "Thanks, and now open the mail.",
        "What is this?",
        "Can you tell me what it costs?",
        "Tell me when it is ready.",
        "Is this the right one?",
        "Yes, please.",
        "Okay, thank you.",
        "Go on.",
        "Go ahead.",
        "Keep going.",
        "Continue.",
        "Eyeline, what does this mean?",
        "The second one was nicer.",
        "Eyeline?",
        "",
        // It is to go on.
        "Don't stop.",
        "No, don't stop!",
        "Don't give up.",
        "No, keep going.",
        "No, continue.",
        "No, go on.",
        "No, that's fine.",
        "No, thanks.",
        "Never mind, that's good.",
        "Take your time.",
        "Take it easy.",
        "Not yet.",
        "No, not yet.",
        // Or faster.
        "Let's go!",
        "Go!",
        "Go for it!",
        "Work faster.",
        "Start already!",
        "Make it quick.",
        "Finish it.",
        "Make sure it is saved.",
        // A film, or friends.
        "No, he never came back.",
        "No, that's not true.",
        "No, the kids are asleep.",
        "Not that I know of.",
        "Actually, she likes it.",
        "Don't say that.",
        "Do nothing.",
        "Oh no!",
        "Sorry.",
        // The words of an order are none here.
        "No answer yet.",
        "Good work!",
        "Nice find.",
    ] {
        assert!(!replaces(said), "{said}");
    }
}
