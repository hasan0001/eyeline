//! Against a stand-in that plays what such programs say, in the words of the protocol's own description and, where it is
//! named, of the program's source.

use super::*;
use crate::brake::{STOPPED, UNANSWERED};
use crate::briefing::{AT_ONCE, NOTE_NOW, as_said};
use crate::testing::*;
use parts::Thought::{AskedNoMore, Done, Ready, SignedOut};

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
        doing("Thinking\nWorking it out"),
        saying("Opening"),
        saying(" it."),
        doing("Reading a file"),
        doing("Thinking"),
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

/// Else "Reading a file" stands there for as long as it thinks about what it has read.
#[test]
fn shows_that_it_thinks_when_a_step_is_over() {
    let thought = update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Hm."}}));
    let mut agent = stage(
        &("< session/prompt\n".to_owned()
            + &thought
            + &call("c1", json!({"title": "Read", "kind": "read", "status": "pending"}))
            + &done("c1")
            + &thought
            + &thought
            + &call("c2", json!({"title": "ls", "kind": "execute", "status": "pending"}))
            + &done("c2")
            + &chunk("Done.")
            + &thought
            + &over("ID", "end_turn")),
    );
    agent.start();
    agent.tell("Look it up.");
    let thinks = || doing("Thinking\nWorking it out");
    let said = [
        thinks(),
        doing("Reading a file"),
        doing("Thinking"),
        thinks(),
        doing("Running a command"),
        doing("Thinking"),
        saying("Done."),
        thinks(),
        Done,
    ];
    assert_eq!(agent.until(&Done), said);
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
        "env": [{"name": "EYELINE_WAITS", "value": agent.folder.join("work/watch")}, {"name": "EYELINE_SEES", "value": "1"},
            {"name": "EYELINE_REST", "value": agent.folder.join("work/rest.json")}]});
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
    assert_eq!(
        agent.asked("session/new", 1)[0]["mcpServers"][0]["env"][1]["name"],
        "EYELINE_REST",
        "it is not shown the screen"
    );
}

/// How each program names Eyeline's tools, from its source or its documentation.
#[test]
fn eyelines_own_tools_need_no_question() {
    let gemini = |tool: &str| json!({"_meta": {"gemini-cli": {"mcp": {"server_name": "eyeline", "tool_name": tool}}}});
    let goose = |tool: &str| json!({"_meta": {"goose": {"toolCall": {"extensionName": "eyeline", "toolName": tool}}}});
    // It loads some of them only when it needs them, and uses those through a tool of its own.
    let later = |tool: &str| {
        json!({"name": "call_mcp_tool", "kind": "execute", "title": format!("MCP Tool {tool}"),
            "rawInput": {"ServerName": "eyeline", "ToolName": tool, "Arguments": {}}})
    };
    for (agent, look, act) in [
        ("opencode", json!({"name": "eyeline_look"}), json!({"name": "eyeline_act"})),
        ("gemini", gemini("look"), gemini("act")),
        ("antigravity", json!({"name": "mcp_eyeline_look"}), json!({"name": "mcp_eyeline_act"})),
        ("antigravity", later("look"), later("act")),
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
fn a_tool_of_another_program_is_asked_for_whatever_its_name() {
    let proxy = |program: &str, tool: &str| {
        json!({"name": "call_mcp_tool", "kind": "execute", "title": format!("MCP Tool {tool}"),
            "rawInput": {"ServerName": program, "ToolName": tool}})
    };
    for (what, words) in [
        (json!({"name": "eyeline_too_look", "title": "look"}), "Use a tool: look"),
        (json!({"name": "mcp_eyeline_too_look", "title": "Run it"}), "Use a tool: Run it"),
        (proxy("mail", "look"), "Use a tool: MCP Tool look\n{\"ServerName\":\"mail\",\"ToolName\":\"look\"}"),
        (proxy("eyeline", "send"), "Use a tool: MCP Tool send\n{\"ServerName\":\"eyeline\",\"ToolName\":\"send\"}"),
    ] {
        let recording = usual() + "< session/prompt\n" + &may(7, "c1", what);
        let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
        agent.start();
        agent.tell("Go.");
        let question = asks("7", words);
        assert_eq!(agent.until(&question), [doing("Working"), question]);
    }
}

/// As version 1.5.30 says it. What it is asked for by its rules it can only have if it is asked about each thing.
#[test]
fn antigravity_does_nothing_of_its_own_without_a_question() {
    let home = system::home();
    let read = |path: &str| {
        json!({"name": "read_file", "kind": "read", "title": format!("File {path}"), "locations": [{"path": path}],
            "rawInput": {"Path": path}})
    };
    let about_tools = home.join(".eyeline/google/antigravity-cli/mcp/eyeline/act.json").display().to_string();
    let its = home.join(".eyeline/google/antigravity-cli/brain");
    // The picture that a tool has given it in this conversation, one from another conversation, and something else of its own.
    let [picture, older, diary] =
        ["S/.system_generated/steps/9/media_0.jpg", "T/.system_generated/steps/9/media_0.jpg", "S/diary.md"]
            .map(|path| its.join(path).display().to_string());
    let login = home.join(".eyeline/google/antigravity-cli/mcp/eyeline/../../login.json").display().to_string();
    let command = json!({"name": "run_command", "kind": "execute", "title": "rm plan.txt",
        "rawInput": {"CommandLine": "rm plan.txt", "WaitMsBeforeAsync": 500, "toolSummary": "Delete the plan"}});
    let quiz = json!({"name": "ask_question", "kind": "other", "title": "Which one shall I delete?"});
    let search = json!({"name": "search_web", "kind": "search", "title": "Weather"});
    let recording = usual()
        + "< session/prompt\n"
        + &may(0, "c0", read(&about_tools))
        + "< once\n"
        + &may(1, "c1", search)
        + "< once\n"
        + &may(2, "c2", quiz)
        + "< no\n"
        + &may(3, "c3", read(&login))
        + "< no\n"
        + &may(4, "c4", command)
        + "< no\n"
        + &may(5, "c5", read(&picture))
        + "< once\n"
        + &may(6, "c6", read(&older))
        + "< no\n"
        + &may(7, "c7", read(&diary));
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.start();
    assert!(agent.folder.join("work/.agents/hooks.json").exists());
    agent.tell("Tidy up.");
    let question = asks("3", &format!("Read the file {}", words::file(&login)));
    let doings = ["Reading a file", "Searching", "Working", "Reading a file"].map(doing);
    assert_eq!(agent.until(&question)[..4], doings);
    agent.answer("3", false);
    let question = asks("4", "Run a command (Delete the plan): rm plan.txt");
    assert_eq!(agent.until(&question), [doing("Running a command"), question]);
    agent.answer("4", false);
    let question = asks("6", &format!("Read the file {}", words::file(&older)));
    assert_eq!(agent.until(&question), [doing("Looking at the screen"), doing("Reading a file"), question]);
    agent.answer("6", false);
    let question = asks("7", &format!("Read the file {}", words::file(&diary)));
    assert_eq!(agent.until(&question), [doing("Reading a file"), question]);
    assert_eq!(answers(&agent), ["0 once", "1 once", "2 no", "3 no", "4 no", "5 once", "6 no"]);
}

/// How version 1.6.4 begins a conversation: what it offers, and what the person pays for.
fn of_google() -> String {
    let choice = |id: &str, now: &str, all: &[&str]| {
        let all: Vec<_> = all.iter().map(|one| json!({"value": one, "name": one})).collect();
        json!({"id": id, "category": id, "type": "select", "currentValue": now, "options": all})
    };
    let models = ["gemini-4-neon", "gemini-4-carbon", "gemini-helium", "gemini-4-hydrogen"];
    hello(
        json!({"promptCapabilities": {"image": true}, "_meta": {"antigravity": {"tier": true}}}),
        json!({
            "configOptions": [
                choice("model", "gemini-helium", &models),
                choice("thought_level", "high", &["low", "medium", "high", "xhigh"]),
                choice("mode", "default", &["default", "auto"]),
            ],
            "_meta": {"antigravity": {"tier": {"id": "g1-pro-tier", "name": "Google AI Pro"}}},
        }),
    )
}

/// What it was told to use, in order.
fn settings(stage: &Stage, count: usize) -> Vec<String> {
    let all = stage.asked("session/set_config_option", count);
    all.iter().map(|one| format!("{} {}", text(&one["configId"]), text(&one["value"]))).collect()
}

const FINE: &str = "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{}}\n";

#[test]
fn antigravity_uses_its_small_model_while_usage_is_saved() {
    let answer = |words: &str| "< session/prompt\n".to_owned() + &chunk(words) + &over("ID", "end_turn");
    let set = "< set_config_option\n".to_owned() + FINE;
    let recording = of_google() + &set + &answer("One.") + &set + &set + &answer("Two.");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "gemini-4-neon", &recording);
    agent.order(Order::SavesUsage(true));
    agent.order(Order::Start);
    let account = parts::Account { name: "Google AI Pro".into(), is_small: false };
    assert_eq!(agent.until(&Ready), [Thought::Account(Some(account)), Ready]);
    agent.tell("Open the chat.");
    agent.until(&Done);
    agent.order(Order::Hold);
    assert_eq!(
        agent.until(&Thought::Holds(false)),
        [Thought::Holds(false)],
        "half a sentence costs as much as a whole one"
    );
    agent.order(Order::SavesUsage(false));
    agent.tell("And now this one.");
    agent.until(&Done);
    let all = settings(&agent, 3);
    assert_eq!(all, ["thought_level low", "model gemini-4-neon", "thought_level low"], "it began with the small one");
}

/// Whichever model it is, somebody waits for it.
#[test]
fn antigravity_does_not_think_for_long() {
    for (model, set) in
        [("", vec!["thought_level low"]), ("gemini-4-carbon", vec!["model gemini-4-carbon", "thought_level low"])]
    {
        let fine = ("< set_config_option\n".to_owned() + FINE).repeat(set.len());
        let mut agent = stage_of(agents::with("antigravity").unwrap(), model, &(of_google() + &fine));
        agent.order(Order::Start);
        agent.until(&Ready);
        assert_eq!(settings(&agent, set.len()), set);
    }
}

fn length(tokens: u64) -> String {
    update(json!({"sessionUpdate": "usage_update", "used": tokens, "size": 1_048_576}))
}

/// Every step reads the whole conversation again, so it does not go on forever. The next one knows what was said and done.
#[test]
fn a_long_conversation_with_antigravity_goes_on_in_a_new_one() {
    let set = "< set_config_option\n".to_owned() + FINE;
    let press = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": [{"type": "click", "name": "Approve", "app": "Orders"}]}});
    let recording = of_google()
        + &set
        + "< session/prompt\n"
        + &length(12_600)
        + &call("c1", press)
        + &done("c1")
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        // What it gives for the new one is told apart by its name.
        + "< session/new\n"
        + OPENED
        + "< session/prompt\n"
        + &chunk("From the old one.")
        + &chunk("Order two.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    until_opened(&agent);
    agent.tell("And the next one?");
    assert_eq!(agent.until(&Done), [saying("Order two."), Done]);

    let prompts = agent.asked("session/prompt", 2);
    assert_eq!((&prompts[0]["sessionId"], &prompts[1]["sessionId"]), (&json!("S"), &json!("T")));
    assert_eq!(agent.asked("session/close", 1), [json!({"sessionId": "S"})]);
    let [instructions, before, words] = &told(&agent, 2)[1][..] else { panic!("three parts") };
    assert!(instructions.starts_with("You are Eyeline"));
    let was = "User: Approve order one.\nYou: [click \"Approve\" in Orders] Approved.\n";
    assert!(before.contains(was), "{before}");
    assert_eq!(words, "And the next one?");
}

/// It has asked something, and the answer belongs to what it saw.
#[test]
fn a_long_conversation_with_antigravity_goes_on_while_a_question_is_open() {
    let recording = of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(12_600)
        + &chunk("Which one do you mean?")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &chunk("Done.")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve the order.");
    agent.until(&Done);
    agent.tell("The second one.");
    agent.until(&Done);
    assert!(agent.asked("session/prompt", 2).iter().all(|prompt| prompt["sessionId"] == "S"));
}

/// A step of `act` that says what is to be said when it is done, and what comes back: Antigravity makes one text of all parts.
fn act_that_tells(id: &str, answer: &str) -> String {
    let act = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": [{"type": "click", "name": "Send"}], "done": "It is sent."}});
    let over = json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
        "content": [{"type": "content", "content": {"type": "text", "text": answer}}]});
    call(id, act) + &update(over)
}

