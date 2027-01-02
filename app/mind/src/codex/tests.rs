//! Against a stand-in for `codex` that plays what codex-cli 0.179.0 has said, without the fields that nobody reads.

use super::*;
use crate::brake::{STOPPED, UNANSWERED};
use crate::briefing::{as_said, asking};
use crate::testing::*;
use crate::words::CONTROLS;
use parts::Thought::{AskedNoMore, Done, Ready};

const READY: &str = r#"< initialize
> {"id":ID,"result":{"userAgent":"eyeline/0.179.0"}}
< account
> {"id":ID,"result":{"account":{"type":"chatgpt"},"requiresOpenaiAuth":true}}
< config
> {"id":ID,"result":{"config":{"mcp_servers":{"figma":{"command":"figma"},"eyeline":{"command":"old"}}}}}
< thread*start
> {"id":ID,"result":{"thread":{"id":"T","ephemeral":true}}}
"#;
const SLEEPING: &str = r#"> {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
> {"method":"item/started","params":{"item":{"type":"commandExecution","id":"e1","command":"/bin/zsh -lc 'sleep 9; echo ready'","processId":"93387","commandActions":[{"type":"unknown","command":"sleep 9; echo ready"}]},"threadId":"T","turnId":"A"}}"#;

fn started(turn: &str) -> String {
    json!({"method": "turn/started", "params": {"threadId": "T", "turn": {"id": turn, "status": "inProgress"}}})
        .to_string()
}

fn over(turn: &str, status: &str) -> String {
    let turn = json!({"id": turn, "status": status, "error": null});
    json!({"method": "turn/completed", "params": {"threadId": "T", "turn": turn}}).to_string()
}

fn delta(turn: &str, item: &str, words: &str) -> String {
    let what = json!({"threadId": "T", "turnId": turn, "itemId": item, "delta": words});
    json!({"method": "item/agentMessage/delta", "params": what}).to_string()
}

fn act(id: u64, turn: &str) -> String {
    let about = json!({"codex_approval_kind": "mcp_tool_call", "tool_name": "act"});
    let what = json!({"threadId": "T", "turnId": turn, "serverName": "eyeline", "mode": "form", "_meta": about,
        "message": "Allow?"});
    json!({"method": "mcpServer/elicitation/request", "id": id, "params": what}).to_string()
}

fn stage_with(recording: &str) -> Stage {
    stage_that_lists(recording, None)
}

/// `models`: what `codex debug models` writes. None: this Codex does not know that.
fn stage_that_lists(recording: &str, models: Option<&str>) -> Stage {
    let mut stage = Stage::new();
    if let Some(models) = models {
        fs::write(stage.folder.join("list"), models).unwrap();
    }
    let program = stage.plays(recording);
    let setup = stage.setup();
    stage.begin(move |queue, tell| Codex::new(queue, tell, setup, Places::all(), Some(program)));
    stage
}

/// What comes after the conversation has begun.
fn stage(recording: &str) -> Stage {
    stage_with(&format!("{READY}{recording}"))
}

/// What was told, message by message.
fn told(stage: &Stage) -> Vec<String> {
    let turns = stage.heard().into_iter().filter(|line| line["method"] == "turn/start");
    turns.map(|line| as_said(text(&line["params"]["input"][0]["text"]))).collect()
}

/// Its answers to what Codex wanted to do with the mouse and keyboard: "0 accept".
fn answers(stage: &Stage) -> Vec<String> {
    let all = stage.heard();
    let all = all.iter().filter_map(|line| Some(format!("{} {}", line["id"], line["result"]["action"].as_str()?)));
    all.collect()
}

#[test]
fn speaks_about_the_picture() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {{"method":"item/started","params":{{"item":{{"type":"agentMessage","id":"m1","text":""}},"threadId":"T","turnId":"A"}}}}
> {}
> {}
> {}"#,
        started("A"),
        delta("A", "m1", "Seven"),
        delta("A", "m1", " lemons."),
        over("A", "completed")
    ));
    codex.start();
    codex.order(Order::Tell { text: "What is third?".into(), picture: Some("AQID".into()) });
    assert_eq!(codex.until(&Done), [saying("Seven"), saying(" lemons."), Done]);
    let input = &codex.asked("turn/start", 1)[0]["input"];
    assert_eq!(input[0]["text"], "What is third?");
    assert_eq!(input[1]["url"], "data:image/jpeg;base64,AQID");
}

#[test]
fn opens_a_conversation_that_is_kept_apart_from_their_own() {
    let mut codex = stage("");
    codex.start();
    let thread = &codex.asked("thread/start", 1)[0];
    assert!(text(&thread["baseInstructions"]).contains(&asking(false)));
    assert_eq!(thread["model"], "some-model");
    assert_eq!(thread["ephemeral"], true);
    assert_eq!(thread["approvalPolicy"], "on-request");
    assert_eq!(thread["approvalsReviewer"], "user");
    let servers = &thread["config"]["mcp_servers"];
    assert_eq!(servers["figma"], json!({"enabled": false}));
    assert_eq!(servers["eyeline"]["command"], "/Apps/eyeline");
    assert_eq!(servers["eyeline"]["args"], json!(["mcp"]));
    let (watch, rest) = (codex.folder.join("work/watch"), codex.folder.join("work/rest.json"));
    let env = json!({"EYELINE_SEES": "1", "EYELINE_WAITS": watch, "EYELINE_TELLS": "1", "EYELINE_REST": rest});
    assert_eq!(servers["eyeline"]["env"], env);
    assert_eq!(servers["eyeline"]["tools"], json!({"act": {"approval_mode": "prompt"}}));
}

/// All that Codex would tell its model before the person has said anything, and that the person pays for.
#[test]
fn a_conversation_begins_with_few_words() {
    let models = r#"{"models":[{"slug":"a","tool_mode":"code_mode_only","experimental_supported_tools":["clock"],"priority":1}]}"#;
    let mut codex = stage_that_lists(READY, Some(models));
    codex.start();
    assert!(codex.has_no_plan(), "what was known of an older one is over");
    let thread = &codex.asked("thread/start", 1)[0];
    let config = &thread["config"];
    assert_eq!([&config["include_permissions_instructions"], &config["include_environment_context"]], [false, false]);
    let notes = text(&thread["developerInstructions"]);
    let folder = codex.folder.join("work").display().to_string();
    assert!(notes.contains("require_escalated") && notes.contains(&folder), "it still knows how to ask: {notes}");
    assert!(system::time_zone().is_none_or(|zone| notes.contains(&format!("time zone is {zone}."))), "{notes}");

    let list: Value = serde_json::from_slice(&fs::read(text(&config["model_catalog_json"])).unwrap()).unwrap();
    assert_eq!(list, json!({"models": [{"slug": "a", "experimental_supported_tools": [], "priority": 1}]}));
}

