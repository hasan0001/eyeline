//! The person talks to somebody else.

use super::fakes::*;
use crate::{Deed, Mode, News, Outcome, aside};
use parts::{Heard, Thought};

#[test]
fn turns_away() {
    for text in [
        "Hey Eyeline, I'm chatting with a neighbour. Keep doing your work, don't interrupt me.",
        "Don't listen to what I'm saying right now.",
        "I'm not talking to you.",
        "Hey island, don't mind what I say now because I'm not talking to you.",
        "Eyeline, I am on a call.",
        "Eyeline, I’m on a call, just go on with your work.",
        "I'm talking to a friend, keep working.",
        "Eyeline, don't talk to me.",
        "Stop listening.",
        "I'm chatting with a neighbour, just do your work. Don't interrupt me, and there is no need to stop for us.",
        "Ignore me for a minute.",
        "This is not for you.",
        "Only listen when I say your name.",
    ] {
        assert!(aside::begins(text), "{text}");
    }
}

#[test]
fn is_an_order() {
    for text in [
        "Tell Tom that I'm on a call.",
        "Write that I'm talking to my client tomorrow.",
        "Turn on do not disturb.",
        "Open the call with Sam.",
        "I'm talking to you.",
        "Eyeline, I'm talking to you, keep going.",
        "Don't click on that.",
        "Reply to Robin and say don't disturb me today.",
        "Play the song Don't Stop Me Now.",
        "I'm talking to my client tomorrow, so open the calendar.",
        "Don't answer that email.",
        "Listen to the recording.",
    ] {
        assert!(!aside::begins(text), "{text}");
    }
}

#[test]
fn knows_what_sounds_as_if_it_was_said_to_it() {
    for text in [
        "Open the calendar.",
        "Okay, now scroll down a bit.",
        "Could you answer Sam?",
        "Please send it.",
        "I want you to rename these files.",
        "I\u{2019}d like you to sort them.",
        "What does this page say?",
        "What\u{2019}s on the screen?",
        "Is that the right one?",
        "Do I need this window?",
        "Hey Eyeline, how are you?",
        "Eyeline, what time is it?",
        "Show me the numbers.",
        "Stop!",
        "Well, then close it.",
        "Summarize the second one.",
        "Please remind me at ten.",
        "\u{41e}\u{442}\u{43a}\u{440}\u{43e}\u{439} \u{43f}\u{43e}\u{447}\u{442}\u{443}.",
    ] {
        assert!(aside::is_meant(text), "{text}");
    }
    for text in [
        "He never came back.",
        "What did you eat yesterday?",
        "You know what, I like it.",
        "You look tired.",
        "Are you open tomorrow?",
        "And then she said no.",
        "Do you want some tea?",
        "Yeah, me too.",
        "How are the kids?",
        "The film was really long.",
        "I need to eat something soon.",
        "\u{c7}a va, Zo\u{eb}.",
        "So",
        "",
    ] {
        assert!(!aside::is_meant(text), "{text}");
    }
}

#[test]
fn knows_thanks_that_need_no_answer() {
    for text in [
        "Thank you.",
        "Okay, great, thank you.",
        "Nice!",
        "That\u{2019}s perfect.",
        "Well done, Eyeline.",
        "Thanks a lot.",
    ] {
        assert!(aside::is_thanks(text), "{text}");
    }
    // It has asked them to sign in and to say when they are done.
    for text in ["Thank you, and now open the calendar.", "So, you.", "Eyeline.", "Good question.", "Well", "Done.", ""]
    {
        assert!(!aside::is_thanks(text), "{text}");
    }
}

#[test]
fn they_come_back_with_its_name() {
    for text in [
        "Eyeline.",
        "Hey Eyeline!",
        "Eyeline, I'm back.",
        "Hey Eyeline, you there?",
        "You can listen again.",
        "I'm talking to you.",
    ] {
        assert!(aside::ends(text), "{text}");
    }
    for text in ["I'm back.", "Eyeline, scroll down.", "So where were we?", "Listen, he was wrong."] {
        assert!(!aside::ends(text), "{text}");
    }
}

#[test]
fn knows_whether_there_is_more_to_do() {
    for text in [
        "Eyeline, start working on the slides, I'm chatting with a neighbour.",
        "Eyeline, make the thumbnails while I talk to Sam.",
    ] {
        assert!(aside::has_order(text), "{text}");
    }
    assert!(!aside::has_order("Hey Eyeline, I'm chatting with a neighbour. Keep doing your work, don't interrupt me."));
}

