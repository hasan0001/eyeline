//! An act that the AI had ready and that nobody carried out, because the person began to speak just then. The AI needed seconds to write
//! it, and would need them once more to write the same again. So it can say "carry out what was left" instead, and the connector finds
//! the act in this file. What was stopped in the middle the connector knows itself.

use crate::words::{self, wants_rest};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The connector finds the file by this variable.
pub(crate) const VARIABLE: &str = "EYELINE_REST";
/// The connector does none that is older than three minutes, and the AI needs a moment until it asks for it.
const KEPT: Duration = Duration::from_secs(150);
/// What Antigravity lets its AI say about each call. No tool takes that, and the connector would refuse the whole act for it.
const ABOUT_THE_CALL: [&str; 2] = ["toolSummary", "toolAction"];

pub(crate) struct Rest {
    file: PathBuf,
    /// How many steps the act has that the AI has not heard of yet. 0: nobody knows.
    news: Option<usize>,
    /// How many the one in the file has, and since when it has been there.
    steps: usize,
    at: SystemTime,
    /// One is in the file, unless the connector has taken it.
    holds: bool,
    /// More than one was ready, so there is nothing to tell.
    are_several: bool,
    /// It has a place in the picture of the whole screen, and that looks different since the AI has written it.
    is_on_screen: bool,
    is_elsewhere: bool,
    /// What it wanted to say when its last acts were done.
    closings: VecDeque<String>,
}

