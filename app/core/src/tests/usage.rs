//! What counts as an order, and what is said about a plan that is nearly full.

use super::fakes::*;
use crate::{Known, News};
use parts::{Heard, Saving, Thought, Window};
use std::time::{SystemTime, UNIX_EPOCH};

fn today(bar: &Bar) -> &str {
    &bar.talk.state().usage[0]
}

#[test]
fn an_order_is_a_sentence_that_somebody_has_finished() {
    let mut bar = Bar::new();
    bar.said("What is this?");
    bar.think([saying("The sea. "), Thought::Doing("Clicking".into()), saying("Done."), Thought::Done]);
    // A note of its own, which nobody has ordered.
    bar.think([Thought::Doing("Making a note".into()), saying("(nothing)"), Thought::Done]);
    bar.tell(News::Silence);
    assert_eq!(today(&bar), "Today: 1 order");
    // Two parts that were one sentence.
    bar.said("Write to Kim.");
    bar.pass(ms(500));
    bar.hear([Heard::Words(text("that I am late")), Heard::Said(text("That I am late."))]);
    bar.rest();
    assert_eq!(bar.outside().interrupts, 1);
    bar.think([saying("Writing. "), Thought::Done]);
    bar.tell(News::Silence);
    // Somebody else.
    bar.said("He never came back.");
    bar.think([saying("(nothing)"), Thought::Done]);
    assert_eq!(today(&bar), "Today: 2 orders");
}

#[test]
fn what_is_done_without_the_ai_is_told_apart() {
    let mut bar = Bar::new();
    bar.set().things = in_front([thing(1, "button", "Archive")]);
    bar.pause("Click archive");
    bar.said("Click archive.");
    bar.pass(ms(1000));
    assert_eq!(bar.outside().told, []);
    assert_eq!(today(&bar), "Today: 1 order, 1 of them without Claude");
}

#[test]
fn what_the_engine_knows_is_done_without_the_ai_too() {
    let mut bar = Bar::new();
    bar.set().knows = |_, _| Known { steps: vec![serde_json::json!({"type": "open"})], ..Known::default() };
    bar.said("Show me the Ads of May.");
    assert_eq!((today(&bar), bar.outside().did.len()), ("Today: 1 order, 1 of them without Claude", 1));
}

/// It had been asked early, and the sentence was over before it got it.
#[test]
fn an_order_that_was_on_its_way_counts_once() {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().look_takes = ms(60);
    bar.pause("What is this");
    bar.said("What is this?");
    bar.pass(ms(80));
    bar.think([saying("The sea. "), Thought::Done]);
    assert_eq!((today(&bar), bar.outside().told.len()), ("Today: 1 order", 1));
}

#[test]
fn says_in_a_quiet_moment_that_the_plan_is_nearly_full_and_saves_only_if_allowed() {
    let mut bar = Bar::new();
    bar.tell(News::Saving(Some(Saving::Never)));
    let in_an_hour = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 3600;
    bar.said("What is this?");
    let plan = vec![Window { hours: 5, used: 92.0, until: Some(in_an_hour) }];
    bar.think([Thought::Plan(plan), saying("The sea. "), Thought::Done]);
    assert_eq!(bar.outside().said, ["The sea."], "not into an answer");
    bar.tell(News::Silence);
    bar.rest();
    assert!(bar.outside().said[1].starts_with("Your Claude plan is 92 percent used"), "{:?}", bar.outside().said);
    assert!(!bar.outside().saves);
    bar.tell(News::Saving(Some(Saving::WhenNearlyFull)));
    assert!(bar.outside().saves);
    bar.tell(News::Saving(None));
    assert!(!bar.outside().saves, "there is no small model");
}