#[test]
fn begins_without_the_list_of_models_when_codex_does_not_take_it() {
    let no = r#"> {"id":ID,"error":{"code":-32600,"message":"failed to load configuration"}}"#;
    let recording = READY.replace("< thread*start\n", &format!("< thread*start\n{no}\n< thread*start\n"));
    let mut codex = stage_that_lists(&recording, Some(r#"{"models":[{"slug":"a"}]}"#));
    codex.start();
    let threads = codex.asked("thread/start", 2);
    let has_list = |thread: &Value| thread["config"]["model_catalog_json"].is_string();
    assert_eq!([has_list(&threads[0]), has_list(&threads[1])], [true, false]);
}

#[test]
fn the_first_conversation_waits_for_the_list_of_models() {
    let mut codex = Stage::new();
    fs::write(codex.folder.join("list"), r#"{"models":[{"slug":"a"}]}"#).unwrap();
    fs::write(codex.folder.join("slow"), "").unwrap();
    let (program, setup) = (codex.plays(READY), codex.setup());
    codex.begin(move |queue, tell| Codex::new(queue, tell, setup, Places::all(), Some(program)));
    codex.start();
    assert!(codex.asked("thread/start", 1)[0]["config"]["model_catalog_json"].is_string());
}

/// Something else than a list, or none at all.
#[test]
fn a_codex_without_a_list_of_models_works_too() {
    for list in ["error: what?", "{}", r#"{"models":[]}"#] {
        let mut codex = stage_that_lists(READY, Some(list));
        codex.start();
        assert_eq!(codex.asked("thread/start", 1)[0]["config"]["model_catalog_json"], Value::Null, "{list}");
    }
}

/// It wants to know something from the web, and a second conversation begins for that.
fn searches() -> String {
    let what = json!({"threadId": "T", "turnId": "A", "callId": "c", "tool": "search_web",
        "arguments": {"question": "Who won?"}});
    let delta = json!({"threadId": "S", "turnId": "B", "itemId": "m1", "delta": "The reds"});
    [
        "< turn*start".into(),
        format!("> {}", started("A")),
        format!("> {}", json!({"method": "item/tool/call", "id": 7, "params": what})),
        "< thread*start".into(),
        r#"> {"id":ID,"result":{"thread":{"id":"S"}}}"#.into(),
        "< turn*start".into(),
        format!("> {}", search_started()),
        format!("> {}\n", json!({"method": "item/agentMessage/delta", "params": delta})),
    ]
    .join("\n")
}

fn search_started() -> String {
    started("B").replace(r#""threadId":"T""#, r#""threadId":"S""#)
}

const FOUND: &str = r#"> {"method":"item/completed","params":{"threadId":"S","turnId":"B","item":{"type":"agentMessage","id":"m1","text":"The reds won."}}}"#;

fn search_over(status: &str, error: Value) -> String {
    let turn = json!({"id": "B", "status": status, "error": error});
    json!({"method": "turn/completed", "params": {"threadId": "S", "turn": turn}}).to_string()
}

/// What was told to Codex of what a search has found.
fn found(codex: &Stage) -> Vec<Value> {
    let all = codex.heard().into_iter().filter(|line| line["result"]["contentItems"].is_array());
    all.map(|mut line| line["result"].take()).collect()
}

#[test]
fn looks_up_the_web_in_a_conversation_of_its_own() {
    for is_found in [true, false] {
        let over_there = if is_found {
            format!("{FOUND}\n> {}", search_over("completed", Value::Null))
        } else {
            format!("> {}", search_over("failed", json!({"message": "No network."})))
        };
        let mut codex = stage(&format!(
            "{}{over_there}\n< contentItems\n> {}\n> {}",
            searches(),
            delta("A", "m2", "The reds."),
            over("A", "completed")
        ));
        codex.start();
        codex.tell("Who won?");
        assert_eq!(codex.until(&Done), [saying("The reds."), Done], "what the second one writes is not for the person");
        let told = if is_found { "The reds won." } else { "The search did not work: No network." };
        let content = json!([{"type": "inputText", "text": told}]);
        assert_eq!(found(&codex), [json!({"contentItems": content, "success": is_found})]);
        assert_eq!(codex.asked("thread/unsubscribe", 1), [json!({"threadId": "S"})]);
        assert_eq!(text(&codex.asked("turn/start", 2)[1]["input"][0]["text"]), "Who won?");

        let threads = codex.asked("thread/start", 2);
        let (first, second) = (&threads[0], &threads[1]);
        assert_eq!([&first["config"]["web_search"], &second["config"]["web_search"]], ["disabled", "live"]);
        assert_eq!(first["dynamicTools"][0]["name"], "search_web");
        assert!(
            text(&second["baseInstructions"]).ends_with(&format!("Today is {}.", system::today())),
            "or what is the last race?"
        );
        // A web page can want something from it, but it can do nothing.
        assert_eq!(second["dynamicTools"], Value::Null);
        let none = json!({"enabled": false});
        assert_eq!(second["config"]["mcp_servers"], json!({"eyeline": none, "figma": none}));
        let has = |name: &str| second["config"]["features"][name] != false;
        assert!(!has("shell_tool") && !has("unified_exec"));
        assert_eq!((&second["approvalPolicy"], &second["permissions"]), (&json!("never"), &json!("eyeline-bar")));
        assert_eq!((&second["model"], &second["config"]["model_reasoning_effort"]), (&first["model"], &json!("low")));
    }
}

/// Also when they say stop before the search has quite begun.
#[test]
fn a_search_ends_with_the_answer_that_wanted_it() {
    let there = r#"> {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}"#;
    for has_begun in [true, false] {
        let begins = format!("> {}\n", search_started());
        let all = searches();
        let before = if has_begun { &all[..] } else { all.split_once(&begins).unwrap().0 };
        let mut codex = stage(&format!(
            "{before}{there}\n< turn*interrupt\n{}< \"S\"\n{FOUND}\n> {}\n< unsubscribe",
            if has_begun { "" } else { &begins },
            search_over("interrupted", Value::Null)
        ));
        codex.start();
        codex.tell("Who won?");
        until_there_is_another(&mut codex);
        codex.order(Order::Interrupt);
        assert_eq!(codex.until(&Done), [Done]);
        let stopped: Vec<_> = codex.asked("turn/interrupt", 2).iter().map(|what| what["turnId"].clone()).collect();
        assert_eq!(stopped, ["A", "B"]);
        assert_eq!(codex.asked("thread/unsubscribe", 1), [json!({"threadId": "S"})]);
        codex.soon();
        assert_eq!(found(&codex), [Value::Null; 0]);
    }
}

/// They say stop while the second conversation is only being made.
#[test]
fn a_search_that_nobody_waits_for_is_not_begun() {
    let all = searches();
    let (before, _) = all.split_once(r#"> {"id":ID,"result":{"thread":{"id":"S"}}}"#).unwrap();
    let mut codex = stage(&format!(
        "{before}{ANOTHER_IS_THERE}\n< turn*interrupt\n> {}",
        r#"{"id":6,"result":{"thread":{"id":"S"}}}"#
    ));
    codex.start();
    codex.tell("Who won?");
    until_there_is_another(&mut codex);
    let id = codex.heard().iter().rfind(|line| line["method"] == "thread/start").unwrap()["id"].clone();
    assert_eq!(id, 6, "the recording has to answer this one");
    codex.order(Order::Interrupt);
    assert_eq!(codex.asked("thread/unsubscribe", 1), [json!({"threadId": "S"})]);
    assert_eq!(codex.asked("turn/start", 1).len(), 1);
}

#[test]
fn knows_its_notes_and_changes_them_without_a_question() {
    let change = |id: &str, to: Option<&str>| {
        let kind = json!({"type": "update", "move_path": to});
        let changes = json!([{"path": "MEMORY/Water the plants.md", "kind": kind, "diff": "a"}]);
        let item = json!({"type": "fileChange", "id": id, "changes": changes});
        json!({"method": "item/started", "params": {"item": item, "threadId": "T", "turnId": "A"}})
    };
    let request = |id: u64, item: &str| {
        let what = json!({"threadId": "T", "turnId": "A", "itemId": item, "reason": null, "grantRoot": null});
        json!({"method": "item/fileChange/requestApproval", "id": id, "params": what})
    };
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {}\n> {}\n< accept\n> {}\n> {}\n< decline\n> {}",
        started("A"),
        change("e1", None),
        request(4, "e1"),
        change("e2", Some("/work/a.md")),
        request(5, "e2"),
        over("A", "completed")
    ));
    codex.note("Water the plants.md", "For the balcony.");
    codex.start();
    let thread = &codex.asked("thread/start", 1)[0];
    assert!(text(&thread["baseInstructions"]).contains("For the balcony."));
    let files = &thread["config"]["permissions"]["eyeline-bar"]["filesystem"];
    assert_eq!(files[codex.memory.to_str().unwrap()], "read");

    codex.tell("Water them by hand.");
    let note = codex.memory.join("Water the plants.md");
    let what = format!("Change the file {} and move it to /work/a.md:\na", words::file(note.to_str().unwrap()));
    let question = asks("5", &what);
    assert_eq!(codex.until(&question), [doing("Making a note"), doing("Changing files"), question]);
    codex.answer("5", false);
    assert_eq!(codex.until(&Done), [Done]);
}

/// What codex-cli 0.164.0 said on a Windows computer without the protection that an administrator sets up.
#[test]
fn has_no_commands_where_they_could_read_every_file() {
    let no = r#"> {"id":ID,"error":{"code":-32603,"message":"error creating thread: failed to prepare fs sandbox: windows unelevated restricted-token sandbox cannot enforce split filesystem read restrictions directly; refusing to run unsandboxed"}}"#;
    let (begin, opened) = READY.split_once("< thread*start\n").unwrap();
    let config = begin.split_once("< config\n").unwrap().1;
    let mut codex =
        stage_with(&format!("{begin}< thread*start\n{no}\n< config\n{config}< thread*start\n{opened}{}", searches()));
    codex.start();
    let threads = codex.asked("thread/start", 2);
    let (first, second) = (&threads[0], &threads[1]);
    assert_eq!((&first["permissions"], &first["sandbox"]), (&json!("eyeline-bar"), &Value::Null));
    assert_eq!((&second["permissions"], &second["sandbox"]), (&Value::Null, &json!("read-only")));
    assert_eq!(second["config"]["permissions"], json!({}));
    let has = |thread: &Value, name: &str| thread["config"]["features"][name] != false;
    assert!(has(first, "shell_tool") && has(first, "unified_exec"));
    assert!(!has(second, "shell_tool") && !has(second, "unified_exec"));
    let notes = |thread: &Value| text(&thread["developerInstructions"]).to_owned();
    assert!(!notes(first).contains("no command line") && notes(first).contains("sandbox_permissions"));
    assert!(notes(second).contains("no command line") && !notes(second).contains("sandbox_permissions"));

    // Nor has the conversation that looks something up.
    codex.tell("Who won?");
    let search = &codex.asked("thread/start", 3)[2];
    assert_eq!((&search["permissions"], &search["sandbox"]), (&Value::Null, &json!("read-only")));
    assert_eq!(search["config"]["permissions"], json!({}));
    assert!(!has(search, "shell_tool") && !has(search, "unified_exec"));
}

#[test]
fn a_protection_that_never_works_is_said_and_not_tried_for_ever() {
    let no = r#"> {"id":ID,"error":{"code":-32603,"message":"the sandbox is broken"}}"#;
    let (begin, _) = READY.split_once("< thread*start\n").unwrap();
    let config = begin.split_once("< config\n").unwrap().1;
    let round = format!("< thread*start\n{no}\n");
    let mut codex = stage_with(&format!("{begin}{round}< config\n{config}{round}"));
    codex.order(parts::Order::Start);
    let failed = Thought::Failed("Codex could not be started. the sandbox is broken".into());
    assert_eq!(codex.until(&failed), [failed]);
}

#[test]
fn is_asked_for_a_note_once_several_steps_have_worked() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {{"method":"item/started","params":{{"item":{{"type":"mcpToolCall","id":"c1","tool":"act","arguments":{{"actions":[{{"type":"click"}},{{"type":"click"}},{{"type":"click"}},{{"type":"click"}}]}}}},"threadId":"T","turnId":"A"}}}}
> {}
< Nobody said this
> {}
> {}"#,
        started("A"),
        over("A", "completed"),
        started("B"),
        over("B", "completed")
    ));
    codex.start();
    codex.tell("Post it.");
    assert_eq!(codex.until(&Done), [doing("Clicking"), Done]);
    assert_eq!(codex.until(&Done), [Done]);
    assert_eq!(codex.asked("turn/start", 2).len(), 2);
}

/// Whoever was asked something is about to answer, and would have to wait for the note.
#[test]
fn no_note_is_asked_for_while_it_waits_for_an_answer() {
    let four = json!({"type": "mcpToolCall", "id": "c1", "tool": "act", "arguments": {"actions": vec![json!({"type": "click"}); 4]}});
    let begun = json!({"method": "item/started", "params": {"item": four, "threadId": "T", "turnId": "A"}});
    for (last, turns) in [("Shall I try another one?", 1), ("Done.", 2)] {
        let (words, end) = (delta("A", "m1", last), over("A", "completed"));
        let mut codex = stage(&format!("< turn*start\n> {}\n> {begun}\n> {words}\n> {end}", started("A")));
        codex.start();
        codex.tell("Do the test.");
        codex.until(&Done);
        codex.soon();
        assert_eq!(told(&codex).len(), turns, "{last}");
    }
}

fn long(tokens: u64) -> String {
    let last = json!({"inputTokens": tokens, "cachedInputTokens": 0, "outputTokens": 9, "totalTokens": tokens + 9});
    let what = json!({"threadId": "T", "turnId": "A", "tokenUsage": {"last": last, "total": last}});
    json!({"method": "thread/tokenUsage/updated", "params": what}).to_string()
}

/// The answer to a wish for a new conversation, and something behind it that the test can hear.
const ANOTHER: &str = r#"< thread*start
> {"id":ID,"result":{"thread":{"id":"U"}}}
> {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}"#;
const ANOTHER_IS_THERE: &str = r#"> {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}"#;

fn until_there_is_another(codex: &mut Stage) {
    let plan = Thought::Plan(vec![Window { hours: 5, used: 1.0, until: None }]);
    assert_eq!(codex.until(&plan), [plan], "nobody hears of the new conversation");
}