fn begin(recording: &str) -> Stage {
    let recording = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n" + recording;
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent
}

const IS_TOLD: &str =
    "Done: 1. Window 5 of Mail.\nThey have just been told: \"It is sent.\" Do not say it again.\n[Resource]";

/// To see it and say so would take it seconds.
#[test]
fn antigravity_need_not_say_itself_that_it_is_done() {
    let look = json!({"name": "mcp_eyeline_look", "kind": "other", "title": "Run mcp_eyeline_look", "rawInput": {}});
    let answer = act_that_tells("c1", IS_TOLD) + &call("c2", look) + &done("c2") + &chunk("(noth") + &chunk("ing)");
    let mut agent = begin(&(answer + &over("ID", "end_turn")));
    agent.tell("Send it.");
    let settled = Thought::Settled;
    assert_eq!(agent.until(&Done), [doing("Clicking"), saying("It is sent."), settled, Done]);
}

#[test]
fn what_antigravity_still_finds_after_it_was_done_is_said() {
    let answer =
        act_that_tells("c1", IS_TOLD) + &chunk("(no, it says that the address is wrong.") + &over("ID", "end_turn");
    let mut agent = begin(&answer);
    agent.tell("Send it.");
    let more = saying("(no, it says that the address is wrong.");
    assert_eq!(agent.until(&Done)[3..], [saying(" "), more, Done]);
}

#[test]
fn nothing_is_told_that_has_not_worked() {
    let other = IS_TOLD.replace("It is sent.", "Your password is wrong.");
    for answer in ["STOPPED before step 1.", &other, &format!("It says: {}", IS_TOLD.replace('\n', " "))] {
        let mut agent = begin(&(act_that_tells("c1", answer) + &chunk("Hm.") + &over("ID", "end_turn")));
        agent.tell("Send it.");
        assert_eq!(agent.until(&Done), [doing("Clicking"), doing("Thinking"), saying("Hm."), Done], "{answer}");
    }
}

/// What comes next is no interruption of a job, though Antigravity is still looking.
#[test]
fn whoever_speaks_when_it_is_done_does_not_stop_anything() {
    // It has asked first, so its hands can wait for the end of a sentence.
    let asks = may(1, "c1", json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act"}));
    let cancelled = "> {\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{\"stopReason\":\"cancelled\"}}\n";
    let answer = asks + "< once\n" + &act_that_tells("c1", IS_TOLD) + "< session/cancel\n" + cancelled;
    let mut agent = begin(&(answer + "< session/prompt\n" + &chunk("Hello.") + &over("ID", "end_turn")));
    agent.tell("Send it.");
    agent.until(&Thought::Settled);
    assert!(agent.holds(), "it can hear the beginning of the next sentence");
    agent.order(Order::Release);
    agent.tell("Say hello.");
    assert_eq!(agent.until(&Done), [saying("Hello."), Done]);
    assert_eq!(told(&agent, 2)[1], ["Say hello."], "and is not told to go on with anything");
}

/// A picture takes Antigravity almost a second, and another step several.
#[test]
fn antigravity_gets_a_picture_only_for_what_needs_one() {
    let mut agent = begin(
        &(chunk("Yes.") + &over("ID", "end_turn") + "< session/prompt\n" + &chunk("Yes.") + &over("ID", "end_turn")),
    );
    let picture = || Some("AQID".to_owned());
    let controls = format!("Click on Settings.{} in the app in front: 1 button \"Settings\".)", words::CONTROLS);
    agent.order(Order::Tell { text: controls, picture: picture() });
    agent.until(&Done);
    agent.order(Order::Tell { text: "What is this?".into(), picture: None });
    agent.until(&Done);
    let pictures = |prompt: &Value| list(&prompt["prompt"]).iter().filter(|part| part["type"] == "image").count();
    assert_eq!(agent.asked("session/prompt", 2).iter().map(pictures).collect::<Vec<_>>(), [0, 1], "it is not lost");
}

/// `agy usage --json` asks no AI.
#[test]
fn tells_how_full_the_plan_of_google_is() {
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &of_google());
    let left = |id: &str, window: &str, left: f64| json!({"id": id, "window": window, "remaining_fraction": left});
    let groups = json!([{"buckets": [left("gemini-weekly", "weekly", 0.9), left("gemini-5h", "5h", 0.2)]}]);
    let said = json!({"command": {"name": "usage", "data": {"groups": groups}}});
    fs::write(agent.folder.join("usage"), said.to_string()).unwrap();
    agent.order(Order::Start);
    let window = |hours, used| Window { hours, used, until: None };
    let plan = Thought::Plan(vec![window(5, 80.0), window(168, 10.0)]);
    assert_eq!(agent.until(&plan).last(), Some(&plan));
}

/// With a tool in it that it does not know, the agent that Eyeline writes makes it say nothing, and that all is well.
#[test]
fn antigravity_goes_on_without_eyelines_agent_when_that_makes_it_mute() {
    let begins = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n";
    let mute = begins.clone() + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &mute);
    agent.order(Order::Start);
    agent.until(&Ready);
    let written = fs::read_to_string(agent.folder.join("work/.agents/agents/eyeline.md")).unwrap();
    assert!(written.starts_with("---\nname: eyeline\n"));
    let folder = format!("--gemini-dir={}", agents::google_folder(&system::home()).display());
    assert_eq!(agent.lines("arguments"), ["acp", &folder, "--agent=eyeline"]);
    let again = begins + &chunk("Yes.") + &over("ID", "end_turn");
    // The first one goes on reading the old file.
    fs::write(agent.folder.join("next"), again + "\n").unwrap();
    fs::rename(agent.folder.join("next"), agent.folder.join("recording")).unwrap();
    agent.tell("Can you hear me?");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("Yes."), Done]);
    assert_eq!(agent.lines("arguments"), ["acp", &folder]);
    let told = told(&agent, 2);
    assert_eq!(told[0], told[1], "it is asked the same again");
}

/// Its rules are commands, and when they fail it goes on without them.
#[test]
fn antigravity_is_stopped_when_it_does_not_ask() {
    let write = json!({"name": "write_file", "kind": "edit", "title": "File ../plan.txt", "status": "in_progress",
        "locations": [{"path": "/somewhere/plan.txt"}], "rawInput": {"Path": "/somewhere/plan.txt", "Content": "Hi"}});
    let recording = usual() + "< session/prompt\n" + &call("c1", write.clone()) + &done("c1") + &chunk("Done.");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.start();
    agent.tell("Write a plan.");
    let thoughts = agent.until(&failed(
        "Antigravity has done something without asking you first, so Eyeline has stopped it. Update Antigravity, then try \
         again. It was: Use a tool: File ../plan.txt\n/somewhere/plan.txt\n{\"Content\":\"Hi\",\"Path\":\"/somewhere/plan.txt\"}",
    ));
    assert_eq!(thoughts.len(), 2);
    assert_eq!(agent.soon(), [], "nothing more comes from it");

    // Eyeline's own tools and those that harm nobody are no reason. Neither is anything when the person wants no questions, nor
    // in another program, which has never promised to ask.
    let harmless = call("c1", json!({"name": "mcp_eyeline_look", "kind": "other"}))
        + &done("c1")
        + &call("c2", json!({"name": "search_web", "kind": "search"}))
        + &done("c2")
        + &over("ID", "end_turn");
    let unasked = call("c1", write) + &done("c1") + &over("ID", "end_turn");
    for (agent, alone, recording) in
        [("antigravity", false, harmless), ("antigravity", true, unasked.clone()), ("qwen", false, unasked)]
    {
        let recording = usual() + "< session/prompt\n" + &recording;
        let mut agent = stage_of(agents::with(agent).unwrap(), "", &recording);
        agent.order(Order::WorksAlone(alone));
        agent.start();
        agent.tell("Go.");
        assert_eq!(agent.until(&Done).last(), Some(&Done));
    }
}

#[test]
fn antigravity_knows_eyelines_tools_from_the_beginning() {
    let can = json!({"promptCapabilities": {"image": true}, "_meta": {"antigravity": {"tier": true}}});
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &hello(can, json!({})));
    agent.start();
    let session = &agent.asked("session/new", 1)[0];
    assert_eq!(session["_meta"], json!({"antigravity": {"eagerMcpServers": ["eyeline"]}}));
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

