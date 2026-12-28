//! "Open the bills and click on May": the bills are open before the sentence is over. The same as `MeanwhileTests.swift`.

use super::fakes::*;
use crate::{Deed, Known, Mode};
use serde_json::json;

fn step(name: &str, rest: &str) -> Known {
    let (doing, done) = (format!("Opening {name}"), format!("opened {name}"));
    Known { steps: vec![json!({"type": "open", "path": name})], doing, done, rest: rest.into(), ..Known::default() }
}

fn did(name: &str) -> Deed {
    Deed::Steps(step(name, "").steps)
}

fn bar() -> Bar {
    let mut bar = Bar::new();
    bar.set().can_hold = true;
    bar.set().clear =
        |text| if text == "open the bills and click on" { step("Bills", "click on") } else { Known::default() };
    bar.set().knows = |text, is_over| {
        if is_over && text.starts_with("click on May now") { step("May", "") } else { Known::default() }
    };
    bar
}

impl Bar {
    fn says(&mut self, parts: &[&str]) {
        for part in parts {
            self.words(part);
            self.pass(ms(200));
        }
    }

    fn done(&self) -> Vec<Deed> {
        self.outside().did.clone()
    }

    fn asked(&self) -> Vec<String> {
        self.outside().about_orders.clone()
    }
}

#[test]
fn a_step_is_done_while_they_say_the_next_one() {
    let mut bar = bar();
    bar.says(&["open the bills", "open the bills and click on", "open the bills and click on May"]);
    assert_eq!(
        (bar.done(), bar.talk.state().doing.as_str()),
        (vec![did("Bills")], "Opening Bills"),
        "they still speak"
    );
    bar.said("Open the bills and click on May now.");
    bar.pass(ms(200));
    assert_eq!(bar.done(), [did("Bills"), did("May")]);
    assert_eq!(bar.asked(), ["clear: open the bills and click on", "over: click on May now."]);
    assert!(bar.outside().told.is_empty());
    assert_eq!(bar.talk.state().mode, Mode::Listening);
}

#[test]
fn only_words_that_were_heard_twice_count() {
    let mut bar = bar();
    bar.says(&["open the pills", "open the bills and click on"]);
    assert!(bar.asked().is_empty() && bar.done().is_empty());
    bar.says(&["open the bills and click on", "open the bills and click on"]);
    assert_eq!((bar.asked(), bar.done().len()), (vec!["clear: open the bills and click on".into()], 1), "asked once");
}

/// At the end the recogniser finds one more word at the beginning, and nothing is done twice or left out.
#[test]
fn the_words_may_still_change() {
    for said in ["Okay, open the bills and click on May now.", "Open bills and click on May now."] {
        let mut bar = bar();
        bar.says(&["open the bills and click on", "open the bills and click on May"]);
        bar.said(said);
        bar.pass(ms(200));
        assert_eq!(bar.done(), [did("Bills"), did("May")], "{said}");
        assert_eq!(bar.asked().last().unwrap(), "over: click on May now.");
    }
}

#[test]
fn okay_and_ok_are_the_same_word() {
    let mut bar = bar();
    bar.set().clear = |text| if text.starts_with("Ok, open") { step("Bills", "click on") } else { Known::default() };
    bar.says(&["Okay, open the bills and click on", "Ok, open the bills and click on May"]);
    assert_eq!(bar.done(), [did("Bills")]);
}

#[test]
fn an_app_opens_too() {
    let mut bar = Bar::new();
    bar.says(&["open Slack and write", "open Slack and write to the", "open Slack and write to the team"]);
    assert_eq!(bar.done(), [Deed::OpenApp("Slack".into())]);
    bar.said("Open Slack and write to the team that I am late.");
    bar.pass(ms(400));
    assert_eq!((bar.done().len(), bar.outside().told.len()), (1, 1));
}

#[test]
fn what_is_no_order_waits_for_the_end() {
    let mut bar = bar();
    let begin = "she wants to open the bills and";
    bar.says(&[begin, &format!("{begin} click on"), &format!("{begin} click on May")]);
    assert!(bar.asked().is_empty() && bar.done().is_empty());
}

/// They pause before the engine has answered. Then the whole sentence is asked about, and nothing is done twice.
#[test]
fn a_late_answer_is_not_taken() {
    let mut bar = bar();
    bar.set().knowing_takes = ms(250);
    bar.words("open the bills and click on");
    bar.words("open the bills and click on May");
    bar.pass(ms(50));
    bar.pause("open the bills and click on May");
    bar.pass(ms(600));
    assert!(bar.done().is_empty(), "{:?}", bar.done());
}

#[test]
fn a_stop_while_they_speak_stops_it_too() {
    let mut bar = bar();
    bar.set().act_takes = ms(80);
    bar.words("open the bills and click on");
    bar.words("open the bills and click on May");
    bar.words("stop");
    bar.said("Stop.");
    bar.pass(ms(300));
    assert_eq!(bar.done().len(), 1);
    assert!(bar.talk.state().doing.is_empty() && !bar.asked().iter().any(|asked| asked.starts_with("over")));
}
