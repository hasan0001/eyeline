//! What the engine knows needs no AI, and nobody waits longer for the AI because the engine was asked first. The same as
//! `OrdersTests.swift`.

use super::fakes::*;
use crate::{Deed, Known, Mode, News, Outcome};
use parts::{Heard, Thought};
use serde_json::json;

const ADS: &str = "Show me the Ads of May";

fn steps(name: &str) -> Vec<serde_json::Value> {
    vec![json!({"type": "open", "path": format!("/Users/me/{name}"), "front": true})]
}

/// It opens this, and `rest` is left for the AI.
fn opens(name: &str, rest: &str) -> Known {
    let (doing, done) = (format!("Opening {name}"), format!("opened the folder {name}"));
    Known { steps: steps(name), doing, done, rest: rest.into(), ..Known::default() }
}

fn opened(name: &str) -> Deed {
    Deed::Steps(steps(name))
}

fn no() -> Known {
    Known::default()
}

fn more() -> Known {
    Known { more: true, ..Known::default() }
}

/// With an AI that can begin before a sentence is over.
fn bar(knows: fn(&str, bool) -> Known) -> Bar {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().knows = knows;
    bar
}

fn knows_ads(text: &str, _: bool) -> Known {
    if text.trim_end_matches(['.', ',']) == ADS { opens("Ads", "") } else { no() }
}

impl Bar {
    fn tell_of(&mut self, heard: Heard) {
        self.tell(News::Heard(heard));
    }

    fn did(&self) -> Vec<Deed> {
        self.outside().did.clone()
    }

    fn told(&self) -> Vec<String> {
        self.outside().told.iter().map(|(text, _)| text.clone()).collect()
    }

    fn about(&self) -> Vec<String> {
        self.outside().about_orders.clone()
    }
}

#[test]
fn what_the_engine_knows_is_done_in_the_pause_and_the_ai_hears_of_it_later() {
    let mut bar = bar(knows_ads);
    bar.hear([Heard::Begins, Heard::Words(text(ADS)), Heard::Breath(text(ADS))]);
    assert!(bar.about().is_empty() && bar.did().is_empty(), "whoever speaks is let finish");
    bar.hear([Heard::Pause(text(ADS))]);
    assert_eq!((bar.did(), bar.about()), (vec![opened("Ads")], vec![format!("order: {ADS}")]));
    assert_eq!(bar.talk.state().doing, "Opening Ads");
    bar.said(&format!("{ADS}."));
    assert_eq!((bar.did().len(), bar.about().len()), (1, 1), "nothing is asked or done twice");
    assert!(bar.told().is_empty() && !bar.outside().is_holding);
    assert_eq!(bar.outside().learned, [format!("{ADS}. true")]);
    assert_eq!(bar.talk.state().mode, Mode::Listening);
    bar.said("How many are in there?");
    assert!(bar.told()[0].contains("done for me without you: opened the folder Ads"), "{:?}", bar.told());
}

#[test]
fn an_order_that_can_go_on_waits_for_the_end_and_so_does_the_ai() {
    let mut bar = bar(|_, is_over| if is_over { opens("Ads", "") } else { more() });
    bar.pause("Open the Ads folder");
    bar.pass(ms(500));
    assert!(bar.did().is_empty() && bar.told().is_empty() && !bar.outside().is_holding);
    bar.said("Open the Ads folder.");
    assert_eq!(bar.about(), ["order: Open the Ads folder", "over: Open the Ads folder."]);
    assert_eq!((bar.did(), bar.told().len()), (vec![opened("Ads")], 0));
}

#[test]
fn a_sentence_that_lacks_its_end_is_not_carried_out() {
    let mut bar = bar(|_, _| opens("Ads", ""));
    bar.pause("Open the Ads folder of");
    assert!(bar.did().is_empty() && bar.told().is_empty());
    bar.said("Open the Ads folder of.");
    assert_eq!((bar.did().len(), bar.about().len()), (1, 1));
}

