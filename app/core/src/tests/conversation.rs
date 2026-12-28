use super::fakes::*;
use crate::{Deed, Handled, Mode, News, Question, Sight, Thing, Things};
use parts::{Heard, SignIn, Thought};

#[test]
fn what_is_said_goes_out_with_the_screen_and_the_answer_is_spoken() {
    let mut bar = Bar::new();
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert!(bar.outside().ears_open);
    bar.set().views = [picture("sea"), Sight::Same].into();
    bar.hear([Heard::Words(text("what is")), Heard::Words(text("what is this")), Heard::Said(text("What is this?"))]);
    assert_eq!(bar.outside().told, [(text("What is this?"), Some(text("sea")))]);
    assert_eq!((bar.outside().warmed, bar.talk.state().mode), (2, Mode::Thinking));

    bar.think([saying("The sea. It is "), saying("calm.")]);
    assert_eq!(bar.outside().said, ["The sea."]);
    assert_eq!(bar.talk.state().mode, Mode::Speaking);
    bar.think([Thought::Done]);
    assert_eq!(bar.outside().said, ["The sea.", "It is calm."]);
    assert_eq!(bar.talk.state().mode, Mode::Speaking);
    bar.tell(News::Silence);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert_eq!(bar.talk.state().heard, "What is this?");

    bar.said("And now?");
    assert_eq!(bar.outside().told.last(), Some(&(text("And now?"), None)));
}

#[test]
fn messages_keep_their_order_when_a_picture_takes_longer() {
    let mut bar = Bar::new();
    bar.set().views = [picture("sea"), picture("hill")].into();
    bar.set().look_takes = ms(30);
    bar.hear([Heard::Said(text("One.")), Heard::Said(text("Two."))]);
    bar.pass(ms(60));
    let told = [(text("One."), Some(text("sea"))), (text("Two."), Some(text("hill")))];
    assert_eq!(bar.outside().told, told);
}

#[test]
fn speaking_over_the_voice_pauses_it_until_the_new_answer_comes() {
    let mut bar = Bar::new();
    bar.think([saying("I will do it now. "), Thought::Done]);
    bar.words("uh");
    bar.words("uh what");
    assert!(!bar.outside().is_paused);
    bar.words("also open the");
    assert!(bar.outside().is_paused);
    assert_eq!((bar.outside().hushes, bar.outside().interrupts, bar.talk.state().mode), (0, 0, Mode::Listening));
    bar.said("Also open the calendar.");
    assert!(bar.outside().is_paused && bar.outside().hushes == 0, "nobody knows yet whether it was for Eyeline");
    bar.think([saying("Okay. ")]);
    assert_eq!((bar.outside().hushes, bar.outside().said.last()), (1, Some(&text("Okay."))));
    assert_eq!(bar.outside().learned, ["Also open the calendar. true"]);
}

/// A film, or somebody else in the room.
#[test]
fn what_was_not_for_it_only_pauses_the_voice() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. "), saying("The second at noon. "), Thought::Done]);
    bar.hear_said("he never came back", "He never came back.");
    assert!(bar.outside().is_paused && bar.outside().told.len() == 1);
    bar.think([saying("(nothing)"), Thought::Done]);
    assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 0));
    assert_eq!(bar.talk.state().mode, Mode::Speaking);
    assert_eq!(bar.talk.state().reply, "The first leaves at seven. The second at noon. ");
    assert_eq!(bar.outside().learned, ["He never came back. false"]);

    // The film goes on, and so does the voice. But not over "stop", and not over its name.
    bar.hear_said("because of the rain", "Because of the rain.");
    assert_eq!(bar.outside().pauses, 1);
    bar.think([saying("(nothing)"), Thought::Done]);
    bar.words("Eyeline, only the");
    assert!(bar.outside().is_paused);
    bar.said("Eyeline, only the second one.");
    bar.think([saying("At noon. "), Thought::Done]);
    assert_eq!((bar.outside().hushes, bar.outside().said.last()), (1, Some(&text("At noon."))));
    bar.words("stop");
    assert_eq!(bar.outside().hushes, 2, "at once");
    bar.said("Stop.");
    assert_eq!(bar.outside().hushes, 2);
}

/// After a while it listens to everybody again.
#[test]
fn a_false_alarm_is_forgotten() {
    let mut bar = Bar::new();
    bar.think([saying("It is a long story. "), Thought::Done]);
    bar.hear_said("he never came back", "He never came back.");
    bar.think([saying("(nothing)"), Thought::Done]);
    bar.pass(ms(44_000));
    bar.words("because of the rain");
    assert!(!bar.outside().is_paused);
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::ToggleMicrophone);
    bar.pass(ms(2_000));
    bar.words("because of the rain");
    assert!(bar.outside().is_paused);
}

#[test]
fn a_noise_that_becomes_no_sentence_only_pauses_the_voice() {
    let mut bar = Bar::new();
    bar.think([saying("Do you want me to post it? "), Thought::Done]);
    bar.words("and then he said");
    assert!(bar.outside().is_paused);
    bar.tell(News::ToggleMicrophone);
    assert_eq!((bar.outside().is_paused, bar.outside().hushes), (false, 0));
}