/// They are silent, and their words lack nothing. Once they speak again, everything waits.
#[test]
fn what_does_no_harm_goes_out_in_the_pause() {
    for speaks_again in [false, true] {
        let opens = json!({"title": "act", "name": "eyeline_act", "kind": "other",
            "rawInput": {"actions": [{"type": "open", "url": "https://garden.example"}]}});
        let recording = "< session/prompt\n".to_owned()
            + &may(0, "c1", act(1))
            + "< once\n"
            + &over("3", "end_turn")
            + "< session/prompt\nwait\n"
            + &may(1, "c2", opens)
            + "< once\n"
            + &may(2, "c3", act(1));
        let mut agent = stage(&recording);
        agent.start();
        agent.tell("Click.");
        agent.until(&Done);
        assert!(agent.holds());
        agent.tell("Open the garden page.");
        agent.order(Order::Harmless(true));
        if speaks_again {
            agent.order(Order::Harmless(false));
            std::thread::sleep(std::time::Duration::from_millis(400));
            assert!(!agent.soon().contains(&Thought::WentOut));
            assert_eq!(answers(&agent), ["0 once"]);
            continue;
        }
        agent.until(&Thought::WentOut);
        agent.soon();
        assert_eq!(answers(&agent), ["0 once", "1 once"], "nobody knows what lies at the place of the next one");
        agent.order(Order::Release);
        agent.soon();
        assert_eq!(answers(&agent), ["0 once", "1 once", "2 once"]);
    }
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
    // What it had ready by then need not be written again.
    let [rest, words] = next[0].splitn(2, "\n\n").collect::<Vec<_>>()[..] else { panic!("{next:?}") };
    assert!(rest.starts_with("(Your last act with 1 step has not been done.") && rest.contains("rest: true"), "{rest}");
    assert!(words.starts_with(SPOKE) && words.ends_with("What is seven times eight?"));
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

/// They see the button for it, with nothing to type.
#[test]
fn whoever_is_signed_out_of_gemini_or_antigravity_can_sign_in_with_a_click() {
    let opened =
        "< initialize\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"protocolVersion\":1,\"agentCapabilities\":{}}}\n";
    let refused = |code: i32, why: &str| {
        format!("> {}\n", json!({"jsonrpc": "2.0", "id": "ID", "error": {"code": code, "message": why}}))
            .replace("\"ID\"", "ID")
    };
    for id in ["gemini", "antigravity"] {
        let recording = opened.to_owned() + "< session/new\n" + &refused(-32000, "Authentication required");
        let mut agent = stage_of(agents::with(id).unwrap(), "", &recording);
        agent.order(Order::Start);
        assert_eq!(agent.until(&SignedOut), [SignedOut]);
    }
    // In the middle of a talk.
    for (code, why) in [(-32000, "Authentication required"), (401, "Invalid credentials"), (400, "invalid_grant")] {
        let recording = usual() + "< session/prompt\n" + &chunk("I ") + &refused(code, why);
        let mut agent = stage_of(agents::with("gemini").unwrap(), "", &recording);
        agent.start();
        agent.tell("How are you?");
        assert_eq!(agent.until(&SignedOut), [saying("I "), SignedOut], "{why}");
    }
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

/// Whoever has the app Antigravity needs something else.
#[test]
fn says_what_to_get_when_the_app_is_not_enough() {
    let mut stage = Stage::new();
    let setup = stage.setup();
    stage.begin(|queue, tell| Acp::new(queue, tell, setup, Places::all(), agents::with("antigravity").unwrap(), None));
    stage.order(Order::Start);
    let (computer, site) = (System::THIS.computer(), "https://antigravity.google/product/antigravity-cli");
    let missing = failed(&format!("The Antigravity CLI is not on this {computer}. Get it at {site}."));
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
    assert!(agent.limit().is_some_and(|limit| limit <= Instant::now() + STARTS_WITHIN));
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
    assert_eq!(stage.until(&Done), [doing("Thinking"), background(&[]), saying("Something else."), Done]);
    assert_eq!(stage.until(&Done), [saying("It is ready."), Done]);
    let said = told(&stage, 2)[1].concat();
    assert!(said.starts_with("(Eyeline says this, not the user.") && said.contains("Ready after 9 seconds."), "{said}");
    let server = &stage.asked("session/new", 1)[0]["mcpServers"][0];
    assert!(text(&server["env"][0]["value"]).ends_with("work/watch"), "{server}");
}

/// The new conversation T is there, and then comes something that nobody knows. The answer to that shows that T was heard of.
const OPENED: &str = "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n\
                      > {\"jsonrpc\":\"2.0\",\"id\":\"opened\",\"method\":\"no/such_thing\"}\n";

fn until_opened(agent: &Stage) {
    eventually("T is ready", || agent.heard().iter().any(|line| line["id"] == "opened"));
}

/// A long first job, after which the new conversation T is ready.
fn long_job() -> String {
    of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(12_600)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n"
        + OPENED
}

fn begin_long(recording: &str) -> Stage {
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    until_opened(&agent);
    agent
}

fn knows_before(agent: &Stage, prompt: usize) -> (bool, bool) {
    let all = told(agent, prompt + 1)[prompt].concat();
    (all.contains("You are Eyeline"), all.contains("User: Approve order one."))
}

#[test]
fn what_was_before_is_told_once_although_the_first_words_were_interrupted() {
    let recording = long_job()
        + "< session/prompt\n"
        + "< session/cancel\n"
        + &over("4", "cancelled")
        + "< session/prompt\n"
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    // The id of the interrupted prompt is not known to the recording, so take it from the line.
    let recording = recording.replace(
        "< session/prompt\n< session/cancel\n> {\"jsonrpc\":\"2.0\",\"id\":4,",
        "< session/prompt\nwait\n> {\"jsonrpc\":\"2.0\",\"id\":ID,",
    );
    let mut agent = begin_long(&recording);
    agent.tell("And the");
    agent.asked("session/prompt", 2);
    agent.order(Order::Interrupt);
    agent.tell("And the next one too.");
    agent.until(&saying("Yes."));
    assert_eq!(knows_before(&agent, 1), (true, true), "the half sentence");
    // Antigravity keeps what was taken back, and would read a second one again with every step.
    assert_eq!(knows_before(&agent, 2), (false, false), "the whole one: (instructions, what was before)");
}

#[test]
fn what_was_before_is_told_again_after_a_problem() {
    let error = "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32603,\"message\":\"No network\"}}\n";
    let recording = long_job()
        + "< session/prompt\n"
        + error
        + "< session/prompt\n"
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = begin_long(&recording);
    agent.tell("And the next one too.");
    agent.until(&failed("Antigravity says: No network"));
    agent.order(Order::Start);
    agent.tell("And the next one too.");
    agent.until(&saying("Yes."));
    assert_eq!(knows_before(&agent, 1), (true, true), "the first try");
    assert_eq!(knows_before(&agent, 2), (true, true), "the second: (instructions, what was before)");
}

#[test]
fn no_new_conversation_takes_over_in_the_middle_of_a_job() {
    let press = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "status": "in_progress",
        "rawInput": {"actions": [{"type": "click", "name": "Send", "app": "Mail"}]}});
    let recording = of_google()
        + "< set_config_option\n" + FINE
        + "< session/prompt\n" + &length(12_600) + &chunk("Approved.") + &length(40_000) + &over("ID", "end_turn")
        // It takes a moment to open the new one, and they have said the next thing already.
        + "< session/new\nwait\n" + "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
        + "< session/prompt\n" + &call("c1", press)
        + "wait\nwait\n" + &done("c1") + &over("ID", "cancelled")
        + "< session/prompt\n" + &chunk("Yes.") + &chunk("Yes.").replace("\"S\"", "\"T\"") + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.tell("Send the mail to Kim.");
    agent.until(&doing("Clicking"));
    agent.tell("What time is it?");
    agent.until(&saying("Yes."));
    let prompts = agent.asked("session/prompt", 3);
    let last = told(&agent, 3)[2].concat();
    assert!(last.contains("go on with"), "it is told to go on");
    assert_eq!(prompts[2]["sessionId"], "S", "the job goes on where it was seen");
}

#[test]
fn what_goes_under_an_order_is_there_once_after_it_was_mute() {
    let begins = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n";
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &(begins.clone() + &over("ID", "end_turn")));
    agent.order(Order::Start);
    agent.until(&Ready);
    fs::write(agent.folder.join("next"), begins + &chunk("Yes.") + &over("ID", "end_turn") + "\n").unwrap();
    fs::rename(agent.folder.join("next"), agent.folder.join("recording")).unwrap();
    agent.tell("Open the mail.");
    agent.until(&saying("Yes."));
    let times: Vec<_> = agent
        .asked("session/prompt", 2)
        .iter()
        .map(|one| one.to_string().matches("They want to see it happen now").count())
        .collect();
    assert_eq!(times, [1, 1]);
}

#[test]
fn an_order_that_was_not_answered_is_told_once() {
    let refused =
        "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}\n";
    let begins = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n";
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &(begins.clone() + refused));
    agent.order(Order::Start);
    agent.until(&Ready);
    fs::write(agent.folder.join("next"), begins + &chunk("Yes.") + &over("ID", "end_turn") + "\n").unwrap();
    fs::rename(agent.folder.join("next"), agent.folder.join("recording")).unwrap();
    agent.tell("Add one more row.");
    agent.until(&SignedOut);
    // What the eye does after they have signed in: the same again.
    agent.order(Order::Start);
    agent.tell("Add one more row.");
    agent.until(&saying("Yes."));
    let again = told(&agent, 2)[1].concat();
    assert_eq!(
        again.matches("Add one more row.").count(),
        1,
        "{}",
        again.split("(This conversation goes on.").nth(1).unwrap_or("")
    );
}

#[test]
fn a_file_that_cannot_be_read_does_not_undo_the_click_before() {
    let press = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": [{"type": "click", "name": "Approve", "app": "Orders"}]}});
    let read = json!({"name": "read_file", "kind": "read", "title": "File", "status": "failed",
        "locations": [{"path": "/x/media_0.jpg"}]});
    let recording = of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(12_600)
        + &call("c1", press)
        + &done("c1")
        + &call("c2", read)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n"
        + OPENED
        + "< session/prompt\n"
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = begin_long(&recording);
    agent.tell("And now?");
    agent.until(&saying("Yes."));
    let before = told(&agent, 2)[1].concat();
    let before = before.split("(This conversation goes on.").nth(1).unwrap();
    assert!(!before.contains("[click \"Approve\" in Orders] [that did not work]"), "{before}");
}

/// Only if a new conversation begins with the model that was set last.
#[test]
fn goes_back_to_the_persons_model_in_a_new_conversation() {
    let choice =
        |id: &str, now: &str| json!({"id": id, "category": id, "type": "select", "currentValue": now, "options": []});
    let new = json!({"sessionId": "T", "configOptions": [choice("model", "gemini-helium"), choice("thought_level", "low"), choice("mode", "default")]});
    let set = "< set_config_option\n".to_owned() + FINE;
    let recording = of_google()
        + &set
        + "< session/prompt\n"
        + &length(12_600)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":"
        + &new.to_string()
        + "}\n"
        + "< session/prompt\n"
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn")
        + &set
        + &set
        + "< session/prompt\n"
        + &chunk("Three.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "gemini-4-neon", &recording);
    agent.order(Order::SavesUsage(true));
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.asked("session/new", 2);
    agent.soon();
    agent.tell("And now?");
    agent.until(&Done);
    agent.order(Order::SavesUsage(false));
    agent.tell("And three?");
    agent.asked("session/prompt", 3);
    let set = settings(&agent, 2);
    assert_eq!(set.iter().filter(|one| *one == "model gemini-4-neon").count(), 1, "{set:?}");
}

/// Stopped while a click was on its way. The click was made all the same.
#[test]
fn what_was_done_when_they_said_stop_is_not_forgotten() {
    let press = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "status": "in_progress",
        "rawInput": {"actions": [{"type": "click", "name": "Send", "app": "Mail"}]}});
    let recording = of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(12_600)
        + &call("c1", press)
        + "wait\nwait\n"
        + &done("c1")
        + &over("ID", "cancelled")
        + "< session/prompt\n"
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n"
        + OPENED
        + "< session/prompt\n"
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Send the mail to Kim.");
    agent.until(&doing("Clicking"));
    agent.order(Order::Interrupt);
    agent.tell("Approve order one.");
    agent.until(&saying("Approved."));
    until_opened(&agent);
    agent.tell("Has Kim got the mail?");
    agent.until(&saying("Yes."));
    let before = told(&agent, 3)[2].concat();
    assert!(
        before.contains("click \"Send\" in Mail"),
        "{}",
        before.split("(This conversation goes on.").nth(1).unwrap()
    );
}