/// The AI had begun before the engine said that more could come.
#[test]
fn what_can_still_be_one_is_asked_again_at_the_end_while_the_ai_goes_on() {
    for is_known in [true, false] {
        let knows = |_: &str, is_over: bool| if is_over { opens("Ads", "") } else { more() };
        let mut bar = bar(if is_known { knows } else { |_, is_over| if is_over { no() } else { more() } });
        bar.set().knowing_takes = ms(100);
        bar.pause("Open the Ads folder");
        bar.pass(ms(150));
        bar.think([saying("Opening it. ")]);
        assert!(bar.did().is_empty() && bar.told().len() == 1);
        bar.said("Open the Ads folder.");
        assert!(bar.outside().is_holding, "it is not certain yet");
        bar.pass(ms(150));
        assert_eq!(bar.about(), ["order: Open the Ads folder", "over: Open the Ads folder"]);
        assert_eq!((bar.did().len(), bar.outside().said.len()), if is_known { (1, 0) } else { (0, 1) });
        assert_eq!((bar.told().len(), bar.outside().is_holding), (1, false));
    }
}

#[test]
fn what_is_left_goes_to_the_ai_with_what_is_done_and_the_picture_of_after_it() {
    let mut bar = bar(|text, _| {
        let hint = Some("(This worked before for \"count X\": act {}.)".to_string());
        if text.starts_with("Open") { Known { hint, ..opens("Ads", "and count what is in there") } } else { no() }
    });
    bar.set().act_takes = ms(300);
    bar.pause("Open the Ads folder and count what is in there");
    assert_eq!(bar.did(), [opened("Ads")]);
    bar.pass(ms(200));
    assert!(bar.told().is_empty(), "the folder is not open yet");
    bar.pass(ms(150));
    assert_eq!(bar.outside().order, ["act", "told"]);
    let told = &bar.told()[0];
    let expected = "Open the Ads folder and count what is in there\n(Already done of this: opened the folder Ads.)\n(This worked \
                    before for \"count X\": act {}.)";
    assert_eq!(told, expected);
    bar.said("Open the Ads folder and count what is in there.");
    assert_eq!((bar.did().len(), bar.told().len(), bar.outside().releases, bar.about().len()), (1, 1, 1, 1));
}

/// The engine does not know "scroll down", the eye does.
#[test]
fn what_is_left_can_be_something_that_the_eye_does_by_itself() {
    let mut bar = bar(|_, _| opens("Ads", "and scroll down"));
    bar.pause("Open the Ads folder and scroll down");
    bar.said("Open the Ads folder and scroll down.");
    assert_eq!(bar.did(), [opened("Ads"), Deed::Scroll(10)]);
    assert!(bar.told().is_empty() && bar.about().len() == 1);
}

#[test]
fn what_they_add_after_the_pause_is_asked_alone() {
    let mut bar = bar(|text, _| if text.contains("cats") { opens("Cats", "") } else { opens("Ads", "") });
    bar.pause("Open the Ads folder");
    bar.pause("Open the Ads folder and look for cats");
    bar.said("Open the Ads folder and look for cats.");
    assert_eq!(bar.about(), ["order: Open the Ads folder", "order: and look for cats"]);
    assert_eq!((bar.did(), bar.told().len()), (vec![opened("Ads"), opened("Cats")], 0));
}

#[test]
fn a_question_opens_what_it_is_about_once_and_all_of_it_is_for_the_ai() {
    let mut bar = bar(|text, _| opens("Calendar", text));
    bar.pause("What is on my calendar");
    assert_eq!(bar.did(), [opened("Calendar")]);
    assert_eq!(bar.told(), ["What is on my calendar\n(Already done of this: opened the folder Calendar.)"]);
    bar.pause("What is on my calendar for tomorrow");
    bar.said("What is on my calendar for tomorrow?");
    assert_eq!((bar.did().len(), bar.about().len()), (1, 1), "it is open already");
    let last = "What is on my calendar for tomorrow\n(Already done of this: opened the folder Calendar.)";
    assert_eq!(bar.told()[1], last);
}

/// "Open a new tab" is done by the eye, and only then the browser is where the engine has to look.
#[test]
fn the_engine_is_asked_for_the_words_that_are_left_once_the_ones_before_are_done() {
    let mut bar = bar(|_, _| opens("Cats", ""));
    bar.set().act_takes = ms(200);
    bar.pause("Open Notes and, please, search for “Cats”");
    bar.pass(ms(100));
    assert!(bar.about().is_empty());
    bar.set().front = Some(text("notes"));
    bar.pass(ms(300));
    assert_eq!(bar.about(), ["order: and, please, search for “Cats”"], "as they were said");
    assert_eq!(bar.outside().asked_in, [Some(text("notes"))]);
    assert_eq!(bar.did(), [open_app("Notes"), opened("Cats")]);
}