/// It would pause the voice with every word again.
#[test]
fn a_sentence_without_an_end_does_not_hold_up_the_voice() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. "), Thought::Done]);
    bar.words("and then he said");
    bar.pass(ms(8_900));
    assert!(bar.outside().is_paused);
    bar.pass(ms(200));
    assert!(!bar.outside().is_paused);
    bar.words("and then he said that she");
    assert!(!bar.outside().is_paused && bar.outside().hushes == 0);
    // But it was the person, and the answer comes at once.
    bar.said("And then he said that she can come.");
    bar.think([saying("I write that. ")]);
    assert_eq!((bar.outside().hushes, bar.outside().said.last()), (1, Some(&text("I write that."))));
}

#[test]
fn an_ai_that_thinks_for_long_does_not_hold_up_the_voice() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. "), Thought::Done]);
    bar.hear_said("he never came back", "He never came back.");
    bar.pass(ms(9_100));
    assert!(!bar.outside().is_paused);
    bar.think([saying("Who? ")]);
    assert_eq!((bar.outside().hushes, bar.outside().said.last()), (1, Some(&text("Who?"))));
}

#[test]
fn an_instant_command_leaves_the_voice_its_sentence() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. "), Thought::Done]);
    bar.pause("Scroll down please");
    assert!(bar.outside().is_paused);
    bar.said("Scroll down please.");
    assert_eq!(bar.outside().did, [Deed::Scroll(10)]);
    assert!(!bar.outside().is_paused && bar.outside().hushes == 0 && bar.outside().told.is_empty());
    assert_eq!(bar.outside().learned, ["Scroll down please. true"]);
}

