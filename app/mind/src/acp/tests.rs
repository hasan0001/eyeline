//! Against a stand-in that plays what such programs say, in the words of the protocol's own description and, where it is
//! named, of the program's source.

use super::*;
use crate::briefing::{AT_ONCE, NOTE_NOW, as_said};
use crate::testing::*;
use parts::Thought::{AskedNoMore, Done, Ready};

/// How it opens a conversation, with what it can do and what a session offers.
fn hello(can: Value, session: Value) -> String {
    let mut session = session;
    session["sessionId"] = json!("S");
    let hello = json!({"protocolVersion": 1, "agentCapabilities": can});
    format!(
        "< initialize\n> {{\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{hello}}}\n\
         < session/new\n> {{\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{session}}}\n"
    )
}

fn usual() -> String {
    hello(json!({"promptCapabilities": {"image": true}}), json!({}))
}

fn update(what: Value) -> String {
    format!(
        "> {}\n",
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S", "update": what}})
    )
}

fn chunk(words: &str) -> String {
    update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": words}}))
}

fn call(id: &str, mut what: Value) -> String {
    what["sessionUpdate"] = json!("tool_call");
    what["toolCallId"] = json!(id);
    update(what)
}

fn done(id: &str) -> String {
    update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"}))
}

/// It asks whether it may do `what`.
fn may(request: u64, id: &str, mut what: Value) -> String {
    what["toolCallId"] = json!(id);
    let options = json!([
        {"optionId": "always", "name": "Always", "kind": "allow_always"},
        {"optionId": "once", "name": "Yes", "kind": "allow_once"},
        {"optionId": "no", "name": "No", "kind": "reject_once"},
    ]);
    let what = json!({"sessionId": "S", "toolCall": what, "options": options});
    let line = json!({"jsonrpc": "2.0", "id": request, "method": "session/request_permission", "params": what});
    format!("> {line}\n")
}

/// The answer to the last thing that it was asked, or to the one with this number.
fn over(id: &str, reason: &str) -> String {
    format!("> {{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"stopReason\":\"{reason}\"}}}}\n")
}

fn act(count: usize) -> Value {
    let actions = vec![json!({"type": "click", "x": 1, "y": 2}); count];
    json!({"title": "act", "name": "eyeline_act", "kind": "other", "rawInput": {"actions": actions}})
}

fn stage_of(agent: Agent, model: &str, recording: &str) -> Stage {
    let mut stage = Stage::new();
    let program = stage.plays(recording.trim_end());
    let mut setup = stage.setup();
    setup.model = model.into();
    stage.begin(move |queue, tell| Acp::new(queue, tell, setup, Places::all(), agent, Some(program)));
    stage
}

fn some_agent() -> Agent {
    agents::with("program:some-agent").unwrap()
}

/// What comes after the conversation has begun.
fn stage(recording: &str) -> Stage {
    stage_of(some_agent(), "", &(usual() + recording))
}

/// What it was told, message by message, without the pictures.
fn told(stage: &Stage, count: usize) -> Vec<Vec<String>> {
    let words = |prompt: &Value| {
        list(&prompt["prompt"]).iter().filter_map(|part| Some(as_said(part["text"].as_str()?))).collect()
    };
    stage.asked("session/prompt", count).iter().map(words).collect()
}

/// The answers to what it wanted to do: "7 once".
fn answers(stage: &Stage) -> Vec<String> {
    let all = stage.heard();
    let all = all.iter().filter(|line| line["result"]["outcome"].is_object()).map(|line| {
        let outcome = &line["result"]["outcome"];
        format!("{} {}", line["id"], outcome["optionId"].as_str().unwrap_or(text(&outcome["outcome"])))
    });
    all.collect()
}