#[test]
fn it_works_on_in_silence_until_it_is_called() {
    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.think([saying("On it. "), Thought::Doing(text("Clicking"))]);
    bar.hear_said("Eyeline I'm chatting", "Eyeline, I'm chatting with a neighbour, keep doing your work.");
    assert!(bar.talk.state().is_aside);
    assert_eq!((bar.outside().interrupts, bar.outside().told.len()), (0, 1), "its work goes on");

    // They talk, and it takes nothing of it.
    bar.hear_said("so what did he say", "So what did he say?");
    bar.pause("Scroll down");
    bar.hear_said("stop it", "Stop it!");
    assert_eq!((bar.outside().interrupts, bar.outside().told.len()), (0, 1));
    assert!(bar.outside().did.is_empty() && bar.talk.state().heard.contains("a neighbour"));
    bar.think([saying("The thumbnails are ready. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["On it."]);
    assert!(bar.talk.state().reply.contains("ready"), "it is only shown");

    bar.said("Hey Eyeline.");
    assert!(!bar.talk.state().is_aside);
    // Not what they have heard already.
    assert_eq!(bar.outside().said, ["On it.", "I'm here.", "The thumbnails are ready."]);
    assert_eq!(bar.outside().told.len(), 1);
    bar.said("Thank you, that is good.");
    assert_eq!(bar.outside().told.len(), 2);
}

#[test]
fn an_order_in_the_sentence_that_ends_it_is_not_lost() {
    for text in [
        "Eyeline, I'm back, scroll down.",
        "Eyeline, I'm back. What is new there today?",
        "Eyeline, listen to the tape.",
    ] {
        assert!(aside::has_more(text), "{text}");
    }
    for text in [
        "Eyeline.",
        "Hey Eyeline, you there?",
        "Eyeline, I'm back.",
        "Eyeline, the call is over.",
        "I'm talking to you.",
    ] {
        assert!(!aside::has_more(text), "{text}");
    }
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.said("Eyeline, I'm back, open the calendar.");
    assert!(!bar.talk.state().is_aside && bar.outside().said.is_empty());
    assert!(bar.outside().told[0].0.starts_with("Eyeline, I'm back, open the calendar."));
}

#[test]
fn a_result_that_waited_for_the_end_of_the_sentence_is_not_spoken_either() {
    let mut bar = Bar::new();
    bar.words("Eyeline I'm chatting with");
    bar.think([saying("The search is done. "), Thought::Done]);
    bar.said("Eyeline, I'm chatting with a neighbour.");
    assert!(bar.outside().said.is_empty());
    bar.said("Eyeline, I'm back.");
    assert_eq!(bar.outside().said, ["I'm here.", "The search is done."]);
}

#[test]
fn an_order_in_the_same_sentence_is_carried_out() {
    let mut bar = Bar::new();
    bar.said("Eyeline, start working on the slides, I'm chatting with a neighbour.");
    assert!(bar.talk.state().is_aside);
    assert_eq!(bar.outside().told.len(), 1);
    assert!(bar.outside().told[0].0.contains("(They talk to other people now."));
    bar.think([saying("On it. "), Thought::Done]);
    assert!(bar.outside().said.is_empty());
}

#[test]
fn it_answers_what_is_said_to_its_name_meanwhile() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.said("Eyeline, what time is it in Berlin?");
    assert!(bar.outside().told.len() == 1 && bar.talk.state().is_aside);
    bar.think([saying("Five past twelve. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Five past twelve."]);
    bar.said("He is always late.");
    assert_eq!(bar.outside().told.len(), 1);

    // It asks back: the answer needs no name, and may take its time once it has begun.
    bar.said("Eyeline, open the folder.");
    bar.think([saying("Which one? "), Thought::Done]);
    bar.pass(ms(11_000));
    bar.words("The one with");
    bar.pass(ms(4_000));
    bar.said("The one with the invoices.");
    assert_eq!(bar.outside().told.len(), 3);
    bar.think([saying("It is open. "), Thought::Done]);
    assert_eq!(bar.outside().said.last(), Some(&text("It is open.")));
    bar.said("And what did she say?");
    assert_eq!(bar.outside().told.len(), 3, "that was all it had asked");
}

#[test]
fn an_answer_that_never_comes_is_not_waited_for() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.said("Eyeline, open the folder.");
    bar.think([saying("Which one? "), Thought::Done]);
    bar.pass(ms(12_100));
    bar.said("The one with the invoices.");
    assert_eq!(bar.outside().told.len(), 1);
}

/// The command is not the question that the next result answers.
#[test]
fn an_instant_command_to_its_name_makes_nothing_else_loud() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.pause("Eyeline, scroll down");
    bar.said("Eyeline, scroll down.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    bar.think([saying("The search is done. "), Thought::Done]);
    assert!(bar.outside().said.is_empty());
    // But why it did not work is for them to hear.
    bar.set().outcome = Outcome::Refused(text("Clicking is switched off."));
    bar.said("Eyeline, scroll down.");
    assert_eq!(bar.outside().said, ["Clicking is switched off."]);
}

/// The old answer ends while the new question waits for that.
#[test]
fn a_question_into_an_old_answer_is_answered_aloud() {
    let mut bar = Bar::new();
    bar.said("Tidy up.");
    bar.tell(News::Aside(true));
    bar.think([saying("I have tidied up all ")]);
    bar.said("Eyeline, what time is it?");
    bar.think([saying("of your folders. "), Thought::Done]);
    bar.rest();
    bar.think([saying("Five past twelve. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Five past twelve."]);
}

#[test]
fn also_when_only_the_ai_understood_it() {
    let mut bar = Bar::new();
    bar.said("Give me a moment with these guys here.");
    bar.think([saying("(as"), saying("ide)"), Thought::Done]);
    assert!(bar.talk.state().is_aside && bar.outside().said.is_empty() && bar.talk.state().reply.is_empty());
    assert_eq!(bar.outside().learned, ["Give me a moment with these guys here. true"]);
}

#[test]
fn a_typed_message_needs_no_name() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.tell(News::Send(text("What is this?")));
    bar.rest();
    assert_eq!(bar.outside().told.len(), 1);
    bar.think([saying("A map. "), Thought::Done]);
    assert!(bar.outside().said.is_empty() && bar.talk.state().reply.contains("A map."));
}

#[test]
fn a_question_for_a_yes_is_asked_when_they_come_back() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.think([asks("a", "Delete a file")]);
    assert!(bar.outside().said.is_empty() && bar.talk.state().mode == Mode::Asking);
    bar.said("Yes.");
    bar.said("No, I don't.");
    assert!(bar.outside().answers.is_empty(), "that was for the others");
    bar.said("Eyeline, I'm back.");
    assert_eq!(bar.outside().said, ["I'm here.", "I need your OK for this."]);
}

#[test]
fn nothing_goes_out_early_that_turns_away() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.pause("Eyeline, I'm chatting with a neighbour");
    assert!(bar.outside().told.is_empty());
    bar.said("Eyeline, I'm chatting with a neighbour.");
    bar.pause("Eyeline, what is this");
    assert!(bar.outside().told.is_empty() && bar.talk.state().is_aside);
}