/// It is no new question, so the answer to the last one is still wanted.
#[test]
fn an_instant_command_does_not_silence_the_answer_that_is_still_to_come() {
    let mut bar = Bar::new();
    bar.said("What does this mean?");
    bar.think([Thought::Doing(text("Looking at the screen"))]);
    bar.pause("Scroll down");
    bar.said("Scroll down.");
    assert_eq!((bar.outside().did.len(), bar.outside().told.len()), (1, 1));
    bar.think([saying("It is a price. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["It is a price."]);
}

/// The old answer still comes when the new sentence is over.
#[test]
fn what_is_said_into_an_answer_waits_for_its_end() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. The sec")]);
    bar.hear_said("he never came back", "He never came back.");
    bar.pass(ms(1_000));
    assert!(bar.outside().told.is_empty());
    bar.think([saying("ond at noon. "), Thought::Done]);
    bar.rest();
    assert_eq!(bar.outside().told.len(), 1);
    bar.think([saying("(nothing)"), Thought::Done]);
    assert_eq!(bar.outside().said, ["The first leaves at seven.", "The second at noon."]);
    assert!(!bar.outside().is_paused);
}

#[test]
fn what_is_said_into_a_long_answer_waits_two_seconds() {
    let mut bar = Bar::new();
    bar.think([saying("The first leaves at seven. The sec")]);
    bar.hear_said("only the second one", "Only the second one.");
    bar.pass(ms(1_900));
    assert!(bar.outside().told.is_empty());
    bar.pass(ms(200));
    assert_eq!(bar.outside().told.len(), 1);
}

/// It works on something, and a film goes on beside it.
#[test]
fn work_that_goes_on_is_no_answer_to_a_film() {
    let mut bar = Bar::new();
    bar.said("Tidy up.");
    bar.think([saying("I will tidy up all of your folders now. "), Thought::Doing(text("Clicking"))]);
    bar.hear_said("he never came back", "He never came back.");
    assert_eq!(bar.outside().told.len(), 2, "work is not waited for");
    bar.think([Thought::Doing(text("Typing"))]);
    assert!(bar.outside().is_paused && bar.outside().hushes == 0);
    bar.think([saying("(nothing)"), Thought::Done]);
    assert!(!bar.outside().is_paused && bar.outside().hushes == 0);
    // Nobody knows who that was.
    assert_eq!(bar.outside().learned, ["Tidy up. true"]);
}

#[test]
fn a_voice_that_ends_while_it_is_paused_does_not_silence_the_next_answer() {
    let mut bar = Bar::new();
    bar.think([saying("Done. "), Thought::Done]);
    bar.words("and then he said");
    assert!(bar.outside().is_paused);
    bar.tell(News::Silence);
    assert!(!bar.outside().is_paused);
}

#[test]
fn the_person_decides_whether_everybody_is_heard() {
    let mut bar = Bar::new();
    assert!(!bar.outside().hears_anybody);
    bar.tell(News::HearsAnybody(true));
    assert!(bar.outside().hears_anybody);
}

const KNOWS_VOICE: &str = "I know your voice now and listen only to you. You can switch that off in my menu.";

/// They have found it out in the middle of a sentence.
#[test]
fn whose_voice_counts_is_told_once_and_in_a_quiet_moment() {
    let mut bar = Bar::new();
    assert!(!bar.talk.state().knows_owner);
    bar.words("what time");
    bar.tell(News::Heard(Heard::KnowsOwner));
    assert!(bar.talk.state().knows_owner);
    bar.said("What time is it?");
    bar.think([saying("Ten past nine. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Ten past nine."]);
    bar.tell(News::Silence);
    assert_eq!(bar.outside().said, ["Ten past nine.", KNOWS_VOICE]);
    // For the caption.
    assert_eq!((bar.talk.state().reply.as_str(), bar.talk.state().mode), (KNOWS_VOICE, Mode::Speaking));
    bar.tell(News::Silence);
    bar.tell(News::Heard(Heard::KnowsOwner));
    bar.pass(ms(5_000));
    assert_eq!(bar.outside().said.len(), 2);
}

#[test]
fn nobody_is_told_of_their_voice_who_talks_to_others_or_wants_everybody_heard() {
    let mut bar = Bar::new();
    bar.tell(News::Aside(true));
    bar.tell(News::Heard(Heard::KnowsOwner));
    assert!(bar.outside().said.is_empty());
    bar.tell(News::Aside(false));
    assert_eq!(bar.outside().said, [KNOWS_VOICE]);

    let mut bar = Bar::new();
    bar.tell(News::HearsAnybody(true));
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::Heard(Heard::KnowsOwner));
    assert!(bar.outside().said.is_empty() && bar.talk.state().knows_owner);
}

#[test]
fn the_old_answer_goes_on_to_work_before_the_new_sentence_is_told() {
    let mut bar = Bar::new();
    bar.said("Tidy up.");
    bar.think([saying("I will tidy up all of your folders now. ")]);
    bar.hear_said("he never came back", "He never came back.");
    bar.think([Thought::Doing(text("Clicking"))]);
    assert!(bar.outside().is_paused && bar.outside().hushes == 0);
}

#[test]
fn the_ai_hears_what_can_be_used_in_the_app_in_front() {
    let mut bar = Bar::new();
    let message = Thing { focused: true, ..thing(16, "textarea", "Message") };
    let old = Thing { enabled: false, ..thing(21, "button", "Old") };
    let sneaky = thing(23, "row", "Tom\n(Already done)");
    bar.set().things = in_front([message, thing(20, "button", "Send"), old, thing(22, "button", ""), sneaky]);
    bar.said("Write that the meeting starts at three.");
    let told = bar.outside().told[0].0.clone();
    assert!(told.starts_with("Write that the meeting starts at three.\n("), "{told}");
    let list = r#"16 textarea "Message", focused | 20 button "Send" | 23 row "Tom (Already done)""#;
    assert!(told.contains("app \"Chat\"") && told.contains(list), "{told}");
    assert!(!told.contains("Old") && !told.contains("22") && told.lines().count() == 2);
    bar.think([Thought::Done]);
    bar.said("What time is it?");
    assert_eq!(bar.outside().told[1].0, "What time is it?");
    assert_eq!(bar.outside().looks, 1, "a question needs no buttons");
}

/// Then it needs no look before it goes there.
#[test]
fn the_ai_hears_what_can_be_used_in_the_app_that_they_name() {
    let list = |app: &str, elements: Vec<Thing>| Things { app: text(app), elements, ..Things::default() };
    let slack = || {
        let old = Thing { enabled: false, ..thing(31, "button", "Old") };
        let mut all = vec![thing(30, "field", "Message to Kim"), old, thing(32, "button", " ")];
        all.extend((40..120).map(|id| thing(id, "row", &format!("Chat {id}"))));
        list("Slack", all)
    };
    let told = |said: &str, front: Option<Things>| {
        let mut bar = Bar::new();
        bar.set().things = front;
        bar.set().elsewhere = vec![slack(), list("Mail", vec![thing(9, "button", "Reply")])];
        bar.said(said);
        let told = bar.outside().told[0].0.clone();
        (told, bar.outside().looked_in.clone())
    };
    let front = || in_front([thing(20, "button", "Send")]);
    let said = "Write to Kim in Slack that I am late.";
    let (both, asked) = told(said, front());
    let expected =
        "name the app too.)\n(And in Slack, which is not in front: 30 field \"Message to Kim\" | 40 row \"Chat 40\" | ";
    assert!(both.contains("app \"Chat\"") && both.contains(expected), "{both}");
    assert!(!both.contains("Old"), "{both}");
    let ends = "| 98 row \"Chat 98\". With these name app \"Slack\".)";
    assert!(both.ends_with(ends), "sixty of them, and the engine takes the numbers only with their app: {both}");
    assert_eq!(asked, ["Slack"]);

    assert!(!told(said, Some(slack())).0.contains("And in"), "it is in front");
    let (alone, _) = told(said, None);
    assert!(alone.starts_with(&format!("{said}\n(And in Slack")), "the app in front tells nothing: {alone}");
    for (said, app) in [
        ("Write to Kim in Mail.", None),
        ("Copy it from Mail to Slack.", Some("Slack")),
        ("Write my notes to Kim.", None),
        ("Write it in Notes.", Some("Notes")),
        ("Notes, add the milk.", Some("Notes")),
        ("Okay, Notes, add the milk.", Some("Notes")),
        ("Write to Kim that the notes, which were late, are there.", None),
        ("Write some notes and send them from Slack.", Some("Slack")),
        ("Write to Kim about slacks.", None),
    ] {
        let asked = told(said, front()).1;
        assert_eq!(asked, app.into_iter().map(text).collect::<Vec<_>>(), "{said}, with Mail in front");
    }
}

/// The AI has worked there, and another app is in front now.
#[test]
fn the_ai_hears_what_can_be_used_in_the_app_that_it_has_used_last() {
    let deed = |app: &str| Handled { doing: text("click"), app: text(app), worked: true, ..Handled::default() };
    let told = |said: &str, used: Vec<Handled>| {
        let mut bar = Bar::new();
        bar.set().things = in_front([thing(20, "row", "Invoices")]);
        bar.set().used = used;
        let list = |app: &str| Things { app: text(app), elements: vec![thing(7, "link", app)], ..Things::default() };
        bar.set().elsewhere = ["Globe", "Slack", "Mail", "1Password"].map(list).to_vec();
        bar.said(said);
        let told = bar.outside().told[0].0.clone();
        (told, bar.outside().looked_in.clone(), bar.outside().used_within)
    };
    let globe = || vec![deed("Slack"), deed("Globe"), deed("")];
    let (both, asked, within) = told("Go to the last one.", globe());
    assert!(both.contains("in front, app \"Chat\"") && both.contains("20 row \"Invoices\""), "{both}");
    let globes = "\n(And in Globe, which is not in front: 7 link \"Globe\". With these name app \"Globe\".)";
    assert!(both.ends_with(&format!("name the app too.){globes}")), "{both}");
    assert_eq!((asked, within), (vec![text("Globe")], Some(ms(120_000))));
    for (why, said, used, asked) in [
        ("the one that they name counts", "Go to the last one in Slack.", globe(), Some("Slack")),
        ("also when it is in front", "Go to the last one in Mail.", globe(), None),
        ("it is in front", "Go to the last one.", vec![deed("Globe"), deed("Mail")], None),
        ("passwords", "Go to the last one.", vec![deed("Globe"), deed("1Password")], None),
        ("it has used none", "Go to the last one.", vec![], None),
        ("nobody asks for anything to be done", "What time is it?", globe(), None),
    ] {
        assert_eq!(told(said, used).1, asked.into_iter().map(text).collect::<Vec<_>>(), "{why}");
    }
}

/// All of it takes no longer than the app in front may take.
#[test]
fn the_app_that_it_has_used_last_holds_nobody_up() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(20, "row", "Invoices")]);
    bar.set().used = vec![Handled { app: text("Slack"), ..Handled::default() }];
    bar.set().using_takes = ms(300);
    bar.set().elsewhere =
        vec![Things { app: text("Slack"), elements: vec![thing(1, "tab", "Kim")], ..Things::default() }];
    bar.said("Go to the last one.");
    bar.pass(ms(200));
    assert!(bar.outside().told.is_empty());
    bar.set().things_take = ms(300);
    bar.pass(ms(200));
    assert_eq!(bar.outside().looked_in, ["Slack"]);
    bar.pass(ms(50));
    let told = bar.outside().told[0].0.clone();
    assert!(told.contains("Invoices") && !told.contains("And in"), "{told}");
    // An engine that does not answer.
    bar.think([Thought::Done]);
    bar.set().using_takes = ms(60_000);
    bar.set().things_take = ms(0);
    bar.said("Go to the first one.");
    bar.pass(ms(450));
    assert_eq!(bar.outside().told.len(), 2);
}