#[test]
fn the_ai_waits_for_a_quick_answer_of_the_engine_and_not_for_a_slow_one() {
    for (takes, early) in [(60, 60), (400, 80)] {
        let mut bar = bar(|_, _| no());
        bar.set().knowing_takes = ms(takes);
        bar.tell_of(Heard::Words(text("Tidy this up")));
        bar.tell_of(Heard::Pause(text("Tidy this up")));
        bar.pass(ms(early - 1));
        assert!(!bar.outside().is_holding && bar.told().is_empty(), "{takes}");
        bar.pass(ms(2));
        assert!(bar.outside().is_holding, "{takes}");
        assert_eq!(bar.told(), ["Tidy this up"], "{takes}");
        bar.pass(ms(500));
        bar.said("Tidy this up.");
        assert_eq!((bar.outside().releases, bar.about().len(), bar.outside().interrupts), (1, 1, 0), "{takes}");
        assert_eq!(bar.told().len(), 1, "{takes}");
        bar.think([saying("Tidy. "), Thought::Done]);
        assert_eq!(bar.outside().said, ["Tidy."]);
    }
}

#[test]
fn what_the_ai_has_begun_is_dropped_when_the_engine_knows_it_after_all() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(200);
    bar.pause(ADS);
    bar.pass(ms(100));
    assert_eq!(bar.told().len(), 1);
    bar.think([saying("Opening it. "), asks("a", "Run a command")]);
    bar.pass(ms(100));
    assert_eq!((bar.did(), bar.outside().interrupts), (vec![opened("Ads")], 1));
    assert!(!bar.outside().is_holding && bar.outside().forgotten == 1);
    bar.said(&format!("{ADS}."));
    assert_eq!((bar.told().len(), bar.did().len()), (1, 1));
    assert!(bar.outside().said.is_empty() && bar.question().is_none(), "nothing of that is for anybody");
    assert_eq!(bar.talk.state().mode, Mode::Listening);
}

/// The sentence is over, and nobody knows yet who carries it out.
#[test]
fn the_hands_of_the_ai_wait_until_the_engine_has_answered() {
    for is_known in [true, false] {
        let mut bar = bar(if is_known { knows_ads } else { |_, _| no() });
        bar.set().knowing_takes = ms(300);
        bar.pause(ADS);
        bar.pass(ms(100));
        bar.think([saying("Opening it. "), Thought::Doing(text("Clicking"))]);
        bar.said(&format!("{ADS}."));
        assert!(bar.outside().is_holding && bar.outside().said.is_empty(), "or it would be done twice");
        assert_eq!(bar.talk.state().mode, Mode::Thinking);
        bar.pass(ms(200));
        assert!(!bar.outside().is_holding);
        assert_eq!(bar.did().len(), usize::from(is_known));
        assert_eq!(bar.outside().said.len(), usize::from(!is_known));
        assert_eq!((bar.outside().interrupts, bar.told().len()), (u32::from(is_known), 1));
        if !is_known {
            bar.think([Thought::Done]);
            bar.tell(News::Silence);
        }
        assert_eq!(bar.talk.state().mode, Mode::Listening);
    }
}

/// Typed, or heard without a pause before the end.
#[test]
fn the_ai_begins_beside_a_slow_engine_also_when_the_sentence_is_over() {
    for (can_hold, is_known) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut bar = bar(if is_known { knows_ads } else { |_, _| no() });
        bar.set().can_hold = can_hold;
        bar.set().knowing_takes = ms(300);
        bar.tell(News::Send(text(ADS)));
        bar.pass(ms(100));
        assert_eq!((bar.told().len(), bar.outside().is_holding), (usize::from(can_hold), can_hold));
        bar.pass(ms(250));
        assert_eq!(bar.did().len(), usize::from(is_known));
        assert_eq!(bar.told().len(), usize::from(can_hold || !is_known));
        assert!(!bar.outside().is_holding);
        bar.think([saying("Yes. "), Thought::Done]);
        if !is_known {
            assert_eq!((bar.outside().said.as_slice(), bar.outside().interrupts), (&[text("Yes.")][..], 0));
        }
    }
}