#[test]
fn a_microphone_that_is_switched_on_hears_everything() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::ToggleMicrophone);
    assert!(!bar.talk.state().is_aside);
    bar.hear([Heard::Said(text("What is this?"))]);
    assert_eq!(bar.outside().told.len(), 1);
}

// Another program has the microphone too: Discord, Zoom, or one that takes dictation.

#[test]
fn nothing_of_a_call_is_an_order() {
    let mut bar = Bar::new();
    bar.tell(News::OthersListen(true));
    assert!(bar.talk.state().is_aside && bar.talk.state().is_in_call);
    bar.hear_said("open the door", "Open the door for me, will you?");
    bar.pause("Scroll down");
    bar.hear_said("scroll down", "Scroll down a bit.");
    bar.said("Stop!");
    assert!(bar.outside().told.is_empty() && bar.outside().did.is_empty() && bar.outside().interrupts == 0);
    bar.said("Eyeline, what time is it in Berlin?");
    assert_eq!(bar.outside().told.len(), 1);
    bar.think([saying("Five past twelve. "), Thought::Done]);
    assert!(bar.outside().said == ["Five past twelve."] && bar.talk.state().is_in_call);

    bar.tell(News::OthersListen(false));
    assert!(!bar.talk.state().is_aside && !bar.talk.state().is_in_call);
    bar.said("What is on my calendar?");
    assert_eq!(bar.outside().told.len(), 2);
}