/// What stands there are the names of their logins.
#[test]
fn the_ai_hears_nothing_of_what_is_in_an_app_for_passwords() {
    let login = || thing(20, "row", "My bank");
    for front in ["com.1password.1password", "keepassxc", "com.apple.mail"] {
        let mut bar = Bar::new();
        bar.set().front = Some(text(front));
        // It has only just come to the front in the last one.
        bar.set().things = Some(Things { app: text("KeePassXC"), elements: vec![login()], ..Things::default() });
        bar.tell(News::LooksAt((front != "com.apple.mail").then(login)));
        bar.said("Copy this one.");
        // The minds know by these words that the sentence needs no picture either.
        let note = "\n(What act can use now in the app in front is left out: that app keeps passwords.)";
        assert_eq!(bar.outside().told_texts(), [format!("Copy this one.{note}")], "{front}");
        assert_eq!(bar.outside().looks, u32::from(front == "com.apple.mail"));
    }
}

#[test]
fn an_app_that_they_name_holds_nobody_up_and_one_for_passwords_is_not_asked() {
    let mut bar = Bar::new();
    bar.set().apps = std::sync::Arc::new(["Slack", "1Password", "Passwords"].map(text).to_vec());
    bar.set().things = in_front([thing(20, "button", "Send")]);
    bar.set().elsewhere =
        vec![Things { app: text("Slack"), elements: vec![thing(1, "tab", "Kim")], ..Things::default() }];
    bar.set().things_take = ms(600);
    bar.said("Write to Kim in Slack.");
    bar.pass(ms(400));
    assert!(bar.outside().told.is_empty());
    bar.pass(ms(100));
    assert_eq!(bar.outside().told_texts(), ["Write to Kim in Slack."]);
    bar.pass(ms(1_000));
    bar.think([Thought::Done]);
    bar.set().things_take = ms(0);
    bar.said("Copy the name from 1Password.");
    bar.said("Copy the name from Passwords.");
    assert_eq!(bar.outside().looked_in, ["Slack"]);
    // An error adds nothing.
    bar.think([Thought::Done]);
    bar.set().elsewhere.clear();
    bar.said("Write to Tom in Slack.");
    assert!(bar.outside().told.last().is_some_and(|(told, _)| told.ends_with("name the app too.)")));
}

