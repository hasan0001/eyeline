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

/// "Open Slack and click on design": the second step is on another screen, and needs no AI either.
#[test]
fn the_next_step_is_asked_of_the_engine_when_the_first_is_done() {
    let mut bar = bar(|text, _| match text {
        _ if text.starts_with("Open") => Known { again: true, ..opens("Ads", "click on May and add it up") },
        _ if text.starts_with("click") => opens("May", "add it up"),
        _ => no(),
    });
    bar.said("Open the Ads and click on May and add it up");
    bar.pass(ms(200));
    assert_eq!(bar.did(), [opened("Ads"), opened("May")]);
    assert_eq!(bar.about(), ["over: Open the Ads and click on May and add it up", "over: click on May and add it up"]);
    assert_eq!(bar.told().len(), 1, "only what takes thought is for the AI");
}

/// The ear always tells of a pause before a sentence is over.
#[test]
fn the_first_pause_takes_nothing_from_a_whole_order() {
    let said = "Open the Ads and click on May";
    let mut bar = bar(|text, is_over| match text {
        _ if !is_over => more(),
        _ if text.starts_with("Open") => Known { again: true, ..opens("Ads", "click on May") },
        _ => opens("May", ""),
    });
    bar.pause(said);
    assert!(bar.did().is_empty() && bar.told().is_empty());
    bar.said(said);
    bar.pass(ms(200));
    assert_eq!(bar.about(), [format!("order: {said}"), format!("over: {said}"), text("over: click on May")]);
    assert_eq!((bar.did(), bar.told().len()), (vec![opened("Ads"), opened("May")], 0));
    assert!(!bar.outside().is_holding && bar.talk.state().mode == Mode::Listening);
}

