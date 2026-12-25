//! "Click this", while a camera follows their eyes.

use super::fakes::{Bar, in_front, ms};
use crate::reflexes::{Moment, Reflexes};
use crate::{Deed, News, Outcome, System, Thing, Things};

fn button(id: u64, label: &str, x: f64) -> Thing {
    let (role, label) = ("button".into(), label.into());
    Thing { id, role, label, x, y: 10.0, w: 80.0, h: 20.0, enabled: true, ..Thing::default() }
}

fn archive() -> Thing {
    button(7, "Archive", 200.0)
}

fn page() -> Things {
    Things { app: "Mail".into(), elements: vec![archive(), button(8, "Reply", 400.0)], ..Things::default() }
}

fn clicks_at(text: &str, moment: Moment, looked_at: Option<Thing>) -> Vec<u64> {
    let mut reflexes = Reflexes::new(System::Windows, super::reflexes::apps(&["Mail"]));
    reflexes.see(Some(page()));
    reflexes.looked_at = looked_at;
    let steps = reflexes.read(text, moment, 0, None).steps.into_iter();
    steps.filter_map(|step| if let Deed::Click(thing) = step.reflex.deed { Some(thing.id) } else { None }).collect()
}

fn clicks(text: &str) -> Vec<u64> {
    clicks_at(text, Moment::Over, Some(archive()))
}

#[test]
fn what_they_look_at_is_clicked() {
    let all =
        ["Click", "click this", "Click that.", "press it", "tap here", "click on this one, please", "click it now"];
    for text in all {
        assert_eq!(clicks(text), [7], "{text}");
        assert!(clicks_at(text, Moment::Over, None).is_empty(), "without a camera nobody knows what is meant: {text}");
    }
}

#[test]
fn a_name_still_counts_more_than_the_eyes() {
    assert_eq!(clicks("click Reply"), [8]);
    assert_eq!(clicks("click the Reply button"), [8]);
}

#[test]
fn another_sentence_is_not_a_click() {
    assert!(clicks("click this and then write a letter to Kim").is_empty());
    assert!(clicks("this is nice").is_empty());
    assert!(clicks_at("Click", Moment::Speaking, Some(archive())).is_empty(), "more may come");
}

#[test]
fn what_cannot_be_taken_back_is_not_clicked_by_eyes_alone() {
    for label in ["Delete", "Send", "Pay now", "Delete draft"] {
        assert!(clicks_at("click this", Moment::Over, Some(button(9, label, 200.0))).is_empty(), "{label}");
    }
}

#[test]
fn click_this_goes_to_the_engine_and_not_to_the_ai() {
    let mut bar = Bar::new();
    bar.set().things = in_front([archive()]);
    bar.tell(News::LooksAt(Some(archive())));
    bar.hear_said("click this", "Click this.");
    bar.pass(ms(100));
    assert_eq!(bar.outside().did, [Deed::Click(archive())]);
    assert!(bar.outside().told.is_empty());
    // They look away.
    bar.tell(News::LooksAt(None));
    bar.hear_said("click this", "Click this.");
    bar.pass(ms(1000));
    assert_eq!((bar.outside().did.len(), bar.outside().told.len()), (1, 1), "now only the AI can find out");
}

#[test]
fn the_ai_hears_what_they_look_at() {
    let told = |looked_at: Option<Thing>, text: &str| {
        let mut bar = Bar::new();
        bar.tell(News::LooksAt(looked_at));
        bar.hear_said(text, text);
        bar.pass(ms(1000));
        bar.outside().told[0].0.clone()
    };
    assert_eq!(told(None, "What is this?"), "What is this?");
    let text = told(Some(archive()), "What is this?");
    assert!(text.contains("7 button \"Archive\", at 200, 10"), "{text}");
    let text = told(Some(archive()), "What time is it now in Lisbon?");
    assert_eq!(text, "What time is it now in Lisbon?", "nothing is meant there");
}

/// The same way as a spoken order, so what it needs to be allowed, and a "stop", count here too.
#[test]
fn a_blink_is_carried_out_as_a_spoken_order_is() {
    let mut bar = Bar::new();
    bar.set().things = in_front([archive()]);
    bar.tell(News::Stop);
    bar.tell(News::Press(archive()));
    assert_eq!(bar.talk.state().doing, "Clicking Archive");
    bar.pass(ms(100));
    assert_eq!(bar.outside().did, [Deed::Click(archive())]);
    let order = bar.outside().order.clone();
    assert_eq!(order[order.len() - 2..], ["lift", "act"], "the hands may move again after the stop");
    bar.pass(ms(2000));
    assert_eq!(bar.talk.state().doing, "");
    assert!(bar.outside().told.is_empty(), "the AI has nothing to do with it");

    bar.set().outcome = Outcome::Refused("I may not click or type yet.".into());
    bar.tell(News::Press(archive()));
    bar.pass(ms(100));
    assert_eq!(bar.outside().said, ["I may not click or type yet."]);
}

#[test]
fn what_is_gone_is_not_pressed() {
    let mut bar = Bar::new();
    bar.set().things = in_front([button(8, "Reply", 400.0)]);
    bar.tell(News::Press(archive()));
    bar.pass(ms(100));
    assert!(bar.outside().did.is_empty());
}

#[test]
fn a_thing_without_a_name_can_be_pressed_too() {
    let mut bar = Bar::new();
    bar.set().things = in_front([button(9, "", 400.0)]);
    bar.tell(News::Press(button(9, "", 400.0)));
    assert_eq!(bar.talk.state().doing, "Clicking");
    bar.pass(ms(100));
    assert_eq!(bar.outside().did.len(), 1);
}