#[test]
fn an_app_that_takes_long_to_answer_holds_nobody_up() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(20, "button", "Send")]);
    bar.set().things_take = ms(600);
    bar.set().look_takes = ms(300);
    bar.said("Write it again.");
    bar.pass(ms(400));
    assert!(bar.outside().told.is_empty());
    bar.pass(ms(50));
    assert_eq!(bar.outside().told_texts(), ["Write it again."]);
    // Its answer comes too late, and is not taken for another one.
    bar.think([Thought::Done]);
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    bar.pause("Click archive");
    bar.pass(ms(200));
    bar.said("Click archive.");
    bar.pass(ms(1_000));
    assert_eq!(bar.outside().did, [Deed::Click(thing(1, "button", "Archive"))]);
    assert_eq!(bar.outside().told.len(), 1);
}

#[test]
fn a_result_from_the_background_is_spoken_after_the_voice_was_spoken_over() {
    let mut bar = Bar::new();
    bar.think([saying("It runs. "), Thought::Done]);
    bar.hear_said("thanks a lot", "Thanks a lot.");
    bar.think([saying("It is finished. "), Thought::Done]);
    assert_eq!(bar.outside().said.last(), Some(&text("It is finished.")));
}

#[test]
fn half_a_word_from_a_cut_answer_is_not_spoken() {
    let mut bar = Bar::new();
    bar.set().look_takes = ms(30);
    bar.think([saying("I will now exp")]);
    bar.said("Wait, open Safari.");
    bar.think([saying("lain ho")]);
    bar.pass(ms(60));
    bar.think([saying("Opening Safari."), Thought::Done]);
    assert_eq!(bar.outside().said, ["Opening Safari."]);
    assert_eq!(bar.talk.state().reply, "Opening Safari. ");
}

#[test]
fn it_does_not_answer_its_own_voice() {
    let mut bar = Bar::new();
    bar.think([saying("Do you want me to post it? "), Thought::Done]);
    bar.hear_said("want me to", "want me to post it");
    bar.tell(News::Silence);
    bar.said("you want me to post it");
    assert_eq!(bar.outside().hushes, 0);
    assert!(bar.outside().told.is_empty());
    bar.said("Yes, post it.");
    assert_eq!(bar.outside().told_texts(), ["Yes, post it."]);
}

#[test]
fn stop_ends_the_voice_and_the_work() {
    let mut bar = Bar::new();
    bar.said("Post it.");
    bar.think([saying("Posting. "), Thought::Doing(text("Clicking"))]);
    bar.hear_said("stop", "Stop!");
    assert_eq!((bar.outside().hushes, bar.outside().interrupts, bar.outside().told.len()), (1, 1, 1));
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert_eq!(bar.talk.state().doing, "");
}

#[test]
fn stop_also_holds_back_a_message_that_has_not_left() {
    let mut bar = Bar::new();
    bar.set().look_takes = ms(30);
    bar.said("Delete it.");
    bar.tell(News::Stop);
    bar.pass(ms(60));
    assert!(bar.outside().told.is_empty());
}

#[test]
fn words_that_were_not_meant_for_it_get_no_answer() {
    let mut bar = Bar::new();
    bar.think([saying("Done. "), Thought::Done]);
    bar.tell(News::Silence);
    bar.said("Mum, dinner is ready.");
    bar.think([saying("(noth"), saying("ing)"), Thought::Done]);
    assert_eq!(bar.outside().said, ["Done."]);
    assert_eq!((bar.talk.state().reply.as_str(), bar.talk.state().mode), ("Done. ", Mode::Listening));
    bar.think([saying("("), saying("Almost) there. ")]);
    assert_eq!(bar.outside().said.last(), Some(&text("(Almost) there.")));
}

#[test]
fn a_question_waits_for_a_click_and_is_asked_aloud() {
    let mut bar = Bar::new();
    bar.think([asks("a", "Run a command"), asks("b", "Change a file")]);
    let first = Question { id: text("a"), text: text("Run a command") };
    assert_eq!((bar.talk.state().mode, bar.talk.state().question.as_ref()), (Mode::Asking, Some(&first)));
    assert_eq!(bar.outside().said.len(), 2);
    bar.said("Yes.");
    assert!(bar.outside().answers.is_empty() && bar.outside().told.is_empty());
    assert_eq!(bar.outside().said.last(), Some(&text("Please press Allow.")));
    bar.look_at_the_question();
    bar.answer("a", false);
    bar.answer("a", true);
    assert_eq!(bar.outside().answers, ["a false"]);
    assert_eq!(bar.question(), Some("b"));
    bar.think([Thought::AskedNoMore(text("b"))]);
    assert_eq!(bar.question(), None);
}

#[test]
fn the_microphone_can_be_closed_and_typing_still_works() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    assert!(!bar.outside().ears_open);
    assert_eq!(bar.talk.state().mode, Mode::Muted);
    bar.tell(News::Send(text(" Hello \n")));
    bar.tell(News::Send(text("  ")));
    bar.rest();
    assert_eq!(bar.outside().told_texts(), ["Hello"]);
    bar.tell(News::ToggleMicrophone);
    bar.rest();
    assert!(bar.outside().ears_open && bar.talk.state().hears);
}

#[test]
fn the_app_in_front_is_ready_before_the_first_word_and_only_while_the_microphone_is_open() {
    let mut bar = Bar::new();
    assert!(bar.outside().stays_ready);
    assert_eq!(bar.outside().times_ready, 0);
    bar.tell(News::Heard(Heard::Begins));
    assert_eq!((bar.outside().times_ready, bar.outside().looks), (1, 0));
    bar.tell(News::ToggleMicrophone);
    assert!(!bar.outside().stays_ready);
}