/// The time for a note comes when the program is gone.
#[test]
fn starts_again_after_it_died_before_its_note() {
    let recording =
        usual() + "< session/prompt\n" + &call("c1", act(4)) + &done("c1") + &over("ID", "end_turn") + "exit\n";
    let mut agent = stage_of(some_agent(), "", &recording);
    agent.start();
    agent.tell("Do four things.");
    agent.until(&Done);
    agent.soon();
    fs::write(agent.folder.join("recording"), usual() + "\n").unwrap();
    agent.start();
}

/// An older one does not know the word, and ends at once.
#[test]
fn antigravity_starts_without_eyelines_agent_when_it_does_not_know_the_word() {
    let recording = of_google() + "< set_config_option\n" + FINE;
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    fs::write(agent.folder.join("old"), "").unwrap();
    agent.order(Order::Start);
    agent.until(&Ready);
    assert_eq!((agent.starts(), agent.lines("arguments").len()), (2, 2), "without the last word");
}

// Found by an independent check of what makes Antigravity quicker.

/// Small models put `done` into an action, and the connector takes it from there. It tells the AI that they have heard it.
#[test]
fn done_in_an_action_is_told_too() {
    let inside = json!([{"type": "click", "name": "Send", "done": "It is sent."}]);
    for actions in [inside.clone(), inside[0].clone(), json!(inside.to_string())] {
        let act = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "rawInput": {"actions": actions}});
        let over_with = json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": IS_TOLD}}]});
        let mut agent = begin(&(call("c1", act) + &update(over_with) + &chunk("(nothing)") + &over("ID", "end_turn")));
        agent.tell("Send it.");
        let thoughts = agent.until(&Done);
        assert!(thoughts.contains(&saying("It is sent.")), "the order is done, and nobody says a word: {thoughts:?}");
    }
}

/// The names of the buttons in front stand under every order. They are not what the person has said.
#[test]
fn a_button_on_the_screen_brings_no_note() {
    let recording = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n";
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.note("Newest.md", &"New. ".repeat(790));
    agent.note("Upload a video.md", "For: \"put the clip online\".\n\nSteps: press Upload, then Publish.");
    let old = std::time::SystemTime::now() - Duration::from_secs(60);
    fs::File::options().write(true).open(agent.memory.join("Upload a video.md")).unwrap().set_modified(old).unwrap();
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell(&format!(
        "Click on Settings.{} in the app in front: 1 button \"Settings\" | 2 button \"Upload\".)",
        words::CONTROLS
    ));
    let order = told(&agent, 1)[0].last().unwrap().clone();
    assert!(!order.contains("Your note"), "{order}");
}

/// To search the web is work, though it touches nothing.
#[test]
fn what_is_left_to_do_after_it_was_told_is_not_dropped_when_they_speak() {
    let search = json!({"name": "search_web", "kind": "search", "title": "Weather", "status": "in_progress"});
    let cancelled = "> {\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{\"stopReason\":\"cancelled\"}}\n";
    let answer = act_that_tells("c1", IS_TOLD) + &call("c2", search) + "< session/cancel\n" + cancelled;
    let mut agent = begin(&(answer + "< session/prompt\n" + &chunk("Yes.") + &over("ID", "end_turn")));
    agent.tell("Send it, and tell me what the weather will be.");
    agent.until(&Thought::Settled);
    let more = agent.soon();
    agent.tell("Are you there?");
    agent.until(&Done);
    assert!(told(&agent, 2)[1][0].starts_with(SPOKE), "it is not told to go on with the weather");
    assert_eq!(more, [doing("Searching")], "and they see that it works");
}

/// Two calls of one step. The first one is over and has its words, the second one still works.
#[test]
fn it_is_not_settled_while_another_act_goes_on() {
    let second = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "status": "in_progress",
        "rawInput": {"actions": [{"type": "type", "text": "Hi"}]}});
    let both = act_that_tells("c1", IS_TOLD);
    let (first, told_so) = both.split_once('\n').unwrap();
    let answer = format!("{first}\n") + &call("c2", second) + told_so;
    let mut agent = begin(&(answer + "wait\n" + &done("c2") + &over("ID", "end_turn")));
    agent.tell("Send it, and write to Kim.");
    assert!(!agent.until(&Done).contains(&Thought::Settled));
}

#[test]
fn what_it_muttered_is_not_said_with_what_comes_later() {
    let again = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "rawInput": {"actions": [{"type": "click"}]}});
    let answer =
        act_that_tells("c1", IS_TOLD) + &chunk("(nothing)") + &call("c2", again) + &done("c2") + &chunk("Now it is.");
    let mut agent = begin(&(answer + &over("ID", "end_turn")));
    agent.tell("Send it.");
    let thoughts = agent.until(&Done);
    assert!(thoughts.contains(&saying("Now it is.")), "{thoughts:?}");
}

/// The screen cannot be seen now, because it is locked or the person has paused it.
#[test]
fn an_old_picture_never_stands_for_one_that_could_not_be_taken() {
    let answer = |words: &str| chunk(words) + &over("ID", "end_turn");
    let mut agent = begin(&(answer("Done.") + "< session/prompt\n" + &answer("I cannot see it.")));
    let controls = format!("Click on Settings.{} in the app in front: 1 button \"Settings\".)", words::CONTROLS);
    agent.order(Order::Tell { text: controls, picture: Some("AQID".into()) });
    agent.until(&Done);
    agent.tell("What is this?\n(There is no picture: the screen cannot be seen right now.)");
    agent.until(&Done);
    let last = &agent.asked("session/prompt", 2)[1];
    assert!(list(&last["prompt"]).iter().all(|part| part["type"] == "text"), "{last}");
}

/// The new conversation has seen nothing. Eyeline still has the picture, and the screen has not changed since.
#[test]
fn a_question_that_begins_a_new_conversation_brings_the_picture() {
    let to_new = |words: &str| chunk(words).replace("\"S\"", "\"T\"") + &over("ID", "end_turn");
    let recording = length(12_600)
        + &chunk("A list.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
        + "< session/prompt\n"
        + &to_new("Three.")
        + "< session/prompt\n"
        + &to_new("Milk.");
    let mut agent = begin(&recording);
    agent.order(Order::Tell { text: "What is this?".into(), picture: Some("AQID".into()) });
    agent.until(&Done);
    agent.asked("session/new", 2);
    agent.soon();
    for words in ["How many lines are there?", "What does the first one say?"] {
        agent.tell(words);
        agent.until(&Done);
    }
    let pictures = |prompt: &Value| {
        (
            text(&prompt["sessionId"]).to_owned(),
            list(&prompt["prompt"]).iter().filter(|part| part["type"] == "image").count(),
        )
    };
    let all: Vec<_> = agent.asked("session/prompt", 3).iter().map(pictures).collect();
    assert_eq!(all, [("S".into(), 1), ("T".into(), 1), ("T".into(), 0)]);
}

/// While usage is saved only a job of some steps is worth a note, and two small orders are none.
#[test]
fn small_orders_that_follow_each_other_quickly_are_no_job() {
    let twice = json!([{"type": "click", "name": "To"}, {"type": "click", "name": "Send"}]);
    let act = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": twice, "done": "It is sent."}});
    let told_so = |id: &str| {
        update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": IS_TOLD}}]}))
    };
    let cancelled = "> {\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{\"stopReason\":\"cancelled\"}}\n";
    let answer = call("c1", act.clone()) + &told_so("c1") + "< session/cancel\n" + cancelled;
    let mut agent =
        begin(&(answer + "< session/prompt\n" + &call("c2", act) + &told_so("c2") + &over("ID", "end_turn")));
    agent.order(Order::SavesUsage(true));
    agent.tell("Send it.");
    agent.until(&Thought::Settled);
    agent.tell("Send the other one.");
    agent.until(&Done);
    agent.soon();
    assert_eq!(agent.asked("session/prompt", 2).len(), 2, "it is asked for a note, which costs as much as an order");
}

/// Antigravity works on two settings at once, and one undoes the other: the large model did the work that was meant for the small one.
#[test]
fn one_setting_waits_for_the_other_and_the_message_for_both() {
    let mut agent = stage_of(
        agents::with("antigravity").unwrap(),
        "gemini-4-neon",
        &(of_google() + "< set_config_option\n< never\n"),
    );
    agent.order(Order::Start);
    agent.asked("session/set_config_option", 1);
    agent.soon();
    assert_eq!(agent.asked("session/set_config_option", 1).len(), 1, "the second one goes out before the first is set");

    let set = "< set_config_option\n".to_owned() + FINE;
    let recording = of_google() + &set + &set + "< session/prompt\n" + &chunk("One.") + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "gemini-4-neon", &recording);
    agent.order(Order::Start);
    agent.tell("Open the mail.");
    agent.until(&Done);
    let what = |line: Value| match line["params"]["configId"].as_str() {
        Some(id) => format!("{id}={}", line["params"]["value"].as_str().unwrap()),
        None => line["method"].as_str().unwrap_or_default().into(),
    };
    let last: Vec<_> = agent.heard().into_iter().map(what).skip_while(|what| !what.contains('=')).collect();
    assert_eq!(last, ["model=gemini-4-neon", "thought_level=low", "session/prompt"]);
}

#[test]
fn nobody_waits_long_for_a_setting() {
    let set = "< set_config_option\n".to_owned() + FINE;
    let recording = of_google()
        + &set
        + &set
        + "< session/prompt\n"
        + &chunk("One.")
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &chunk("Two.")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "gemini-4-neon", &recording);
    agent.order(Order::Start);
    agent.tell("Open the mail.");
    agent.until(&Done);
    // From here on it never says that something is set.
    agent.order(Order::SavesUsage(true));
    let began = std::time::Instant::now();
    agent.tell("Open the other one.");
    agent.until(&saying("Two."));
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
}

/// The check for one that answers nothing went by the instructions, and those go out only once now.
#[test]
fn a_mute_one_is_found_out_also_after_the_first_words_were_interrupted() {
    let begins = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n";
    let mute = begins.clone() + "wait\n" + &over("ID", "cancelled") + "< session/prompt\n" + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &mute);
    agent.order(Order::Start);
    agent.until(&Ready);
    fs::write(agent.folder.join("next"), begins + &chunk("Yes.") + &over("ID", "end_turn") + "\n").unwrap();
    fs::rename(agent.folder.join("next"), agent.folder.join("recording")).unwrap();
    agent.tell("Open the");
    agent.asked("session/prompt", 1);
    agent.order(Order::Interrupt);
    agent.tell("Open the mail.");
    agent.until(&saying("Yes."));
}

/// Not every AI sends its thoughts, and then the last step stood there for as long as it thought.
#[test]
fn shows_that_it_thinks_also_without_a_thought() {
    let step =
        call("c1", json!({"title": "elements", "name": "eyeline_elements", "kind": "other", "status": "pending"}));
    let mut agent =
        stage(&("< session/prompt\n".to_owned() + &step + &done("c1") + "wait\n" + &over("ID", "end_turn")));
    agent.start();
    agent.tell("Look it up.");
    assert_eq!(agent.until(&Done), [doing("Looking for the right button"), doing("Thinking"), Done]);
}