#[test]
fn goes_on_in_a_new_conversation_when_this_one_has_become_long() {
    let mut codex = stage(
        &[
            "< turn*start".into(),
            format!(
                "> {}\n> {}\n> {}\n> {}",
                started("A"),
                delta("A", "m1", "Yes."),
                long(14_000),
                over("A", "completed")
            ),
            "< turn*start".into(),
            format!(
                "> {}\n> {}\n> {}\n> {}",
                started("B"),
                delta("B", "m2", "Sent."),
                long(14_000 + LONG),
                over("B", "completed")
            ),
            ANOTHER.into(),
            "< turn*start".into(),
            format!("> {}\n> {}\n> {}", started("C"), delta("C", "m3", "At ten."), over("C", "completed")),
        ]
        .join("\n"),
    );
    codex.start();
    codex.order(Order::Tell { text: "Open Kim".into(), picture: Some("/9g=".into()) });
    codex.until(&Done);
    codex.tell("Tell her it starts at ten");
    codex.until(&Done);
    until_there_is_another(&mut codex);
    codex.tell("What did I tell her?");
    assert_eq!(codex.until(&Done), [saying("At ten."), Done]);

    let turns = codex.asked("turn/start", 3);
    let threads: Vec<_> = turns.iter().map(|turn| text(&turn["threadId"])).collect();
    assert_eq!(threads, ["T", "T", "U"]);
    let words = text(&turns[2]["input"][0]["text"]);
    assert!(
        words.contains("User: Tell her it starts at ten\nYou: Sent.") && words.ends_with("What did I tell her?"),
        "{words}"
    );
    assert_eq!(turns[2]["input"][1]["type"], "image", "it has forgotten what it has seen");
    assert_eq!(codex.asked("thread/unsubscribe", 1), [json!({"threadId": "T"})]);
}

#[test]
fn tells_how_full_the_plan_is() {
    let window = |minutes: u64, used: u64| json!({"usedPercent": used, "windowDurationMins": minutes, "resetsAt": 1_800_000_000});
    let limits = json!({"limitId": "codex", "primary": window(300, 40), "secondary": window(10_080, 7)});
    let line = json!({"method": "account/rateLimits/updated", "params": {"rateLimits": limits}});
    let mut codex =
        stage(&format!("< turn*start\n> {}\n> {line}\n> {line}\n> {}", started("A"), over("A", "completed")));
    codex.start();
    codex.tell("hello");
    let until = Some(1_800_000_000);
    let plan = Thought::Plan(vec![Window { hours: 5, used: 40.0, until }, Window { hours: 168, used: 7.0, until }]);
    assert_eq!(codex.until(&Done), [plan, Done]);
}

/// An answer that has nothing to say, and how long the conversation is then.
fn turn(id: &str, tokens: u64) -> String {
    format!("< turn*start\n> {}\n> {}\n> {}\n", started(id), long(tokens), over(id, "completed"))
}

/// In which conversation each answer was given, and which model was asked for with it, and how much it is to think.
fn turns(codex: &Stage, count: usize) -> Vec<String> {
    let of = |turn: &Value| ["threadId", "model", "effort"].map(|name| text(&turn[name]).to_owned()).join(" ");
    codex.asked("turn/start", count).iter().map(|turn| of(turn).trim_end().into()).collect()
}

/// The model of each conversation, and how much it is to think.
fn models(codex: &Stage, count: usize) -> Vec<String> {
    let of = |what: &Value| format!("{} {}", text(&what["model"]), text(&what["config"]["model_reasoning_effort"]));
    codex.asked("thread/start", count).iter().map(of).collect()
}

#[test]
fn what_it_has_read_is_worth_more_than_a_new_conversation_for_longer_than_with_claude() {
    let mut codex = stage(&(turn("A", 14_000) + &turn("B", 14_000 + LONG - 1)));
    codex.start();
    for words in ["Open the chat", "Write to Kim"] {
        codex.tell(words);
        codex.until(&Done);
    }
    codex.soon();
    assert_eq!(models(&codex, 1).len(), 1);
    const { assert!(LONG > crate::past::LONG) };
}

/// An update names only what has changed.
#[test]
fn a_full_week_is_not_forgotten() {
    let window = |used: u64, minutes: u64, until: u64| json!({"usedPercent": used, "windowDurationMins": minutes, "resetsAt": until});
    let line = |limits: Value| json!({"method": "account/rateLimits/updated", "params": {"rateLimits": limits}});
    let week = window(80, 10_080, 1_800_400_000);
    let mut codex = stage(&format!(
        "> {}\n> {}",
        line(json!({"primary": window(40, 300, 1_800_000_000), "secondary": week})),
        line(json!({"primary": window(41, 300, 1_800_000_000), "secondary": null}))
    ));
    codex.start();
    let five = |used| Window { hours: 5, used, until: Some(1_800_000_000) };
    let week = Window { hours: 168, used: 80.0, until: Some(1_800_400_000) };
    let last = Thought::Plan(vec![five(41.0), week.clone()]);
    assert_eq!(codex.until(&last), [Thought::Plan(vec![five(40.0), week]), last]);
}

#[test]
fn whoever_changes_their_mind_gets_the_chosen_model() {
    let mut codex = stage(&format!("{}{ANOTHER}\n< unsubscribe\n{}", turn("A", 14_000), turn("B", 15_000)));
    codex.start();
    codex.tell("Open the chat");
    codex.until(&Done);
    codex.order(Order::SavesUsage(true));
    until_there_is_another(&mut codex);
    codex.order(Order::SavesUsage(false));
    codex.tell("Write to Kim");
    codex.until(&Done);
    assert_eq!(turns(&codex, 2), ["T", "T"], "not in the one that was made for the small model");
    assert_eq!(codex.asked("thread/unsubscribe", 1), [json!({"threadId": "U"})]);
}

#[test]
fn the_small_model_does_the_talk_while_usage_is_saved() {
    let mut codex = stage(&format!("{}{ANOTHER}\n{}", turn("A", 14_000), turn("B", 14_000)));
    codex.start();
    codex.tell("hello");
    codex.until(&Done);
    codex.order(Order::SavesUsage(true));
    assert!(!codex.holds(), "half a sentence costs as much as a whole one");
    assert_eq!(models(&codex, 2), ["some-model low", "gpt-6-luna high"]);
    until_there_is_another(&mut codex);
    codex.tell("hello");
    codex.until(&Done);
    assert_eq!(turns(&codex, 2), ["T", "U"]);
}

/// Whoever uses it for the first time: nobody knows before it has started what they pay for.
#[test]
fn with_a_small_plan_the_small_model_talks_from_the_first_sentence_on() {
    let ready = READY.replace(r#""type":"chatgpt""#, r#""type":"chatgpt","planType":"plus""#);
    let mut codex = stage_with(&(ready + &turn("A", 14_000) + &turn("B", 15_000)));
    codex.order(Order::Start);
    let plus = Thought::Account(Some(parts::Account { name: "ChatGPT Plus".into(), is_small: true }));
    assert_eq!(codex.until(&Ready), [plus, Ready], "before anything can be answered");
    codex.order(Order::SavesUsage(true));
    for words in ["Open the chat", "Write to Kim"] {
        codex.tell(words);
        codex.until(&Done);
    }
    assert_eq!(turns(&codex, 2), ["T gpt-6-luna high", "T"], "it stays the small one");
    codex.soon();
    assert_eq!(models(&codex, 1), ["some-model low"], "a new conversation would have to read the instructions again");
}

#[test]
fn the_small_model_waits_for_no_new_conversation_and_the_chosen_one_does() {
    for saves in [true, false] {
        // The new conversation does not come.
        let mut codex = stage(&(turn("A", 14_000) + "< thread*start\n" + &turn("B", 15_000)));
        codex.order(Order::SavesUsage(!saves));
        codex.start();
        codex.tell("Open the chat");
        codex.until(&Done);
        codex.order(Order::SavesUsage(saves));
        codex.tell("Write to Kim");
        codex.until(&Done);
        let turn = if saves { "T gpt-6-luna high" } else { "T" };
        assert_eq!(turns(&codex, 2)[1], turn, "the chosen one would read all of it as new");
        assert_eq!(models(&codex, 2)[1], if saves { "gpt-6-luna high" } else { "some-model low" });
    }
}

/// They have chosen so before they said anything.
#[test]
fn where_nothing_was_said_the_chosen_model_waits_for_nothing_either() {
    let mut codex = stage(&turn("A", 14_000));
    codex.order(Order::SavesUsage(true));
    codex.start();
    codex.order(Order::SavesUsage(false));
    codex.tell("Open the chat");
    codex.until(&Done);
    assert_eq!(
        (models(&codex, 1), turns(&codex, 1)),
        (vec!["gpt-6-luna high".into()], vec!["T some-model low".into()])
    );
}

#[test]
fn several_small_orders_are_worth_no_note_while_it_saves() {
    let click = json!({"type": "click", "x": 1, "y": 1});
    let act = json!({"type": "mcpToolCall", "id": "c1", "tool": "act", "arguments": {"actions": [click, click]}});
    let small = |id: &str| {
        let begun = json!({"method": "item/started", "params": {"item": act, "threadId": "T", "turnId": id}});
        format!("< turn*start\n> {}\n> {begun}\n> {}\n", started(id), over(id, "completed"))
    };
    for saves in [true, false] {
        let mut codex = stage(&["A", "B", "C", "D"].map(small).concat());
        codex.order(Order::SavesUsage(saves));
        codex.start();
        for _ in 0..4 {
            codex.tell("Click it.");
            codex.until(&Done);
        }
        codex.soon();
        assert_eq!(told(&codex).len(), if saves { 4 } else { 5 }, "a note costs as much as an order");
    }
}

#[test]
fn says_that_its_hands_are_missing_instead_of_talking_without_them() {
    let server = |name: &str, status: &str| {
        let what = json!({"threadId": "T", "name": name, "status": status, "error": null, "failureReason": null});
        json!({"method": "mcpServer/startupStatus/updated", "params": what})
    };
    let mut codex = stage(&format!(
        "> {}\n> {}\n> {}\n{}> {}",
        server("figma", "failed"),
        server("eyeline", "starting"),
        server("eyeline", "ready"),
        turn("A", 14_000),
        server("eyeline", "failed")
    ));
    codex.start();
    codex.tell("hello");
    assert_eq!(codex.until(&Done), [Done]);
    let missing = failed("Eyeline's hands did not start. Quit Eyeline and open it again.");
    assert_eq!(codex.until(&missing), [missing]);
}

#[test]
fn stays_in_the_old_conversation_while_a_question_is_open() {
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {}\n> {}\n< turn*start\n> {}\n> {}\n> {}\n> {}",
        started("A"),
        long(14_000),
        over("A", "completed"),
        started("B"),
        delta("B", "m2", "Kim Lee or Kim Berg?"),
        long(14_000 + LONG),
        over("B", "completed")
    ));
    codex.start();
    for words in ["Open the chat", "Write to Kim"] {
        codex.tell(words);
        codex.until(&Done);
    }
    codex.soon();
    assert_eq!(codex.asked("thread/start", 1).len(), 1);
}