impl Rest {
    /// `folder`: where the AI works.
    pub fn new(folder: &Path) -> Rest {
        let mut rest = Rest {
            file: folder.join("rest.json"),
            news: None,
            steps: 0,
            at: SystemTime::now(),
            holds: false,
            are_several: false,
            is_on_screen: false,
            is_elsewhere: false,
            closings: VecDeque::new(),
        };
        rest.forget();
        rest
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The person has said something, and the screen has changed since the last picture of it or not. Its places may lie on something
    /// else then, and the engine goes by the newest picture. That of a single window stays as it was when the AI wrote the act.
    pub fn hears(&mut self, screen_has_changed: bool) {
        self.is_elsewhere = screen_has_changed || (self.is_elsewhere && self.is_there());
    }

    /// These were ready. Of several nobody can say which one is meant, and to do only the last would leave something out.
    pub fn keep(&mut self, acts: &[Value]) {
        let [act] = acts else {
            if !acts.is_empty() {
                self.give_up(acts);
                self.are_several = true;
            }
            return;
        };
        self.remember(act);
        // One that comes before the AI has heard of the other is from the same answer.
        if self.are_several || self.news.is_some() {
            self.give_up(acts);
            self.are_several = true;
            return;
        }
        if words::wants_only_rest(act) {
            // That was not carried out either, and is still where it was. What was stopped in the middle only the connector knows.
            if !self.is_there() {
                (self.at, self.steps) = (SystemTime::now(), 0);
            }
            self.news = Some(self.steps);
            return;
        }
        // Some steps before the rest. To those that the connector knows it adds them itself, but in the file is room for one act only.
        if wants_rest(act) && self.file.exists() {
            return self.give_up(acts);
        }
        self.is_on_screen = words::goes_to_the_screen(act);
        self.at = SystemTime::now();
        let at = self.at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        self.steps = if wants_rest(act) { 0 } else { words::count(act) };
        let mut args = act.clone();
        if let Some(args) = args.as_object_mut() {
            args.retain(|name, _| !ABOUT_THE_CALL.contains(&name.as_str()));
        }
        if self.write(&json!({"args": args, "at": at})).is_err() {
            // The one before it lies there still, and nobody means that one.
            let _ = fs::remove_file(self.file.with_extension("new"));
            return self.forget();
        }
        (self.holds, self.news) = (true, Some(self.steps));
    }

    /// The person goes on speaking, and the words that told of it are taken back. So the next ones have to tell it.
    /// `acts`: these were ready by now. Nobody wants them, and the one before is old then, unless they only wished for that one.
    pub fn is_interrupted(&mut self, acts: &[Value]) {
        if !acts.iter().all(words::wants_only_rest) {
            self.give_up(acts);
        } else if self.is_there() {
            self.news = Some(self.steps);
        } else if !acts.is_empty() {
            // What was stopped in the middle only the connector knows.
            (self.at, self.steps, self.news) = (SystemTime::now(), 0, Some(0));
        }
    }

    /// The AI does this now.
    pub fn goes_out(&mut self, act: &Value) {
        self.remember(act);
        // Whatever was ready before that is old now.
        if !wants_rest(act) {
            self.is_old();
        }
        // Else it would hear later that this has not been done.
        self.news = None;
    }

    /// What it may have told the person when this act is done: its own words for that, or those of the one that it goes on with.
    pub fn closings(&mut self, act: &Value) -> Vec<String> {
        self.remember(act);
        match words::done(act) {
            Some(words) => vec![words],
            None if wants_rest(act) => self.closings.iter().cloned().collect(),
            None => Vec::new(),
        }
    }

    fn remember(&mut self, act: &Value) {
        if let Some(words) = words::done(act).filter(|words| !self.closings.contains(words)) {
            self.closings.push_front(words);
            self.closings.truncate(8);
        }
    }

    /// The AI does not know any more what it was.
    pub fn forget(&mut self) {
        let _ = fs::remove_file(&self.file);
        (self.news, self.steps, self.holds, self.is_on_screen) = (None, 0, false, false);
    }

    /// Something was ready and may still be done. A new conversation would know nothing of it.
    pub fn is_waiting(&self) -> bool {
        (self.is_there() || self.news.is_some()) && self.at.elapsed().is_ok_and(|age| age <= KEPT)
    }

    fn is_there(&self) -> bool {
        self.holds && self.file.exists()
    }

    /// Nobody does the one in the file any more: the AI has done something else since, or they have said stop.
    pub fn is_old(&mut self) {
        if self.is_there() {
            self.bury(self.at);
        }
        self.news = None;
    }

    /// Nobody does these any more. If they were to go on with what the connector has stopped, that is still what is left.
    fn give_up(&mut self, acts: &[Value]) {
        let went_on = self.news.is_some() || acts.iter().any(wants_rest);
        if self.is_there() || !went_on {
            self.bury(SystemTime::now());
        }
        self.news = None;
    }

    /// An act that was ready at that time is old now, and so is all that the connector had stopped before it. The connector never heard
    /// of that act and would go on with the older one, so it finds one without steps.
    fn bury(&mut self, at: SystemTime) {
        self.forget();
        let at = at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        let _ = self.write(&json!({"args": {}, "at": at}));
    }

    /// For the AI, before the next words of the person. Once.
    pub fn before(&mut self) -> String {
        self.are_several = false;
        if self.at.elapsed().is_ok_and(|age| age > KEPT) || (self.is_elsewhere && self.is_on_screen) {
            self.is_old();
        }
        let what = match self.news.take() {
            None => return String::new(),
            Some(0) => "Your last act".into(),
            Some(1) => "Your last act with 1 step".into(),
            Some(steps) => format!("Your last act with {steps} steps"),
        };
        format!(
            "({what} has not been done. If it still fits, act with rest: true does it, and you need not write it again.)\n\n"
        )
    }

    /// Nobody else on this computer may read it, and nobody ever reads half of it.
    fn write(&self, act: &Value) -> std::io::Result<()> {
        let new = self.file.with_extension("new");
        let mut open = fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        open.open(&new)?.write_all(act.to_string().as_bytes())?;
        fs::rename(&new, &self.file)
    }
}

impl Drop for Rest {
    fn drop(&mut self) {
        self.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_act_is_kept_for_the_connector_and_told_once() {
        let folder = std::env::temp_dir().join(format!("eye-mind-rest-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut rest = Rest::new(&folder);
        assert_eq!(rest.before(), "");
        let act =
            json!({"actions": [{"type": "type", "text": "4"}, {"type": "type", "text": "7"}], "done": "Filled in."});
        rest.keep(std::slice::from_ref(&act));
        let kept: Value = serde_json::from_slice(&fs::read(rest.file()).unwrap()).unwrap();
        assert_eq!(kept["args"], act);
        assert!(kept["at"].as_u64().unwrap() > 1_700_000_000);
        #[cfg(unix)]
        {
            let mode = std::os::unix::fs::MetadataExt::mode(&fs::metadata(rest.file()).unwrap());
            assert_eq!(mode & 0o077, 0, "nobody else may read it");
        }
        assert!(rest.before().starts_with("(Your last act with 2 steps has not been done."));
        assert_eq!(rest.before(), "");
        // It wanted just that, and they spoke again.
        rest.keep(&[json!({"rest": true})]);
        assert!(rest.before().contains("2 steps"));
        assert!(rest.file().exists());
        rest.is_interrupted(&[]);
        assert!(rest.before().contains("2 steps"), "they have not heard it");
        rest.is_interrupted(&[json!({"rest": true})]);
        assert!(rest.before().contains("2 steps"), "it wanted just that");
        rest.keep(&[act.clone(), act.clone()]);
        rest.is_interrupted(&[]);
        assert_eq!((rest.before(), self::kept(&rest)), (String::new(), None), "nobody knows which one is meant");
        rest.keep(&[json!({"rest": true})]);
        assert!(rest.before().starts_with("(Your last act has not been done."), "the connector knows what it stopped");
        rest.keep(&[act]);
        let file = rest.file().to_owned();
        drop(rest);
        assert!(!file.exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    fn with(name: &str, check: impl FnOnce(&mut Rest)) {
        let folder = std::env::temp_dir().join(format!("eye-mind-rest-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        check(&mut Rest::new(&folder));
        fs::remove_dir_all(&folder).unwrap();
    }

    fn kept(rest: &Rest) -> Option<Value> {
        let args =
            fs::read(rest.file()).ok().map(|kept| serde_json::from_slice::<Value>(&kept).unwrap()["args"].take());
        args.filter(|args| *args != json!({}))
    }

    fn fills(count: usize) -> Value {
        json!({"actions": vec![json!({"type": "type", "text": "4"}); count]})
    }

    /// The connector says "act has no argument toolSummary" then, and nothing of the rest is ever done.
    #[test]
    fn what_the_ai_says_about_its_call_is_no_part_of_it() {
        with("about", |rest| {
            let mut act = fills(2);
            act["toolSummary"] = "Fill in the last row".into();
            rest.keep(&[act]);
            assert_eq!(kept(rest), Some(fills(2)));
        });
    }

    /// The connector does none that is older, so the AI would lose a step with it.
    #[test]
    fn nobody_hears_of_one_that_is_old() {
        with("old", |rest| {
            rest.keep(&[fills(3)]);
            assert!(rest.before().contains("3 steps"));
            rest.at -= Duration::from_secs(170);
            rest.is_interrupted(&[]);
            assert_eq!((rest.before(), kept(rest)), (String::new(), None));
            rest.keep(&[json!({"rest": true})]);
            assert!(rest.before().starts_with("(Your last act has not"), "that one is new");
        });
    }

    /// They go on with their sentence, or say stop, while something was ready.
    #[test]
    fn only_another_act_makes_the_one_before_it_old() {
        with("interrupted", |rest| {
            rest.is_interrupted(&[json!({"rest": true})]);
            assert!(rest.before().starts_with("(Your last act has not"), "the connector knows what it stopped");
            rest.keep(&[fills(3)]);
            rest.before();
            rest.is_interrupted(&[fills(1)]);
            assert_eq!((rest.before(), kept(rest)), (String::new(), None));
            rest.keep(&[fills(3)]);
            rest.is_old();
            assert_eq!((rest.before(), kept(rest)), (String::new(), None), "they said stop");
        });
    }

    /// The connector has stopped one, and the AI has written another one instead, of which only this here knows. When nobody does that
    /// either, the connector must not go on with the older one.
    #[test]
    fn a_newer_one_that_is_given_up_takes_the_older_one_of_the_connector_with_it() {
        let says_so = |rest: &Rest| rest.file().exists() && kept(rest).is_none();
        with("newer", |rest| {
            rest.keep(&[fills(3)]);
            rest.before();
            rest.goes_out(&fills(1));
            assert!(says_so(rest), "a step of its own came first");
            rest.keep(&[fills(3), fills(2)]);
            assert!(says_so(rest), "two were ready");
            rest.forget();
            rest.is_interrupted(&[fills(3)]);
            assert!(says_so(rest), "they said stop");
            // Nothing new was written here, so the connector knows best what is left.
            let mut puts_right = fills(1);
            puts_right["rest"] = true.into();
            for wants in [json!({"rest": true}), puts_right] {
                rest.forget();
                rest.keep(std::slice::from_ref(&wants));
                rest.keep(&[fills(1)]);
                rest.forget();
                rest.is_interrupted(&[wants]);
                rest.goes_out(&fills(1));
                assert!(!rest.file().exists());
            }
        });
    }

    /// It was to put one step right, and then the rest. Without that step the rest would be done as if nothing had been wrong.
    #[test]
    fn what_was_to_be_done_before_the_rest_is_not_left_out() {
        with("before", |rest| {
            let mut puts_right = fills(1);
            puts_right["rest"] = true.into();
            rest.keep(&[puts_right.clone()]);
            assert_eq!(kept(rest), Some(puts_right.clone()), "the connector puts the two together");
            assert!(rest.before().starts_with("(Your last act has not"));
            rest.keep(&[fills(5)]);
            rest.before();
            rest.keep(&[puts_right]);
            assert_eq!((rest.before(), kept(rest)), (String::new(), None), "two do not fit into the file");
        });
    }

    /// The engine compares the screen with the newest picture, which came with their words. So the steps went to the places of the old one.
    #[test]
    fn places_on_a_screen_that_has_changed_since_are_not_offered() {
        with("places", |rest| {
            let act = |more: Value| json!({"window": more, "actions": [{"type": "type", "x": 1, "y": 2, "text": "4"}]});
            for (window, has_changed, is_offered) in
                [(Value::Null, true, false), (Value::Null, false, true), (json!(812), true, true)]
            {
                // They speak, and it hears of it with this message or, where the act is broken off later, with the next one.
                for comes_late in [false, true] {
                    rest.hears(has_changed);
                    rest.keep(&[act(window.clone())]);
                    if comes_late {
                        rest.hears(false);
                    }
                    assert_eq!(!rest.before().is_empty(), is_offered, "{window} {has_changed} {comes_late}");
                    assert_eq!(kept(rest).is_some(), is_offered);
                    rest.forget();
                }
            }
            rest.keep(&[fills(2)]);
            rest.hears(true);
            assert!(rest.before().contains("2 steps"), "these have no place");
        });
    }

    /// Else the one before it is done for it.
    #[test]
    fn one_that_finds_no_room_on_the_disk_leaves_no_older_one_there() {
        with("full", |rest| {
            rest.keep(&[fills(5)]);
            rest.before();
            // As when nothing can be written there.
            fs::create_dir(rest.file().with_extension("new")).unwrap();
            rest.keep(&[fills(2)]);
            assert_eq!(kept(rest), None);
            rest.is_interrupted(&[]);
            assert_eq!(rest.before(), "");
        });
    }

    #[test]
    fn a_second_one_of_the_same_answer_takes_nothing_for_itself() {
        with("second", |rest| {
            rest.keep(&[fills(2)]);
            rest.keep(&[fills(3)]);
            rest.keep(&[fills(4)]);
            assert_eq!((rest.before(), kept(rest)), (String::new(), None));
            rest.keep(&[fills(5)]);
            assert!(rest.before().contains("5 steps"), "that is from the next answer");
        });
    }

    #[test]
    fn the_rest_is_known_however_it_is_written() {
        with("written", |rest| {
            for wants in [
                json!({"rest": true}),
                json!({"rest": "true"}),
                json!({"actions": [{"type": "rest"}]}),
                json!({"actions": [{"rest": true}], "toolSummary": "Go on"}),
            ] {
                rest.keep(&[fills(2)]);
                rest.before();
                rest.goes_out(&wants);
                assert_eq!(kept(rest), Some(fills(2)), "the connector has to find it: {wants}");
                rest.keep(std::slice::from_ref(&wants));
                assert!(rest.before().contains("2 steps"), "{wants}");
            }
            rest.goes_out(&json!({"rest": false, "actions": [{"type": "click"}]}));
            assert_eq!(kept(rest), None);
        });
    }
}