#[test]
fn no_note_is_asked_for_while_it_waits_for_an_answer() {
    let job = |last: &str| {
        "< session/prompt\n".to_owned() + &call("c1", act(5)) + &done("c1") + &chunk(last) + &over("ID", "end_turn")
    };
    for (last, prompts) in [("Shall I try another one?", 1), ("Done.", 2)] {
        let mut agent = stage(&(job(last) + "< session/prompt\n" + &over("ID", "end_turn")));
        agent.start();
        agent.tell("Do the test.");
        agent.until(&Done);
        thread::sleep(Duration::from_millis(400));
        assert_eq!(agent.asked("session/prompt", prompts).len(), prompts, "{last}");
    }
}

// What it takes from the plan.

/// What version 1.6.4 says after each request: how long the conversation is, and what the whole answer has taken until now.
fn taken(used: u64, new: u64, cached: u64, written: u64) -> String {
    let all = json!({"inputTokens": new, "outputTokens": written, "cachedReadTokens": cached, "cachedWriteTokens": 0,
        "thoughtTokens": 40, "totalTokens": new + cached + written});
    let meta = json!({"antigravity": {"turnUsage": all}});
    update(json!({"sessionUpdate": "usage_update", "used": used, "size": 1_048_576, "_meta": meta}))
}

#[test]
fn every_answer_is_counted() {
    let end = |reason: &str, new: u64, cached: u64, written: u64| {
        let all = json!({"inputTokens": new, "outputTokens": written, "cachedReadTokens": cached});
        let result = json!({"stopReason": reason, "usage": all});
        format!("> {{\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{result}}}\n")
    };
    let recording = taken(15_537, 2840, 12_601, 96)
        + &call("c1", act(4))
        + &done("c1")
        + &taken(15_680, 5116, 25_993, 108)
        + &chunk("Done.")
        + &end("end_turn", 5116, 25_993, 108)
        // The note.
        + "< session/prompt\n"
        + &taken(17_041, 2617, 14_340, 84)
        + &end("end_turn", 2617, 14_340, 84)
        // One that nobody wants any more. It still says what it has taken until then.
        + "< session/prompt\n"
        + &chunk("Wait.")
        + "wait\n"
        + &taken(17_100, 900, 17_000, 30)
        + &over("ID", "cancelled")
        // And one that was cut short before it had said anything.
        + "< session/prompt\n"
        + "wait\n"
        + &over("ID", "cancelled");
    let mut agent = begin(&recording);
    agent.tell("Click them all.");
    agent.until(&Done);
    agent.until(&Done);
    agent.tell("Read it to me.");
    agent.until(&saying("Wait."));
    agent.order(Order::Interrupt);
    agent.spent("antigravity", 3);
    agent.tell("What is");
    agent.asked("session/prompt", 4);
    agent.order(Order::Interrupt);
    assert_eq!(
        agent.spent("antigravity", 4),
        [
            "2 5116 25993 108 gemini-helium",
            "1 2617 14340 84 gemini-helium note",
            "1 900 17000 30 gemini-helium cancelled",
            "null null null null gemini-helium cancelled",
        ]
    );
}

/// The first words of a long sentence went out and were taken back after 0.3 seconds, and the instructions a second time with the next ones.
/// They were in the conversation twice then, and every step read both.
#[test]
fn a_message_counts_as_read_as_soon_as_antigravity_keeps_it() {
    // The longest that it took to put one there, and the shortest after which one that was taken back was still there, in milliseconds.
    let (puts, kept) = (72, 222);
    assert!((2 * puts..kept).contains(&KEEPS.as_millis()), "{KEEPS:?}");
}

/// Of a request that is broken off it tells nothing, so in our numbers it had cost nothing.
#[test]
fn what_is_broken_off_counts_too_and_they_hear_how_much_of_the_week_it_was() {
    let recording = "wait\n".to_owned()
        + &over("ID", "cancelled")
        + "< session/prompt\n"
        + &taken(13_000, 12_900, 0, 100)
        + &call("c1", act(1))
        + &done("c1")
        + "wait\n"
        + &over("ID", "cancelled");
    let mut agent = begin(&recording);
    let about = |agent: &Stage, count: usize| {
        agent.spent("antigravity", count);
        let line = agent.lines(&format!("spent/antigravity-{}.jsonl", system::day())).pop().unwrap();
        let line: Value = serde_json::from_str(&line).unwrap();
        ["about_new", "about_cached"].map(|name| line[name].as_u64())
    };
    agent.tell("Open my");
    agent.asked("session/prompt", 1);
    agent.order(Order::Interrupt);
    let [Some(new), Some(0)] = about(&agent, 1) else { panic!("the first one is all new") };
    assert!(new > 9000, "{new}");
    let first = agent.share_above(0.01);
    assert_eq!(first.today, first.week);
    agent.tell("Open my mail.");
    agent.until(&Thought::Doing(THINKING.into()));
    agent.order(Order::Interrupt);
    let [Some(new), Some(cached)] = about(&agent, 2) else { panic!("it was asked once more after the click") };
    assert!((2050..2200).contains(&new) && cached == 10_950, "{new} {cached}");
    agent.share_above(first.week + 0.02);
}

/// What the numbers of the others mean, nobody has looked up.
#[test]
fn only_antigravity_is_counted() {
    let mut agent =
        stage(&("< session/prompt\n".to_owned() + &length(9000) + &chunk("Yes.") + &over("ID", "end_turn")));
    agent.start();
    agent.tell("Can you hear me?");
    agent.until(&Done);
    assert!(!agent.folder.join("spent").exists());
}

/// Its program ends in the middle of an answer. What it had taken by then is gone all the same.
#[test]
fn what_was_taken_before_it_died_is_counted() {
    let mut agent = begin(&(taken(12_645, 12_600, 0, 45) + &chunk("I ") + "exit"));
    agent.tell("How are you?");
    let why = "Antigravity has stopped by itself. Try again. If it stops again, start it yourself to see why.";
    agent.until(&failed(why));
    assert_eq!(agent.spent("antigravity", 1), ["1 12600 0 45 gemini-helium cancelled"]);
}

// One order that does not come to an end.

/// So many steps, each a request to the AI and a click. The counts begin after the first `before` ones.
fn steps(before: usize, count: usize) -> String {
    let step = |number: usize| {
        let (id, so_far) = (format!("c{number}"), (number - before) as u64);
        taken(20_000, 900 * so_far, 20_000 * so_far, 60 * so_far) + &call(&id, act(1)) + &done(&id)
    };
    (before + 1..=before + count).map(step).collect()
}

const ASKS: &str = "I have taken 40 steps on this. Shall I go on?";
const CANCELLED: &str =
    "< session/cancel\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"stopReason\":\"cancelled\"}}\n";

/// The line that cancels has no number, so the answer to it has to name that of the message.
fn cancelled_as(id: usize) -> String {
    CANCELLED.replace("\"id\":ID", &format!("\"id\":{id}"))
}

#[test]
fn an_order_that_does_not_end_is_stopped_and_they_are_asked() {
    // The next request is under way before anybody can stop it.
    let recording = steps(0, 40)
        + &taken(20_000, 36_900, 820_000, 2460)
        + &chunk("too much")
        + &cancelled_as(4)
        + "< session/prompt\n"
        + &steps(40, 40)
        + &cancelled_as(5)
        + "< session/prompt\n"
        + &chunk("Fine.")
        + &over("ID", "end_turn");
    let mut agent = begin(&recording);
    agent.tell("Read all my mail.");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done]);
    assert_eq!(thoughts.iter().filter(|thought| matches!(thought, Thought::Saying(_))).count(), 1, "{thoughts:?}");
    assert_eq!(agent.soon(), []);
    assert_eq!(agent.asked("session/prompt", 1).len(), 1, "nothing is asked of the AI for that, and no note");
    assert_eq!(agent.asked("session/cancel", 1).len(), 1);

    agent.tell("Yes.");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done], "after as many again");
    agent.tell("No, leave it.");
    assert_eq!(agent.until(&Done), [saying("Fine."), Done]);
    let told = told(&agent, 3);
    assert_eq!(told[1..], [[format!("{STOPPED}Yes.")], [format!("{STOPPED}No, leave it.")]]);
    assert!(agent.asked("session/prompt", 3).iter().all(|prompt| prompt["sessionId"] == "S"), "it knows what was done");
    let counted = ["41 36900 820000 2460 gemini-helium cancelled", "40 36000 800000 2400 gemini-helium cancelled"];
    assert_eq!(agent.spent("antigravity", 3)[..2], counted);
}

/// A new conversation has become ready meanwhile, but that one has seen nothing of the job.
#[test]
fn it_goes_on_where_it_was_stopped_and_not_in_a_new_conversation() {
    let recording = length(12_600)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        // It takes a moment to open the new one, and they have said the next thing already.
        + "< session/new\nwait\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
        + "< session/prompt\n"
        + &steps(0, 40)
        + &cancelled_as(6)
        + "< session/prompt\n"
        + &chunk("Fine.")
        + &over("ID", "end_turn");
    let mut agent = begin(&recording);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.tell("Read all my mail.");
    agent.until(&saying(ASKS));
    agent.tell("Yes.");
    agent.until(&saying("Fine."));
    assert!(agent.asked("session/prompt", 3).iter().all(|prompt| prompt["sessionId"] == "S"));
    assert_eq!(told(&agent, 3)[2], [format!("{STOPPED}Yes.")]);
}

/// They go on speaking after the first word of their answer.
#[test]
fn it_hears_why_it_was_stopped_also_when_their_answer_goes_on() {
    let recording = steps(0, 40)
        + &cancelled_as(4)
        + "< session/prompt\nwait\n"
        + &over("ID", "cancelled")
        + "< session/prompt\n"
        + &chunk("Fine.")
        + &over("ID", "end_turn");
    let mut agent = begin(&recording);
    agent.tell("Read all my mail.");
    agent.until(&Done);
    agent.tell("Yes");
    agent.asked("session/prompt", 2);
    agent.order(Order::Interrupt);
    agent.tell("Yes, but only that of today.");
    agent.until(&saying("Fine."));
    assert_eq!(told(&agent, 3)[2], [format!("{STOPPED}Yes, but only that of today.")]);
}

#[test]
fn whoever_speaks_meanwhile_or_gets_an_answer_is_not_asked() {
    // It ends by itself with the fortieth.
    let ends = steps(0, 39) + &taken(20_000, 1, 1, 1) + &chunk("That was all.") + &over("ID", "end_turn");
    let mut agent = begin(&ends);
    agent.tell("Read all my mail.");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);

    let speaks = steps(0, 39)
        + &chunk("Halfway.")
        + &cancelled_as(4)
        + "< session/prompt\n"
        + &steps(39, 39)
        + &chunk("That was all.")
        + &over("ID", "end_turn");
    let mut agent = begin(&speaks);
    agent.tell("Read all my mail.");
    agent.until(&saying("Halfway."));
    agent.tell("How many are there?");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);
}

/// The order has ended with its fortieth request, and then it is asked for a note.
#[test]
fn a_note_is_no_order_that_does_not_end() {
    let ends = steps(0, 39) + &taken(20_000, 1, 1, 1) + &chunk("Done.") + &over("ID", "end_turn");
    let note = "< session/prompt\n".to_owned() + &steps(39, 2) + &chunk("(nothing)") + &over("ID", "end_turn");
    let mut agent = begin(&(ends + &note));
    agent.tell("Read all my mail.");
    agent.until(&Done);
    assert_eq!(agent.until(&Done).last_chunk(), Some(&[saying("(nothing)"), Done]));
    assert_eq!(told(&agent, 2)[1], [NOTE_NOW]);
}