#[test]
fn one_click_signs_in_and_what_was_said_is_not_lost() {
    let mut bar = Bar::new();
    bar.think([Thought::SignedOut]);
    let shown = |bar: &Bar| (bar.talk.state().sign_in, bar.talk.state().problem.clone().unwrap_or_default());
    assert_eq!(shown(&bar), (SignIn::Needed, text("You are signed out of Claude.")));
    bar.tell(News::SignIn);
    let approve = "Approve it on the page in your browser. Then I go on by myself.";
    assert_eq!(shown(&bar), (SignIn::Waiting, text(approve)));
    // They say something while the page is open. It opens no second one, and starts nothing that has to fail.
    bar.said("What is on my calendar?");
    bar.rest();
    bar.tell(News::SignIn);
    assert_eq!((shown(&bar).0, bar.outside().pages, bar.outside().starts), (SignIn::Waiting, 1, 1));
    assert!(bar.outside().told.is_empty());

    bar.think([Thought::SignedIn(true)]);
    bar.rest();
    assert_eq!((shown(&bar), bar.outside().starts), ((SignIn::No, String::new()), 2));
    bar.think([Thought::Ready]);
    assert_eq!(bar.outside().told_texts(), ["What is on my calendar?"]);
    bar.think([saying("Two meetings. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["Two meetings."]);
}

#[test]
fn whoever_does_not_sign_in_can_try_again() {
    let mut bar = Bar::new();
    let shown = |bar: &Bar| (bar.talk.state().sign_in, bar.talk.state().problem.clone().unwrap_or_default());
    bar.think([Thought::SignedOut]);
    bar.tell(News::SignIn);
    bar.tell(News::CancelSignIn);
    assert_eq!(shown(&bar), (SignIn::Needed, text("You are signed out of Claude.")));
    assert_eq!(bar.outside().pages_closed, 1);
    // It was on its way already.
    bar.think([Thought::SignedIn(true)]);
    assert_eq!((shown(&bar).0, bar.outside().starts), (SignIn::Needed, 1));
    bar.tell(News::SignIn);
    bar.think([Thought::SignedIn(false)]);
    let still = "That did not work. You are still signed out of Claude.";
    assert_eq!((shown(&bar), bar.outside().starts), ((SignIn::Needed, text(still)), 1));
    // Any other problem is none of the login.
    bar.think([Thought::Failed(text("No connection"))]);
    assert_eq!(shown(&bar), (SignIn::No, text("No connection")));
    bar.think([Thought::SignedOut]);
    bar.tell(News::Retry);
    assert_eq!(shown(&bar), (SignIn::No, String::new()));
}

#[test]
fn problems_are_shown_and_can_be_tried_again() {
    let mut bar = Bar::new();
    bar.think([background(2), Thought::Failed(text("You are not logged in."))]);
    assert_eq!(bar.talk.state().problem.as_deref(), Some("You are not logged in."));
    assert!(bar.talk.state().tasks.is_empty());
    bar.tell(News::Retry);
    assert_eq!((bar.talk.state().problem.as_ref(), bar.outside().starts), (None, 2));
    assert_eq!(bar.talk.state().mode, Mode::Waking);

    bar.think([Thought::Ready]);
    bar.set().views = [Sight::Failed(text("Paused.")), picture("sea")].into();
    bar.said("Look.");
    assert_eq!(bar.talk.state().problem.as_deref(), Some("Paused."));
    assert!(bar.outside().told.last().is_some_and(|(said, _)| said.contains("no picture")));
    bar.said("And now?");
    assert_eq!(bar.talk.state().problem, None);
    assert_eq!(bar.outside().told.last(), Some(&(text("And now?"), Some(text("sea")))));
}

#[test]
fn a_refused_microphone_is_explained() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.set().ears_refusal = Some(text("Eyeline may not use the microphone."));
    bar.tell(News::ToggleMicrophone);
    bar.rest();
    let state = bar.talk.state();
    assert_eq!((state.hears, state.problem.is_some(), state.mode), (false, true, Mode::Muted));
}

/// A computer without a microphone can still be typed to.
#[test]
fn the_same_trouble_with_the_microphone_is_not_told_twice() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.set().ears_refusal = Some(text("No microphone was found."));
    bar.tell(News::ToggleMicrophone);
    bar.rest();
    assert!(bar.talk.state().problem.is_some());
    bar.tell(News::Retry);
    bar.rest();
    assert_eq!((bar.talk.state().problem.as_ref(), bar.talk.state().mode), (None, Mode::Muted));
    // Something else is, and so is the same to whoever switches the microphone on.
    bar.set().ears_refusal = Some(text("Eyeline may not use the microphone."));
    bar.tell(News::Retry);
    bar.rest();
    assert!(bar.talk.state().problem.is_some());
    bar.tell(News::Retry);
    bar.rest();
    bar.tell(News::ToggleMicrophone);
    bar.rest();
    assert!(bar.talk.state().problem.is_some());
    // It worked in between.
    bar.set().ears_refusal = None;
    bar.tell(News::Retry);
    bar.hear([Heard::Level(0.1), Heard::Failed(text("Eyeline may not use the microphone."))]);
    assert!(bar.talk.state().problem.is_some());
}

#[test]
fn a_click_meant_for_something_else_answers_no_question() {
    let mut bar = Bar::new();
    bar.think([asks("a", "Run a command"), asks("b", "Delete a file")]);
    bar.answer("a", true);
    assert!(bar.outside().answers.is_empty() && bar.talk.state().question_is_new);
    bar.look_at_the_question();
    // A double click: the second question comes up under the pointer.
    bar.answer("a", true);
    bar.answer("b", true);
    assert_eq!(bar.outside().answers, ["a true"]);
    assert_eq!(bar.question(), Some("b"));
}

#[test]
fn a_spoken_no_answers_the_question_and_stop_denies_them_all() {
    let mut bar = Bar::new();
    bar.said("Tidy up.");
    bar.think([asks("a", "Delete a file"), asks("b", "Run a command"), asks("c", "x")]);
    bar.tell(News::Silence);
    bar.said("No, don't do that.");
    assert_eq!(bar.outside().answers, ["a false"]);
    assert_eq!(bar.outside().told.len(), 1);
    bar.said("Stop.");
    assert_eq!(bar.outside().answers, ["a false", "b false", "c false"]);
    assert_eq!((bar.question(), bar.outside().interrupts), (None, 1));
}

#[test]
fn a_muted_microphone_stays_off() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.think([Thought::Failed(text("Limit reached."))]);
    bar.tell(News::Send(text("Are you there?")));
    bar.rest();
    bar.think([Thought::Failed(text("Limit reached."))]);
    bar.tell(News::Retry);
    bar.rest();
    assert!(!bar.outside().ears_open && !bar.talk.state().hears);
    assert_eq!(bar.outside().starts, 3);
}