#[test]
fn an_answer_for_other_words_does_nothing() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(50);
    bar.tell_of(Heard::Words(text(ADS)));
    bar.tell_of(Heard::Pause(text(ADS)));
    bar.tell_of(Heard::Words(format!("{ADS} and")));
    bar.pass(ms(300));
    assert!(bar.did().is_empty() && bar.told().is_empty());
    bar.said("Open the Ads folder of June.");
    bar.pass(ms(100));
    assert_eq!((bar.did().len(), bar.told()), (0, vec![text("Open the Ads folder of June.")]));
}

#[test]
fn nothing_begins_into_their_next_words() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(60);
    bar.tell_of(Heard::Words(text(ADS)));
    bar.tell_of(Heard::Pause(text(ADS)));
    bar.rest();
    assert_eq!(bar.about().len(), 1);
    // They go on, and nobody knows with what yet.
    bar.tell_of(Heard::Begins);
    bar.pass(ms(300));
    assert!(bar.did().is_empty());
    // It was only a cough.
    bar.said(&format!("{ADS}."));
    assert_eq!((bar.did(), bar.about().len()), (vec![opened("Ads")], 1));
}

#[test]
fn a_comma_is_no_new_word() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(60);
    bar.tell_of(Heard::Words(text(ADS)));
    bar.tell_of(Heard::Pause(text(ADS)));
    bar.rest();
    bar.tell_of(Heard::Words(format!("{ADS},")));
    bar.pass(ms(100));
    assert_eq!((bar.did(), bar.about().len()), (vec![opened("Ads")], 1));
}

#[test]
fn stop_ends_the_question_and_the_steps() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(50);
    bar.tell_of(Heard::Said(text(ADS)));
    bar.tell_of(Heard::Words(text("stop")));
    bar.said("Stop.");
    bar.pass(ms(300));
    assert!(bar.did().is_empty() && bar.told().is_empty(), "it was only asked for");

    bar.set().act_takes = ms(1000);
    bar.set().outcome = Outcome::Failed(text("1 of 2 steps were done, then: the user has said stop"));
    bar.said(ADS);
    bar.pass(ms(60));
    assert_eq!((bar.did().len(), bar.talk.state().doing.as_str()), (1, "Opening Ads"));
    bar.set().order.clear();
    bar.set().about_orders.clear();
    bar.tell_of(Heard::Words(text("stop")));
    assert_eq!((&bar.outside().order[..], bar.talk.state().doing.as_str()), (&[text("halt talk")][..], ""), "at once");
    assert_eq!(bar.about(), ["wrong"], "that was not what they wanted");
    bar.said("Stop.");
    // The engine says that it was stopped, which is nothing that went wrong.
    bar.pass(ms(2000));
    assert_eq!((bar.about().len(), bar.told().len(), bar.did().len()), (1, 0, 1));
}

#[test]
fn the_ai_goes_on_where_the_steps_have_stopped() {
    let mut bar = bar(knows_ads);
    let why = "1 of 2 steps were done, then: STOPPED after step 1 of 2: something else has opened.";
    bar.set().outcome = Outcome::Failed(text(why));
    bar.pause(ADS);
    assert_eq!(bar.about(), [format!("order: {ADS}"), text("wrong")]);
    // It begins before the sentence is over.
    assert_eq!(bar.told(), [format!("{ADS}\n(Opening Ads did not work: {why})")]);
    bar.said(&format!("{ADS}."));
    assert_eq!((bar.did().len(), bar.told().len(), bar.about().len(), bar.outside().releases), (1, 1, 2, 1));
}

#[test]
fn what_only_the_person_can_allow_is_said_and_nothing_is_forgotten() {
    let mut bar = bar(knows_ads);
    bar.set().outcome = Outcome::Refused(text("Eyeline is paused."));
    bar.said(ADS);
    assert_eq!(bar.outside().said, ["Eyeline is paused."]);
    assert!(bar.told().is_empty() && !bar.about().contains(&text("wrong")));
}

#[test]
fn a_password_app_is_left_alone_unless_something_else_is_opened() {
    let mut bar = bar(|text, _| match text {
        "Find the garden" => Known { steps: vec![json!({"type": "key", "key": "f"})], ..opens("", "") },
        _ => opens("Ads", ""),
    });
    bar.set().front = Some(text("com.1password.1password"));
    bar.said("Find the garden");
    assert!(bar.did().is_empty() && bar.told().len() == 1);
    bar.think([Thought::Done]);
    bar.said(ADS);
    assert_eq!(bar.did(), [opened("Ads")]);
}