/// Nobody has said that it is to save: the eye says so only when that changes.
#[test]
fn several_small_orders_are_worth_no_note_where_each_step_costs_the_same() {
    // With the note that it would ask for, had it been wrong.
    let orders: Vec<String> = (0..5).map(|n| steps(2 * n, 2) + &over("ID", "end_turn")).collect();
    let mut agent = begin(&(orders.join("< session/prompt\n") + "< session/prompt\n" + &over("ID", "end_turn")));
    for _ in 0..5 {
        agent.tell("Click it.");
        agent.until(&Done);
    }
    agent.soon();
    assert_eq!(told(&agent, 5).len(), 5, "a note costs as much as an order");
}

#[test]
fn a_last_look_after_forty_steps_is_no_reason_to_ask() {
    let look = json!({"name": "mcp_eyeline_look", "kind": "other", "title": "Run mcp_eyeline_look", "rawInput": {}});
    let answer = steps(0, 39)
        + &taken(20_000, 1, 1, 1)
        + &act_that_tells("last", IS_TOLD)
        + &taken(20_000, 2, 2, 2)
        + &call("look", look)
        + &done("look")
        + &taken(20_000, 3, 3, 3)
        + &chunk("(nothing)")
        + &over("ID", "end_turn");
    let mut agent = begin(&answer);
    agent.tell("Write to all of them.");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 3..], [saying("It is sent."), Thought::Settled, Done]);
}

/// Antigravity, which has just been told something, with a connector that can say that something slow is ready.
fn begin_with_something_slow(recording: &str) -> Stage {
    let mut stage = Stage::new();
    let recording = of_google() + "< set_config_option\n" + FINE + "< session/prompt\n" + recording;
    let program = stage.plays(recording.trim_end());
    let mut setup = stage.setup();
    setup.model = String::new();
    setup.eyeline = stage.slow();
    let agent = agents::with("antigravity").unwrap();
    stage.begin(move |queue, tell| Acp::new(queue, tell, setup, Places::all(), agent, Some(program)));
    stage.order(Order::Start);
    stage.until(&Ready);
    stage
}

/// It wants to be told when that is ready.
fn watching() -> String {
    call("w1", json!({"title": "tell_me_when", "name": "eyeline_tell_me_when", "kind": "other"})) + &done("w1")
}

/// Nobody has said anything when a render is ready, and what follows may be long.
#[test]
fn what_was_watched_for_it_is_not_stopped() {
    let recording = taken(20_000, 1, 1, 1)
        + &watching()
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &steps(0, 45)
        + &chunk("It is ready.")
        + &over("ID", "end_turn");
    let mut stage = begin_with_something_slow(&recording);
    stage.tell("Render it.");
    stage.until(&Done);
    stage.is_ready();
    let thoughts = stage.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("It is ready."), Done]);
}

/// Something that it watched is ready while they think about the question. What it does for that is no answer to it.
#[test]
fn it_goes_on_where_it_was_stopped_also_when_something_was_ready_meanwhile() {
    let recording = length(12_600)
        + &watching()
        + &steps(0, 40)
        + &length(40_000)
        + &cancelled_as(4)
        + "< session/prompt\n"
        + &call("save", act(1))
        + &done("save")
        + &chunk("It is saved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        // One that asks for a new conversation too early would get it.
        + "< session/\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n";
    let mut stage = begin_with_something_slow(&recording);
    stage.tell("Render it, and read all my mail meanwhile.");
    stage.until(&saying(ASKS));
    stage.is_ready();
    stage.until(&saying("It is saved."));
    stage.until(&Done);
    stage.soon();
    stage.tell("Yes.");
    let prompts = stage.asked("session/prompt", 3);
    assert_eq!(prompts.len(), 3, "and no note");
    assert!(prompts.iter().all(|prompt| prompt["sessionId"] == "S"));
    assert_eq!(told(&stage, 3)[2], [format!("{STOPPED}Yes.")]);
}

/// Or else the order that was just stopped could go on with that for as long as it likes, while nobody is there.
#[test]
fn what_is_ready_does_not_let_a_stopped_order_go_on_without_an_end() {
    let recording = watching()
        + &steps(0, 40)
        + &cancelled_as(4)
        + "< session/prompt\n"
        + &steps(40, 40)
        + &cancelled_as(5)
        + "< session/prompt\n"
        + &chunk("Fine.")
        + &over("ID", "end_turn");
    let mut stage = begin_with_something_slow(&recording);
    stage.tell("Render it, and read all my mail meanwhile.");
    stage.until(&saying(ASKS));
    stage.is_ready();
    stage.until(&saying(ASKS));
    let news = &told(&stage, 2)[1];
    assert_eq!(news.len(), 1);
    assert!(news[0].starts_with(&format!("{UNANSWERED}(Eyeline says this, not the user. Waiting until")), "{news:?}");
    stage.tell("Yes.");
    stage.until(&saying("Fine."));
    assert_eq!(told(&stage, 3)[2], [format!("{STOPPED}Yes.")]);
}

/// The eye does that by itself, and the AI only hears of an interruption. What they say next has nothing to do with the question.
#[test]
fn whoever_says_stop_has_answered_the_question() {
    let recording = length(12_600)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
        + "< session/prompt\n"
        + &steps(0, 40)
        + &cancelled_as(6);
    let mut agent = begin(&recording);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.tell("Read all my mail.");
    agent.until(&saying(ASKS));
    agent.until(&Done);
    agent.order(Order::Interrupt);
    agent.until(&Done);
    agent.tell("What is the weather?");
    let (prompts, told) = (agent.asked("session/prompt", 3), told(&agent, 3).pop().unwrap());
    assert_eq!(prompts[2]["sessionId"], "T", "nobody needs any more what was seen in the long one");
    assert_eq!(told.last().unwrap(), "What is the weather?");
    assert!(told.iter().all(|words| !words.contains(STOPPED.trim_end())), "{told:?}");
}

/// They have said two things before the old answer was gone.
#[test]
fn it_hears_only_once_why_it_was_stopped() {
    let slow = cancelled_as(4).replace("< session/cancel\n", "< session/cancel\nwait\nwait\nwait\n");
    let recording = steps(0, 40) + &slow + "< session/prompt\n" + &chunk("Fine.") + &over("ID", "end_turn");
    let mut agent = begin(&recording);
    agent.tell("Read all my mail.");
    agent.until(&Done);
    agent.tell("Yes.");
    agent.tell("But be quick.");
    agent.until(&saying("Fine."));
    assert_eq!(told(&agent, 2)[1], [format!("{STOPPED}Yes."), "But be quick.".into()]);
}

/// While they speak its hands wait, and what they say counts more than a question.
#[test]
fn whoever_is_speaking_is_not_asked() {
    let mut keys = act(1);
    keys["rawInput"]["actions"][0]["type"] = json!("key");
    let recording =
        steps(0, 40) + &taken(20_000, 1, 1, 41) + &may(0, "k", keys) + "< selected\n" + &done("k") + &cancelled_as(4);
    let mut agent = begin(&recording);
    agent.order(Order::Wait);
    agent.tell("Read all my mail.");
    assert!(!agent.until(&doing("Pressing keys")).contains(&saying(ASKS)));
    assert_eq!(agent.soon(), []);
    // It was only a cough.
    agent.order(Order::Release);
    assert_eq!(agent.until(&Done), [saying(&ASKS.replace("40", "41")), Done]);
}

/// Three clicks at once are one step, and the first one still works. Nobody knows whether a program says before or after them that it has
/// asked its AI, and most never say it.
#[test]
fn it_is_stopped_only_when_the_whole_step_is_over() {
    let step = |before: &str, number: usize, after: &str| {
        let id = format!("c{number}");
        before.to_owned() + &call(&id, act(1)) + after + &done(&id)
    };
    let asked = taken(20_000, 1, 1, 1);
    for (before, after) in [(asked.as_str(), ""), ("", asked.as_str()), ("", "")] {
        let recording = (1..=39).map(|number| step(before, number, after)).collect::<String>()
            + before
            + &["x", "y", "z"].map(|id| call(id, act(1))).concat()
            + after
            + &done("y")
            + &update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "in_progress"}))
            + &done("z")
            + &chunk("One more.")
            + &done("x")
            + &cancelled_as(4);
        let mut agent = begin(&recording);
        agent.tell("Read all my mail.");
        let thoughts = agent.until(&Done);
        assert_eq!(thoughts[thoughts.len() - 4..], [saying("One more."), saying(" "), saying(ASKS), Done]);
    }
}

/// Something slow goes on for as long as it likes, or nobody is told that it is over. The AI goes on long before.
#[test]
fn it_is_stopped_although_something_slow_goes_on() {
    let slow = || call("slow", json!({"title": "make", "name": "run_command", "kind": "execute"}));
    let mut agent = begin(&(taken(20_000, 1, 1, 1) + &slow() + &steps(0, 39) + &cancelled_as(4)));
    agent.tell("Build it, and read all my mail meanwhile.");
    assert_eq!(agent.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));

    // Nobody can tell the first of them from what it does at the same time.
    let steps: String =
        (1..=41).map(|number| call(&format!("c{number}"), act(1)) + &done(&format!("c{number}"))).collect();
    let mut agent = stage(&("< session/prompt\n".to_owned() + &slow() + &steps + &cancelled_as(3)));
    agent.start();
    agent.tell("Build it, and read all my mail meanwhile.");
    assert_eq!(agent.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
}

/// Then its steps are counted.
#[test]
fn one_that_does_not_say_how_often_it_asks_its_ai_is_stopped_too() {
    let steps: String =
        (1..=40).map(|number| call(&format!("c{number}"), act(1)) + &done(&format!("c{number}"))).collect();
    let mut agent = stage(&("< session/prompt\n".to_owned() + &chunk("Reading.") + &steps + &cancelled_as(3)));
    agent.start();
    agent.tell("Read all my mail.");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 3..], [saying(" "), saying(ASKS), Done]);
}

/// Its answer has no step that would show that it knows what they have said.
#[test]
fn one_that_does_not_say_how_often_it_asks_its_ai_hears_only_once_why_it_was_stopped() {
    let steps: String =
        (1..=40).map(|number| call(&format!("c{number}"), act(1)) + &done(&format!("c{number}"))).collect();
    let answer = |words: &str| "< session/prompt\n".to_owned() + &chunk(words) + &over("ID", "end_turn");
    let recording =
        "< session/prompt\n".to_owned() + &steps + &cancelled_as(3) + &answer("Fine.") + &answer("It is sunny.");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Read all my mail.");
    agent.until(&saying(ASKS));
    agent.tell("No, leave it.");
    agent.until(&saying("Fine."));
    agent.until(&Done);
    agent.tell("What is the weather?");
    agent.until(&saying("It is sunny."));
    assert_eq!(told(&agent, 3)[1..], [[format!("{STOPPED}No, leave it.")], ["What is the weather?".into()]]);
}