#[test]
fn says_what_it_says_and_does() {
    let mut agent = stage(
        &("< session/prompt\n".to_owned()
            + &update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Hm."}}))
            + &chunk("Opening")
            + &chunk(" it.")
            + &call("c1", json!({"title": "Read", "kind": "read", "status": "pending"}))
            + &done("c1")
            + &call("c2", json!({"title": "ls", "kind": "execute", "status": "pending"}))
            + &chunk("Done.")
            + &over("ID", "end_turn")),
    );
    agent.start();
    agent.order(Order::Tell { text: "Open it.".into(), picture: Some("AQID".into()) });
    let said = [
        saying("Opening"),
        saying(" it."),
        doing("Reading a file"),
        doing("Running a command"),
        saying(" "),
        saying("Done."),
        Done,
    ];
    assert_eq!(agent.until(&Done), said);
    let prompt = &agent.asked("session/prompt", 1)[0];
    assert_eq!(prompt["sessionId"], "S");
    let parts = list(&prompt["prompt"]);
    assert!(text(&parts[0]["text"]).starts_with("You are Eyeline"));
    assert_eq!(parts[1], json!({"type": "image", "mimeType": "image/jpeg", "data": "AQID"}));
    assert_eq!(parts[2]["text"], format!("Open it.{AT_ONCE}"));
}

#[test]
fn opens_a_conversation_with_eyelines_eyes_and_hands() {
    let mut agent = stage("< session/prompt\n");
    agent.start();
    let hello = &agent.asked("initialize", 1)[0];
    assert_eq!((&hello["protocolVersion"], &hello["clientInfo"]["name"]), (&json!(1), &json!("eyeline")));
    let session = &agent.asked("session/new", 1)[0];
    assert_eq!(session["cwd"], agent.folder.join("work").to_str().unwrap());
    let server = json!({"name": "eyeline", "command": "/Apps/eyeline", "args": ["mcp"],
        "env": [{"name": "EYELINE_WAITS", "value": agent.folder.join("work/watch")}, {"name": "EYELINE_SEES", "value": "1"}]});
    assert_eq!(session["mcpServers"], json!([server]));
    assert!(session["systemPrompt"].is_null() && session["additionalDirectories"].is_null());
}

#[test]
fn gives_the_instructions_where_the_program_has_a_place_for_them() {
    let can = json!({"promptCapabilities": {"image": true}, "sessionCapabilities": {"systemPrompt": {}, "additionalDirectories": {}}});
    let mut agent = stage_of(some_agent(), "", &(hello(can, json!({})) + "< session/prompt\n"));
    agent.start();
    agent.tell("Hello.");
    let session = &agent.asked("session/new", 1)[0];
    assert_eq!(session["systemPrompt"]["mode"], "append");
    assert!(text(&session["systemPrompt"]["content"][0]["text"]).starts_with("You are Eyeline"));
    assert_eq!(session["additionalDirectories"], json!([agent.memory]));
    assert_eq!(told(&agent, 1), [["Hello."]]);
}

#[test]
fn one_that_takes_no_pictures_looks_for_itself() {
    let mut agent = stage_of(some_agent(), "", &(hello(json!({}), json!({})) + "< session/prompt\n"));
    agent.start();
    agent.order(Order::Tell { text: "What is this?".into(), picture: Some("AQID".into()) });
    let prompt = &agent.asked("session/prompt", 1)[0]["prompt"];
    assert!(list(prompt).iter().all(|part| part["type"] == "text"));
    assert!(text(&prompt[0]["text"]).contains(BLIND));
    assert_eq!(agent.asked("session/new", 1)[0]["mcpServers"][0]["env"][0]["name"], "EYELINE_WAITS");
    assert!(agent.asked("session/new", 1)[0]["mcpServers"][0]["env"][1].is_null(), "it is not shown the screen");
}

/// How each program names Eyeline's tools, from its source or its documentation.
#[test]
fn eyelines_own_tools_need_no_question() {
    let gemini = |tool: &str| json!({"_meta": {"gemini-cli": {"mcp": {"server_name": "eyeline", "tool_name": tool}}}});
    let goose = |tool: &str| json!({"_meta": {"goose": {"toolCall": {"extensionName": "eyeline", "toolName": tool}}}});
    for (agent, look, act) in [
        ("opencode", json!({"name": "eyeline_look"}), json!({"name": "eyeline_act"})),
        ("gemini", gemini("look"), gemini("act")),
        ("goose", goose("look"), goose("act")),
        ("goose", goose("eyeline__look"), goose("eyeline__act")),
        (
            "qwen",
            json!({"_meta": {"toolName": "mcp__eyeline__look"}}),
            json!({"_meta": {"toolName": "mcp__eyeline__act"}}),
        ),
        ("kimi", json!({"title": "mcp__eyeline__look"}), json!({"title": "mcp__eyeline__act"})),
    ] {
        let recording = usual()
            + "< session/prompt\n"
            + &call("c1", look)
            // Goose says only on the call what it is, not when it asks.
            + &may(7, "c1", json!({}))
            + "< once\n"
            + &may(8, "c2", act)
            + "< once\n"
            + &over("3", "end_turn");
        let mut stage = stage_of(agents::with(agent).unwrap(), "", &recording);
        stage.start();
        stage.tell("Go.");
        assert_eq!(stage.until(&Done), [doing("Looking at the screen"), doing("Using the mouse"), Done], "{agent}");
    }
}