/// There Ctrl and a letter end what runs in it, or hold it up. A Mac has another key for its shortcuts.
#[test]
fn in_a_terminal_no_shortcut_of_the_engine_is_pressed() {
    let save = |_: &str, _: bool| {
        let key = json!({"type": "key", "key": "s", "modifiers": ["ctrl"]});
        Known { steps: vec![key], doing: text("Saving"), done: text("saved it"), ..Known::default() }
    };
    for (front, count) in [("org.gnome.Terminal", 0), ("gedit", 1)] {
        let mut bar = Bar::on(crate::System::Linux);
        bar.set().knows = save;
        bar.set().front = Some(text(front));
        bar.said("Store the document");
        assert_eq!((bar.did().len(), bar.told().len()), (count, 1 - count), "{front}");
    }
}

/// The words go to the engine of this computer only if they are for Eyeline and for its hands.
#[test]
fn what_is_not_for_the_hands_is_not_asked() {
    let mut bar = bar(|_, _| no());
    for said in ["Stop.", "I'm talking to a friend now, do your job."] {
        bar.pause(said);
        bar.said(said);
        assert!(bar.about().iter().all(|about| about == "wrong"), "{said}: {:?}", bar.about());
    }
    bar.pause("He never came back");
    bar.said("He never came back.");
    assert!(bar.about().iter().all(|about| about == "wrong"), "they talk to somebody else");
    bar.said("Eyeline, I'm back.");
    bar.set().about_orders.clear();
    bar.tell(News::Heard(Heard::Guess(text("ads"))));
    bar.rest();
    assert!(bar.about().is_empty(), "it is not clear what they said");
}

#[test]
fn what_turns_out_to_be_a_guess_is_not_done() {
    let mut bar = bar(knows_ads);
    bar.set().knowing_takes = ms(60);
    bar.tell_of(Heard::Words(text(ADS)));
    bar.tell_of(Heard::Pause(text(ADS)));
    bar.tell_of(Heard::Guess(text(ADS)));
    bar.pass(ms(300));
    assert!(bar.did().is_empty());
    assert_eq!(bar.told(), [ADS]);
}

/// The engine still looks for a file when they go on.
#[test]
fn whoever_goes_on_before_the_engine_has_answered_had_not_finished() {
    for can_hold in [true, false] {
        let mut bar = bar(|text, _| if text == "Open the Ads folder" { opens("Ads", "") } else { no() });
        bar.set().can_hold = can_hold;
        bar.set().knowing_takes = ms(200);
        bar.tell_of(Heard::Said(text("Open the Ads folder")));
        bar.pass(ms(120));
        bar.tell_of(Heard::Words(text("with")));
        bar.pass(ms(300));
        assert!(bar.did().is_empty());
        bar.said("With the red ones.");
        bar.pass(ms(300));
        assert_eq!(bar.told().last(), Some(&text("Open the Ads folder, with the red ones.")));
        assert_eq!(bar.told().len(), 1 + usize::from(can_hold));
        assert!(bar.did().is_empty() && !bar.outside().is_holding);
        bar.think([saying("Here. "), Thought::Done]);
        assert_eq!(bar.outside().said, ["Here."]);
    }
}

/// They went on so often that this is taken for a new sentence, and the AI is let go for the one before it meanwhile.
#[test]
fn the_hands_of_the_ai_do_not_begin_into_the_next_sentence() {
    let mut bar = bar(|_, _| no());
    bar.said("Write that I am late");
    for more in ["because of the rain", "and of the train"] {
        bar.hear_said(more, more);
    }
    bar.set().knowing_takes = ms(300);
    bar.pause("and of my dog");
    bar.pass(ms(100));
    bar.said("And of my dog.");
    assert!(bar.outside().is_holding && bar.outside().hands_wait.is_empty());
    bar.words("he never came back");
    assert_eq!(bar.outside().hands_wait, [true]);
    bar.pass(ms(250));
    assert_eq!(bar.outside().hands_wait, [true, false, true], "the AI has the sentence, but they speak");
    bar.said("He never came back.");
    bar.pass(ms(400));
    assert_eq!(bar.outside().hands_wait, [true, false, true, false]);
    assert_eq!(bar.told().last(), Some(&text("He never came back.")));
}

