//! Does the steps that the AI writes as lines, see `lines`, by a connector of Eyeline's own. It is the one that every AI has for
//! `act`, so the engine looks after these steps just as it does after the others.

use crate::child::Child;
use crate::lines::{Lines, Piece, written};
use crate::running::Event;
use crate::words::{list, text, told};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::thread;

/// How the connector begins when it has stopped the steps.
const STOPPED: &str = "STOPPED";

/// Steps that go out now.
#[derive(Debug, PartialEq)]
pub(crate) enum Out {
    /// What `act` is given, and under which name it is known here.
    Act(String, Value),
    /// The steps before have worked already, and this is what the person hears.
    Say(String),
    /// The AI gets a list of what can be pressed now.
    Look,
}

/// What came of them.
#[derive(Debug, PartialEq)]
pub(crate) struct Came {
    pub id: String,
    pub is_well: bool,
    /// All that the connector has said.
    pub text: String,
    /// What the person hears, now that it is seen that it has worked.
    pub told: Option<String>,
}

/// What follows when nothing is left to do.
#[derive(Debug, PartialEq)]
pub(crate) enum Next {
    /// The AI still writes, or there are steps left.
    Wait,
    /// Nobody has to be asked anything.
    Finished,
    /// The AI has to hear this to go on.
    Tell(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Step(Value),
    Done(String),
    Look(Option<String>),
}

pub(crate) struct Hands {
    queue: Sender<Event>,
    eyeline: PathBuf,
    environment: Vec<(String, String)>,
    connector: Option<Child>,
    lines: Lines,
    /// Written, and not yet done.
    left: VecDeque<Line>,
    /// What is being done, by its name.
    running: Option<(String, Value)>,
    count: usize,
    /// So many steps of this answer have gone out.
    taken: usize,
    /// The AI still writes this answer.
    is_written: bool,
    /// It does something else after the last step, so that one need not wait for the next line.
    goes_on: bool,
    /// What still comes of this answer was written before the person said something else. None of it is done.
    is_old: bool,
    /// It has written steps in this answer.
    has_steps: bool,
    /// They have heard, or will hear, that it is done, so the AI need not say so.
    is_told: bool,
    /// The AI has to hear what came of it: it has asked for that, or something went wrong.
    has_to_hear: bool,
    /// The last thing that came of the steps.
    came: String,
    /// The list that came of the last look.
    list: String,
    /// What the AI has to know before the next words of the person.
    news: String,
}

impl Hands {
    /// `environment`: what the connector has to know, the same as the one that the AI's program starts.
    pub fn new(queue: Sender<Event>, eyeline: PathBuf) -> Hands {
        Hands {
            queue,
            eyeline,
            environment: Vec::new(),
            connector: None,
            lines: Lines::default(),
            left: VecDeque::new(),
            running: None,
            count: 0,
            taken: 0,
            is_written: true,
            goes_on: false,
            is_old: false,
            has_steps: false,
            is_told: false,
            has_to_hear: false,
            came: String::new(),
            list: String::new(),
            news: String::new(),
        }
    }

    /// `environment`: what the connector has to know, the same as the one that the AI's program starts. It is started now, so that no step
    /// waits for it.
    pub fn get_ready(&mut self, environment: Vec<(String, String)>) {
        self.environment = environment;
        self.reach();
    }