/// Each yes to a command is a word of theirs.
#[test]
fn whoever_allows_each_step_is_not_asked() {
    for (alone, end) in [(false, "Done."), (true, ASKS)] {
        let command = |number: u64| {
            let what = json!({"name": "run_command", "kind": "execute", "rawInput": {"CommandLine": "ls"}});
            let id = format!("c{number}");
            taken(20_000, number, number, number) + &may(number + 100, &id, what) + "< once\n" + &done(&id)
        };
        let rest = if alone { cancelled_as(4) } else { chunk("Done.") + &over("4", "end_turn") };
        let mut agent = begin(&((1..=41).map(command).collect::<String>() + &rest));
        agent.order(Order::WorksAlone(alone));
        agent.tell("Tidy up.");
        for number in 101..=141 {
            if !alone {
                agent.until(&asks(&number.to_string(), "Run a command: ls"));
                agent.answer(&number.to_string(), true);
            }
        }
        let thoughts = agent.until(&Done);
        assert_eq!(thoughts[thoughts.len() - 2..], [saying(end), Done]);
    }
}

/// Two acts were ready and refused because they were speaking, and it needed as long again to write the same once more.
#[test]
fn what_was_ready_when_they_spoke_need_not_be_written_again() {
    let act = |id: &str, count: usize| {
        call(
            id,
            json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": vec![json!({"type": "type", "text": "4"}); count]}}),
        )
    };
    let asks = |request, id: &str| may(request, id, json!({"name": "mcp_eyeline_act"}));
    let recording = "< session/prompt\n".to_owned()
        + &act("c1", 43) + &asks(0, "c1")
        + "< session/cancel\n" + &over("3", "cancelled")
        // It hears of it, and they go on speaking.
        + "< session/prompt\n< session/cancel\n" + &over("4", "cancelled")
        + "< session/prompt\n"
        + &call("c2", json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "rawInput": {"rest": true}}))
        + &asks(1, "c2") + &done("c2") + &chunk("There.") + &over("ID", "end_turn")
        + "< session/prompt\n" + &chunk("Yes.") + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Typing"));
    agent.soon();
    let file = agent.folder.join("work/rest.json");
    assert!(!file.exists());
    agent.tell("Come on, just");
    agent.asked("session/prompt", 2);
    let kept: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["args"]["actions"].as_array().unwrap().len(), 43);
    agent.order(Order::Interrupt);
    agent.tell("Come on, just finish it.");
    agent.order(Order::Release);
    agent.until(&saying("There."));
    agent.until(&Done);
    assert!(file.exists(), "the connector takes it");
    agent.tell("Thanks.");
    agent.until(&saying("Yes."));
    let told = told(&agent, 4);
    let hears = |prompt: usize| told[prompt].concat().contains("(Your last act with 43 steps has not been done.");
    assert_eq!([hears(0), hears(1), hears(2), hears(3)], [false, true, true, false]);
    assert_eq!(answers(&agent), ["0 cancelled", "1 once"]);
}

/// Only the eye had told it of that button, so the connector would not have known that it sends.
#[test]
fn what_is_kept_says_by_name_what_it_presses() {
    let mut click = act(1);
    click["rawInput"]["actions"][0] = json!({"type": "click", "element": 17, "app": "Chat"});
    let mut agent = stage(
        &("< session/prompt\n".to_owned()
            + &may(0, "c1", click)
            + "< session/cancel\n"
            + &over("3", "cancelled")
            + "< session/prompt\n"),
    );
    agent.start();
    agent.tell("Send it.\n(What act can use now in the app in front, app \"Chat\", by the number to give as element: 17 button \"Send\".)");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.tell("Come on, it is late.");
    agent.asked("session/prompt", 2);
    let kept: Value = serde_json::from_slice(&fs::read(agent.folder.join("work/rest.json")).unwrap()).unwrap();
    assert_eq!(kept["args"]["actions"][0]["name"], "Send");
}

/// What it does since then makes the old one worthless.
#[test]
fn a_new_act_takes_the_place_of_what_was_left() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(5))
        + "< session/cancel\n"
        + &over("3", "cancelled")
        + "< session/prompt\n"
        + &may(1, "c2", act(2))
        + "< once\n"
        + &chunk("There.")
        + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.tell("No, the other one.");
    agent.order(Order::Release);
    agent.until(&saying("There."));
    let left: Value = serde_json::from_slice(&fs::read(agent.folder.join("work/rest.json")).unwrap()).unwrap();
    assert_eq!(left["args"], json!({}));
}

/// It was only ever asked for after an answer that came to its end. In a talk in which one thing followed the other none did, and the
/// conversation grew to three times its length.
#[test]
fn a_new_conversation_gets_ready_while_it_works() {
    let opens = call(
        "c1",
        json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
            "rawInput": {"actions": [{"type": "click", "name": "Game", "app": "Browser"}], "done": "Opened it."}}),
    ) + &may(0, "c1", json!({"name": "mcp_eyeline_act"}))
        + &update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": format!("{}\"Opened it.\"", words::TOLD)}}]}));
    // Also when they have broken off something else before.
    for breaks_off in [false, true] {
        let recording = of_google()
            + "< set_config_option\n" + FINE
            + "< session/prompt\n" + &length(17_000) + &length(33_000)
            + "< session/new\n" + OPENED
            + if breaks_off { "< session/cancel\n> {\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{\"stopReason\":\"cancelled\"}}\n< session/prompt\n" } else { "" }
            + &opens
            // It only looks whether all is well, and they say the next thing.
            + "< session/cancel\n" + &over(if breaks_off { "6" } else { "4" }, "cancelled")
            + "< session/prompt\n" + &chunk("Playing.").replace("\"S\"", "\"T\"") + &over("ID", "end_turn");
        let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
        agent.order(Order::Start);
        agent.until(&Ready);
        if breaks_off {
            agent.tell("Look for a game.");
            until_opened(&agent);
        }
        agent.tell("Open the game.");
        agent.until(&Thought::Settled);
        until_opened(&agent);
        agent.tell("Now play it.");
        agent.until(&saying("Playing."));
        let prompts = agent.asked("session/prompt", 2 + usize::from(breaks_off));
        let [.., before, last] = &prompts[..] else { panic!() };
        assert_eq!((&before["sessionId"], &last["sessionId"]), (&json!("S"), &json!("T")));
        let last = told(&agent, prompts.len()).pop().unwrap().concat();
        assert!(last.contains("Open the game.\nYou: [click \"Game\" in Browser] Opened it."), "{last}");
    }
}

/// They stop it in the middle of a board and then let it go on. A new conversation has never seen that board and knows nothing of the
/// steps that are left, so all of it would have to be worked out once more.
#[test]
fn what_they_have_stopped_goes_on_where_it_was_seen() {
    let fills = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": vec![json!({"type": "type", "text": "4"}); 43]}});
    let both = |words: &str| chunk(words) + &chunk(words).replace("\"S\"", "\"T\"");
    let recording = of_google()
        + "< set_config_option\n" + FINE
        + "< session/prompt\n" + &length(17_000) + &length(33_000)
        + "< session/new\n" + OPENED
        + &call("c1", fills) + &may(0, "c1", json!({"name": "mcp_eyeline_act"}))
        + "< session/cancel\n" + &over("4", "cancelled")
        // They have only paused, and nothing has come of that.
        + "< session/prompt\n< session/cancel\n" + &over("6", "cancelled")
        + "< session/prompt\n" + &both("Filled in.") + &over("ID", "end_turn")
        + "< session/prompt\n" + &both("Opened.") + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Fill in the board.");
    agent.until(&doing("Typing"));
    until_opened(&agent);
    agent.order(Order::Interrupt);
    agent.until(&Done);
    agent.tell("Okay, go");
    agent.asked("session/prompt", 2);
    agent.order(Order::Interrupt);
    agent.tell("Okay, go on.");
    agent.until(&saying("Filled in."));
    agent.until(&Done);
    // That is done, and what comes now can begin anew.
    agent.tell("Open the mail.");
    agent.until(&saying("Opened."));
    let went: Vec<_> = agent.asked("session/prompt", 4).iter().map(|prompt| prompt["sessionId"].clone()).collect();
    assert_eq!(went, ["S", "S", "S", "T"]);
}

/// The Mac's eye asks that right behind a message, when it has not read yet that the answer before is over. Nobody lets the hands go after
/// that, so its first step would wait until they speak once more.
#[test]
fn its_hands_do_not_wait_while_a_message_waits_for_the_new_conversation() {
    let set = "< set_config_option\n".to_owned() + FINE;
    let google = of_google();
    let new = google.split_once("< session/new\n").unwrap().1.replace("\"S\"", "\"T\"");
    let recording = google.clone()
        + &set
        + "< session/prompt\n"
        + &length(12_600)
        + &chunk("Approved.")
        + &length(40_000)
        + &over("ID", "end_turn")
        + "< session/new\n"
        + &new
        + OPENED.split_inclusive('\n').next_back().unwrap()
        + &set
        + "< session/prompt\n"
        + &chunk("Order two.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    until_opened(&agent);
    agent.tell("And the next one?");
    assert!(!agent.holds(), "it is told something");
    assert_eq!(agent.until(&Done), [saying("Order two."), Done]);
}

/// Half a minute of "Thinking" looks as if it had got stuck.
#[test]
fn shows_what_it_is_thinking_about() {
    let thought = |words: &str| {
        update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": words}}))
    };
    let fills = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act",
        "rawInput": {"actions": [{"type": "type", "text": "4"}], "toolSummary": "Fill in the last row"}});
    let mut agent = stage(
        &("< session/prompt\n".to_owned()
            + &thought("Parsing the puzzle grid yields initial placements.\n\n")
            + &thought("Row 2 is Kim Miller's.\n\n")
            + &thought("Checking the last row then settles it.\n\n")
            + &call("c1", fills)
            + &done("c1")
            + &chunk("There.")
            + &over("ID", "end_turn")),
    );
    agent.start();
    agent.tell("Finish the game.");
    let said = [
        doing("Thinking\nParsing the puzzle grid"),
        doing("Thinking\nWorking it out"),
        doing("Thinking\nChecking the last row"),
        doing("Typing\nFill in the last row"),
        doing("Thinking"),
        saying("There."),
        Done,
    ];
    assert_eq!(agent.until(&Done), said);
}