#[test]
fn a_name_that_the_ai_could_have_written_is_not_believed() {
    let recording =
        "< session/prompt\n".to_owned() + &may(7, "c1", json!({"title": "mcp__eyeline__act", "kind": "other"}));
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Go.");
    let question = asks("7", "Use a tool: mcp__eyeline__act");
    assert_eq!(agent.until(&question), [doing("Working"), question]);
}

#[test]
fn asks_and_hears_the_answer() {
    let command =
        json!({"title": "mkdir", "kind": "execute", "rawInput": {"command": "mkdir blue", "description": "Make it"}});
    for (allow, option) in [(true, "once"), (false, "no")] {
        let recording = "< session/prompt\n".to_owned()
            + &may(0, "c1", command.clone())
            + &format!("< {option}\n")
            + &over("3", "end_turn");
        let mut agent = stage(&recording);
        agent.start();
        agent.tell("Make a folder.");
        let question = asks("0", "Run a command (Make it): mkdir blue");
        assert_eq!(agent.until(&question), [doing("Running a command"), question]);
        agent.answer("0", allow);
        assert_eq!(agent.until(&Done), [Done]);
        assert_eq!(answers(&agent), [format!("0 {option}")]);
    }
}

#[test]
fn shows_what_a_yes_would_allow() {
    let long = "same\n".repeat(300);
    let change = json!({"type": "diff", "path": "/work/a.txt", "oldText": format!("{long}at one\nend\n"),
        "newText": format!("{long}at two\nend\n")});
    for (what, words) in [
        (
            json!({"kind": "edit", "title": "Edit", "content": [change]}),
            "Change the file /work/a.txt. Replace:\nat one\nwith:\nat two",
        ),
        (
            json!({"kind": "edit", "title": "Write", "content": [{"type": "diff", "path": "/work/a.txt", "newText": "Hi"}]}),
            "Write the file /work/a.txt:\nHi",
        ),
        (
            json!({"kind": "edit", "title": "Edit a file", "locations": [{"path": "/work/a.txt"}], "rawInput": {"new": "Hi"}}),
            "Use a tool: Edit a file\n/work/a.txt\n{\"new\":\"Hi\"}",
        ),
        (
            json!({"kind": "read", "title": "Read", "locations": [{"path": "/etc/hosts"}], "rawInput": {"filePath": "/etc/hosts"}}),
            "Read the file /etc/hosts",
        ),
        (
            json!({"kind": "fetch", "title": "Fetch", "rawInput": {"url": "https://example.com/?q=1"}}),
            "Open the web page https://example.com/?q=1",
        ),
        (
            json!({"kind": "execute", "title": "Terminal", "rawInput": {"command": ["git", "push"]}}),
            "Run a command: git push",
        ),
        (json!({"kind": "execute", "title": "rm -r x"}), "Run a command: rm -r x"),
    ] {
        assert_eq!(question_about(&what), words);
    }
}

#[test]
fn works_alone_when_it_may() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", json!({"kind": "execute", "rawInput": {"command": "make"}}))
        + "< once\n"
        + &over("3", "end_turn");
    let mut agent = stage(&recording);
    agent.order(Order::WorksAlone(true));
    agent.start();
    agent.tell("Make it.");
    assert_eq!(agent.until(&Done), [doing("Running a command"), Done]);
}

#[test]
fn changes_its_notes_without_a_question() {
    let file = |path: &str| json!({"kind": "edit", "title": "Write", "locations": [{"path": path}], "rawInput": {"filePath": path}});
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", file("MEMORY/Water the plants.md"))
        + "< once\n"
        + &may(1, "c2", file("MEMORY/../plan.md"));
    let mut agent = stage(&recording);
    agent.note("Water the plants.md", "For the balcony.");
    agent.start();
    agent.tell("By hand.");
    let thoughts = agent.until(&doing("Writing a file"));
    assert_eq!(thoughts, [doing("Making a note"), doing("Writing a file")]);
    assert!(matches!(&agent.soon()[..], [Thought::Asks { id, .. }] if id == "1"));
    assert!(told(&agent, 1)[0][0].contains("For the balcony."));
}