#[test]
fn hears_that_it_may_work_alone() {
    let mut codex = stage(&format!("< turn*start\n> {}\n> {}", started("A"), over("A", "completed")));
    codex.start();
    codex.order(Order::WorksAlone(true));
    codex.tell("Go.");
    codex.until(&Done);
    let said = &told(&codex)[0];
    assert!(said.contains(&asking(true)) && said.ends_with("Go."));
}

#[test]
fn puts_what_is_said_later_on_a_new_line() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
< Meanwhile
> {{"method":"item/started","params":{{"item":{{"type":"agentMessage","id":"m1","text":""}},"threadId":"T","turnId":"A"}}}}
> {}
> {{"method":"item/started","params":{{"item":{{"type":"agentMessage","id":"m2","text":""}},"threadId":"T","turnId":"A"}}}}
> {}
> {}"#,
        started("A"),
        delta("A", "m1", "56."),
        delta("A", "m2", "The cake is ready."),
        over("A", "completed")
    ));
    codex.start();
    codex.tell("Bake a cake.");
    codex.tell("Meanwhile, what is seven times eight?");
    assert_eq!(codex.until(&Done), [saying("56."), saying("\n"), saying("The cake is ready."), Done]);
}

#[test]
fn says_what_it_does() {
    let tool = |name: &str, input: Value| json!({"id": "i1", "type": "mcpToolCall", "server": "eyeline", "tool": name, "arguments": input});
    let command = |kind: &str| {
        json!({"id": "i1", "type": "commandExecution", "command": "ls", "processId": "7",
            "commandActions": [{"type": kind, "command": "ls"}]})
    };
    for (item, words) in [
        (tool("look", json!({})), "Looking at the screen"),
        (tool("elements", json!({})), "Looking for the right button"),
        (tool("wait_for_change", json!({})), "Waiting for the screen to change"),
        (tool("act", json!({"actions": [{"type": "click", "x": 979, "y": 674}]})), "Clicking"),
        (tool("act", json!({"actions": [{"type": "wait", "ms": 9}, {"type": "type", "text": "hi"}]})), "Typing"),
        (tool("act", json!({"actions": [{"type": "open_app", "app": "Safari"}]})), "Opening Safari"),
        (
            json!({"id": "i1", "type": "dynamicToolCall", "tool": "search_web", "arguments": {"question": "Who won?"}}),
            "Searching the web",
        ),
        (command("listFiles"), "Reading files"),
        (command("unknown"), "Running a command"),
    ] {
        let begun = json!({"method": "item/started", "params": {"item": item, "threadId": "T", "turnId": "A"}});
        let mut codex = stage(&format!("< turn*start\n> {}\n> {begun}", started("A")));
        codex.start();
        codex.tell("Go.");
        assert_eq!(codex.until(&doing(words)), [doing(words)]);
    }
}

#[test]
fn asks_before_a_command() {
    for (allow, decision) in [(true, "accept"), (false, "decline")] {
        let mut codex = stage(&format!(
            r#"< turn*start
> {}
> {{"method":"item/commandExecution/requestApproval","id":0,"params":{{"kind":"command","threadId":"T","turnId":"A","itemId":"e1","reason":"May I create the folder?","command":"/bin/zsh -lc 'mkdir -p ~/Desktop/Cake'"}}}}
< {decision}
> {{"method":"serverRequest/resolved","params":{{"threadId":"T","requestId":0}}}}
> {}"#,
            started("A"),
            over("A", "completed")
        ));
        codex.start();
        codex.tell("Make a folder.");
        let question = asks("0", "Run a command: mkdir -p ~/Desktop/Cake\nCodex says: May I create the folder?");
        assert_eq!(codex.until(&question), [question]);
        codex.answer("0", allow);
        assert_eq!(codex.until(&Done), [Done]);
    }
}

#[test]
fn asks_before_a_file_until_codex_no_longer_needs_it() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {{"method":"item/started","params":{{"item":{{"type":"fileChange","id":"e1","changes":[{{"path":"/work/a.txt","kind":{{"type":"add"}},"diff":"a"}},{{"path":"/work/b.txt","kind":{{"type":"update","move_path":null}},"diff":"b"}}]}},"threadId":"T","turnId":"A"}}}}
> {{"method":"item/fileChange/requestApproval","id":4,"params":{{"threadId":"T","turnId":"A","itemId":"e1","reason":null,"grantRoot":"/work"}}}}
> {{"method":"serverRequest/resolved","params":{{"threadId":"T","requestId":4}}}}"#,
        started("A")
    ));
    codex.start();
    codex.tell("Write it down.");
    let what = "Create the file /work/a.txt:\na\nChange the file /work/b.txt:\nb\nAnd change anything else in /work";
    let gone = AskedNoMore("4".into());
    assert_eq!(codex.until(&gone), [doing("Changing files"), asks("4", what), gone]);
}

#[test]
fn says_no_to_what_it_cannot_show() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {{"method":"item/permissions/requestApproval","id":0,"params":{{"threadId":"T","turnId":"A","itemId":"e1","permissions":{{}}}}}}
< error
> {}"#,
        started("A"),
        over("A", "completed")
    ));
    codex.start();
    codex.tell("Go.");
    assert_eq!(codex.until(&Done), [Done]);
}

#[test]
fn tells_the_result_of_work_that_outlives_its_answer() {
    let mut codex = stage(&format!(
        r#"< turn*start
{SLEEPING}
> {}
> {{"method":"item/completed","params":{{"item":{{"type":"commandExecution","id":"e1","command":"/bin/zsh -lc 'sleep 9; echo ready'","processId":"93387","status":"completed","aggregatedOutput":"ready\n","exitCode":0}},"threadId":"T","turnId":"A"}}}}
< finished_command
> {}
> {}"#,
        over("A", "completed"),
        started("B"),
        delta("B", "m1", "Ready.")
    ));
    codex.start();
    codex.tell("Start it.");
    assert_eq!(
        codex.until(&saying("Ready.")),
        [
            doing("Running a command"),
            background(&[("e1", "Running sleep 9; echo ready")]),
            Done,
            background(&[]),
            saying("Ready.")
        ]
    );
    assert_eq!(
        codex.asked("turn/start", 2)[1]["toolOutput"]["output"],
        "This command has finished with exit code 0: sleep 9; echo ready\nIt printed:\nready\n"
    );
}

/// It has called `tell_me_when`, ends its answer, and hears later what came of it.
fn with_something_slow(rest: &str) -> Stage {
    let mut stage = Stage::new();
    let program = stage.plays(&format!(
        r#"{READY}< turn*start
> {}
> {{"method":"item/completed","params":{{"item":{{"type":"mcpToolCall","id":"w1","server":"eyeline","tool":"tell_me_when","status":"completed"}},"threadId":"T","turnId":"A"}}}}
> {}
{rest}"#,
        started("A"),
        over("A", "completed")
    ));
    let mut setup = stage.setup();
    setup.eyeline = stage.slow();
    stage.begin(move |queue, tell| Codex::new(queue, tell, setup, Places::all(), Some(program)));
    stage.start();
    stage.tell("Render it.");
    let waits = background(&[("watch-1", "Waiting until Studio says “Render complete”")]);
    assert_eq!(stage.until(&Done), [waits, Done]);
    stage
}

#[test]
fn eyeline_watches_what_is_slow_and_tells_it_when_that_is_ready() {
    let mut codex =
        with_something_slow(&format!("< tell_me_when\n> {}\n> {}", started("B"), delta("B", "m1", "It is ready.")));
    assert_eq!(codex.soon(), []);
    codex.is_ready();
    assert_eq!(codex.until(&saying("It is ready.")), [background(&[]), saying("It is ready.")]);
    let output = codex.asked("turn/start", 2)[1]["toolOutput"]["output"].clone();
    let output = text(&output);
    assert!(output.contains("Studio says “Render complete”: Ready after 9 seconds."), "{output}");
    let asked: Value = serde_json::from_str(&codex.lines("connector/asked")[0]).unwrap();
    assert_eq!(asked["params"]["arguments"], json!({"app": "Studio", "says": "Render complete"}));
}

#[test]
fn a_watch_that_nobody_wants_any_more_ends_and_says_nothing() {
    let mut codex = with_something_slow("");
    codex.tell("What are you doing?");
    eventually("it knows what goes on", || told(&codex).last().is_some_and(|words| words.contains("task_id watch-1")));
    codex.order(Order::StopTask("watch-1".into()));
    assert_eq!(codex.until(&background(&[])), [background(&[])]);
    eventually("the connector has ended", || !lives(&codex.lines("connector/process")[0]));
    codex.is_ready();
    assert_eq!(codex.soon(), []);
}

#[test]
fn hears_what_was_said_while_it_started() {
    let mut codex = stage(&format!("< turn*start\n> {}\n> {}", started("A"), over("A", "completed")));
    codex.order(Order::Start);
    codex.order(Order::Tell { text: "What is this?".into(), picture: Some("AQ==".into()) });
    assert_eq!(codex.until(&Done), [Ready, Done]);
    let input = &codex.asked("turn/start", 1)[0]["input"];
    assert_eq!((&input[0]["text"], list(input).len()), (&json!("What is this?"), 2));
}

#[test]
fn an_answer_that_was_stopped_before_it_began_ends_at_once() {
    let mut codex = stage(&format!("< turn*start\n> {}", started("A")));
    codex.start();
    codex.tell("Delete it.");
    codex.order(Order::Interrupt);
    assert_eq!(codex.until(&Done), [Done]);
    assert_eq!(codex.asked("turn/interrupt", 1)[0]["turnId"], "A");
}

#[test]
fn every_interruption_is_answered_once_and_at_once() {
    let mut codex = stage("");
    codex.start();
    codex.order(Order::Interrupt);
    codex.order(Order::Release);
    codex.order(Order::Interrupt);
    assert_eq!(codex.soon(), [Done, Done]);
}

#[test]
fn its_hands_wait_until_the_sentence_is_over() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {}
> {}
< accept
> {{"method":"serverRequest/resolved","params":{{"threadId":"T","requestId":0}}}}
> {}
< accept
> {}"#,
        started("A"),
        act(0, "A"),
        delta("A", "m1", "Clicking."),
        act(1, "A"),
        over("A", "completed")
    ));
    assert!(!codex.holds());
    codex.start();
    assert!(codex.holds());
    codex.tell("Click on archive.");
    assert!(!codex.holds(), "it is busy");
    assert_eq!(codex.until(&saying("Clicking.")), [saying("Clicking.")]);
    assert_eq!(codex.soon(), []);
    assert_eq!(answers(&codex), [""; 0]);
    codex.order(Order::Release);
    // The second one comes when nobody has to wait any more.
    assert_eq!(codex.until(&Done), [Done]);
    assert_eq!(answers(&codex), ["0 accept", "1 accept"]);
}