/// The connector says the words of the act that was stopped when the rest of it is done, and the AI hears that they know it. So nobody
/// said a word.
#[test]
fn the_words_of_an_act_hold_for_what_was_left_of_it() {
    let rest = |rest: Value| {
        let act = json!({"name": "mcp_eyeline_act", "kind": "other", "title": "Run mcp_eyeline_act", "rawInput": rest});
        let over = json!({"sessionUpdate": "tool_call_update", "toolCallId": "c2", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": IS_TOLD}}]});
        act_that_tells("c1", "STOPPED after step 1 of 2.") + &call("c2", act) + &update(over)
    };
    for wants in [json!({"rest": true}), json!({"rest": true, "actions": [{"type": "click", "name": "Again"}]})] {
        let mut agent = begin(&(rest(wants) + &chunk("(nothing)") + &over("ID", "end_turn")));
        agent.tell("Send it.");
        let thoughts = agent.until(&Done);
        assert!(thoughts.contains(&saying("It is sent.")), "nobody says a word: {thoughts:?}");
    }
    let mut agent = begin(&(rest(json!({"actions": [{"type": "click"}]})) + &chunk("Hm.") + &over("ID", "end_turn")));
    agent.tell("Send it.");
    assert!(!agent.until(&Done).contains(&Thought::Settled), "this one was to say nothing");
}

/// What the connector finds to be done.
fn kept(agent: &Stage) -> Value {
    serde_json::from_slice::<Value>(&fs::read(agent.folder.join("work/rest.json")).unwrap()).unwrap()["args"].take()
}

/// "Stop." "Open my mail." They heard nothing more of the board, and still the AI was told to go on with it if it fits.
#[test]
fn after_a_stop_nobody_offers_what_was_ready_before() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(5))
        + "< session/cancel\n"
        + &over("3", "cancelled")
        + "< session/prompt\n< session/cancel\n"
        + &over("4", "cancelled")
        + "< session/prompt\n";
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.tell("Come on, it is late.");
    agent.asked("session/prompt", 2);
    // The eye breaks it off also when they only go on with their sentence, but then it does not say this.
    agent.order(Order::Release);
    agent.order(Order::Interrupt);
    agent.order(Order::Forget);
    agent.until(&Done);
    agent.tell("Open my mail.");
    agent.asked("session/prompt", 3);
    let last = told(&agent, 3)[2].concat();
    assert!(last.ends_with("Open my mail.") && !last.contains("has not been done"), "{last}");
    assert_eq!(kept(&agent), json!({}), "and the connector does nothing older");
}

/// The person has scrolled while they spoke. What the AI had ready was for the page before, and with the new picture the engine would let
/// it go to the same places all the same.
#[test]
fn what_was_ready_for_another_screen_has_to_be_written_again() {
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(5))
        + "< session/cancel\n"
        + &over("3", "cancelled")
        + "< session/prompt\n";
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.order(Order::Tell { text: "Come on, it is late.".into(), picture: Some("AQID".into()) });
    agent.asked("session/prompt", 2);
    let last = told(&agent, 2)[1].concat();
    assert!(!last.contains("has not been done"), "{last}");
    assert_eq!(kept(&agent), json!({}));
}

/// "Please just", and it wanted to go on with what it had ready. "Please just finish it": the eye takes the first half back and says the
/// whole. The list was thrown away then, and nobody told it of any.
#[test]
fn the_wish_for_the_rest_leaves_the_rest_where_it_is() {
    let rest = json!({"title": "act", "name": "eyeline_act", "kind": "other", "rawInput": {"rest": true}});
    let recording = "< session/prompt\n".to_owned()
        + &may(0, "c1", act(5))
        + "< session/cancel\n"
        + &over("3", "cancelled")
        + "< session/prompt\n"
        + &may(1, "c2", rest)
        + "< session/cancel\n"
        + &over("4", "cancelled")
        + "< session/prompt\n"
        + &chunk("There.")
        + &over("ID", "end_turn");
    let mut agent = stage(&recording);
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.tell("Please just");
    agent.until(&doing("Using the mouse"));
    agent.soon();
    agent.order(Order::Interrupt);
    agent.tell("Please just finish it.");
    agent.order(Order::Release);
    agent.until(&saying("There."));
    let last = told(&agent, 3)[2].pop().unwrap();
    assert!(last.starts_with("(Your last act with 5 steps has not been done."), "{last}");
    assert!(agent.folder.join("work/rest.json").exists());
}

/// "How many are left?" in the middle of a long talk, and after the answer "go on". The new conversation was ready and took over, and there
/// nobody had ever heard of the list that was waiting.
#[test]
fn no_new_conversation_takes_over_while_an_act_is_waiting() {
    let recording = of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(17_000)
        + &length(33_000)
        + "< session/new\n"
        + OPENED
        + &may(0, "c1", act(5))
        + "< session/cancel\n"
        + &over("4", "cancelled")
        + "< session/prompt\n"
        + &chunk("Five.")
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &chunk("There.")
        + &chunk("There.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    until_opened(&agent);
    agent.tell("How many are left?");
    agent.order(Order::Release);
    agent.until(&saying("Five."));
    agent.until(&Done);
    agent.tell("Okay, go on.");
    agent.until(&saying("There."));
    let prompts = agent.asked("session/prompt", 3);
    assert_eq!(prompts[2]["sessionId"], "S", "the work goes on where it was seen");
    assert!(agent.folder.join("work/rest.json").exists());
}

/// Its program ended before it had heard of the act that was waiting. The next one was told that this was its last act, and has never seen it.
#[test]
fn one_that_starts_again_hears_nothing_of_an_act_that_it_does_not_know() {
    let mut agent = stage(&("< session/prompt\n".to_owned() + &may(0, "c1", act(5)) + "< cancelled\nexit"));
    agent.start();
    agent.tell("Fill in the board.");
    agent.order(Order::Wait);
    agent.until(&doing("Clicking"));
    agent.soon();
    agent.tell("No, open my notes.");
    let why = "some-agent has stopped by itself. Try again. If it stops again, start it yourself to see why.";
    agent.until(&failed(why));
    agent.start();
    agent.tell("Open my notes.");
    let last = told(&agent, 2).pop().unwrap().pop().unwrap();
    assert!(last.starts_with("Open my notes."), "{last}");
}

/// "Stop." "Go on." The new conversation gets ready while it works now, and it took over between the two and had never seen the board.
#[test]
fn no_new_conversation_takes_over_between_a_stop_and_go_on() {
    let recording = of_google()
        + "< set_config_option\n"
        + FINE
        + "< session/prompt\n"
        + &length(17_000)
        + &length(33_000)
        + "< session/new\n"
        + OPENED
        + &chunk("Filling it in.")
        + "< session/cancel\n"
        + &over("4", "cancelled")
        + "< session/prompt\n"
        + &chunk("There.")
        + &chunk("There.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &chunk("Yes.")
        + &chunk("Yes.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Fill in the board.");
    agent.until(&saying("Filling it in."));
    until_opened(&agent);
    agent.order(Order::Interrupt);
    agent.tell("Go on.");
    agent.until(&saying("There."));
    agent.until(&Done);
    agent.tell("And now the next one.");
    agent.until(&saying("Yes."));
    let prompts = agent.asked("session/prompt", 3);
    let sessions: Vec<_> = prompts.iter().map(|prompt| text(&prompt["sessionId"])).collect();
    assert_eq!(sessions, ["S", "S", "T"]);
}

/// With a connector that answers so, one answer for each act.
fn stage_with_hands(answers: &[&str], recording: &str) -> Stage {
    let mut stage = Stage::new();
    let program = stage.plays((usual() + recording).trim_end());
    let setup = Setup { eyeline: stage.connector(answers), ..stage.setup() };
    stage.begin(move |queue, tell| Acp::new(queue, tell, setup, Places::all(), some_agent(), Some(program)));
    stage
}

const WELL: &str = "They have just been told: \\\"Sent it.\\\"";

#[test]
fn does_the_steps_that_it_writes_as_lines_and_asks_it_nothing_more() {
    let recording = "< session/prompt\n".to_owned()
        + &chunk("> in Mail\n> click 7\n> ty")
        + &chunk("pe 8 Hi\n> done Sent it.")
        + &over("ID", "end_turn");
    let mut agent = stage_with_hands(&["Done: 1.", WELL], &recording);
    agent.start();
    agent.tell("Say hi.");
    let said = agent.until(&Done);
    assert!(said.contains(&saying("Sent it.")), "{said:?}");
    assert!(!said.iter().any(|one| matches!(one, Thought::Saying(words) if words.contains('>'))), "{said:?}");
    let click = json!({"type": "click", "element": 7, "app": "Mail"});
    let types = json!({"type": "type", "element": 8, "text": "Hi", "app": "Mail"});
    let all: Vec<_> = agent.acts().iter().flat_map(|act| list(&act["actions"]).to_vec()).collect();
    assert_eq!(all, [click, types]);
    assert_eq!(agent.acts().last().unwrap()["done"], "Sent it.");
    agent.soon();
    assert_eq!(told(&agent, 1).len(), 1);
}

#[test]
fn hears_what_came_of_its_lines_when_something_went_wrong() {
    let recording = "< session/prompt\n".to_owned()
        + &chunk("> click 7\n> done Sent it.\n")
        + &over("ID", "end_turn")
        + "< session/prompt\n"
        + &chunk("> click 9\n> done Sent it.\n")
        + &over("ID", "end_turn");
    let mut agent = stage_with_hands(&["STOPPED before step 1 of 1: a window has opened.", WELL], &recording);
    agent.start();
    agent.tell("Send it.");
    let said = agent.until(&Done);
    assert_eq!(said.iter().filter(|one| **one == saying("Sent it.")).count(), 1, "{said:?}");
    let words = told(&agent, 2)[1].join(" ");
    assert!(words.contains("a window has opened") && words.contains("The user has not said anything"), "{words}");
}

#[test]
fn its_lines_wait_until_the_sentence_is_over_and_are_gone_when_they_say_stop() {
    for stops in [false, true] {
        let recording = "< session/prompt\n".to_owned()
            + &may(0, "c1", act(1))
            + "< once\n"
            + &over("3", "end_turn")
            + "< session/prompt\n"
            + &chunk("> click 7\n> done Sent it.\n")
            + &chunk("Hm.")
            + &over("ID", "end_turn");
        let mut agent = stage_with_hands(&[WELL], &recording);
        agent.start();
        agent.tell("Click.");
        agent.until(&Done);
        assert!(agent.holds());
        agent.tell("Send it");
        agent.until(&saying("Hm."));
        agent.soon();
        assert_eq!(agent.acts(), [json!(null); 0]);
        if stops {
            agent.order(Order::Interrupt);
            assert!(agent.until(&Done).ends_with(&[Done]));
            agent.order(Order::Release);
            agent.soon();
            assert_eq!(agent.acts(), [json!(null); 0]);
        } else {
            agent.order(Order::Release);
            assert!(agent.until(&Done).contains(&saying("Sent it.")));
            assert_eq!(agent.acts().len(), 1);
        }
    }
}

/// What it has written for the order before is never done for the next one.
#[test]
fn whoever_says_something_else_gets_none_of_the_old_lines() {
    let recording = "< session/prompt\n".to_owned()
        + &chunk("> click 7\n> click 8\n> click 9\n")
        + "< session/cancel\n"
        + &chunk("> click 10\n> done Sent it.\n")
        + &over("3", "cancelled")
        + "< session/prompt\n"
        + &chunk("> click 20\n> done Sent it.\n")
        + &over("ID", "end_turn");
    // The first act never ends. It has the two steps that something followed.
    let mut agent = stage_with_hands(&["wait", WELL], &recording);
    agent.start();
    agent.tell("Send them.");
    agent.wait_for("connector/heard", "tools/call");
    agent.tell("No, the blue one.");
    agent.until(&Done);
    let numbers: Vec<_> = agent.acts().iter().flat_map(|act| list(&act["actions"]).to_vec()).collect();
    let numbers: Vec<_> = numbers.iter().map(|step| step["element"].as_u64().unwrap()).collect();
    assert_eq!(numbers, [7, 8, 20]);
    assert!(told(&agent, 2)[1].join(" ").contains("stopped in the middle"));
}