#[test]
fn is_asked_for_a_note_once_several_steps_have_worked() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(4))
        + "< once\n"
        + &over("3", "end_turn")
        + "< session/prompt\n"
        + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Post it.");
    assert_eq!(agent.until(&Done), [doing("Clicking"), Done]);
    assert_eq!(agent.until(&Done), [Done]);
    assert_eq!(told(&agent, 2)[1], [NOTE_NOW]);
}

#[test]
fn its_hands_wait_until_the_sentence_is_over() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(1))
        + "< once\n"
        + &over("3", "end_turn")
        + "< session/prompt\n"
        + &may(1, "c2", act(1))
        + &chunk("Clicking.")
        + "< once\n"
        + &over("4", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    assert!(!agent.holds(), "nobody knows yet whether it asks first");
    agent.order(Order::Release);
    agent.tell("Click.");
    agent.until(&Done);
    assert!(agent.holds());
    agent.tell("Click on archive.");
    assert!(!agent.holds(), "it is busy");
    agent.until(&saying("Clicking."));
    assert_eq!(agent.soon(), []);
    assert_eq!(answers(&agent), ["0 once"]);
    agent.order(Order::Release);
    assert_eq!(agent.until(&Done), [Done]);
    assert_eq!(answers(&agent), ["0 once", "1 once"]);
}

#[test]
fn its_hands_wait_while_the_person_speaks_in_the_middle_of_its_work() {
    for goes_on in [true, false] {
        let recording = "< session/prompt\n".to_owned() + &chunk("Working.") + "wait\n" + &may(0, "c1", act(1));
        let mut agent = stage(&recording);
        agent.start();
        agent.tell("Archive all of them.");
        agent.until(&saying("Working."));
        agent.order(Order::Wait);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(agent.soon().iter().all(|thought| !matches!(thought, Thought::Asks { .. })));
        assert_eq!(answers(&agent), [""; 0], "it asks for nothing and does nothing");
        agent.order(if goes_on { Order::Release } else { Order::Interrupt });
        agent.order(Order::Release);
        agent.soon();
        let allowed = answers(&agent).iter().filter(|answer| *answer == "0 once").count();
        assert_eq!(allowed, usize::from(goes_on));
    }
}

#[test]
fn one_that_does_not_ask_cannot_be_told_half_a_sentence() {
    let recording = "< session/prompt\n".to_owned() + &call("c1", act(1)) + &done("c1") + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Click.");
    agent.until(&Done);
    assert!(!agent.holds());
}

#[test]
fn the_next_message_comes_first_and_the_work_goes_on_after_it() {
    let recording = "< session/prompt\n".to_owned()
        + &chunk("Baking.")
        + &may(0, "c1", json!({"kind": "execute", "rawInput": {"command": "bake"}}))
        + "< session/cancel\n"
        + &chunk("too late")
        + &may(1, "c2", act(1))
        + &over("3", "cancelled")
        + "< session/prompt\n"
        + &chunk("56.")
        + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Bake a cake.");
    agent.until(&asks("0", "Run a command: bake"));
    agent.tell("What is seven times eight?");
    assert_eq!(agent.until(&Done), [AskedNoMore("0".into()), saying("56."), Done]);
    assert_eq!(answers(&agent), ["0 cancelled", "1 cancelled"]);
    let next = &told(&agent, 2)[1];
    assert_eq!(next.len(), 1);
    assert!(next[0].starts_with(SPOKE) && next[0].ends_with("What is seven times eight?"));
}