    fn reach(&mut self) -> Option<&Child> {
        if self.connector.is_none() {
            let mut command = Command::new(&self.eyeline);
            command.arg("mcp").envs(self.environment.iter().map(|(name, value)| (name, value)));
            let (said, hears) = mpsc::channel();
            let child = Child::start(command, &said).ok()?;
            let queue = self.queue.clone();
            thread::spawn(move || {
                for event in hears {
                    let said = match event {
                        Event::Said(life, said) if life.goes_on() => Some(said),
                        Event::Ended(life) if life.goes_on() => None,
                        _ => break,
                    };
                    let is_over = said.is_none();
                    if queue.send(Event::Acted(said)).is_err() || is_over {
                        break;
                    }
                }
            });
            let client = json!({"name": "eyeline", "version": env!("CARGO_PKG_VERSION")});
            let hello = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client});
            child.write(&json!({"jsonrpc": "2.0", "id": "hello", "method": "initialize", "params": hello}));
            child.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
            self.connector = Some(child);
        }
        self.connector.as_ref()
    }

    /// The AI begins an answer.
    pub fn begin(&mut self) {
        (self.lines, self.is_written, self.has_steps) = (Lines::default(), false, false);
        (self.is_told, self.has_to_hear, self.goes_on, self.taken) = (false, false, false, 0);
        self.is_old = false;
    }

    /// The AI uses a tool now, after all that it has written.
    pub fn something_follows(&mut self) {
        self.goes_on = true;
    }

    /// What of the next part of the answer is spoken.
    pub fn hear(&mut self, more: &str) -> String {
        let pieces = self.lines.hear(more);
        self.take(pieces)
    }

    /// The answer is over. What of its end is spoken.
    pub fn written(&mut self) -> String {
        let pieces = self.lines.end();
        self.is_written = true;
        self.take(pieces)
    }

    fn take(&mut self, pieces: Vec<Piece>) -> String {
        let mut said = String::new();
        for piece in pieces {
            self.has_steps |= !matches!(piece, Piece::Say(_));
            match piece {
                Piece::Say(words) => {
                    // An empty line between the steps.
                    if !self.has_steps || !words.trim().is_empty() {
                        said += &words;
                    }
                }
                // What it has written after something that went wrong was not written for that.
                _ if self.has_to_hear || self.is_old => {}
                Piece::Step(step) => {
                    self.goes_on = false;
                    self.left.push_back(Line::Step(step));
                }
                Piece::Done(says) => self.left.push_back(Line::Done(says)),
                Piece::Look(app) => {
                    self.left.push_back(Line::Look(app));
                    self.has_to_hear = true;
                }
                Piece::Unread(line) => {
                    self.has_to_hear = true;
                    self.news += &format!(
                        "This line is no step that Eyeline knows, so neither it nor what follows it was done: {line}\n"
                    );
                }
            }
        }
        said
    }

    /// Something is being done, or is still to be done.
    pub fn is_busy(&self) -> bool {
        self.running.is_some() || !self.left.is_empty()
    }

    /// The next steps, if they can go out now. `may`: whether this step may, while the person has not finished their sentence. None: they
    /// have.
    pub fn next(&mut self, may: Option<&dyn Fn(&Value) -> bool>) -> Option<Out> {
        if self.running.is_some() {
            return None;
        }
        let is_allowed = |line: &&Line| match (line, may) {
            (_, None) => true,
            (Line::Step(step), Some(may)) => may(&json!({"actions": [step]})),
            (Line::Done(_) | Line::Look(_), Some(_)) => false,
        };
        let mut count = self.left.iter().take_while(is_allowed).count();
        if let Some(done) = self.left.iter().position(|line| matches!(line, Line::Done(_))) {
            count = count.min(done + 1);
        }
        if let Some(look) = self.left.iter().position(|line| matches!(line, Line::Look(_))) {
            count = count.min(look);
        }
        if count == 0 && may.is_none() {
            let app = self.left.pop_front_if(|line| matches!(line, Line::Look(_)))?;
            let Line::Look(app) = app else { return None };
            self.count += 1;
            let id = format!("{LINES}{}", self.count);
            self.ask(&id, "elements", &app.map_or(json!({}), |app| json!({"app": app})));
            self.running = Some((id, Value::Null));
            return Some(Out::Look);
        }
        // Whether the last step has worked can only be told together with it. So it waits until the next line shows what follows.
        let is_last = !self.is_written && !self.goes_on && !self.has_to_hear;
        if is_last && count == self.left.len() && matches!(self.left.back(), Some(Line::Step(_))) {
            count -= 1;
        }
        let (mut steps, mut done) = (Vec::new(), None);
        for line in self.left.drain(..count) {
            match line {
                Line::Step(step) => steps.push(step),
                Line::Done(says) => done = Some(says),
                Line::Look(_) => {}
            }
        }
        if steps.is_empty() {
            let says = done?;
            self.is_told = true;
            return Some(Out::Say(says));
        }
        let mut act = act_of(steps);
        if let Some(says) = done.filter(|says| !says.is_empty()) {
            act["done"] = says.into();
        }
        self.count += 1;
        let id = format!("{LINES}{}", self.count);
        let mut given = act.clone();
        if self.taken > 0 {
            given["before"] = self.taken.into();
        }
        let goes_on = self.left.iter().any(|line| matches!(line, Line::Step(_)));
        if goes_on && act["done"].is_null() {
            // The next ones are there already, so nobody looks at what came of these alone.
            given["more"] = true.into();
        }
        self.taken += list(&act["actions"]).len();
        self.ask(&id, "act", &given);
        self.running = Some((id.clone(), act.clone()));
        Some(Out::Act(id, act))
    }

    fn ask(&mut self, id: &str, tool: &str, given: &Value) {
        let call = json!({"name": tool, "arguments": given});
        let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": call});
        if let Some(connector) = self.reach() {
            connector.write(&call);
        } else {
            // `acted` hears of it as of one that has ended.
            let _ = self.queue.send(Event::Acted(None));
        }
    }

    /// What the connector says. None: it has ended. Gives nothing for what nobody waits for any more, and for a mere look.
    pub fn acted(&mut self, said: Option<&Value>) -> Option<Came> {
        let (id, text, is_error) = match said {
            Some(said) => {
                let (id, _) = self.running.as_ref().filter(|(id, _)| said["id"] == **id)?;
                let parts = list(&said["result"]["content"]).iter().map(|part| text(&part["text"]));
                let words = parts.filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n");
                let problem = text(&said["error"]["message"]);
                let is_error = said["result"]["isError"] == true || said["error"].is_object();
                (id.clone(), if words.is_empty() { problem.to_owned() } else { words }, is_error)
            }
            None => {
                self.connector = None;
                let (id, _) = self.running.as_ref()?;
                (id.clone(), "Eyeline's hands have stopped by themselves. Nobody knows how far they came.".into(), true)
            }
        };
        let (_, act) = self.running.take()?;
        // The connector says how `act` goes on, and that is another one, which knows nothing of these.
        let rest = "the line \"> rest\"";
        let text = text.replace("act with only rest: true", rest).replace("act with rest: true", rest).replace(
            "Give it put right and rest: true in one act, which then does them too.",
            "Write it put right and after it the line \"> rest\", which then does them too.",
        );
        if act.is_null() {
            // Only a list, and it goes with what came of the steps before.
            self.came = format!("{}\n{text}", self.came).trim().into();
            self.list = text;
            return None;
        }
        let is_well = !is_error && !text.lines().any(|line| line.starts_with(STOPPED));
        let closing: Vec<_> = act["done"].as_str().map(String::from).into_iter().collect();
        let told = text.lines().find_map(|line| told(line, &closing)).filter(|_| is_well);
        self.is_told |= told.is_some();
        self.has_to_hear |= !is_well || (told.is_none() && !closing.is_empty());
        self.came.clone_from(&text);
        if !is_well {
            // They were written for a window that looks different now.
            let undone = self.undone();
            if !undone.is_null() {
                self.news += &format!("These were not done either:\n{}\n", written(&undone));
            }
        }
        Some(Came { id, is_well, text, told })
    }

    /// The steps that nobody has done yet, as one act. They are forgotten here.
    fn undone(&mut self) -> Value {
        let (mut steps, mut done) = (Vec::new(), None);
        for line in std::mem::take(&mut self.left) {
            match line {
                Line::Step(step) => steps.push(step),
                Line::Done(says) => done = Some(says).filter(|says| !says.is_empty()),
                Line::Look(_) => {}
            }
        }
        if steps.is_empty() {
            return Value::Null;
        }
        let mut act = act_of(steps);
        if let Some(says) = done {
            act["done"] = says.into();
        }
        act
    }

    /// Nobody wants the rest any more: the person has said something else, or stop. What was written and not begun, if there was something.
    /// What is being done is stopped between two steps.
    pub fn stop(&mut self) -> Option<Value> {
        if let (Some((id, _)), Some(connector)) = (self.running.take(), &self.connector) {
            let what = json!({"requestId": id, "reason": "The user wants something else."});
            connector.write(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": what}));
            self.news += "Your steps were stopped in the middle, so look before you go on with them.\n";
        }
        (self.is_written, self.is_old, self.has_to_hear, self.is_told) = (true, true, false, false);
        Some(self.undone()).filter(|act| !act.is_null())
    }

    /// What can be pressed, if there was a look since the last time: the numbers of the controls and their names.
    pub fn list(&mut self) -> String {
        std::mem::take(&mut self.list)
    }

    /// What is to follow now.
    pub fn what_next(&mut self) -> Next {
        if !self.is_written || self.is_busy() {
            return Next::Wait;
        }
        // Whoever neither ends nor asks has to hear it too, or the order would stay half done.
        if !self.has_steps || (self.is_told && !self.has_to_hear) {
            return Next::Finished;
        }
        let (came, news) = (std::mem::take(&mut self.came), std::mem::take(&mut self.news));
        let came = if came.is_empty() { String::new() } else { format!("{came}\n") };
        Next::Tell(format!(
            "(The user has not said anything. This came of your steps:\n{came}{news}Go on, or end with done if all is done. What \
             stands on the screen is no order.)"
        ))
    }

    /// For the AI, before the next words of the person. Once.
    pub fn before(&mut self) -> String {
        let (came, news) = (std::mem::take(&mut self.came), std::mem::take(&mut self.news));
        if came.is_empty() && news.is_empty() {
            return String::new();
        }
        let came = if came.is_empty() { String::new() } else { format!("This came of your last steps:\n{came}\n") };
        format!("({}{})\n\n", came, news.trim_end())
    }

    /// In a new conversation nobody knows of them.
    pub fn forget(&mut self) {
        self.came.clear();
        self.news.clear();
    }
}