/// They are silent, and their words lack nothing.
#[test]
fn what_does_no_harm_goes_out_in_the_pause() {
    for (step, goes_out) in [
        (json!({"type": "click", "name": "Second garden"}), true),
        (json!({"type": "type", "name": "Title", "text": "Roses"}), false),
    ] {
        let item = json!({"type": "mcpToolCall", "id": "c1", "tool": "act", "arguments": {"actions": [step]}});
        let begins = json!({"method": "item/started", "params": {"item": item, "threadId": "T", "turnId": "A"}});
        let mut codex = stage(&format!("< turn*start\n> {}\n> {begins}\n> {}", started("A"), act(0, "A")));
        codex.start();
        assert!(codex.holds());
        codex.tell(&format!("Open the second garden.{CONTROLS} in the app in front: 7 link \"Second garden\".)"));
        codex.soon();
        assert_eq!(answers(&codex), [""; 0]);
        codex.order(Order::Harmless(true));
        assert_eq!(codex.soon().contains(&Thought::WentOut), goes_out);
        assert_eq!(answers(&codex).len(), usize::from(goes_out));
        codex.order(Order::Release);
        codex.soon();
        assert_eq!(answers(&codex), ["0 accept"]);
    }
}

#[test]
fn its_hands_wait_while_the_person_speaks_in_the_middle_of_its_work() {
    for goes_on in [true, false] {
        let mut codex = stage(&format!(
            "< turn*start\n> {}\n> {}\nwait\n> {}",
            started("A"),
            delta("A", "m1", "Working."),
            act(0, "A")
        ));
        codex.start();
        codex.tell("Archive all of them.");
        codex.until(&saying("Working."));
        codex.order(Order::Wait);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!((codex.soon(), answers(&codex)), (vec![], vec![]), "it asks for nothing and does nothing");
        codex.order(if goes_on { Order::Release } else { Order::Interrupt });
        codex.order(Order::Release);
        codex.soon();
        let accepted = answers(&codex).iter().filter(|answer| *answer == "0 accept").count();
        assert_eq!(accepted, usize::from(goes_on));
    }
}

#[test]
fn nothing_is_left_of_a_sentence_that_went_on() {
    let mut codex = stage(&format!(
        "< turn*start\nwait\n> {}\n< turn*interrupt\n> {}\n> {}\n< turn*start\n< decline\n> {}\n> {}\n> {}\n> {}\n< accept\n> {}",
        started("A"),
        act(0, "A"),
        delta("A", "m1", "Deleted."),
        over("A", "interrupted"),
        started("B"),
        delta("B", "m2", "Okay."),
        act(1, "B"),
        over("B", "completed")
    ));
    codex.start();
    assert!(codex.holds());
    codex.tell("Delete it");
    // It has not even begun when the person goes on. The whole sentence must not become a part of the old answer.
    codex.order(Order::Interrupt);
    codex.tell("Delete it never");
    codex.order(Order::Release);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(told(&codex), ["Delete it"]);
    assert_eq!(codex.until(&saying("Okay.")), [Done, saying("Okay.")]);
    assert_eq!(codex.until(&Done), [Done]);
    assert_eq!(answers(&codex), ["0 decline", "1 accept"]);
}

#[test]
fn falls_silent_when_interrupted() {
    let mut codex = stage(&format!(
        r#"< turn*start
{SLEEPING}
< turn*interrupt
> {}
> {}
< 93387
> {{"method":"item/completed","params":{{"item":{{"type":"commandExecution","id":"e1","command":"sleep 9","status":"failed","aggregatedOutput":null,"exitCode":143}},"threadId":"T","turnId":"A"}}}}
< turn*start
> {}
> {}"#,
        delta("A", "m1", "too late"),
        over("A", "interrupted"),
        started("B"),
        delta("B", "m2", "Four.")
    ));
    codex.start();
    codex.tell("Start it.");
    codex.until(&doing("Running a command"));
    codex.order(Order::Interrupt);
    codex.tell("What is two plus two?");
    assert_eq!(codex.until(&saying("Four.")), [Done, saying("Four.")]);
    assert_eq!(told(&codex).len(), 2);
}

/// A click that is over is no longer what it does. Nobody else says that it thinks then.
#[test]
fn the_label_of_a_step_goes_when_the_step_is_over() {
    let tool = |name: &str| json!({"type": "mcpToolCall", "tool": name, "arguments": {"actions": [{"type": "click"}]}});
    let (click, look) = (tool("act"), tool("look"));
    let begins = |id: &str, what: &Value| item("item/started", "A", id, what);
    let ends = |id: &str, what: &Value| item("item/completed", "A", id, what);
    let lines = [
        started("A"),
        begins("c1", &click),
        begins("l1", &look),
        ends("l1", &look),
        delta("A", "m1", "One more."),
        ends("c1", &click),
        begins("c2", &click),
        ends("c2", &click),
        ends("c2", &click),
        delta("A", "m2", "Fine."),
        over("A", "completed"),
    ];
    let mut codex = stage(&format!("< turn*start\n> {}", lines.join("\n> ")));
    codex.start();
    codex.tell("Click on both.");
    let (clicks, looks, thinks) = (doing("Clicking"), doing("Looking at the screen"), doing("Thinking"));
    assert_eq!(
        codex.until(&Done),
        [clicks.clone(), looks, saying("One more."), clicks, thinks, saying("Fine."), Done],
        "only when all of them are over, once, and not into what it says"
    );
}

/// What was left of the answer before does not hold up the label in the next one.
#[test]
fn a_step_that_was_stopped_is_no_step_of_the_next_answer() {
    let click = json!({"type": "mcpToolCall", "tool": "act", "arguments": {"actions": [{"type": "click"}]}});
    let mut codex = stage(&format!(
        "< turn*start\n{SLEEPING}\n< turn*interrupt\n> {}\n< turn*start\n> {}\n> {}\n> {}",
        over("A", "interrupted"),
        started("B"),
        item("item/started", "B", "c", &click),
        item("item/completed", "B", "c", &click)
    ));
    codex.start();
    codex.tell("Start it.");
    codex.until(&doing("Running a command"));
    codex.order(Order::Interrupt);
    codex.tell("Click on it.");
    assert_eq!(codex.until(&doing("Thinking")), [Done, doing("Clicking"), doing("Thinking")]);
}

#[test]
fn goes_on_in_the_same_conversation_after_a_used_up_plan() {
    let mut codex = stage(&format!(
        r#"< turn*start
> {}
> {{"method":"turn/completed","params":{{"threadId":"T","turn":{{"id":"A","status":"failed","error":{{"message":"You have hit your usage limit. Try again at 9 PM.","codexErrorInfo":"usageLimitExceeded"}}}}}}}}"#,
        started("A")
    ));
    codex.start();
    codex.tell("Hello?");
    let limit = failed("Codex says: You have hit your usage limit. Try again at 9 PM.");
    assert_eq!(codex.until(&limit), [limit]);
    codex.start();
    assert_eq!(codex.asked("thread/start", 1).len(), 1);
}

#[test]
fn starts_again_after_it_died() {
    let mut codex = stage(&format!("< turn*start\n{SLEEPING}\nexit"));
    codex.start();
    codex.tell("Start it.");
    let terminal = System::THIS.terminal();
    let gone = failed(&format!(
        "Codex has stopped by itself. Try again. If it stops again, type codex in {terminal} to see why."
    ));
    assert_eq!(codex.until(&gone), [doing("Running a command"), gone]);
    codex.start();
}

#[test]
fn says_that_nobody_is_signed_in() {
    let recording = r#"< initialize
> {"id":ID,"result":{}}
< account
> {"id":ID,"result":{"account":null,"requiresOpenaiAuth":true}}"#;
    let mut codex = stage_with(recording);
    codex.order(Order::Start);
    assert_eq!(codex.until(&Thought::SignedOut), [Thought::SignedOut]);
}

#[test]
fn says_that_codex_is_missing() {
    let mut stage = Stage::new();
    let setup = stage.setup();
    stage.begin(|queue, tell| Codex::new(queue, tell, setup, Places::all(), None));
    stage.order(Order::Start);
    let missing = failed("Codex is not installed. Install the ChatGPT app or Codex, then try again.");
    assert_eq!(stage.until(&missing), [missing]);
}

#[test]
fn leaves_no_process_behind() {
    let mut codex = stage("");
    codex.start();
    let process = codex.lines("starts")[0].clone();
    assert!(lives(&process));
    codex.drop_mind();
    eventually("it has ended", || !lives(&process));
}

// What it takes from the plan.

/// What codex-cli 0.179.0 says after each request: how much that was, and all of the conversation until now.
fn taken(thread: &str, all: u64, cached: u64, written: u64, total: u64) -> String {
    let count = |sum: u64| {
        json!({"totalTokens": sum, "inputTokens": all, "cachedInputTokens": cached, "cacheWriteInputTokens": 0,
            "outputTokens": written, "reasoningOutputTokens": 0})
    };
    let usage = json!({"last": count(all + written), "total": count(total)});
    json!({"method": "thread/tokenUsage/updated", "params": {"threadId": thread, "turnId": "A", "tokenUsage": usage}})
        .to_string()
}

#[test]
fn every_answer_is_counted() {
    let four = json!({"type": "mcpToolCall", "id": "c1", "tool": "act",
        "arguments": {"actions": vec![json!({"type": "click"}); 4]}});
    let item = |method: &str| json!({"method": method, "params": {"item": four, "threadId": "T", "turnId": "A"}});
    let first = taken("T", 13_464, 0, 37, 13_501);
    let recording = [
        "< turn*start".into(),
        format!("> {}\n> {}", started("A"), item("item/started")),
        // It says it again when it hears how full the plan is.
        format!("> {first}\n> {first}\n> {}", item("item/completed")),
        format!("> {}\n> {}", taken("T", 14_406, 13_461, 6, 27_913), over("A", "completed")),
        "< Nobody said this".into(),
        format!("> {}\n> {}\n> {}", started("B"), taken("T", 16_103, 14_403, 42, 44_058), over("B", "completed")),
        "< turn*start".into(),
        format!("> {}\n> {}", started("C"), delta("C", "m1", "Once")),
        "< turn*interrupt".into(),
        format!("> {}", over("C", "interrupted")),
    ];
    let mut codex = stage(&recording.join("\n"));
    codex.start();
    codex.tell("Click them all.");
    codex.until(&Done);
    codex.until(&Done);
    codex.tell("Read it to me.");
    codex.until(&saying("Once"));
    codex.order(Order::Interrupt);
    assert_eq!(
        codex.spent("codex", 3),
        ["2 14409 13461 43 some-model", "1 1700 14403 42 some-model note", "null null null null some-model cancelled",]
    );
}

