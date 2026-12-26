//! Against a stand-in that plays what such programs say, in the words of the protocol's own description and, where it is
//! named, of the program's source.

use super::*;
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
    let about_tools = home.join(".gemini/antigravity-cli/mcp/eyeline/act.json").display().to_string();
    let its = home.join(".gemini/antigravity-cli/brain");
    // The picture that a tool has given it in this conversation, one from another conversation, and something else of its own.
    let [picture, older, diary] =
        ["S/.system_generated/steps/9/media_0.jpg", "T/.system_generated/steps/9/media_0.jpg", "S/diary.md"]
            .map(|path| its.join(path).display().to_string());
    let login = home.join(".gemini/antigravity-cli/mcp/eyeline/../../login.json").display().to_string();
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
    assert_eq!(agent.until(&question), [doing("Reading a file"), doing("Reading a file"), question]);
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
                choice("model", "gemini-4-neon", &models),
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
    let recording = of_google() + &set + &set + &answer("One.") + &set + &set + &answer("Two.");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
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
    let small = ["model gemini-helium", "thought_level low"];
    assert_eq!(settings(&agent, 4), [small, ["model gemini-4-neon", "thought_level low"]].concat());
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
        + "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
        + "< session/prompt\n"
        + &chunk("From the old one.")
        + &chunk("Order two.").replace("\"S\"", "\"T\"")
        + &over("ID", "end_turn");
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.asked("session/new", 2);
    // So that its answer has come.
    agent.soon();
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
    let arguments = || fs::read_to_string(agent.folder.join("arguments")).unwrap();
    assert_eq!(arguments(), "acp\n--agent=eyeline\n");
    let again = begins + &chunk("Yes.") + &over("ID", "end_turn");
    // The first one goes on reading the old file.
    fs::write(agent.folder.join("next"), again + "\n").unwrap();
    fs::rename(agent.folder.join("next"), agent.folder.join("recording")).unwrap();
    agent.tell("Can you hear me?");
    let thoughts = agent.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("Yes."), Done]);
    assert_eq!(fs::read_to_string(agent.folder.join("arguments")).unwrap(), "acp\n");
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
        + "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
}

fn begin_long(recording: &str) -> Stage {
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", recording);
    agent.order(Order::Start);
    agent.until(&Ready);
    agent.tell("Approve order one.");
    agent.until(&Done);
    agent.asked("session/new", 2);
    agent.soon();
    agent
}

fn knows_before(agent: &Stage, prompt: usize) -> (bool, bool) {
    let all = told(agent, prompt + 1)[prompt].concat();
    (all.contains("You are Eyeline"), all.contains("User: Approve order one."))
}

#[test]
fn what_was_before_is_told_again_when_the_first_words_were_interrupted() {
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
    assert_eq!(knows_before(&agent, 2), (true, true), "the whole one: (instructions, what was before)");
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
        + "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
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
    let mut agent = stage_of(agents::with("antigravity").unwrap(), "", &recording);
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
        + "> {\"jsonrpc\":\"2.0\",\"id\":ID,\"result\":{\"sessionId\":\"T\"}}\n"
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
    agent.asked("session/new", 2);
    agent.soon();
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
    assert_eq!((agent.starts(), agent.lines("arguments")), (2, vec!["acp".to_owned()]));
}