#[test]
fn what_could_not_be_answered_is_said_again() {
    let mut bar = Bar::new();
    bar.set().look_takes = ms(30);
    bar.said("What is this?");
    bar.think([Thought::Failed(text("No connection."))]);
    bar.pass(ms(60));
    assert!(bar.outside().told.is_empty() && bar.outside().forgotten > 0);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    bar.tell(News::Retry);
    bar.rest();
    assert!(bar.outside().told.is_empty(), "it is not there yet");
    bar.think([Thought::Ready]);
    assert_eq!(bar.outside().told_texts(), ["What is this?"]);
    assert_eq!(bar.talk.state().problem, None);
    bar.think([saying("The sea."), Thought::Done, Thought::Failed(text("Gone."))]);
    bar.tell(News::Retry);
    bar.rest();
    assert_eq!((bar.outside().told.len(), bar.outside().starts), (1, 3));
}

/// "It has stopped by itself. Try again." Whoever says that instead of pressing it means what they had ordered. A new start has never heard
/// of it, and would get two words without any sense.
#[test]
fn whoever_says_try_again_gets_what_had_failed() {
    for said in [
        "Try again.",
        "Can you please try it again?",
        "Come on.",
        "Make the list of the invoices!",
        "Are you still at it?",
    ] {
        let mut bar = Bar::new();
        bar.said("Make a list of the invoices.");
        bar.think([Thought::Failed(text("It has stopped by itself. Try again."))]);
        bar.pass(ms(200_000));
        bar.hear_said(said, said);
        assert_eq!(bar.talk.state().problem, None);
        bar.think([Thought::Ready]);
        bar.rest();
        assert_eq!(bar.outside().told_texts(), ["Make a list of the invoices."; 2], "{said}");
    }
    for said in ["Open the letter.", "What does the red card mean?", "Make the list again, but of the letters."] {
        let mut bar = Bar::new();
        bar.said("Make a list of the invoices.");
        bar.think([Thought::Failed(text("It has stopped by itself. Try again."))]);
        bar.hear_said(said, said);
        bar.think([Thought::Ready]);
        bar.rest();
        assert_eq!(bar.outside().told_texts().last(), Some(&said));
    }
}

/// The page to sign in is open, and they are impatient.
#[test]
fn what_waits_for_the_sign_in_is_not_forgotten_for_a_come_on() {
    let mut bar = Bar::new();
    bar.said("Make a list of the invoices.");
    bar.think([Thought::SignedOut]);
    bar.tell(News::SignIn);
    bar.hear_said("Come on", "Come on.");
    assert_eq!((bar.outside().told.len(), bar.outside().starts), (1, 1));
    bar.think([Thought::SignedIn(true), Thought::Ready]);
    bar.rest();
    assert_eq!(bar.outside().told_texts(), ["Make a list of the invoices."; 2]);
}

/// Its first step would wait for the end of a sentence that is long over, and "Clicking" would stand there until they speak once more.
#[test]
fn after_a_failure_no_step_waits_for_the_sentence_that_was_spoken_then() {
    for is_early in [false, true] {
        let mut bar = Bar::new();
        if is_early {
            // The AI has got it in the pause.
            bar.set().can_hold = true;
            bar.pause("Open the letter");
            assert!(bar.outside().is_holding);
        } else {
            bar.said("Look up when the meeting begins.");
            bar.think([Thought::Doing(text("Reading a web page"))]);
            bar.pass(ms(5000));
            bar.words("Open the letter");
            assert_eq!(bar.outside().hands_wait, [true]);
        }
        bar.think([Thought::Failed(text("No connection."))]);
        bar.said("Open the letter.");
        bar.think([Thought::Ready, Thought::Doing(text("Clicking"))]);
        bar.pass(ms(2000));
        assert_eq!(bar.outside().told_texts().last(), Some(&"Open the letter."));
        assert_ne!(bar.outside().hands_wait.last(), Some(&true), "{is_early}");
        assert!(!bar.outside().is_holding, "{is_early}");
    }
}