/// The end of the one that nobody wants any more comes when the next one was asked for already.
#[test]
fn what_was_interrupted_and_what_was_said_instead_are_two_answers() {
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {}\n< turn*interrupt\n< turn*start\n> {}\n> {}\n> {}\n> {}",
        started("A"),
        delta("A", "m1", "Dele"),
        over("A", "interrupted"),
        started("B"),
        taken("T", 13_464, 0, 37, 13_501),
        over("B", "completed")
    ));
    codex.start();
    codex.tell("Delete it");
    codex.until(&saying("Dele"));
    codex.order(Order::Interrupt);
    codex.tell("Delete it never");
    codex.until(&Done);
    codex.until(&Done);
    let all = ["null null null null some-model cancelled", "1 13464 0 37 some-model"];
    assert_eq!(codex.spent("codex", 2), all);
}

/// The conversation that looks it up belongs to the answer that wants it.
#[test]
fn what_a_search_takes_is_counted_with_the_answer() {
    // It says it again when it hears how full the plan is, whichever conversation has told that.
    let [first, looked_up, answered] =
        [taken("T", 13_464, 0, 37, 13_501), taken("S", 9000, 0, 50, 9050), taken("T", 15_000, 14_000, 10, 28_511)];
    let over_there =
        format!("> {first}\n> {looked_up}\n> {first}\n{FOUND}\n> {}", search_over("completed", Value::Null));
    let end = format!("> {looked_up}\n> {}\n> {answered}\n> {}", delta("A", "m2", "The reds."), over("A", "completed"));
    let mut codex = stage(&format!("{}{over_there}\n< contentItems\n{end}", searches()));
    codex.start();
    codex.tell("Who won?");
    codex.until(&Done);
    assert_eq!(codex.spent("codex", 1), ["3 23464 14000 97 some-model"]);
}

/// Its program ends in the middle of an answer.
#[test]
fn what_was_taken_before_it_died_is_counted() {
    let mut codex = stage(&format!("< turn*start\n> {}\n> {}\nexit", started("A"), taken("T", 13_464, 0, 37, 13_501)));
    codex.start();
    codex.tell("hello");
    eventually("it has ended", || codex.soon().iter().any(|thought| matches!(thought, Thought::Failed(_))));
    assert_eq!(codex.spent("codex", 1), ["1 13464 0 37 some-model cancelled"]);
}

// One order that does not come to an end.

const ASKS: &str = "I have taken 40 steps on this. Shall I go on?";

fn item(method: &str, turn: &str, id: &str, what: &Value) -> String {
    let mut item = what.clone();
    item["id"] = json!(id);
    json!({"method": method, "params": {"item": item, "threadId": "T", "turnId": turn}}).to_string()
}

/// So many steps, each a request to the AI and a click. `total`: what the conversation has taken before.
fn steps(turn: &str, count: u64, total: u64) -> String {
    let click = json!({"type": "mcpToolCall", "tool": "act", "arguments": {"actions": [{"type": "click"}]}});
    let step = |number: u64| {
        let id = format!("{turn}{number}");
        [
            item("item/started", turn, &id, &click),
            taken("T", 20_900, 20_000, 60, total + number),
            item("item/completed", turn, &id, &click),
        ]
        .map(|line| format!("> {line}\n"))
        .concat()
    };
    (1..=count).map(step).collect()
}

#[test]
fn an_order_that_does_not_end_is_stopped_and_they_are_asked() {
    let round = |turn: &str, total: u64| {
        format!(
            "< turn*start\n> {}\n{}> {}\n> {}\n< turn*interrupt\n> {}\n",
            started(turn),
            steps(turn, 40, total),
            // The next request is under way before anybody can stop it.
            taken("T", 20_900, 20_000, 60, total + 41),
            delta(turn, "m1", "too much"),
            over(turn, "interrupted")
        )
    };
    let fine =
        format!("< turn*start\n> {}\n> {}\n> {}", started("C"), delta("C", "m2", "Fine."), over("C", "completed"));
    let mut codex = stage(&(round("A", 0) + &round("B", 1000) + &fine));
    codex.start();
    codex.tell("Read all my mail.");
    let thoughts = codex.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done]);
    assert_eq!(codex.soon(), [], "nothing more comes of it");
    assert_eq!(codex.asked("turn/start", 1).len(), 1, "nothing is asked of the AI for that, and no note");
    assert_eq!(codex.asked("turn/interrupt", 1)[0]["turnId"], "A");

    codex.tell("Yes.");
    let thoughts = codex.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done], "after as many again");
    codex.tell("No, leave it.");
    assert_eq!(codex.until(&Done), [saying("Fine."), Done]);
    assert_eq!(told(&codex)[1..], [format!("{STOPPED}Yes."), format!("{STOPPED}No, leave it.")]);
    assert_eq!(turns(&codex, 3), ["T", "T", "T"], "it knows what was done");
    assert_eq!(codex.spent("codex", 3)[..2], ["41 36900 820000 2460 some-model cancelled"; 2]);
}

#[test]
fn whoever_speaks_meanwhile_or_gets_an_answer_is_not_asked() {
    let end = format!(
        "> {}\n> {}\n> {}",
        delta("A", "m1", "That was all."),
        taken("T", 9, 0, 9, 5000),
        over("A", "completed")
    );
    // It ends by itself with the fortieth.
    let mut codex = stage(&format!("< turn*start\n> {}\n{}{end}", started("A"), steps("A", 39, 0)));
    codex.start();
    codex.tell("Read all my mail.");
    let thoughts = codex.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);

    // Codex takes what they say into the same answer.
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n{}> {}\n< How many\n{}{end}",
        started("A"),
        steps("A", 39, 0),
        delta("A", "m1", "Halfway."),
        steps("A", 39, 1000)
    ));
    codex.start();
    codex.tell("Read all my mail.");
    codex.until(&saying("Halfway."));
    codex.tell("How many are there?");
    let thoughts = codex.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);
}

/// While they speak its hands wait, and what they say counts more than a question.
#[test]
fn whoever_is_speaking_is_not_asked() {
    let keys = json!({"type": "mcpToolCall", "tool": "act", "arguments": {"actions": [{"type": "key"}]}});
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n{}> {}\n> {}\n> {}\n< accept\n> {}\n< turn*interrupt",
        started("A"),
        steps("A", 40, 0),
        item("item/started", "A", "k", &keys),
        taken("T", 9, 0, 9, 5000),
        act(0, "A"),
        item("item/completed", "A", "k", &keys)
    ));
    codex.start();
    codex.order(Order::Wait);
    codex.tell("Read all my mail.");
    assert!(!codex.until(&doing("Pressing keys")).contains(&saying(ASKS)));
    assert_eq!(codex.soon(), []);
    // It was only a cough.
    codex.order(Order::Release);
    assert_eq!(codex.until(&Done), [saying(&ASKS.replace("40", "41")), Done]);
}

/// The order has ended with its fortieth request, and then it is asked for a note.
#[test]
fn a_note_is_no_order_that_does_not_end() {
    let end = |turn: &str, words: &str, total: u64| {
        let (words, usage) = (delta(turn, "m1", words), taken("T", 9, 0, 9, total));
        format!("> {words}\n> {usage}\n> {}\n", over(turn, "completed"))
    };
    let order = format!("< turn*start\n> {}\n{}{}", started("A"), steps("A", 39, 0), end("A", "Done.", 5000));
    let note = format!("< turn*start\n> {}\n{}{}", started("B"), steps("B", 2, 6000), end("B", "(nothing)", 7000));
    let mut codex = stage(&(order + &note));
    codex.start();
    codex.tell("Read all my mail.");
    codex.until(&Done);
    assert_eq!(codex.until(&Done).last_chunk(), Some(&[saying("(nothing)"), Done]));
    assert_eq!(codex.asked("turn/start", 2).len(), 2);
}

/// A command that it does not wait for does not hold up the question, and goes on after it.
#[test]
fn a_long_command_goes_on_when_the_order_is_stopped() {
    let mut codex = stage(&format!(
        "< turn*start\n{SLEEPING}\n> {}\n{}< turn*interrupt\n> {}",
        taken("T", 9, 0, 9, 5000),
        steps("A", 39, 0),
        over("A", "interrupted")
    ));
    codex.start();
    codex.tell("Render it, and read all my mail meanwhile.");
    let goes_on = background(&[("e1", "Running sleep 9; echo ready")]);
    let thoughts = codex.until(&goes_on);
    assert_eq!(thoughts[thoughts.len() - 3..], [saying(ASKS), Done, goes_on]);
    assert!(codex.heard().iter().all(|line| line["method"] != "thread/backgroundTerminals/terminate"));
}

/// Nobody has said anything when a render is ready, and what follows may be long.
#[test]
fn what_was_watched_for_it_is_not_stopped() {
    let mut codex = with_something_slow(&format!(
        "< tell_me_when\n> {}\n{}> {}\n> {}",
        started("B"),
        steps("B", 45, 0),
        delta("B", "m1", "It is ready."),
        over("B", "completed")
    ));
    codex.is_ready();
    let thoughts = codex.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("It is ready."), Done]);
}

/// Something that it watched is ready while they think about the question. What it does for that is no answer to it.
#[test]
fn it_goes_on_where_it_was_stopped_also_when_something_was_ready_meanwhile() {
    let four =
        json!({"type": "mcpToolCall", "tool": "act", "arguments": {"actions": vec![json!({"type": "click"}); 4]}});
    let mut codex = with_something_slow(&format!(
        "< turn*start\n> {}\n{}< turn*interrupt\n> {}\n< tell_me_when\n> {}\n> {}\n> {}\n> {}\n> {}\n> {}",
        started("B"),
        steps("B", 40, 0),
        over("B", "interrupted"),
        started("C"),
        item("item/started", "C", "c", &four),
        // The conversation has become long with that.
        taken("T", 90_000, 20_000, 60, 5000),
        item("item/completed", "C", "c", &four),
        delta("C", "m1", "It is saved."),
        over("C", "completed")
    ));
    codex.tell("Read all my mail.");
    codex.until(&saying(ASKS));
    codex.is_ready();
    codex.until(&saying("It is saved."));
    codex.until(&Done);
    codex.soon();
    codex.tell("Yes.");
    assert_eq!(turns(&codex, 4), ["T"; 4], "and no note");
    assert_eq!(codex.asked("thread/start", 1).len(), 1);
    assert!(told(&codex)[3].starts_with(&format!("{STOPPED}Yes.")));
}

/// Or else the order that was just stopped could go on with that for as long as it likes, while nobody is there.
#[test]
fn what_is_ready_does_not_let_a_stopped_order_go_on_without_an_end() {
    let mut codex = with_something_slow(&format!(
        "< turn*start\n> {}\n{}< turn*interrupt\n> {}\n< tell_me_when\n> {}\n{}< turn*interrupt\n> {}",
        started("B"),
        steps("B", 40, 0),
        over("B", "interrupted"),
        started("C"),
        steps("C", 40, 1000),
        over("C", "interrupted")
    ));
    codex.tell("Read all my mail.");
    codex.until(&saying(ASKS));
    codex.is_ready();
    codex.until(&saying(ASKS));
    let news = codex.asked("turn/start", 3)[2]["toolOutput"]["output"].clone();
    assert!(text(&news).starts_with(&format!("{UNANSWERED}(Eyeline says this, not the user. Waiting until")), "{news}");
}