#[test]
fn its_name_alone_is_for_the_next_sentence_and_the_call_goes_on() {
    let mut bar = Bar::new();
    bar.tell(News::OthersListen(true));
    bar.said("Hey Eyeline.");
    assert_eq!(bar.outside().said, ["I'm here."]);
    assert!(bar.talk.state().is_in_call && bar.outside().told.is_empty());
    bar.said("What is on my calendar?");
    assert!(bar.outside().told.len() == 1 && bar.talk.state().is_in_call);
    bar.think([saying("Two meetings. "), Thought::Done]);
    assert_eq!(bar.outside().said.last(), Some(&text("Two meetings.")));
    bar.said("So what did he say?");
    assert_eq!(bar.outside().told.len(), 1, "that is for the call again");
}

#[test]
fn what_was_ready_meanwhile_is_said_after_the_call() {
    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.tell(News::OthersListen(true));
    assert_eq!(bar.outside().interrupts, 0, "its work goes on");
    bar.think([saying("The thumbnails are ready. "), Thought::Done]);
    assert!(bar.outside().said.is_empty());
    bar.tell(News::OthersListen(false));
    assert_eq!(bar.outside().said, ["The thumbnails are ready."]);
}

#[test]
fn whoever_turns_it_back_in_a_call_is_heard_until_the_next_one() {
    for by_hand in [false, true] {
        let mut bar = Bar::new();
        bar.tell(News::OthersListen(true));
        if by_hand {
            bar.tell(News::Aside(false));
        } else {
            bar.said("Eyeline, I'm back.");
        }
        assert!(!bar.talk.state().is_aside && !bar.talk.state().is_in_call);
        bar.said("What is on my calendar?");
        assert_eq!(bar.outside().told.len(), 1);
        bar.tell(News::OthersListen(false));
        assert!(!bar.talk.state().is_aside);
        bar.tell(News::OthersListen(true));
        assert!(bar.talk.state().is_in_call);
    }
}

/// They had said so themselves, so the end of a call does not end it.
#[test]
fn the_end_of_a_call_ends_only_what_it_began() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.tell(News::OthersListen(true));
    assert!(!bar.talk.state().is_in_call);
    bar.tell(News::OthersListen(false));
    assert!(bar.talk.state().is_aside);
}

#[test]
fn a_microphone_that_is_switched_on_in_a_call_is_not_for_the_call() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::OthersListen(true));
    bar.tell(News::ToggleMicrophone);
    assert!(bar.talk.state().hears && bar.talk.state().is_in_call);
    bar.said("So what did he say?");
    assert!(bar.outside().told.is_empty());
}

/// They answer it: "Hello?" The AI may have the first words already.
#[test]
fn a_call_that_begins_in_the_middle_of_a_sentence_gets_all_of_it() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.pause("Hello, how are you today");
    assert_eq!(bar.outside().told.len(), 1, "it was sent early");
    bar.think([saying("I am ")]);
    bar.tell(News::OthersListen(true));
    assert_eq!(bar.outside().interrupts, 1);
    bar.said("Hello, how are you today, Sam?");
    bar.think([Thought::Done]);
    assert!(bar.outside().told.len() == 1 && bar.outside().said.is_empty());
}

#[test]
fn what_was_ready_waits_until_they_have_finished_their_sentence() {
    let mut bar = Bar::new();
    bar.said("Make the thumbnails.");
    bar.tell(News::OthersListen(true));
    bar.think([saying("The thumbnails are ready. "), Thought::Done]);
    bar.words("Eyeline, what is on");
    bar.tell(News::OthersListen(false));
    assert!(bar.outside().said.is_empty() && !bar.talk.state().is_aside);
    bar.said("Eyeline, what is on my calendar?");
    assert_eq!(bar.outside().said, ["The thumbnails are ready."]);
}

#[test]
fn a_typed_message_needs_no_name_in_a_call_either() {
    let mut bar = Bar::new();
    bar.tell(News::OthersListen(true));
    bar.tell(News::Send(text("What is this?")));
    bar.rest();
    assert!(bar.outside().told.len() == 1 && bar.talk.state().is_in_call);
}