#[test]
fn a_sentence_soon_after_a_known_order_is_another_one() {
    let mut bar = bar(knows_ads);
    bar.said(ADS);
    bar.said("How big is it?");
    assert_eq!(bar.told().len(), 1);
    assert!(bar.told()[0].starts_with("How big is it?\n(Since your last answer, done for me"), "{:?}", bar.told());
}

#[test]
fn no_question_gets_its_yes_while_the_engine_thinks() {
    let mut bar = bar(|_, _| no());
    bar.tell(News::WorksAlone(true));
    bar.said("Clean up the folder.");
    bar.think([Thought::Doing(text("Running a command"))]);
    bar.set().knowing_takes = ms(60);
    bar.tell_of(Heard::Words(text("Only the old ones")));
    bar.think([asks("a", "Delete them all")]);
    bar.said("Only the old ones.");
    assert!(bar.outside().answers.is_empty(), "the AI has not heard it yet");
    bar.pass(ms(200));
    assert_eq!((bar.told().len(), &bar.outside().answers[..]), (2, &[text("a true")][..]));

    // But one that the engine carries out is not for the AI, and nothing waits for that.
    bar.set().knows = knows_ads;
    bar.set().act_takes = ms(500);
    bar.tell_of(Heard::Words(text(ADS)));
    bar.think([asks("b", "Delete the rest")]);
    bar.said(ADS);
    bar.pass(ms(100));
    assert_eq!((bar.did().len(), bar.outside().answers.len()), (1, 2), "the steps still run");
}

// What the engine learns.

impl Bar {
    fn order(&mut self, said: &str, doing: &str, reply: &str) {
        self.set().about_orders.clear();
        self.said(said);
        self.think([Thought::Doing(text(doing)), saying(reply), Thought::Done]);
        self.tell(News::Silence);
        self.rest();
    }
}

#[test]
fn the_engine_hears_what_the_ai_has_carried_out() {
    let mut bar = bar(|_, _| no());
    for doing in ["Opening Helium, typing, pressing keys", "Clicking", "Working it out"] {
        bar.order("Look for cats in Helium.", doing, "Done. ");
        let learn = "learn: Look for cats in Helium. / Done.";
        assert_eq!(bar.about(), ["over: Look for cats in Helium.", learn], "{doing}");
    }
}

#[test]
fn the_engine_learns_nothing_from_what_it_cannot_know_all_of() {
    let mut bar = bar(|_, _| no());
    let said = "Look for cats in Helium.";
    for (doing, reply) in [
        ("Searching the web", "Done."),
        ("Running a command", "Done."),
        ("Looking at the screen", "Done."),
        ("Typing", "Which cats?"),
        ("Typing", "Sorry, that did not work."),
    ] {
        bar.order(said, doing, reply);
        assert_eq!(bar.about(), [format!("over: {said}")], "{doing} {reply}");
    }
    // The eye has done a part of it, so the AI's steps are not all.
    bar.order("Open Notes and write hello.", "Typing", "Done.");
    assert_eq!(bar.about(), ["over: and write hello."]);
    // The record belongs to the sentence that the engine was asked for last.
    bar.set().about_orders.clear();
    bar.said(said);
    bar.think([Thought::Doing(text("Typing"))]);
    bar.pause("And what about the dogs");
    bar.think([saying("Done."), Thought::Done]);
    assert_eq!(bar.about(), [format!("over: {said}"), text("order: And what about the dogs")]);
}

#[test]
fn a_word_against_it_is_told_to_the_engine_but_none_against_itself() {
    let mut bar = bar(|text, _| if text.starts_with("Open") { opens("Not Urgent", "") } else { no() });
    bar.said("No, not that one.");
    assert_eq!(bar.about(), ["wrong", "over: No, not that one."]);
    bar.think([Thought::Done]);
    bar.set().about_orders.clear();
    bar.pause("Open the Not Urgent folder");
    bar.said("Open the Not Urgent folder.");
    assert_eq!(bar.about(), ["order: Open the Not Urgent folder"]);
}

#[test]
fn what_the_engine_has_learnt_can_be_forgotten_too() {
    let mut bar = bar(|_, _| no());
    assert!(!bar.talk.state().has_learnt);
    bar.set().has_learnt = true;
    bar.rest();
    bar.tell(News::Clock);
    assert!(bar.talk.state().has_learnt);
    bar.tell(News::ForgetHabits);
    assert_eq!(bar.about(), ["wrong all"]);
}