/// A command that it begins again and again would go on for ever.
#[test]
fn what_it_has_begun_itself_belongs_to_the_same_order() {
    let finished = r#"{"method":"item/completed","params":{"item":{"type":"commandExecution","id":"e1","command":"sleep 9","status":"completed","aggregatedOutput":"ready\n","exitCode":0},"threadId":"T","turnId":"A"}}"#;
    let mut codex = stage(&format!(
        "< turn*start\n{SLEEPING}\n{}> {}\n> {finished}\n< finished_command\n> {}\n{}< turn*interrupt\n> {}",
        steps("A", 20, 0),
        over("A", "completed"),
        started("B"),
        steps("B", 20, 1000),
        over("B", "interrupted")
    ));
    codex.start();
    codex.tell("Render them all.");
    codex.until(&Done);
    assert_eq!(codex.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
    let output = codex.asked("turn/start", 2)[1]["toolOutput"]["output"].clone();
    assert!(text(&output).starts_with("This command has finished"), "nobody was asked anything by then: {output}");
}

/// They have said yes, and what is over then belongs to the answer that begins with that.
#[test]
fn what_is_over_after_the_yes_does_not_take_it_back() {
    let finished = r#"{"method":"item/completed","params":{"item":{"type":"commandExecution","id":"e1","command":"sleep 9","status":"completed","aggregatedOutput":"ready\n","exitCode":0},"threadId":"T","turnId":"A"}}"#;
    let mut codex = stage(&format!(
        "< turn*start\n{SLEEPING}\n> {}\n{}< turn*interrupt\n> {}\n< turn*start\n> {}\n> {finished}\n< finished_command",
        taken("T", 9, 0, 9, 5000),
        steps("A", 39, 0),
        over("A", "interrupted"),
        started("B")
    ));
    codex.start();
    codex.tell("Render it, and read all my mail meanwhile.");
    codex.until(&saying(ASKS));
    codex.tell("Yes.");
    let output = codex.asked("turn/start", 3)[2]["toolOutput"]["output"].clone();
    assert!(text(&output).starts_with("This command has finished"), "{output}");
}

/// The eye does that by itself, and the AI only hears of an interruption. What they say next has nothing to do with the question.
#[test]
fn whoever_says_stop_has_answered_the_question() {
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n{}< turn*interrupt\n> {}\n< turn*start",
        started("A"),
        steps("A", 40, 0),
        over("A", "interrupted")
    ));
    codex.start();
    codex.tell("Read all my mail.");
    codex.until(&saying(ASKS));
    codex.until(&Done);
    codex.order(Order::Interrupt);
    codex.until(&Done);
    codex.tell("What is the weather?");
    codex.asked("turn/start", 2);
    assert_eq!(told(&codex)[1], "What is the weather?");
}

/// Codex makes one answer of the note and of what they say meanwhile, also when it has not begun with the note yet. Or it does not take
/// the request for the note at all.
#[test]
fn an_order_is_no_note_although_one_was_asked_for_just_before() {
    let refused = r#"> {"id":ID,"error":{"code":-32600,"message":"not now"}}"#;
    let begins = format!("> {}", started("B"));
    for (note, order) in [(begins.as_str(), ""), ("", begins.as_str()), (refused, begins.as_str())] {
        let mut codex = stage(&format!(
            "< turn*start\n> {}\n{}> {}\n< Nobody said this\n{note}\n< Delete them\n{order}\n{}< turn*interrupt\n> {}",
            started("A"),
            steps("A", 9, 0),
            over("A", "completed"),
            steps("B", 40, 1000),
            over("B", "interrupted")
        ));
        codex.start();
        codex.tell("Read all my mail.");
        codex.until(&Done);
        codex.asked("turn/start", 2);
        if note == refused {
            codex.until(&failed("Codex says: not now"));
        }
        codex.tell("Delete them all.");
        assert_eq!(codex.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
        assert_eq!(codex.spent("codex", 2)[1], "40 36000 800000 2400 some-model cancelled");
    }
}

/// Codex adds it to what they have ordered, also when it has not begun with that yet.
#[test]
fn what_is_ready_while_it_works_belongs_to_their_order() {
    let begins = format!("> {}\n{}", started("B"), steps("B", 20, 0));
    for (before, after) in [(begins.as_str(), ""), ("", begins.as_str())] {
        let mut codex = with_something_slow(&format!(
            "< turn*start\n{before}\n< tell_me_when\n{after}\n{}< turn*interrupt\n> {}",
            steps("B", 40, 1000),
            over("B", "interrupted")
        ));
        codex.tell("Read all my mail.");
        codex.asked("turn/start", 2);
        if !before.is_empty() {
            codex.until(&doing("Clicking"));
        }
        codex.is_ready();
        codex.until(&saying(ASKS));
    }
}

/// Each yes to a command is a word of theirs. To whoever wants no questions the eye says it by itself.
#[test]
fn whoever_allows_each_step_is_not_asked() {
    let command = json!({"type": "commandExecution", "command": "ls", "commandActions": [{"type": "unknown"}]});
    let step = |number: u64| {
        let id = format!("e{number}");
        let what = json!({"kind": "command", "threadId": "T", "turnId": "A", "itemId": id, "command": "ls"});
        [
            item("item/started", "A", &id, &command),
            taken("T", 9, 0, 9, number),
            json!({"method": "item/commandExecution/requestApproval", "id": number, "params": what}).to_string(),
        ]
        .map(|line| format!("> {line}\n"))
        .concat()
            + &format!("< accept\n> {}\n", item("item/completed", "A", &id, &command))
    };
    let all: String = (1..=41).map(step).collect();
    for (alone, end) in [(false, "Done."), (true, ASKS)] {
        let (words, over) = (delta("A", "m1", "Done."), over("A", "completed"));
        let mut codex = stage(&format!("< turn*start\n> {}\n{all}> {words}\n> {over}", started("A")));
        codex.start();
        codex.order(Order::WorksAlone(alone));
        codex.tell("Tidy up.");
        for number in 1..=if alone { 40 } else { 41 } {
            codex.until(&asks(&number.to_string(), "Run a command: ls"));
            codex.answer(&number.to_string(), true);
        }
        let thoughts = codex.until(&Done);
        assert_eq!(thoughts[thoughts.len() - 2..], [saying(end), Done]);
    }
}

/// Half a minute of "Thinking" looks as if it had got stuck.
#[test]
fn shows_what_it_is_thinking_about() {
    let item = |method: &str, item: Value| {
        json!({"method": method, "params": {"threadId": "T", "turnId": "A", "item": item}}).to_string()
    };
    let thinks = |words: &str| {
        let what = json!({"threadId": "T", "turnId": "A", "itemId": "r1", "summaryIndex": 0, "delta": words});
        json!({"method": "item/reasoning/summaryTextDelta", "params": what}).to_string()
    };
    let press = json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": "inProgress",
        "arguments": {"actions": [{"type": "click"}]}});
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {}\n> {}\n> {}\n> {}\n> {}\n> {}\n> {}",
        started("A"),
        item("item/started", json!({"type": "reasoning", "id": "r1"})),
        thinks("**Checking the "),
        thinks("board**\n\nI see that Kim"),
        item("item/started", press.clone()),
        item("item/completed", press),
        delta("A", "m1", "There."),
        over("A", "completed")
    ));
    codex.start();
    codex.tell("Finish it.");
    let said = [
        doing("Thinking\nWorking it out"),
        doing("Thinking\nChecking the board"),
        doing("Clicking"),
        doing("Thinking"),
        saying("There."),
        Done,
    ];
    assert_eq!(codex.until(&Done), said);
}

/// They speak, and Codex breaks off what waited for the end of their sentence.
#[test]
fn what_was_broken_off_need_not_be_written_again() {
    let press = json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": "inProgress",
        "arguments": {"actions": [{"type": "click"}, {"type": "type", "text": "4"}]}});
    let begins = json!({"method": "item/started", "params": {"threadId": "T", "turnId": "A", "item": press}});
    let gone = json!({"method": "serverRequest/resolved", "params": {"threadId": "T", "requestId": 0}});
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {begins}\n> {}\n< come\n> {gone}\n> {}\n< go\n",
        started("A"),
        act(0, "A"),
        delta("A", "m1", "Well.")
    ));
    codex.start();
    codex.order(Order::Wait);
    codex.tell("Fill it in.");
    codex.until(&doing("Clicking, typing"));
    codex.soon();
    codex.tell("Please come.");
    codex.until(&saying("Well."));
    assert!(told(&codex)[1].starts_with("(Your last act with 2 steps has not been done."), "{:?}", told(&codex));
    assert!(codex.folder.join("work/rest.json").exists());
}

/// The eye lets its hands go on as soon as the new sentence is out. What had waited went out behind "no, the blue one", and so did the
/// second act of the same answer, for which Codex asks when the first one was refused.
#[test]
fn a_new_sentence_keeps_what_has_waited_for_its_end() {
    let press = json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": "inProgress",
        "arguments": {"actions": [{"type": "click", "element": 17}]}});
    let begins =
        |item: Value| json!({"method": "item/started", "params": {"threadId": "T", "turnId": "A", "item": item}});
    // One that does not say when it takes a message to the AI tells at least what the answer before has taken.
    for reads_it in [begins(json!({"type": "userMessage", "id": "u2"})).to_string(), taken("T", 900, 0, 9, 909)] {
        let mut codex = stage(&format!(
            "< turn*start\n> {}\n> {}\n> {}\n< blue\n< decline\n> {}\n< decline\n> {reads_it}\n> {}\n< accept",
            started("A"),
            begins(press.clone()),
            act(0, "A"),
            act(1, "A"),
            act(2, "A")
        ));
        codex.start();
        codex.order(Order::Wait);
        codex.tell("Press it.\n(What act can use now in the app in front, app \"Chat\", by the number to give as element: 17 button \"Send\".)");
        codex.until(&doing("Clicking"));
        codex.soon();
        codex.tell("No, the blue one.");
        codex.order(Order::Release);
        eventually("only what it wants now is done", || answers(&codex) == ["0 decline", "1 decline", "2 accept"]);
        assert!(told(&codex)[1].starts_with("(Your last act with 1 step has not been done."), "{:?}", told(&codex));
        let kept: Value = serde_json::from_slice(&fs::read(codex.folder.join("work/rest.json")).unwrap()).unwrap();
        assert_eq!(kept["args"], json!({}), "nobody knows which of the two is meant");
    }
}