/// Each answer takes a while, and the AI does not begin meanwhile.
#[test]
fn a_whole_order_needs_no_ai_however_long_its_steps_take() {
    let mut bar = bar(|text, _| match text {
        _ if text.starts_with("Open") => Known { again: true, ..opens("Ads", "click on May and close it") },
        _ if text.starts_with("click") => Known { again: true, ..opens("May", "close it") },
        _ if text.starts_with("close") => opens("End", ""),
        _ => no(),
    });
    bar.set().knowing_takes = ms(120);
    bar.said("Open the Ads and click on May and close it");
    bar.pass(ms(2000));
    assert_eq!(bar.did(), [opened("Ads"), opened("May"), opened("End")]);
    assert!(bar.told().is_empty(), "{:?}", bar.told());
    assert_eq!(bar.talk.state().mode, Mode::Listening);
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
        bar.set().knowing_takes = ms(320);
        bar.pause("Open the Ads folder");
        bar.pass(ms(370));
        bar.think([saying("Opening it. ")]);
        assert!(bar.did().is_empty() && bar.told().len() == 1);
        bar.said("Open the Ads folder.");
        assert!(bar.outside().is_holding, "it is not certain yet");
        bar.pass(ms(330));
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

// What is pressed in the first pause. The engine gives the name back and is asked about it again at the end, since the ear hears the
// whole sentence once more then.

fn press(name: &str, rest: &str) -> Known {
    let (doing, done) = (format!("Clicking {name}"), format!("clicked “{name}”"));
    let steps = vec![json!({"type": "click", "name": name})];
    Known { steps, doing, done, rest: rest.into(), again: !rest.is_empty(), ..Known::default() }
}

/// The press was right. The eye would take an answer without a step for none.
fn nothing(rest: &str) -> Known {
    let steps = vec![json!({"type": "wait", "ms": 1})];
    Known { steps, rest: rest.into(), again: !rest.is_empty(), ..Known::default() }
}

/// As `src/orders/early.rs` answers.
fn knows_settings(text: &str, is_over: bool) -> Known {
    match text.trim_end_matches('.') {
        "Open the settings" => press("Settings", "the settings"),
        "the settings" | "the settings, please" | "settings" | "the settings page" | "can you open the settings" => {
            if is_over {
                nothing("")
            } else {
                more()
            }
        }
        "the sightings" if is_over => press("Sightings", ""),
        "the settings and look for cats" if is_over => opens("Cats", ""),
        "the settings and look for cats" => more(),
        "the settings and scroll down" => nothing("and scroll down"),
        _ => no(),
    }
}

fn did(known: &Known) -> Deed {
    Deed::Steps(known.steps.clone())
}

/// "Open the settings", and that is done before they have finished.
fn pressed() -> Bar {
    let mut bar = bar(knows_settings);
    bar.pause("Open the settings");
    assert_eq!((bar.did(), bar.told().len()), (vec![did(&press("Settings", ""))], 0));
    assert_eq!(bar.about(), [text("order: Open the settings"), text("order: the settings")]);
    bar
}

#[test]
fn what_is_pressed_in_the_pause_is_pressed_once() {
    for said in [
        "Open the settings.",
        "Open the settings, please.",
        "Open settings.",
        "Open the settings page.",
        "Okay, can you open the settings.",
    ] {
        let mut bar = pressed();
        bar.hear_said(said, said);
        bar.pass(ms(200));
        assert_eq!((bar.did(), bar.told().len()), (vec![did(&press("Settings", "")), did(&nothing(""))], 0), "{said}");
        assert_eq!((bar.about().len(), bar.talk.state().mode), (3, Mode::Listening), "{said}");
        bar.said("What is new?");
        let told = "What is new?\n(Since your last answer, done for me without you: clicked “Settings”.)";
        assert_eq!(bar.told(), [told]);
    }
}

/// Nobody has to read that it was the right one, and nothing goes wrong where nothing is done.
#[test]
fn the_check_after_a_press_is_neither_shown_nor_told() {
    for outcome in [Outcome::Done, Outcome::Failed("busy".into()), Outcome::Refused("Eyeline is paused.".into())] {
        let mut bar = pressed();
        assert_eq!(bar.talk.state().doing, "Clicking Settings");
        (bar.set().outcome, bar.set().act_takes) = (outcome, ms(100));
        bar.said("Open the settings.");
        assert_eq!((bar.did().len(), bar.talk.state().doing.as_str()), (2, "Clicking Settings"));
        bar.pass(ms(600));
        assert_eq!((bar.talk.state().doing.as_str(), bar.outside().said.len(), bar.told().len()), ("", 0, 0));
        bar.said("What is new?");
        assert!(bar.told()[0].ends_with("without you: clicked “Settings”.)"), "{:?}", bar.told());
    }
}

/// "Close" was heard as "open" in the pause. The name alone would tell nobody.
#[test]
fn another_order_at_the_end_is_a_sentence_of_its_own() {
    // The engine knows it, or the AI has to do it.
    for is_known in [true, false] {
        let mut bar = pressed();
        bar.set().knows = if is_known {
            |text, _| if text.starts_with("Close") { opens("Trash", "") } else { no() }
        } else {
            |_, _| no()
        };
        bar.said("Close the settings.");
        bar.pass(ms(200));
        assert_eq!(bar.about()[2..], ["over: Close the settings."], "all of it, and not only the name");
        assert_eq!((bar.did().len(), bar.told().len()), if is_known { (2, 0) } else { (1, 1) });
        if is_known {
            bar.said("What is new?");
        }
        let done = "done for me without you: clicked “Settings”";
        assert!(bar.told()[0].contains(done) && !bar.told()[0].contains("Already done"), "{:?}", bar.told());
    }
    // The press is still under way.
    let mut bar = bar(knows_settings);
    bar.set().act_takes = ms(400);
    bar.pause("Open the settings");
    bar.said("Don't open the settings.");
    bar.pass(ms(500));
    let told = "Don't open the settings.\n(Since your last answer, done for me without you: clicked “Settings”.)";
    assert_eq!((bar.did().len(), bar.told()), (1, vec![text(told)]));
    // What the eye does by itself.
    let mut bar = self::bar(|_, _| no());
    bar.pause("Open Notes");
    bar.said("Close Notes.");
    let told = "Close Notes.\n(Since your last answer, done for me without you: opened the app Notes.)";
    assert_eq!((bar.did(), bar.told()), (vec![open_app("Notes")], vec![text(told)]));
}

/// So it is with what went wrong, whether that is known before the end or after it.
#[test]
fn what_went_wrong_for_the_words_before_is_told_too() {
    for (takes, outcome) in
        [(0, Outcome::Failed(text("it is not there"))), (300, Outcome::Failed(text("it is not there")))]
    {
        let mut bar = bar(|_, _| no());
        (bar.set().outcome, bar.set().act_takes) = (outcome, ms(takes));
        bar.pause("Open Notes");
        bar.said("Close Notes.");
        bar.pass(ms(400));
        let told = "Close Notes.\n(Since your last answer, done for me without you: Opening Notes did not work: it is not \
                    there.)";
        assert_eq!(bar.told(), [told], "{takes}");
    }
}

/// The step before it is still under way when they turn out to have said something else.
#[test]
fn what_waits_for_the_words_before_is_not_begun_any_more() {
    let mut bar = bar(|_, _| no());
    bar.set().act_takes = ms(400);
    bar.pause("Open Notes and open Slack");
    assert_eq!(bar.did(), [open_app("Notes")]);
    bar.said("Close Notes and open Slack.");
    bar.pass(ms(1000));
    assert_eq!(
        (bar.did(), bar.told().len()),
        (vec![open_app("Notes")], 1),
        "all of it is for the AI: {:?}",
        bar.told()
    );
}

/// The same thing in other words is not done twice, and "play" and "pause" are one key.
#[test]
fn other_words_for_the_same_order_are_no_other_order() {
    for said in [
        "Show the settings.",
        "Go to the settings.",
        "Okay, click on the settings.",
        "Opened the settings.",
        "Settings.",
    ] {
        let mut bar = pressed();
        bar.said(said);
        assert!(!bar.about().contains(&format!("over: {said}")), "{said}: {:?}", bar.about());
    }
    let mut bar = bar(|_, _| no());
    bar.pause("Play");
    bar.said("Pause.");
    assert_eq!((bar.did().len(), bar.told().len()), (1, 0));
}

// A learnt order can wait for its button, for up to 20 seconds.

const SKIP: &str = "Skip the ad";

fn skips(text: &str, _: bool) -> Known {
    if text.trim_end_matches('.') != SKIP {
        return no();
    }
    let steps = vec![json!({"type": "click", "name": "Skip", "within": 20, "app": "Helium"})];
    Known { steps, doing: SKIP.into(), done: "clicked \"Skip\"".into(), ..Known::default() }
}

/// The eye itself waits for the button.
fn skipping() -> Bar {
    let mut bar = bar(skips);
    bar.set().act_takes = ms(15_000);
    bar.pause(SKIP);
    bar.said("Skip the ad.");
    assert_eq!((bar.did().len(), bar.told().len()), (1, 0));
    bar.pass(ms(4000));
    bar.set().act_takes = ms(0);
    bar
}

#[test]
fn a_long_wait_of_its_own_ends_for_the_next_order() {
    // The eye does it, or the AI.
    for (said, is_own) in [("Scroll down.", true), ("Write to Kim.", false)] {
        let mut bar = skipping();
        bar.pause(said);
        bar.said(said);
        bar.pass(ms(300));
        assert_eq!((bar.did().len(), bar.told().len()), if is_own { (2, 0) } else { (1, 1) }, "{said}");
        assert_eq!(bar.outside().left, [1], "the engine does not wait for the button any more");
        bar.pass(ms(20_000));
        assert_eq!(bar.told().len(), usize::from(!is_own), "nor does the AI begin with it");
        if is_own {
            bar.said("What is new?");
        }
        let why = "“Skip the ad” was not done yet when I said something else";
        assert!(bar.told()[0].contains(why), "{:?}", bar.told());
    }
}

#[test]
fn whoever_only_hurries_it_does_not_end_it() {
    let mut bar = skipping();
    bar.hear_said("come on", "Come on!");
    assert_eq!(bar.outside().said, ["Still on it."]);
    bar.pass(ms(12_000));
    assert_eq!((bar.outside().left.len(), bar.outside().interrupts, bar.told().len()), (0, 0, 0));
    bar.said("What is new?");
    assert!(bar.told().last().unwrap().contains("clicked \"Skip\""), "{:?}", bar.told());
}

/// The AI has asked something before, and does not know what the eye is at.
#[test]
fn a_yes_is_for_the_ai_while_the_eye_waits_for_a_button() {
    let mut bar = bar(skips);
    bar.said("Write a letter to Kim.");
    bar.think([saying("It is written. Shall I send it? "), Thought::Done]);
    bar.tell(News::Silence);
    bar.set().act_takes = ms(15_000);
    bar.pause(SKIP);
    bar.said("Skip the ad.");
    bar.pass(ms(5000));
    bar.hear_said("Yes", "Yes, please.");
    bar.pass(ms(20_000));
    assert!(bar.told().last().unwrap().starts_with("Yes, please."), "{:?}", bar.told());
}

/// The voice was silent only as long as they spoke, however long the eye takes to do it.
#[test]
fn an_answer_goes_on_while_the_eye_does_something_itself() {
    let mut bar = bar(skips);
    bar.said("Open the letter.");
    bar.think([saying("The letter is open. "), Thought::Done]);
    bar.set().act_takes = ms(8000);
    bar.words(SKIP);
    assert!(bar.outside().is_paused);
    bar.pause(SKIP);
    bar.said("Skip the ad.");
    assert_eq!((bar.did().len(), bar.outside().is_paused, bar.outside().hushes), (1, false, 0));
}

/// What it does for this very sentence has nothing to do with a wait, though they have said the same a while ago.
#[test]
fn the_same_order_once_more_is_done_once_more() {
    let mut bar = bar(|_, _| no());
    bar.pause("Open Notes");
    bar.said("Open Notes.");
    bar.pass(ms(8000));
    // The app takes its time to come up.
    bar.set().act_takes = ms(1500);
    bar.pause("Open Notes");
    bar.said("Open Notes.");
    bar.pass(ms(2000));
    assert_eq!((bar.did().len(), bar.outside().said.len()), (2, 0), "{:?}", bar.outside().said);
}

#[test]
fn whoever_waits_with_it_hears_that_it_is_at_it() {
    let mut bar = skipping();
    bar.pass(ms(4900));
    assert!(bar.outside().said.is_empty());
    bar.pass(ms(200));
    assert_eq!(bar.outside().said, ["Still on it."]);
    assert_eq!(bar.talk.state().doing, SKIP);
}

/// The ear hears the whole sentence once more when it is over, and sometimes better.
#[test]
fn another_word_at_the_end_is_not_lost() {
    let mut bar = pressed();
    bar.hear_said("Open the settings", "Open the sightings.");
    bar.pass(ms(200));
    assert_eq!((bar.did().last(), bar.told().len()), (Some(&did(&press("Sightings", ""))), 0));
    let mut bar = pressed();
    bar.hear_said("Open the settings", "Open the seedlings.");
    bar.pass(ms(200));
    let told = "Open the seedlings.\n(Already done of this: clicked “Settings”.)";
    assert_eq!((bar.did().len(), bar.told()), (1, vec![text(told)]));
}

#[test]
fn what_they_meant_instead_is_told_to_the_ai_with_what_is_done() {
    let said = "Open the settings of the printer";
    for (pauses, asked) in [(true, "order: the settings of the printer"), (false, "over: the settings of the printer")]
    {
        let mut bar = pressed();
        if pauses {
            bar.pause(said);
        }
        bar.hear_said(said, said);
        bar.pass(ms(200));
        assert_eq!((bar.did().len(), bar.about().len(), bar.about().last()), (1, 3, Some(&text(asked))));
        let told = format!("{said}\n(Already done of this: clicked “Settings”.)");
        assert_eq!(bar.told(), [told], "once, and all of it");
    }
}

#[test]
fn what_they_add_to_a_press_is_done_after_it() {
    let mut bar = pressed();
    let said = "Open the settings and look for cats";
    bar.pause(said);
    bar.said(said);
    assert_eq!((bar.did(), bar.told().len()), (vec![did(&press("Settings", "")), opened("Cats")], 0));
    // The engine gives back what only the eye knows.
    let mut bar = pressed();
    let said = "Open the settings and scroll down";
    bar.pause(said);
    bar.said(said);
    bar.pass(ms(200));
    assert!(matches!(bar.did()[..], [_, _, Deed::Scroll(_)]) && bar.told().is_empty(), "{:?}", bar.did());
}

/// Nobody can take back what is on paper, or what was recorded.
#[test]
fn what_prints_or_records_is_not_pressed_by_itself() {
    for (name, said) in [("Print", "Click print"), ("Start recording", "Click start recording")] {
        let mut bar = bar(|_, _| no());
        bar.set().things = in_front([thing(1, "button", name)]);
        bar.pause(said);
        bar.said(said);
        assert_eq!((bar.did().len(), bar.told().len()), (0, 1), "{said}");
    }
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
    for (takes, early) in [(60, 60), (600, 300)] {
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
    bar.set().knowing_takes = ms(420);
    bar.pause(ADS);
    bar.pass(ms(320));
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
        bar.set().knowing_takes = ms(520);
        bar.pause(ADS);
        bar.pass(ms(320));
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
        bar.set().knowing_takes = ms(520);
        bar.tell(News::Send(text(ADS)));
        bar.pass(ms(320));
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
    for said in ["Stop.", "I'm on the phone now, do your job."] {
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
        bar.set().knowing_takes = ms(420);
        bar.tell_of(Heard::Said(text("Open the Ads folder")));
        bar.pass(ms(340));
        bar.tell_of(Heard::Words(text("with")));
        bar.pass(ms(300));
        assert!(bar.did().is_empty());
        bar.said("With the red ones.");
        bar.pass(ms(500));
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
    bar.set().knowing_takes = ms(520);
    bar.pause("and of my dog");
    bar.pass(ms(320));
    bar.said("And of my dog.");
    assert!(bar.outside().is_holding && bar.outside().hands_wait.is_empty());
    bar.words("he never came back");
    assert_eq!(bar.outside().hands_wait, [true]);
    bar.pass(ms(250));
    assert_eq!(bar.outside().hands_wait, [true, false, true], "the AI has the sentence, but they speak");
    bar.said("He never came back.");
    bar.pass(ms(600));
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