#[test]
fn nothing_is_left_of_what_was_interrupted() {
    let recording = "< session/prompt\n".to_owned()
        + &chunk("Deleting.")
        + "< session/cancel\n"
        + &may(0, "c1", act(1))
        + &chunk("Deleted.")
        + "< cancelled\n"
        + &over("3", "cancelled")
        + "< session/prompt\n"
        + &chunk("Okay.")
        + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Delete it");
    agent.until(&saying("Deleting."));
    agent.order(Order::Interrupt);
    agent.tell("Delete it never");
    agent.order(Order::Release);
    assert_eq!(agent.until(&saying("Okay.")), [Done, saying("Okay.")]);
    assert_eq!(agent.until(&Done), [Done]);
    assert_eq!(answers(&agent), ["0 cancelled"]);
    assert_eq!(told(&agent, 2)[1], ["Delete it never"]);
}

#[test]
fn every_interruption_is_answered_once_and_at_once() {
    let mut agent = stage("");
    agent.start();
    agent.order(Order::Interrupt);
    agent.order(Order::Interrupt);
    assert_eq!(agent.soon(), [Done, Done]);
}

#[test]
fn hears_what_was_said_while_it_started() {
    let mut agent = stage(&("< session/prompt\n".to_owned() + &over("ID", "end_turn")));
    agent.order(Order::Start);
    agent.tell("One.");
    agent.tell("Two.");
    assert_eq!(agent.until(&Done), [Ready, Done]);
    assert_eq!(told(&agent, 1)[0][1..], ["One.", "Two."]);
}

fn option(what: &str, current: &str, all: &[&str]) -> Value {
    let all: Vec<_> = all.iter().map(|value| json!({"value": value, "name": value})).collect();
    json!({"id": format!("the-{what}"), "name": what, "category": what, "type": "select", "currentValue": current, "options": all})
}

#[test]
fn takes_the_chosen_model_and_asks_before_it_does_something() {
    let options = json!({"configOptions": [option("model", "small", &["small", "large"]), option("mode", "yolo", &["default", "yolo"])]});
    let set = "< set_config_option\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"configOptions\":[]}}\n";
    let mut agent = stage_of(agents::with("kimi").unwrap(), "large", &(hello(json!({}), options) + set + set));
    agent.start();
    let set: Vec<_> = agent
        .asked("session/set_config_option", 2)
        .iter()
        .map(|one| (one["configId"].clone(), one["value"].clone()))
        .collect();
    assert_eq!(set, [(json!("the-model"), json!("large")), (json!("the-mode"), json!("default"))]);

    let older = json!({"modes": {"currentModeId": "yolo", "availableModes": [{"id": "default", "name": "Ask"}, {"id": "yolo", "name": "Yolo"}]},
        "models": {"currentModelId": "small", "availableModels": [{"modelId": "large", "name": "Large"}]}});
    let set = "< session/set_model\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{}}\n< session/set_mode\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{}}\n";
    let mut agent = stage_of(agents::with("gemini").unwrap(), "large", &(hello(json!({}), older) + set));
    agent.start();
    assert_eq!(agent.asked("session/set_model", 1)[0]["modelId"], "large");
    assert_eq!(agent.asked("session/set_mode", 1)[0]["modeId"], "default");
}

#[test]
fn one_that_cannot_be_made_to_ask_does_not_start() {
    let modes = json!({"modes": {"currentModeId": "yolo", "availableModes": [{"id": "yolo", "name": "Yolo"}]}});
    let set = "< session/set_mode\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32602,\"message\":\"Unknown mode\"}}\n";
    let mut agent = stage_of(agents::with("gemini").unwrap(), "", &(hello(json!({}), modes) + set));
    agent.order(Order::Start);
    let why = failed("Gemini cannot be made to ask before it does something. Update Gemini, then try again.");
    assert_eq!(agent.until(&why), [why]);
}

#[test]
fn says_that_a_model_is_gone() {
    let options = json!({"configOptions": [option("model", "small", &["small"])]});
    let set = "< set_config_option\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32602,\"message\":\"No\"}}\n";
    let mut agent = stage_of(agents::with("opencode").unwrap(), "old", &(hello(json!({}), options) + set));
    agent.order(Order::Start);
    let why = failed("OpenCode does not offer the model old any more. Choose another one.");
    assert_eq!(agent.until(&why), [why]);
}

#[test]
fn says_how_to_log_in() {
    let refused = "< initialize\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"protocolVersion\":1,\"agentCapabilities\":{}}}\n\
        < session/new\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}\n";
    let mut agent = stage_of(agents::with("kimi").unwrap(), "", refused);
    agent.order(Order::Start);
    let why = failed(&format!("Kimi is not logged in. Type kimi login in {}.", System::THIS.terminal()));
    assert_eq!(agent.until(&why), [why]);
}