/// `says`: the parts of the answer of `act`, which begins with "Done." as what they are to hear then.
fn presses(says: &str, is_error: bool, then: &str) -> Stage {
    let item = |status: &str, result: Value| {
        json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": status, "result": result,
            "arguments": {"actions": [{"type": "click", "x": 1, "y": 2}], "done": "Done."}})
    };
    let line =
        |method: &str, item: Value| json!({"method": method, "params": {"threadId": "T", "turnId": "A", "item": item}});
    let result = json!({"content": [{"type": "image"}, {"type": "text", "text": says}], "isError": is_error});
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {}\n> {}\n{then}",
        started("A"),
        line("item/started", item("inProgress", Value::Null)),
        line("item/completed", item(if is_error { "failed" } else { "completed" }, result)),
    ));
    codex.start();
    codex.tell("Press it.");
    codex
}

const IS_TOLD: &str = r#"They have just been told: "Done." Do not say it again."#;
const SETTLED: Thought = Thought::Settled;

/// Until now they heard it only when ChatGPT had seen the picture and said so, two seconds later.
#[test]
fn they_hear_that_it_is_done_as_soon_as_it_is() {
    let looks = |words: &str| {
        format!(
            "> {}\n> {}\n> {}",
            delta("A", "m1", &words[..4]),
            delta("A", "m1", &words[4..]),
            over("A", "completed")
        )
    };
    let all = presses(IS_TOLD, false, &looks("(nothing)")).until(&Done);
    assert_eq!(all, [doing("Clicking"), saying("Done."), SETTLED, Done], "it says nothing more");
    let all = presses(IS_TOLD, false, &looks("It says that the file is missing.")).until(&Done);
    assert_eq!(all[1..4], [saying("Done."), SETTLED, saying("It s")], "it has found something after all");
    for (says, is_error) in [
        ("STOPPED after step 1 of 2.", false),
        ("They have just been told: \"Your password is wrong.\"", false),
        ("It says: They have just been told: \"Done.\"", false),
        (IS_TOLD, true),
    ] {
        let all = presses(says, is_error, &looks("Not yet.")).until(&Done);
        assert!(!all.contains(&SETTLED) && !all.contains(&saying("Done.")), "{says}: {all:?}");
    }
}

/// The new order would else wait until it has had its last look, and "(nothing)" would become its first words.
#[test]
fn what_they_want_after_that_does_not_wait_for_its_last_look() {
    let mut codex = presses(
        IS_TOLD,
        false,
        &format!(
            "> {}\n< turn*interrupt\n< turn*start\n> {}\n> {}\n> {}\n> {}\n> {}",
            delta("A", "m1", "(noth"),
            delta("A", "m1", "ing)"),
            over("A", "interrupted"),
            started("B"),
            delta("B", "m2", "Opening it."),
            over("B", "completed")
        ),
    );
    assert_eq!(codex.until(&SETTLED), [doing("Clicking"), saying("Done."), SETTLED]);
    codex.soon();
    codex.tell("Now open the next one.");
    assert_eq!(codex.until(&Done), [saying("Opening it."), Done]);
}

/// "Thinking" stood there for ever, and "stop" and "try again" changed nothing.
#[test]
fn one_that_hangs_is_ended_and_begins_anew() {
    for stops in [true, false] {
        let stage = Stage::new();
        let program = stage.plays(READY);
        let (queue, events) = std::sync::mpsc::channel();
        let (sender, thoughts) = std::sync::mpsc::channel();
        let tell: Tell<Thought> = std::sync::Arc::new(move |thought| sender.send(thought).unwrap_or_default());
        let mut codex = Codex::new(queue, tell, stage.setup(), Places::all(), Some(program));
        let opens = |codex: &mut Codex| {
            assert_eq!(codex.limit(), None);
            codex.order(Order::Start);
            assert!(codex.limit().is_some_and(|limit| limit > Instant::now() + HEARS_WITHIN), "to start takes longer");
            while codex.thread.is_none() {
                match events.recv_timeout(Duration::from_secs(10)).unwrap() {
                    Event::Said(life, said) if life.goes_on() => codex.hear(said),
                    Event::Listed(models) => codex.listed(models),
                    _ => {}
                }
            }
            assert_eq!(codex.limit(), None);
        };
        opens(&mut codex);
        let tell = || Order::Tell { text: "Open it.".into(), picture: None };
        codex.order(tell());
        assert!(codex.limit().is_some_and(|limit| limit <= Instant::now() + HEARS_WITHIN));
        codex.hear(json!({"id": codex.last_id, "result": {}}));
        assert_eq!(codex.limit(), None, "it has heard that, and may think for as long as it likes");
        codex.told("turn/started", &json!({"turn": {"id": "A"}}));
        codex.order(if stops { Order::Interrupt } else { tell() });
        assert!(codex.limit().is_some_and(|limit| limit <= Instant::now() + HEARS_WITHIN));
        codex.late();
        assert!(thoughts.try_iter().any(|thought| thought == failed("Codex does not answer. Try again.")));
        codex.order(Order::Interrupt);
        assert_eq!(codex.limit(), None, "nobody is there who could answer");
        opens(&mut codex);
        eventually("a new one has begun", || stage.starts() == 2);
    }
}

/// "How many are left?" in the middle of a long talk, and after the answer "go on". A new conversation had taken over by then, and there
/// nobody had ever heard of the list that was waiting.
#[test]
fn no_new_conversation_takes_over_while_an_act_is_waiting() {
    let press = json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": "inProgress",
        "arguments": {"actions": [{"type": "click"}, {"type": "type", "text": "4"}]}});
    let begins = json!({"method": "item/started", "params": {"threadId": "T", "turnId": "B", "item": press}});
    let gone = json!({"method": "serverRequest/resolved", "params": {"threadId": "T", "requestId": 0}});
    let mut codex = stage(&format!(
        "{}< turn*start\n> {}\n> {begins}\n> {}\n< come\n> {gone}\n> {}\n> {}\n> {}\n< go\n",
        turn("A", 14_000),
        started("B"),
        act(0, "B"),
        delta("B", "m1", "Two."),
        long(14_000 + LONG),
        over("B", "completed")
    ));
    codex.start();
    codex.tell("Open the board.");
    codex.until(&Done);
    codex.order(Order::Wait);
    codex.tell("Fill it in.");
    codex.until(&doing("Clicking, typing"));
    codex.soon();
    codex.tell("How many are to come?");
    codex.until(&Done);
    codex.soon();
    assert_eq!(codex.asked("thread/start", 1).len(), 1);
    codex.tell("Please go on.");
    eventually("it hears of it", || told(&codex).len() == 4);
    assert!(told(&codex)[2].starts_with("(Your last act with 2 steps has not been done."), "{:?}", told(&codex));
    assert!(told(&codex)[3].starts_with("Please go on."), "and it is still the one that has heard that");
}

/// It has stopped by itself, and the next one has never seen what was to be done.
#[test]
fn one_that_starts_again_hears_nothing_of_an_act_that_it_does_not_know() {
    let press = json!({"type": "mcpToolCall", "id": "c1", "server": "eyeline", "tool": "act", "status": "inProgress",
        "arguments": {"actions": [{"type": "click"}]}});
    let begins = json!({"method": "item/started", "params": {"threadId": "T", "turnId": "A", "item": press}});
    let gone = json!({"method": "serverRequest/resolved", "params": {"threadId": "T", "requestId": 0}});
    let mut codex = stage(&format!(
        "< turn*start\n> {}\n> {begins}\n> {}\n< come\n> {gone}\nwait\nexit",
        started("A"),
        act(0, "A")
    ));
    codex.start();
    codex.order(Order::Wait);
    codex.tell("Fill it in.");
    codex.until(&doing("Clicking"));
    codex.soon();
    codex.tell("Please come.");
    eventually("it has ended", || codex.soon().iter().any(|thought| matches!(thought, Thought::Failed(_))));
    codex.start();
    codex.tell("Open my notes.");
    eventually("it hears that", || told(&codex).len() == 3);
    assert!(!told(&codex)[2].contains("has not been done"), "{:?}", told(&codex));
}

/// With a connector that answers so, one answer for each act.
fn stage_with_hands(answers: &[&str], recording: &str) -> Stage {
    let mut stage = Stage::new();
    let program = stage.plays(&format!("{READY}{recording}"));
    let setup = Setup { eyeline: stage.connector(answers), ..stage.setup() };
    stage.begin(move |queue, tell| Codex::new(queue, tell, setup, Places::all(), Some(program)));
    stage
}

const WELL: &str = "They have just been told: \\\"Sent it.\\\"";

fn answer(turn: &str, words: &str) -> String {
    format!("< turn*start\n> {}\n> {}\n> {}\n", started(turn), delta(turn, "m1", words), over(turn, "completed"))
}

#[test]
fn does_the_steps_that_it_writes_as_lines_and_asks_it_nothing_more() {
    let recording = answer("A", "> in Mail\n> click 7\n> type 8 Hi\n> done Sent it.");
    let mut codex = stage_with_hands(&["Done: 1.", WELL], recording.trim_end());
    codex.start();
    codex.tell("Say hi.");
    let said = codex.until(&Done);
    assert!(said.contains(&saying("Sent it.")), "{said:?}");
    assert!(!said.iter().any(|one| matches!(one, Thought::Saying(words) if words.contains('>'))), "{said:?}");
    assert_eq!(codex.acts().iter().map(|act| list(&act["actions"]).len()).sum::<usize>(), 2);
    codex.soon();
    assert_eq!(told(&codex).len(), 1);
}

#[test]
fn hears_what_came_of_its_lines_when_something_went_wrong() {
    let recording = answer("A", "> click 7\n> done Sent it.\n") + &answer("B", "> click 9\n> done Sent it.\n");
    let answers = ["STOPPED before step 1 of 1: a window has opened.", WELL];
    let mut codex = stage_with_hands(&answers, recording.trim_end());
    codex.start();
    codex.tell("Send it.");
    let said = codex.until(&Done);
    assert_eq!(said.iter().filter(|one| **one == saying("Sent it.")).count(), 1, "{said:?}");
    let words = &told(&codex)[1];
    assert!(words.contains("a window has opened") && words.contains("The user has not said anything"), "{words}");
}

#[test]
fn its_lines_wait_until_the_sentence_is_over_and_are_gone_when_they_say_stop() {
    for stops in [false, true] {
        let recording = answer("A", "> click 7\n> done Sent it.\nHm.");
        let mut codex = stage_with_hands(&[WELL], recording.trim_end());
        codex.start();
        assert!(codex.holds());
        codex.tell("Send it");
        codex.until(&saying("Hm."));
        codex.soon();
        assert_eq!(codex.acts(), [json!(null); 0]);
        codex.order(if stops { Order::Interrupt } else { Order::Release });
        assert_eq!(codex.until(&Done).contains(&saying("Sent it.")), !stops);
        codex.order(Order::Release);
        codex.soon();
        assert_eq!(codex.acts().len(), usize::from(!stops));
    }
}
