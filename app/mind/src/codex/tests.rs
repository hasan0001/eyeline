//! Against a stand-in for `codex` that plays what codex-cli 0.179.0 has said, without the fields that nobody reads.

use super::*;
use crate::briefing::{as_said, asking};
use crate::testing::*;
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
    let mut stage = Stage::new();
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
    let watch = codex.folder.join("work/watch");
    assert_eq!(servers["eyeline"]["env"], json!({"EYELINE_SEES": "1", "EYELINE_WAITS": watch}));
    assert_eq!(servers["eyeline"]["tools"], json!({"act": {"approval_mode": "prompt"}}));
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
    let mut codex = stage_with(&format!("{begin}< thread*start\n{no}\n< config\n{config}< thread*start\n{opened}"));
    codex.start();
    let threads = codex.asked("thread/start", 2);
    let (first, second) = (&threads[0], &threads[1]);
    assert_eq!((&first["permissions"], &first["sandbox"]), (&json!("eyeline-bar"), &Value::Null));
    assert_eq!((&second["permissions"], &second["sandbox"]), (&Value::Null, &json!("read-only")));
    assert_eq!(second["config"]["permissions"], json!({}));
    let has = |thread: &Value, name: &str| thread["config"]["features"][name] != false;
    assert!(has(first, "shell_tool") && has(first, "unified_exec"));
    assert!(!has(second, "shell_tool") && !has(second, "unified_exec"));
    assert!(!text(&first["developerInstructions"]).contains("no command line"));
    assert!(text(&second["developerInstructions"]).contains("no command line"));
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

fn long(tokens: u64) -> String {
    let last = json!({"inputTokens": tokens, "cachedInputTokens": 0, "outputTokens": 9, "totalTokens": tokens + 9});
    let what = json!({"threadId": "T", "turnId": "A", "tokenUsage": {"last": last, "total": last}});
    json!({"method": "thread/tokenUsage/updated", "params": what}).to_string()
}

/// The answer to a wish for a new conversation, and something behind it that the test can hear.
const ANOTHER: &str = r#"< thread*start
> {"id":ID,"result":{"thread":{"id":"U"}}}
> {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}"#;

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
                long(30_000),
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

#[test]
fn the_small_model_does_the_talk_while_usage_is_saved() {
    let mut codex = stage(&format!("{ANOTHER}\n< turn*start\n> {}\n> {}", started("A"), over("A", "completed")));
    codex.start();
    codex.order(Order::SavesUsage(true));
    let models: Vec<_> = codex.asked("thread/start", 2).iter().map(|what| text(&what["model"]).to_owned()).collect();
    assert_eq!(models, ["some-model", SMALL_CODEX]);
    until_there_is_another(&mut codex);
    codex.tell("hello");
    codex.until(&Done);
    assert_eq!(codex.asked("turn/start", 1)[0]["threadId"], "U");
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
        long(30_000),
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
        (json!({"id": "i1", "type": "webSearch", "query": "", "action": null}), "Searching the web"),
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