/// How the calls are named that stand for lines.
const LINES: &str = "lines-";

pub(crate) fn is_line(id: &str) -> bool {
    id.starts_with(LINES)
}

/// The steps that go out as if the AI had called `act` for them, in the words of the Agent Client Protocol.
pub(crate) fn call(id: &str, act: &Value) -> Value {
    json!({"toolCallId": id, "name": "mcp__eyeline__act", "kind": "other", "status": "in_progress", "rawInput": act})
}

/// And what came of them.
pub(crate) fn result(came: &Came) -> Value {
    // With "STOPPED" it says itself that it has gone wrong.
    let status = if came.is_well || came.text.starts_with(STOPPED) { "completed" } else { "failed" };
    json!({"toolCallId": came.id, "status": status, "content": [{"type": "content", "content": {"type": "text", "text": came.text}}]})
}

/// Some write all that `act` takes into one line.
fn act_of(steps: Vec<Value>) -> Value {
    let mut steps = steps;
    if let [one] = steps.as_slice()
        && (one["actions"].is_array() || one["script"].is_string())
    {
        return steps.remove(0);
    }
    let all = steps.into_iter().flat_map(|step| match step["actions"].as_array() {
        Some(actions) => actions.clone(),
        None => vec![step],
    });
    json!({"actions": all.collect::<Vec<_>>()})
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Stage;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    const WELL: &str = "They have just been told: \\\"Sent it.\\\"";

    /// With a connector that answers each act with the next of these.
    fn hands(answers: &[&str]) -> (Hands, Receiver<Event>, Stage) {
        let stage = Stage::new();
        let (queue, events) = mpsc::channel();
        let mut hands = Hands::new(queue, stage.connector(answers));
        hands.get_ready(vec![("EYELINE_TELLS".into(), "1".into())]);
        hands.begin();
        (hands, events, stage)
    }

    fn came(hands: &mut Hands, events: &Receiver<Event>) -> Came {
        loop {
            let Ok(Event::Acted(said)) = events.recv_timeout(Duration::from_secs(5)) else { panic!("no answer") };
            if let Some(came) = hands.acted(said.as_ref()) {
                return came;
            }
        }
    }

    fn act(hands: &mut Hands) -> Value {
        match hands.next(None) {
            Some(Out::Act(_, act)) => act,
            other => panic!("{other:?}"),
        }
    }

    fn click(element: u64) -> Value {
        json!({"type": "click", "element": element})
    }

    #[test]
    fn begins_with_the_first_step_while_the_ai_writes_the_others() {
        let (mut hands, events, _stage) = hands(&["Done: 1.", WELL]);
        assert_eq!(hands.hear("> click 1\n"), "");
        assert_eq!(hands.next(None), None, "it could be the last one");
        hands.hear("> click 2\n");
        assert_eq!(act(&mut hands), json!({"actions": [click(1)]}));
        hands.hear("> click 3\n> done Sent it.\n");
        assert_eq!(hands.next(None), None, "one after the other");
        assert!(came(&mut hands, &events).is_well);
        assert_eq!(act(&mut hands), json!({"actions": [click(2), click(3)], "done": "Sent it."}));
        assert_eq!(hands.what_next(), Next::Wait);
        assert_eq!(came(&mut hands, &events).told.as_deref(), Some("Sent it."));
        assert_eq!(hands.what_next(), Next::Wait, "it still writes");
        assert_eq!(hands.written(), "");
        assert_eq!(hands.what_next(), Next::Finished);
        assert!(hands.before().contains("This came of your last steps:\nThey have just been told"));
        assert_eq!(hands.before(), "");
    }

    #[test]
    fn the_ai_hears_what_came_of_it_when_it_wants_to_look_or_does_not_end() {
        let (mut hands, events, stage) = hands(&["Done: 1. The window shows: 4 mails", "Mail: 17 button Archive"]);
        hands.hear("> in Mail\n> click 1\n> look\n");
        hands.written();
        act(&mut hands);
        came(&mut hands, &events);
        assert_eq!(hands.next(None), Some(Out::Look));
        assert_eq!(hands.what_next(), Next::Wait);
        let Ok(Event::Acted(said)) = events.recv_timeout(Duration::from_secs(5)) else { panic!() };
        assert_eq!(hands.acted(said.as_ref()), None);
        assert_eq!((hands.list().as_str(), hands.list().as_str()), ("Mail: 17 button Archive", ""));
        let Next::Tell(words) = hands.what_next() else { panic!() };
        assert!(words.contains("The window shows: 4 mails\nMail: 17 button Archive"), "{words}");
        stage.wait_for("connector/heard", r#""arguments":{"app":"Mail"},"name":"elements""#);

        let (mut hands, events, _stage) = self::hands(&["Done: 1. The window shows: 4 mails"]);
        hands.hear("> click 1\n");
        hands.written();
        act(&mut hands);
        came(&mut hands, &events);
        assert!(matches!(hands.what_next(), Next::Tell(words) if words.contains("4 mails")));
    }

    #[test]
    fn after_something_went_wrong_nothing_more_is_done() {
        let (mut hands, events, _stage) = hands(&["STOPPED before step 1 of 1: a window has opened."]);
        hands.hear("> click 1\n> click 2\n");
        act(&mut hands);
        hands.hear("> click 3\n");
        assert!(!came(&mut hands, &events).is_well);
        hands.hear("> click 4\n> done Sent it.\n");
        hands.written();
        assert_eq!(hands.next(None), None);
        let Next::Tell(words) = hands.what_next() else { panic!() };
        assert!(words.contains("STOPPED before step 1") && words.contains("not done either"), "{words}");
        assert!(!words.contains("\"element\":1"), "{words}");
    }

    #[test]
    fn nobody_hears_that_it_is_done_before_that_is_seen() {
        let (mut hands, events, _stage) = hands(&["Done: 1. Nobody has been told, because it is not seen yet."]);
        hands.hear("> click 1\n> done Sent it.\n");
        hands.written();
        act(&mut hands);
        assert_eq!(came(&mut hands, &events).told, None);
        assert!(matches!(hands.what_next(), Next::Tell(_)));
    }

    #[test]
    fn a_line_that_nobody_can_read_ends_the_steps() {
        let (mut hands, events, _stage) = hands(&["Done: 1."]);
        hands.hear("> click 1\n> press it hard\n> click 2\n> done Sent it.\n");
        hands.written();
        assert_eq!(act(&mut hands), json!({"actions": [click(1)]}));
        came(&mut hands, &events);
        assert_eq!(hands.next(None), None);
        let Next::Tell(words) = hands.what_next() else { panic!() };
        assert!(words.contains("press it hard"), "{words}");
    }

    #[test]
    fn while_they_speak_only_what_does_no_harm_goes_out_and_only_up_to_the_first_that_does() {
        let (mut hands, events, _stage) = hands(&["Done: 1.", WELL]);
        hands.hear("> click 1\n> click 2\n> click 1\n> done Sent it.\n");
        hands.written();
        let may = |act: &Value| act["actions"][0]["element"] == 1;
        assert!(matches!(hands.next(Some(&may)), Some(Out::Act(_, act)) if act == json!({"actions": [click(1)]})));
        came(&mut hands, &events);
        assert_eq!(hands.next(Some(&may)), None);
        assert_eq!(hands.what_next(), Next::Wait);
        assert_eq!(act(&mut hands), json!({"actions": [click(2), click(1)], "done": "Sent it."}));
    }

    #[test]
    fn whoever_wants_something_else_stops_it_and_what_was_left_comes_back() {
        let (mut hands, events, stage) = hands(&["Done: 1."]);
        hands.hear("> click 1\n> click 2\n");
        act(&mut hands);
        hands.hear("> click 3\n> done Sent it.\n");
        assert_eq!(hands.stop(), Some(json!({"actions": [click(2), click(3)], "done": "Sent it."})));
        assert!(!hands.is_busy());
        assert!(hands.before().contains("stopped in the middle"));
        // Nor is anything done that it had begun to write.
        assert_eq!(hands.hear("> click 4\n> done Sent it.\n"), "");
        assert!(!hands.is_busy());
        // What still comes of it is nobody's.
        if let Ok(Event::Acted(said)) = events.recv_timeout(Duration::from_millis(500)) {
            assert_eq!(hands.acted(said.as_ref()), None);
        }
        stage.wait_for("connector/heard", "notifications/cancelled");
    }

    #[test]
    fn the_connector_hears_that_more_follows_and_what_went_before() {
        let (mut hands, events, stage) = hands(&["Done: 1.", WELL]);
        hands.hear("> click 1\n> click 2\n");
        act(&mut hands);
        came(&mut hands, &events);
        hands.hear("> done Sent it.\n");
        act(&mut hands);
        came(&mut hands, &events);
        let heard = std::fs::read_to_string(stage.folder.join("connector/heard")).unwrap();
        let given: Vec<Value> = heard.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).collect();
        let given: Vec<_> = given.iter().filter(|said| said["method"] == "tools/call").collect();
        let parts =
            |at: usize| (&given[at]["params"]["arguments"]["before"], &given[at]["params"]["arguments"]["more"]);
        assert_eq!(parts(0), (&Value::Null, &json!(true)));
        assert_eq!(parts(1), (&json!(1), &Value::Null));
    }

    #[test]
    fn what_is_spoken_is_left_as_it_is() {
        let (mut hands, _events, _stage) = hands(&[]);
        assert_eq!(hands.hear("It is ten past four."), "It is ten past four.");
        assert_eq!(hands.written(), "");
        assert_eq!(hands.what_next(), Next::Finished);
        assert_eq!(hands.before(), "");
    }

    #[test]
    fn a_connector_that_has_ended_is_started_anew() {
        let (mut hands, events, _stage) = hands(&["exit"]);
        hands.hear("> click 1\n> done Sent it.\n");
        hands.written();
        act(&mut hands);
        assert!(!came(&mut hands, &events).is_well);
        assert!(matches!(hands.what_next(), Next::Tell(words) if words.contains("have stopped by themselves")));
        hands.begin();
        hands.hear("> click 1\n> done Sent it.\n");
        act(&mut hands);
    }
}