#[test]
fn a_problem_keeps_the_conversation() {
    let error = "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32603,\"message\":\"Internal error\",\"data\":{\"details\":\"No money left\"}}}\n";
    let mut agent = stage(&("< session/prompt\n".to_owned() + error + "< session/prompt\n" + &over("ID", "end_turn")));
    agent.start();
    agent.tell("Hello?");
    let why = failed("some-agent says: Internal error: No money left");
    assert_eq!(agent.until(&why), [why]);
    agent.start();
    agent.tell("And now?");
    assert_eq!(agent.until(&Done), [Done]);
    assert_eq!(agent.starts(), 1);
    // It has not worked with the instructions yet, so it gets them again.
    assert!(told(&agent, 2).iter().all(|prompt| prompt[0].starts_with("You are Eyeline")));
}

#[test]
fn starts_again_after_it_died() {
    let mut agent = stage("< session/prompt\nexit\n");
    agent.start();
    agent.tell("Hello.");
    let why = "some-agent has stopped by itself. Try again. If it stops again, start it yourself to see why.";
    assert_eq!(agent.until(&failed(why)), [failed(why)]);
    agent.start();
    assert_eq!(agent.starts(), 2);
}

#[test]
fn says_that_the_program_is_missing() {
    let mut stage = Stage::new();
    let setup = stage.setup();
    stage.begin(|queue, tell| Acp::new(queue, tell, setup, Places::all(), agents::with("goose").unwrap(), None));
    stage.order(Order::Start);
    let computer = System::THIS.computer();
    let missing = failed(&format!("Goose is not on this {computer}. Get it at https://goose-docs.ai."));
    assert_eq!(stage.until(&missing), [missing]);
}

#[test]
fn nobody_waits_forever_for_one_that_does_not_answer() {
    let stage = Stage::new();
    let program = stage.plays("< nothing");
    let (queue, _events) = std::sync::mpsc::channel();
    let (sender, thoughts) = std::sync::mpsc::channel();
    let tell: Tell<Thought> = std::sync::Arc::new(move |thought| sender.send(thought).unwrap_or_default());
    let mut agent = Acp::new(queue, tell, stage.setup(), Places::all(), some_agent(), Some(program));
    assert_eq!(agent.limit(), None);
    agent.order(Order::Start);
    assert!(agent.limit().is_some_and(|limit| limit <= Instant::now() + START));
    agent.late();
    assert_eq!(thoughts.try_recv(), Ok(failed("some-agent does not answer. Try again.")));
    assert_eq!(agent.limit(), None);
}

#[test]
fn hears_what_is_ready_once_it_has_finished_its_answer() {
    let mut stage = Stage::new();
    let program = stage.plays(
        (usual()
            + "< session/prompt\n"
            + &call("c1", json!({"title": "tell_me_when", "name": "eyeline_tell_me_when", "kind": "other"}))
            + &done("c1")
            + "wait\nwait\nwait\n"
            + &chunk("Something else.")
            + &over("ID", "end_turn")
            + "< session/prompt\n"
            + &chunk("It is ready.")
            + &over("ID", "end_turn"))
            .trim_end(),
    );
    let mut setup = stage.setup();
    setup.model = String::new();
    setup.eyeline = stage.slow();
    stage.begin(move |queue, tell| Acp::new(queue, tell, setup, Places::all(), some_agent(), Some(program)));
    stage.start();
    stage.tell("Render it.");
    let waits = background(&[("watch-1", "Waiting until Studio says “Render complete”")]);
    let watching = doing("Watching until it is ready");
    assert_eq!(stage.until(&waits), [watching, waits]);
    stage.is_ready();
    // It is not disturbed in its answer.
    assert_eq!(stage.until(&Done), [background(&[]), saying("Something else."), Done]);
    assert_eq!(stage.until(&Done), [saying("It is ready."), Done]);
    let said = told(&stage, 2)[1].concat();
    assert!(said.starts_with("(Eyeline says this, not the user.") && said.contains("Ready after 9 seconds."), "{said}");
    let server = &stage.asked("session/new", 1)[0]["mcpServers"][0];
    assert!(text(&server["env"][0]["value"]).ends_with("work/watch"), "{server}");
}