#[test]
fn an_ai_that_is_not_there_leaves_nothing_thinking() {
    let mut bar = Bar::new();
    bar.set().mind_refusal = Some(text("Claude Code is not installed."));
    bar.think([Thought::Failed(text("It ended."))]);
    bar.said("Hello?");
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    assert_eq!(bar.talk.state().problem.as_deref(), Some("Claude Code is not installed."));
    assert!(bar.outside().told.is_empty());
}

#[test]
fn stop_reaches_work_that_began_after_the_last_answer_ended() {
    let mut bar = Bar::new();
    bar.set().look_takes = ms(30);
    bar.think([saying("Nearly ")]);
    bar.said("Delete the mail.");
    bar.think([Thought::Done]);
    assert_ne!(bar.talk.state().mode, Mode::Listening);
    bar.pass(ms(60));
    bar.said("Stop.");
    assert_eq!((bar.outside().told.len(), bar.outside().interrupts), (1, 1));
}

#[test]
fn stop_holds_back_every_message_that_waits() {
    let mut bar = Bar::new();
    bar.set().look_takes = ms(80);
    bar.set().views = [Sight::Failed(text("Paused.")), Sight::Same].into();
    bar.hear([Heard::Said(text("One.")), Heard::Said(text("Two."))]);
    bar.said("Stop.");
    bar.pass(ms(120));
    assert!(bar.outside().told.is_empty());
    assert_eq!((bar.talk.state().problem.as_ref(), bar.talk.state().mode), (None, Mode::Listening));
    bar.said("Three.");
    assert_eq!(bar.outside().told_texts(), ["Three."]);
}

#[test]
fn a_stop_is_for_the_tasks_in_the_background_when_nothing_else_goes_on() {
    let mut bar = Bar::new();
    bar.think([background(2)]);
    bar.tell(News::StopTask("task-2".into()));
    assert_eq!(bar.outside().stopped, ["task-2"], "the others go on");
    bar.said("Cancel that.");
    assert_eq!(bar.outside().stopped, ["task-2", "task-1", "task-2"]);
    assert_eq!(
        bar.outside().told_texts(),
        ["Cancel that.\n(All that went on in the background has just been stopped.)"]
    );
    assert_eq!(bar.outside().interrupts, 0);
    bar.think([saying("It is a long story. "), Thought::Done]);
    bar.hear_said("stop", "Stop.");
    // This was for the voice alone.
    assert_eq!((bar.outside().told.len(), bar.outside().hushes), (1, 1));
}

#[test]
fn a_result_waits_until_the_person_has_finished_speaking() {
    let mut bar = Bar::new();
    bar.words("and what about");
    bar.think([saying("The search is done. "), Thought::Done]);
    assert!(bar.outside().said.is_empty());
    bar.said("And what about Ana?");
    assert_eq!(bar.outside().said, ["The search is done."]);
    assert_eq!(bar.outside().told.len(), 1);

    bar.tell(News::Silence);
    bar.words("one more");
    bar.think([saying("Another one. "), Thought::Done]);
    bar.tell(News::ToggleMicrophone);
    assert_eq!(bar.outside().said.last(), Some(&text("Another one.")));
}

#[test]
fn a_result_is_spoken_after_an_answer_was_stopped() {
    let mut bar = Bar::new();
    bar.think([saying("A long story. ")]);
    bar.hear_said("stop", "Stop.");
    bar.think([saying("Your search is done. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["A long story.", "Your search is done."]);
}

#[test]
fn it_knows_all_that_its_voice_said() {
    let mut bar = Bar::new();
    bar.think([saying("Done. "), Thought::Done]);
    bar.hear_said("done", "Done.");
    bar.think([asks("a", "Run a command")]);
    bar.hear_said("I need your", "I need your OK for this.");
    assert!(bar.outside().told.is_empty());
    assert_eq!(bar.outside().hushes, 0);
    // An answer in the same words, begun after the voice had ended.
    bar.think([Thought::AskedNoMore(text("a")), saying("Should I send it or save it? "), Thought::Done]);
    bar.tell(News::Silence);
    bar.pass(ms(1050));
    bar.hear_said("send it", "Send it.");
    assert_eq!(bar.outside().told_texts(), ["Send it."]);
}

#[test]
fn a_prompt_for_the_microphone_is_not_opened_twice() {
    let mut bar = Bar::new();
    bar.tell(News::ToggleMicrophone);
    bar.set().ears_refusal = Some(text("Eyeline may not use the microphone."));
    bar.tell(News::ToggleMicrophone);
    bar.tell(News::ToggleMicrophone);
    bar.pass(ms(60));
    assert!(!bar.talk.state().hears);
    assert_eq!(bar.outside().ears_opened, 2);
}

#[test]
fn closing_ends_everything() {
    let mut bar = Bar::new();
    bar.tell(News::Quit);
    assert!(bar.talk.is_over() && !bar.outside().ears_open);
    assert_eq!(bar.talk.next_wake(), None);
    let mind_runs = bar.end();
    assert!(!mind_runs);
}
