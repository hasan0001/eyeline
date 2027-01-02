//! Against a stand-in for `claude` that answers with lines recorded from Claude Code 2.1.332.

use super::*;
use crate::brake::STOPPED;
use crate::briefing::{AT_ONCE, NOTE_NOW, as_said, asking};
use crate::testing::doing;
use crate::testing::*;
use crate::words::CONTROLS;
use parts::Thought::{AskedNoMore, Done};

const START: &str = r#"
*'"initialize"'*) cat <<'END'
{"type":"control_response","response":{"subtype":"success","request_id":"start","response":{"commands":[],"account":ACCOUNT}}}
END
;;
"#;
const END: &str = r#"{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}"#;

struct Start<'a> {
    account: &'a str,
    settings: &'a str,
}

const USUAL: Start = Start { account: r#"{"tokenSource":"oauth"}"#, settings: "{}" };

fn stage(branches: &str) -> Stage {
    stage_with(branches, USUAL)
}

fn stage_with(branches: &str, start: Start) -> Stage {
    let mut stage = Stage::new();
    let program = stage.answers(&(START.replace("ACCOUNT", start.account) + branches));
    let settings = stage.folder.join("settings.json");
    fs::write(&settings, start.settings).unwrap();
    let setup = stage.setup();
    stage.begin(|queue, tell| Claude::new(queue, tell, setup, Places::all(), Some(program), settings));
    stage
}

/// What it was told, without the pictures.
fn told(stage: &Stage) -> Vec<String> {
    let all = stage.heard().into_iter().filter(|line| line["type"] == "user");
    all.map(|line| as_said(text(&list(&line["message"]["content"]).last().unwrap()["text"]))).collect()
}

/// The answers to what it wanted to do: "a allow".
fn answers(stage: &Stage) -> Vec<String> {
    let all = stage.heard().into_iter().filter(|line| line["type"] == "control_response");
    all.map(|line| {
        let answer = &line["response"];
        format!("{} {}", text(&answer["request_id"]), text(&answer["response"]["behavior"]))
    })
    .collect()
}

fn delta(words: &str) -> String {
    json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
        "delta": {"type": "text_delta", "text": words}}, "parent_tool_use_id": null})
    .to_string()
}

fn act(id: &str) -> String {
    json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
        "tool_name": "mcp__eyeline__act", "input": {"actions": [{"type": "click", "x": 554, "y": 85}]}}})
    .to_string()
}

/// What Claude Code says around every message, and a first one to get to know it.
const HELLO: &str = r#"
*'"type":"user"'*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
cat <<END
{"type":"command_lifecycle","command_uuid":"$id","state":"queued"}
{"type":"command_lifecycle","command_uuid":"$id","state":"started"}
{"type":"system","subtype":"status","status":"requesting","user_message_uuids":["$id"]}
END
case "$line" in *hello*) cat <<END
{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}
{"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
END
esac
"#;

#[test]
fn says_what_it_says_and_does() {
    let mut claude = stage(
        r#"
        *"the mail from tom"*) cat <<'END'
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Opening"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" it now."}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{}}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{"}},"parent_tool_use_id":null}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{"actions":[{"type":"open_app","app":"Mail"},{"type":"wait","ms":500},{"type":"click","x":200,"y":290}]}}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_2","name":"Bash","input":{"command":"sleep 20"}}]},"parent_tool_use_id":"toolu_0"}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done."}},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":"Done."}
END
        ;;"#,
    );
    claude.start();
    claude.order(Order::Tell { text: "open the mail from tom".into(), picture: Some("/9g=".into()) });
    assert_eq!(
        claude.until(&Done),
        [saying("Opening"), saying(" it now."), saying(" "), doing("Opening Mail, clicking"), saying("Done."), Done]
    );

    let told = &claude.heard()[1];
    let content = list(&told["message"]["content"]);
    assert_eq!((&content[0]["type"], &content[1]["type"]), (&json!("image"), &json!("text")));
    assert_eq!(content[0]["source"]["data"], "/9g=");
    assert_eq!(content[1]["text"], format!("open the mail from tom{AT_ONCE}"));
    // Only this makes Claude Code hear it at once without cutting off the tool that is running.
    assert_eq!((&told["priority"], &told["origin"]), (&json!("now"), &json!({"kind": "human"})));
    assert!(told["uuid"].is_string() && told["client_composed"].is_null());
}

#[test]
fn what_somebody_types_is_no_command_to_the_program() {
    let mut claude = stage("");
    claude.start();
    claude.tell("/clear");
    eventually("it was told", || !told(&claude).is_empty());
    assert_eq!(told(&claude), ["The user says: /clear"]);
}

#[test]
fn asks_and_hears_the_answer() {
    for allow in [true, false] {
        let mut claude = stage(&format!(
            r#"*"make a folder"*) cat <<'END'
{{"type":"control_request","request_id":"354f0f58","request":{{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{{"command":"mkdir -p blue","description":"Create a folder called blue"}},"tool_use_id":"toolu_1"}}}}
END
;;
*'"behavior":"allow"'* | *'"behavior":"deny"'*) echo '{END}' ;;"#
        ));
        claude.start();
        claude.tell("make a folder");
        claude.until(&asks("354f0f58", "Run a command (Create a folder called blue): mkdir -p blue"));
        claude.answer("354f0f58", allow);
        assert_eq!(claude.until(&Done), [Done]);
        assert_eq!(answers(&claude), [if allow { "354f0f58 allow" } else { "354f0f58 deny" }]);
    }
}

#[test]
fn the_next_message_cuts_the_answer_short() {
    let mut claude = stage(&format!(
        r#"*"make a folder"*) cat <<'END'
{}
{{"type":"control_request","request_id":"354f0f58","request":{{"subtype":"can_use_tool","tool_name":"Read","input":{{"file_path":"/Volumes/x/plan.txt"}},"tool_use_id":"toolu_1"}}}}
END
;;
*australia*) cat <<'END'
{{"type":"control_cancel_request","request_id":"354f0f58"}}
{{"type":"result","subtype":"success","is_error":false,"terminal_reason":"aborted_tools","queued_turn_count":1,"result":""}}
{{"type":"stream_event","event":{{"type":"content_block_start","index":0,"content_block":{{"type":"text","text":""}}}},"parent_tool_use_id":null}}
{}
{END}
END
;;"#,
        delta("Making"),
        delta("Canberra.")
    ));
    claude.start();
    claude.tell("make a folder");
    claude.until(&asks("354f0f58", "Read the file /Volumes/x/plan.txt"));
    claude.tell("what is the capital of australia");
    assert_eq!(claude.until(&Done), [AskedNoMore("354f0f58".into()), saying(" "), saying("Canberra."), Done]);
}

#[test]
fn its_hands_wait_until_the_sentence_is_over() {
    let mut claude = stage(&format!(
        r#"{HELLO}
case "$line" in *archive*) cat <<END
{}
{}
END
esac
;;
*'"behavior":"allow"'*) echo '{END}' ;;"#,
        delta("Clicking."),
        act("a")
    ));
    claude.start();
    assert!(!claude.holds(), "nobody knows yet whether it can wait");
    claude.tell("hello");
    claude.until(&Done);
    claude.wait_until_it_holds();
    claude.tell("click on archive");
    assert!(!claude.holds(), "it is busy");
    claude.until(&saying("Clicking."));
    assert_eq!(claude.soon(), []);
    assert_eq!(answers(&claude), [""; 0]);
    claude.order(Order::Release);
    assert_eq!(claude.until(&Done), [Done]);
    assert_eq!(answers(&claude), ["a allow"]);
}

fn act_of(id: &str, step: Value) -> String {
    json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
        "tool_name": "mcp__eyeline__act", "input": {"actions": [step]}}})
    .to_string()
}

/// They are silent, and their words lack nothing. What they may still say cannot make a link wrong that was pressed, but a text.
#[test]
fn what_does_no_harm_goes_out_in_the_pause() {
    let link = |id: &str| act_of(id, json!({"type": "click", "name": "Second garden"}));
    let typed = act_of("b", json!({"type": "type", "name": "Title", "text": "Roses"}));
    let mut claude = stage(&format!(
        "{HELLO}\ncase \"$line\" in *garden*) cat <<END\n{}\n{typed}\n{}\nEND\nesac\n;;",
        link("a"),
        link("c")
    ));
    claude.start();
    claude.tell("hello");
    claude.until(&Done);
    claude.wait_until_it_holds();
    claude.tell(&format!("open the second garden{CONTROLS} in the app in front: 7 link \"Second garden\".)"));
    claude.soon();
    assert_eq!(answers(&claude), [""; 0]);
    claude.order(Order::Harmless(true));
    assert_eq!(claude.until(&Thought::WentOut).last(), Some(&Thought::WentOut));
    // What comes behind the text waits with it, or the steps would change places.
    assert_eq!(claude.soon(), []);
    assert_eq!(answers(&claude), ["a allow"]);
    claude.order(Order::Release);
    claude.soon();
    assert_eq!(answers(&claude), ["a allow", "b allow", "c allow"]);
}

#[test]
fn its_hands_wait_while_the_person_speaks_in_the_middle_of_its_work() {
    for goes_on in [true, false] {
        let mut claude =
            stage(&format!(r#"*"all of them"*) echo '{}'; sleep 0.3; echo '{}' ;;"#, delta("Working."), act("a")));
        claude.start();
        claude.tell("archive all of them");
        claude.until(&saying("Working."));
        claude.order(Order::Wait);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!((claude.soon(), answers(&claude)), (vec![], vec![]), "it asks for nothing and does nothing");
        claude.order(if goes_on { Order::Release } else { Order::Interrupt });
        claude.order(Order::Release);
        claude.soon();
        let allowed = answers(&claude).iter().filter(|answer| *answer == "a allow").count();
        assert_eq!(allowed, usize::from(goes_on));
    }
}

#[test]
fn nothing_is_left_of_a_sentence_that_went_on() {
    let mut claude = stage(&format!(
        r#"{HELLO}
case "$line" in *'delete it\n('*) old=$id; cat <<END
{}
{}
END
;; *'it never'*) cat <<END
{}
{}
END
esac
;;
*'"interrupt"'*) cat <<END
{}
{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{{"actions":[{{"type":"click"}}]}}}}]}},"parent_tool_use_id":null}}
{}
END
sleep 0.1
cat <<END
{{"type":"control_cancel_request","request_id":"a"}}
{{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}}
{{"type":"command_lifecycle","command_uuid":"$old","state":"cancelled"}}
END
;;"#,
        act("a"),
        delta("Deleting."),
        delta("Okay."),
        act("c"),
        delta(" Deleted."),
        act("b")
    ));
    claude.start();
    claude.tell("hello");
    claude.until(&Done);
    claude.wait_until_it_holds();
    claude.tell("delete it");
    claude.until(&saying("Deleting."));
    // The person goes on, and all that is still on its way arrives after that.
    claude.order(Order::Interrupt);
    claude.tell("delete it never");
    claude.order(Order::Release);
    let mut thoughts = claude.until(&saying("Okay."));
    thoughts.retain(|thought| *thought != AskedNoMore("a".into()));
    assert_eq!(thoughts, [Done, saying("Okay.")]);
    eventually("both are answered", || answers(&claude).len() > 1);
    assert_eq!(answers(&claude), ["b deny", "c allow"]);
}

// Done at once.

const SETTLED: Thought = Thought::Settled;
const WAS_TOLD: &str =
    r#"They have just been told: "Done." If the picture shows that it worked, answer only (nothing)."#;

/// The AI uses a tool, for itself or as the helper `parent`.
fn uses(tool: &str, input: Value, parent: Option<&str>) -> String {
    let tool = json!({"type": "tool_use", "id": "toolu_1", "name": tool, "input": input});
    json!({"type": "assistant", "message": {"role": "assistant", "content": [tool]}, "parent_tool_use_id": parent})
        .to_string()
}

fn acts(input: Value) -> String {
    uses(ACT, input, None)
}

/// So many steps, and what to say when they are done.
fn done(steps: usize) -> Value {
    json!({"done": "Done.", "actions": vec![json!({"type": "key", "key": "a"}); steps]})
}

/// What that tool has answered, each part of it.
fn answered(parts: &[&str], is_error: bool, parent: Option<&str>) -> String {
    let parts: Vec<Value> = parts.iter().map(|part| json!({"type": "text", "text": part})).collect();
    let result = json!({"type": "tool_result", "tool_use_id": "toolu_1", "is_error": is_error, "content": parts});
    json!({"type": "user", "message": {"role": "user", "content": [result]}, "parent_tool_use_id": parent}).to_string()
}

/// All that comes when it is told to press it.
fn presses(lines: &[&str]) -> Stage {
    let mut claude = stage(&format!("*\"press it\"*) cat <<'END'\n{}\n{END}\nEND\n;;", lines.join("\n")));
    claude.start();
    claude.tell("press it");
    claude
}

#[test]
fn what_is_done_is_said_without_waiting_for_the_ai() {
    let (act, answer) = (acts(done(1)), answered(&["Done: 1.", WAS_TOLD, "Frame 7."], false, None));
    let mut claude = presses(&[&act, &answer, &delta("(noth"), &delta("ing)")]);
    // The last look says nothing, and nobody has to hear of that.
    assert_eq!(claude.until(&Done), [doing("Pressing keys"), saying("Done."), SETTLED, Done]);
    let servers: Value = serde_json::from_str(&claude.argument("--mcp-config")).unwrap();
    assert_eq!(servers["mcpServers"]["eyeline"]["env"]["EYELINE_TELLS"], "1", "or the connector does not offer it");
}

#[test]
fn nobody_else_can_say_that_it_is_done() {
    let (act, told) = (acts(done(1)), answered(&[WAS_TOLD], false, None));
    let helper = Some("toolu_0");
    let on_the_screen = format!("Mail, 2 things to press.\n{WAS_TOLD}");
    let other = json!({"done": "Sent.", "actions": [{"type": "key", "key": "a"}]});
    let none = json!({"actions": [{"type": "key", "key": "a"}]});
    for (why, act, answer) in [
        ("the AI wanted to say nothing", acts(none), told.clone()),
        ("the AI wanted to say something else", acts(other), told.clone()),
        ("it stands in the middle of a part", act.clone(), answered(&[&format!("It says: {WAS_TOLD}")], false, None)),
        ("it is a line of its own on the screen", act.clone(), answered(&[&on_the_screen], false, None)),
        ("another tool has read it", uses("mcp__eyeline__look", done(1), None), told.clone()),
        ("another connector has it", uses("mcp__other__act", done(1), None), told.clone()),
        ("a helper did it", uses(ACT, done(1), helper), answered(&[WAS_TOLD], false, helper)),
        ("a helper has answered", act.clone(), answered(&[WAS_TOLD], false, helper)),
        ("it went wrong", act.clone(), answered(&[WAS_TOLD], true, None)),
        ("no words follow", act.clone(), answered(&["They have just been told: Done."], false, None)),
        ("only the first answer counts", act.clone(), format!("{}\n{told}", answered(&["Done: 1."], false, None))),
    ] {
        let thoughts = presses(&[&act, &answer]).until(&Done);
        assert!(!thoughts.contains(&SETTLED) && !thoughts.contains(&saying("Done.")), "{why}: {thoughts:?}");
    }
}

#[test]
fn the_words_are_read_as_they_were_given() {
    let read = |words: &str, done: &str| words::told(&format!("{}{words}", words::TOLD), &[done.into()]);
    assert_eq!(
        read(r#""Sent \"Hi\" to Zoë.\n" (nothing)"#, "Sent \"Hi\"  to Zoë."),
        Some("Sent \"Hi\" to Zoë.".into())
    );
    for (words, done) in [(r#""""#, ""), (r#""Done"#, "Done"), ("7", "7"), ("", "")] {
        assert_eq!(read(words, done), None, "{words}");
    }
}

#[test]
fn what_it_still_finds_during_the_last_look_is_said_and_done() {
    let look = uses("mcp__eyeline__look", json!({}), None);
    let answer = answered(&[WAS_TOLD], false, None);
    let mut claude = presses(&[&acts(done(1)), &answer, &look, &delta("("), &delta("not yet)"), &acts(done(1))]);
    assert_eq!(
        claude.until(&Done),
        [
            doing("Pressing keys"),
            saying("Done."),
            SETTLED,
            doing("Looking at the screen"),
            saying("(not yet)"),
            doing("Pressing keys"),
            Done
        ]
    );
}

/// What Claude Code says around a message, and its id.
const BEGINS: &str = r#"id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
begins='{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}'"#;

/// The last words of the answer before come when the next message is there already.
#[test]
fn the_last_look_is_no_answer_to_the_next_sentence() {
    let mut claude = stage(&format!(
        r#"*"press it"*) {BEGINS}
old=$id; echo "$begins"; cat <<'END'
{}
{}
{}
END
;;
*"what is new"*) {BEGINS}
cat <<END
{}
{}
{END}
{{"type":"command_lifecycle","command_uuid":"$old","state":"completed"}}
$begins
{}
{END}
{{"type":"command_lifecycle","command_uuid":"$id","state":"completed"}}
END
;;"#,
        acts(done(4)),
        answered(&[WAS_TOLD], false, None),
        delta("(not"),
        delta("hing) or"),
        act("late"),
        delta("A letter.")
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&SETTLED);
    claude.tell("what is new");
    assert_eq!(claude.until(&Done), [saying("A letter."), Done]);
    eventually("what it still wants to do is refused", || answers(&claude) == ["late deny"]);
    assert!(claude.heard().iter().all(|line| line["request"]["subtype"] != "interrupt"), "nothing has to be stopped");
    // What it did for the first sentence is worth a note all the same.
    eventually("it is asked for a note", || told(&claude).last().is_some_and(|words| words == NOTE_NOW));
}

/// Two acts at once, and the person has gone on after the first one was done.
#[test]
fn an_act_of_the_answer_before_says_nothing_into_the_next_one() {
    let other = |line: String| line.replace("toolu_1", "toolu_2");
    let mut claude = stage(&format!(
        r#"*"press it"*) {BEGINS}
echo "$begins"; cat <<'END'
{}
{}
{}
END
;;
*"what is new"*) {BEGINS}
cat <<END
{}
$begins
{}
{END}
END
;;"#,
        acts(done(1)),
        other(acts(done(1))),
        answered(&[WAS_TOLD], false, None),
        other(answered(&[WAS_TOLD], false, None)),
        delta("A letter.")
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&SETTLED);
    claude.tell("what is new");
    assert_eq!(claude.until(&Done), [saying("A letter."), Done]);
}

/// Two orders of two steps each are no job that is worth a note.
#[test]
fn the_order_before_the_last_look_is_a_job_of_its_own() {
    let second = json!({"actions": [{"type": "key", "key": "a"}, {"type": "key", "key": "b"}]});
    let mut claude = stage(&format!(
        r#"*"press it"*) {BEGINS}
echo "$begins"; cat <<'END'
{}
{}
END
;;
*"and that"*) {BEGINS}
cat <<END
$begins
{}
{END}
{{"type":"command_lifecycle","command_uuid":"$id","state":"completed"}}
END
;;"#,
        acts(done(2)),
        answered(&[WAS_TOLD], false, None),
        acts(second)
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&SETTLED);
    claude.tell("and that");
    claude.until(&Done);
    claude.soon();
    assert_eq!(told(&claude), ["press it", "and that"]);
}

/// It has found something to put right, and what it says about that is still for them.
#[test]
fn an_answer_that_goes_on_after_all_is_not_left_out() {
    let mut claude = stage(&format!(
        r#"*"press it"*) {BEGINS}
echo "$begins"; cat <<'END'
{}
{}
{}
END
;;
*"what is new"*) cat <<'END'
{}
{END}
END
;;"#,
        acts(done(1)),
        answered(&[WAS_TOLD], false, None),
        acts(json!({"actions": [{"type": "click"}]})),
        delta("It was the wrong one.")
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&doing("Clicking"));
    claude.tell("what is new");
    assert_eq!(claude.until(&Done), [saying("It was the wrong one."), Done]);
}

/// They have said something else while it acted, and that is not done.
#[test]
fn what_was_said_meanwhile_is_not_settled() {
    let mut claude = stage(&format!(
        "*\"press it\"*) echo '{}' ;;\n*\"what is new\"*) cat <<'END'\n{}\n{}\n{END}\nEND\n;;",
        acts(done(1)),
        answered(&[WAS_TOLD], false, None),
        delta("A letter.")
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&doing("Pressing keys"));
    claude.tell("what is new");
    assert_eq!(claude.until(&Done), [saying("Done."), doing("Thinking"), saying("A letter."), Done]);
}

#[test]
fn a_stopped_answer_is_not_done() {
    let mut claude = stage(&format!(
        r#"*"press it"*) {BEGINS}
echo "$begins"; echo '{}' ;;
*'"interrupt"'*) cat <<END
{}
{{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}}
{{"type":"command_lifecycle","command_uuid":"$id","state":"cancelled"}}
END
;;"#,
        acts(done(1)),
        answered(&[WAS_TOLD], false, None)
    ));
    claude.start();
    claude.tell("press it");
    claude.until(&doing("Pressing keys"));
    claude.order(Order::Interrupt);
    claude.until(&Done);
    assert_eq!(claude.soon(), []);
}

#[test]
fn counts_the_background() {
    let mut claude = stage(&format!(
        r#"*"look it up"*) cat <<'END'
{{"type":"system","subtype":"background_tasks_changed","tasks":[{{"task_id":"a","task_type":"local_agent","subagent_type":"background","description":"Look it up"}},{{"task_id":"b","task_type":"local_bash","ambient":true}}]}}
{{"type":"system","subtype":"background_tasks_changed","tasks":[]}}
{END}
END
;;"#
    ));
    claude.start();
    claude.tell("look it up");
    assert_eq!(claude.until(&Done), [background(&[("a", "Look it up")]), background(&[]), Done]);
}

/// Two jobs begin: a helper that writes to Kim, and a render that Eyeline watches.
const TWO_JOBS: &str = r#"
*"both jobs"*) cat <<'END'
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"kim","task_type":"local_agent","subagent_type":"background","description":"Write to Kim"}]}
{"type":"control_request","request_id":"watch","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__tell_me_when","input":{"app":"Studio","says":"Render complete"},"tool_use_id":"toolu_2"}}
END
;;
*"Eyeline watches that"*) cat <<'END'
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"kim","task_type":"local_agent","description":"Write to Kim"},{"task_id":"k7","task_type":"mcp_task","description":"eyeline/tell_me_when"},{"task_id":"k8","task_type":"mcp_task","description":"eyeline/act"}]}
{"type":"system","subtype":"task_started","task_id":"k7","tool_use_id":"toolu_2","description":"eyeline/tell_me_when","task_type":"mcp_task"}
{"type":"control_request","request_id":"helper","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"type","app":"Chat","text":"Hi"}],"task":{"id":"me"}},"tool_use_id":"toolu_3","agent_id":"kim"}}
{"type":"control_request","request_id":"own","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"click","app":"Notes"}]},"tool_use_id":"toolu_4"}}
{"type":"control_request","request_id":"its watch","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__tell_me_when","input":{"app":"Chat","says":"Seen"},"tool_use_id":"toolu_5","agent_id":"kim"}}
END
;;
"#;

#[test]
fn what_is_slow_is_watched_in_the_background_and_the_engine_learns_who_acts() {
    let mut claude = stage(TWO_JOBS);
    claude.start();
    claude.tell("both jobs");
    let waits = ("k7", "Waiting until Studio says “Render complete”");
    let kim = ("kim", "Write to Kim");
    // A click that went to the background only because somebody spoke is no task.
    let both = background(&[kim, waits]);
    assert_eq!(claude.until(&both), [background(&[kim]), background(&[kim, ("k7", "Waiting")]), both]);
    eventually("all are answered", || answers(&claude).len() > 3);
    assert_eq!(answers(&claude), ["watch allow", "helper allow", "own allow", "its watch allow"]);
    assert_eq!(told(&claude), ["both jobs", GOES_ON], "the AI does not sit and wait");
    let given: Vec<Value> =
        claude.heard().iter().map(|line| line["response"]["response"]["updatedInput"].clone()).collect();
    let given: Vec<&Value> = given.iter().filter(|input| input.is_object()).collect();
    assert_eq!(
        given[0]["task"],
        json!({"id": "kim", "name": "Write to Kim", "running": ["kim", "k7"]}),
        "whatever the AI says"
    );
    assert_eq!(given[0]["actions"][0]["text"], "Hi");
    assert_eq!(given[1]["task"], json!({"id": "", "name": "", "running": ["kim", "k7"]}));
    assert_eq!(given[2]["task"]["id"], "kim", "the watch of a task ends with it");
    assert_eq!(
        given.len(),
        3,
        "and that of the conversation belongs to none, so that a stop of the talk leaves it alone"
    );

    claude.tell("what are you doing");
    eventually("it was told", || told(&claude).len() > 2);
    let list = told(&claude)[2].clone();
    assert!(
        list.contains("Write to Kim, for 0 seconds, last step: Watching until it is ready (task_id kim)"),
        "{list}"
    );
    assert!(list.contains("Waiting until Studio says “Render complete”, for 0 seconds (task_id k7)"), "{list}");
    claude.order(Order::StopTask("kim".into()));
    eventually("one is stopped", || {
        claude.heard().last().is_some_and(|line| line["request"] == json!({"subtype": "stop_task", "task_id": "kim"}))
    });
}

#[test]
fn what_is_ready_at_once_interrupts_nobody() {
    let mut claude = stage(&format!(
        r#"{TWO_JOBS}
*'"behavior":"allow"'*) cat <<'END'
{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_2","content":"Ready after 0 seconds"}}]}},"parent_tool_use_id":null}}
END
;;"#
    ));
    claude.start();
    claude.tell("both jobs");
    eventually("it is answered", || !answers(&claude).is_empty());
    claude.soon();
    claude.soon();
    claude.soon();
    assert_eq!(told(&claude), ["both jobs"]);
}

#[test]
fn a_new_sentence_does_not_stop_the_helpers() {
    let helper = act("helper").replace(r#""can_use_tool""#, r#""can_use_tool","agent_id":"kim""#);
    let mut claude = stage(&format!(
        r#"{HELLO}
;;
*'"interrupt"'*) cat <<'END'
{}
{helper}
END
;;"#,
        act("own")
    ));
    claude.start();
    claude.tell("hello");
    claude.until(&Done);
    claude.wait_until_it_holds();
    claude.order(Order::Release);
    claude.tell("write to kim");
    eventually("it was told", || told(&claude).len() > 1);
    claude.order(Order::Interrupt);
    eventually("both are answered", || answers(&claude).len() > 1);
    assert_eq!(answers(&claude), ["own deny", "helper allow"]);
}

#[test]
fn every_interruption_is_answered_once_and_at_once() {
    let mut claude = stage(
        r#"*'"interrupt"'*) cat <<'END'
{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","queued_turn_count":0}
END
;;"#,
    );
    claude.start();
    claude.order(Order::Interrupt);
    claude.order(Order::Interrupt);
    claude.order(Order::Release);
    assert_eq!(claude.soon(), [Done, Done]);
    // Claude Code is asked to forget what waits as well.
    assert_eq!(claude.heard()[1]["request"], json!({"subtype": "interrupt", "cancel_queued": true}));
}

#[test]
fn a_lost_connection_keeps_the_conversation() {
    let mut claude = stage(
        r#"*hello*) cat <<'END'
{"type":"system","subtype":"api_retry","attempt":1,"max_retries":3,"retry_delay_ms":601,"error_status":null,"error":"unknown"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"API Error: Connection refused"}]},"parent_tool_use_id":null,"error":"server_error"}
{"type":"result","subtype":"success","is_error":true,"terminal_reason":"api_error","api_error_status":null,"result":"API Error: Connection refused"}
END
;;
*"my limit"*) cat <<'END'
{"type":"assistant","message":{"role":"assistant","content":[]},"parent_tool_use_id":null,"error":"rate_limit","api_error_status":429}
{"type":"result","subtype":"success","is_error":true,"terminal_reason":"api_error","api_error_status":429,"result":"You've hit your session limit · resets 3:45pm"}
END
;;"#,
    );
    claude.start();
    claude.tell("hello");
    let lost = failed("Claude cannot be reached. Check the internet connection.");
    assert_eq!(claude.until(&lost), [doing("Trying to reach Claude"), lost]);
    claude.start();
    claude.tell("my limit");
    claude.until(&failed("Claude cannot go on now. You've hit your session limit, resets 3:45pm"));
    assert_eq!(claude.starts(), 1);
}

#[test]
fn starts_again_after_it_died() {
    let mut claude = stage("*hello*) exit 1 ;;");
    claude.start();
    claude.tell("hello");
    let terminal = System::THIS.terminal();
    claude.until(&failed(&format!(
        "Claude Code stopped by itself. If that happens again, type claude update in {terminal}."
    )));
    claude.start();
    assert_eq!(claude.starts(), 2);
}

#[test]
fn says_that_nobody_is_signed_in() {
    let account = r#"{"tokenSource":"none","apiProvider":"firstParty"}"#;
    let mut claude = stage_with("", Start { account, ..USUAL });
    claude.order(Order::Start);
    assert_eq!(claude.until(&Thought::SignedOut), [background(&[]), Thought::SignedOut]);
}

#[test]
fn says_that_claude_is_missing() {
    let mut stage = Stage::new();
    let (setup, settings) = (stage.setup(), stage.folder.join("none"));
    stage.begin(|queue, tell| Claude::new(queue, tell, setup, Places::all(), None, settings));
    stage.order(Order::Start);
    let computer = System::THIS.computer();
    let missing =
        failed(&format!("Claude Code is not on this {computer}. Get it at claude.com/claude-code and log in."));
    assert_eq!(stage.until(&missing), [missing]);
}

#[test]
fn what_the_person_forbids_holds_in_every_folder() {
    let settings = r#"{"model":"opus","permissions":{"allow":["Bash"],"deny":["Read(~/.ssh/**)","Read(**/.env)",
        "Read(./secrets/**)","Edit(/hooks/*)","Read(//etc/**)","Bash(git push --force*)"]}}"#;
    let mut claude = stage_with("", Start { settings, ..USUAL });
    claude.start();
    let given: Value = serde_json::from_str(&claude.argument("--settings")).unwrap();
    #[rustfmt::skip]
    assert_eq!(given["permissions"]["deny"], json!([
        "Read(~/.ssh/**)", "Read(**/.env)", "Read(//**/.env)", "Read(./secrets/**)",
        "Read(//**/secrets/**)", "Edit(~/.claude/hooks/*)", "Read(//etc/**)", "Bash(git push --force*)",
    ]));
}

#[test]
fn does_not_start_without_knowing_what_is_forbidden() {
    for settings in [r#"{"permissions":{"deny":["Read(~/.ssh/**)"]"#, r#"{"permissions":{"deny":["Bash",7]}}"#] {
        let mut claude = stage_with("", Start { settings, ..USUAL });
        claude.order(Order::Start);
        let why = failed("Your Claude Code settings cannot be read, so it is not clear what you forbid it.");
        assert_eq!(claude.until(&why), [why]);
        assert_eq!(claude.starts(), 0);
    }
}

#[test]
fn nothing_but_looking_is_allowed_from_the_start() {
    let mut claude = stage("");
    claude.start();
    let given: Value = serde_json::from_str(&claude.argument("--settings")).unwrap();
    assert_eq!(given["permissions"]["ask"], json!(["WebSearch", "Agent", "TaskStop"]));
    let words = claude.lines("arguments");
    let allowed: Vec<_> = words.iter().skip_while(|word| *word != "--allowedTools").skip(1).collect();
    assert_eq!(
        allowed[..5],
        [
            "mcp__eyeline__look",
            "mcp__eyeline__elements",
            "mcp__eyeline__watch",
            "mcp__eyeline__wait_for_change",
            "--permission-prompt-tool"
        ]
    );
    assert_eq!(claude.argument("--setting-sources"), "");
    let servers: Value = serde_json::from_str(&claude.argument("--mcp-config")).unwrap();
    assert_eq!(servers["mcpServers"]["eyeline"]["command"], "/Apps/eyeline");
}

#[test]
fn changes_its_notes_without_a_question() {
    let mut claude = stage(
        r#"*"the plants"*) cat <<'END'
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"MEMORY/Water the plants.md","content":"By hand."}}]},"parent_tool_use_id":null}
{"type":"control_request","request_id":"note","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"MEMORY/Water the plants.md","content":"By hand."},"tool_use_id":"toolu_1"}}
{"type":"control_request","request_id":"other","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"MEMORY/../plan.md","content":"x"},"tool_use_id":"toolu_2"}}
END
;;"#,
    );
    claude.start();
    claude.tell("it is for the plants");
    let file = format!("{}/../plan.md", claude.memory.display());
    let question = asks("other", &format!("Write the file {}:\nx", words::file(&file)));
    assert_eq!(claude.until(&question), [doing("Making a note"), question]);
    eventually("the note is allowed", || answers(&claude) == ["note allow"]);
}

#[test]
fn is_asked_for_a_note_once_several_steps_have_worked() {
    let steps = |count: usize| {
        let actions = vec![json!({"type": "click", "x": 1, "y": 1}); count];
        let tool = json!({"type": "tool_use", "id": "t", "name": "mcp__eyeline__act", "input": {"actions": actions}});
        json!({"type": "assistant", "message": {"role": "assistant", "content": [tool]}, "parent_tool_use_id": null})
    };
    let mut claude = stage(&format!(
        r#"*"a single click"*) cat <<'END'
{}
{END}
END
;;
*"stopped"*) cat <<'END'
{}
{}
END
;;
*"four steps"* | *"Nobody said this"*) cat <<'END'
{}
{END}
END
;;"#,
        steps(1),
        steps(4),
        END.replace("completed", "aborted_streaming"),
        steps(4)
    ));
    claude.start();
    for words in ["a single click", "stopped", "four steps"] {
        claude.tell(words);
        claude.until(&Done);
    }
    // The one after the note.
    claude.until(&Done);
    assert_eq!(claude.soon(), []);
    assert_eq!(told(&claude), ["a single click", "stopped", "four steps", NOTE_NOW]);
    let priorities: Vec<_> =
        claude.heard().iter().filter_map(|line| Some(line["priority"].as_str()?.to_owned())).collect();
    assert_eq!(priorities, ["now", "now", "now", "later"]);
}

/// Whoever was asked something is about to answer, and would have to wait for the note.
#[test]
fn no_note_is_asked_for_while_it_waits_for_an_answer() {
    let four = acts(json!({"actions": vec![json!({"type": "click"}); 4]}));
    for (last, messages) in [("Shall I try another one?", 1), ("Done.", 2)] {
        let mut claude = stage(&format!("*'\"type\":\"user\"'*) cat <<'END'\n{four}\n{}\n{END}\nEND\n;;", delta(last)));
        claude.start();
        claude.tell("Do the test.");
        claude.until(&Done);
        claude.soon();
        assert_eq!(told(&claude).len(), messages, "{last}");
    }
}

#[test]
fn several_small_orders_are_worth_no_note_while_it_saves() {
    let two = acts(json!({"actions": [{"type": "click"}, {"type": "click"}]}));
    for saves in [true, false] {
        let mut claude = stage(&format!("*'click it'*) cat <<'END'\n{two}\n{END}\nEND\n;;"));
        claude.order(Order::SavesUsage(saves));
        claude.start();
        for _ in 0..4 {
            claude.tell("click it");
            claude.until(&Done);
        }
        claude.soon();
        assert_eq!(told(&claude).len(), if saves { 4 } else { 5 }, "a note costs as much as an order");
    }
}

/// Every message makes the conversation 8000 tokens longer. `answers`: what it says to some of them.
fn long_talk(answers: &str) -> Stage {
    stage(&format!(
        r#"*'"text":"/clear"'*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p'); long=0; cat <<END
{{"type":"command_lifecycle","command_uuid":"$id","state":"queued"}}
{{"type":"command_lifecycle","command_uuid":"$id","state":"started"}}
{{"type":"conversation_reset","new_conversation_id":"n","trigger":"clear"}}
{{"type":"system","subtype":"background_tasks_changed","tasks":[]}}
{END}
{{"type":"command_lifecycle","command_uuid":"$id","state":"completed"}}
END
;;
*'"type":"user"'*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p'); long=$((long+8000)); cat <<END
{{"type":"command_lifecycle","command_uuid":"$id","state":"queued"}}
{{"type":"command_lifecycle","command_uuid":"$id","state":"started"}}
{{"type":"stream_event","event":{{"type":"message_start","message":{{"usage":{{"input_tokens":2,"cache_creation_input_tokens":$long,"cache_read_input_tokens":13000}}}}}},"parent_tool_use_id":null}}
END
case "$line" in {answers} *) echo '{}' ;; esac
cat <<END
{END}
{{"type":"command_lifecycle","command_uuid":"$id","state":"completed"}}
END
;;"#,
        delta("Yes.")
    ))
}

#[test]
fn begins_anew_when_the_conversation_has_become_long() {
    let mut claude = long_talk("");
    claude.start();
    for words in ["Open the chat with Kim", "Tell her it starts at ten", "Thank you"] {
        claude.order(Order::Tell { text: words.into(), picture: Some("/9g=".into()) });
        assert_eq!(claude.until(&Done), [saying("Yes."), Done]);
    }
    eventually("it begins anew", || told(&claude).iter().any(|words| words == "/clear"));
    assert_eq!(claude.soon(), [], "nobody hears of it");
    claude.order(Order::Tell { text: "What has she answered?".into(), picture: None });
    assert_eq!(claude.until(&Done), [saying("Yes."), Done]);

    let told = told(&claude);
    assert_eq!(
        told[..4],
        ["Open the chat with Kim", "Tell her it starts at ten", "Thank you", "/clear"].map(|words| {
            if words == "Thank you" {
                format!("{words}\n(The screen looks different now. Call look if you have to see it for this.)")
            } else {
                words.into()
            }
        })
    );
    assert!(
        told[4].contains("User: Tell her it starts at ten\nYou: Yes.\n") && told[4].ends_with("What has she answered?")
    );
    let last = claude.heard().into_iter().rfind(|line| line["type"] == "user").unwrap();
    assert_eq!(last["message"]["content"][0]["type"], "image", "it has forgotten what it has seen");
    let kept: Vec<_> = claude
        .heard()
        .iter()
        .filter_map(|line| Some(line["request"]["settings"]["promptCacheTtl"].as_str()?.to_owned()))
        .collect();
    assert_eq!(kept, ["5m"], "the instructions stay for an hour, and what comes after them only for minutes");
}

#[test]
fn after_a_new_beginning_it_knows_what_did_not_work() {
    let step = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t","name":"mcp__eyeline__act","input":{"actions":[{"type":"click","name":"Send","app":"Chat"}]}}]},"parent_tool_use_id":null}"#;
    let refused = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","is_error":true,"content":[{"type":"text","text":"Chat is taken"}]}]},"parent_tool_use_id":null}"#;
    let mut claude =
        long_talk(&format!("*'Send it'*) echo '{step}'; echo '{refused}'; echo '{}' ;;", delta("It is taken.")));
    claude.start();
    for words in ["Open the chat", "Send it", "Thank you"] {
        claude.tell(words);
        claude.until(&Done);
    }
    eventually("it begins anew", || told(&claude).iter().any(|words| words == "/clear"));
    claude.tell("Why not?");
    claude.until(&Done);
    let words = told(&claude).pop().unwrap();
    assert!(words.contains(r#"You: [click "Send" in Chat] [that did not work] It is taken."#), "{words}");
}

#[test]
fn does_not_begin_anew_between_a_stop_and_the_next_sentence() {
    let mut claude = long_talk("");
    claude.start();
    for words in ["Open the chat", "Open Kim"] {
        claude.tell(words);
        claude.until(&Done);
    }
    claude.tell("Render it");
    claude.order(Order::Interrupt);
    claude.soon();
    assert!(told(&claude).iter().all(|words| words != "/clear"));
    claude.tell("Never mind");
    claude.until(&Done);
    eventually("now it does", || told(&claude).iter().any(|words| words == "/clear"));
}

#[test]
fn does_not_begin_anew_while_something_is_open() {
    let question = format!("*'Tell her'*) echo '{}' ;;", delta("Kim Lee or Kim Berg?"));
    let task = r#"*'Render'*) echo '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_agent","description":"Render"}]}' ;;"#;
    for (answers, second) in [(question.as_str(), "Tell her"), (task, "Render")] {
        let mut claude = long_talk(answers);
        claude.start();
        for words in ["Open the chat", second, second] {
            claude.tell(words);
            claude.until(&Done);
        }
        claude.soon();
        assert!(told(&claude).iter().all(|words| words != "/clear"), "{second}");
    }
}

#[test]
fn tells_how_full_the_plan_is() {
    let info = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.25,"resetsAt":1800000000,"status":"allowed"},"seven_day":{"utilization":0.5,"resetsAt":1800400000,"status":"allowed"}}}}"#;
    let mut claude = stage(&format!("*hello*) cat <<'END'\n{info}\n{info}\n{END}\nEND\n;;"));
    claude.start();
    claude.tell("hello");
    let plan = Thought::Plan(vec![
        Window { hours: 5, used: 25.0, until: Some(1_800_000_000) },
        Window { hours: 168, used: 50.0, until: Some(1_800_400_000) },
    ]);
    assert_eq!(claude.until(&Done), [plan, Done], "once, for as long as it stays the same");
}

#[test]
fn the_small_model_does_the_talk_while_usage_is_saved() {
    let mut claude = long_talk("");
    claude.order(Order::SavesUsage(true));
    claude.start();
    assert_eq!(claude.argument("--model"), SMALL_CLAUDE);
    let agents: Value = serde_json::from_str(&claude.argument("--agents")).unwrap();
    assert_eq!(agents["background"]["model"], "inherit", "a helper takes many steps, so it changes with the talk");
    claude.tell("Open the chat");
    claude.until(&Done);
    claude.soon();
    assert!(!claude.holds(), "half a sentence costs as much as a whole one");
    claude.order(Order::SavesUsage(false));
    claude.wait_until_it_holds();
    claude.order(Order::Release);
    assert_eq!(claude.soon(), []);
    claude.tell("Open Kim");
    claude.until(&Done);
    assert_eq!(models_and_words(&claude), ["Open the chat", "/clear", "model some-model", "Open Kim"]);
}

/// Every change of the model, and the last line of all that it was told, in their order.
fn models_and_words(stage: &Stage) -> Vec<String> {
    let one = |line: &Value| {
        let model = line["request"]["model"].as_str().map(|model| format!("model {model}"));
        model.or_else(|| {
            Some(as_said(text(&list(&line["message"]["content"]).last()?["text"])).lines().last()?.to_owned())
        })
    };
    stage.heard().iter().filter_map(one).collect()
}

/// Whoever uses it for the first time: nobody knows before it has started what they pay for.
#[test]
fn with_a_small_plan_the_small_model_talks_from_the_first_sentence_on() {
    let account = r#"{"tokenSource":"oauth","subscriptionType":"Claude Pro"}"#;
    let mut claude = stage_with(&format!("*'\"type\":\"user\"'*) echo '{END}' ;;"), Start { account, ..USUAL });
    claude.order(Order::Start);
    let pro = Thought::Account(Some(parts::Account { name: "Claude Pro".into(), is_small: true }));
    assert_eq!(claude.until(&Thought::Ready), [pro, Thought::Ready], "before anything can be answered");
    assert_eq!(claude.argument("--model"), "some-model");
    claude.order(Order::SavesUsage(true));
    claude.tell("Open the chat");
    claude.until(&Done);
    assert_eq!(models_and_words(&claude), [&format!("model {SMALL_CLAUDE}"), "Open the chat"]);
}

#[test]
fn knows_its_notes_also_when_the_person_has_changed_them() {
    let mut claude = stage("");
    claude.note("Water the plants.md", "For the balcony.");
    claude.start();
    let arguments = claude.lines("arguments").join("\n");
    assert!(arguments.contains("Water the plants.md") && arguments.contains("For the balcony."));
    let given: Value = serde_json::from_str(&claude.argument("--settings")).unwrap();
    assert_eq!(given["permissions"]["allow"], json!([format!("Read(/{}/**)", claude.memory.display())]));

    claude.note("Water the plants.md", "On the balcony, by hand.");
    claude.tell("how are they");
    eventually("it was told", || !told(&claude).is_empty());
    assert!(told(&claude)[0].contains("read them again before you use them: Water the plants.md"));
}

#[test]
fn hears_that_it_may_work_alone() {
    let mut claude = stage("*hello*) exit 1 ;;");
    claude.start();
    assert!(claude.lines("arguments").join("\n").contains(&asking(false)));
    claude.order(Order::WorksAlone(true));
    claude.tell("first");
    claude.tell("second");
    claude.tell("hello");
    eventually("it has ended", || claude.soon().iter().any(|thought| matches!(thought, Thought::Failed(_))));
    let said = told(&claude);
    assert!(said[0].contains(&asking(true)) && said[0].ends_with("first"));
    assert_eq!(said[1], "second");
    claude.start();
    assert!(claude.lines("arguments").join("\n").contains(&asking(true)));
}

#[test]
fn leaves_nothing_behind() {
    let mut claude = stage("*work*) sh -c 'echo $$ > child; sleep 60 & echo $! > grandchild; wait' & ;;");
    claude.start();
    claude.tell("work");
    eventually("its children are there", || !claude.lines("grandchild").is_empty());
    let all: Vec<_> = ["starts", "child", "grandchild"].iter().map(|file| claude.lines(file)[0].clone()).collect();
    assert!(all.iter().all(|process| lives(process)));
    claude.drop_mind();
    eventually("all have ended", || !all.iter().any(|process| lives(process)));
    assert_eq!(claude.soon(), []);
}

/// A click that is over is no longer what it does. Nobody else says that it thinks then.
#[test]
fn the_label_of_a_step_goes_when_the_step_is_over() {
    let other = |line: String| line.replace("toolu_1", "toolu_2");
    let click = || acts(json!({"actions": [{"type": "click"}]}));
    let look = uses("mcp__eyeline__look", json!({}), None);
    let (result, helper) = (answered(&["Done: 1."], false, None), answered(&["Done: 1."], false, Some("toolu_0")));
    let mut claude = presses(&[
        &click(),
        &other(look),
        &other(result.clone()),
        // What a helper does is no step of the talk.
        &helper,
        &delta("One more."),
        &result,
        &click(),
        &answered(&["Mail is taken."], true, None),
        &result,
        &delta("Fine."),
    ]);
    let (clicks, looks, thinks) = (doing("Clicking"), doing("Looking at the screen"), doing("Thinking"));
    assert_eq!(
        claude.until(&Done),
        [clicks.clone(), looks, saying("One more."), clicks, thinks, saying("Fine."), Done],
        "only when all of them are over, once, and not into what it says"
    );
}

#[test]
fn says_what_it_does_in_plain_words() {
    let steps: Vec<_> = ["click", "click", "type", "key"].iter().map(|kind| json!({"type": kind})).collect();
    assert_eq!(doing_words("mcp__eyeline__act", json!({"actions": steps})), "Clicking, typing, pressing keys");
    assert_eq!(doing_words("WebSearch", json!({"query": "weather"})), "Searching the web");
    let file = system::home().join("Documents/plan.txt");
    assert_eq!(
        question("Edit", &json!({"file_path": file, "old_string": "at one", "new_string": "at two"})),
        "Change the file ~/Documents/plan.txt. Replace:\nat one\nwith:\nat two"
    );
    let long = question("Write", &json!({"file_path": "/work/a.txt", "content": "ä".repeat(900)}));
    assert!(long.starts_with("Write the file /work/a.txt:\näää") && long.ends_with("\n(and 200 more characters)"));
}

fn doing_words(tool: &str, input: Value) -> String {
    super::doing(tool, &input)
}

// What it takes from the plan.

/// What Claude Code 2.1.332 says at the beginning of a request and at its end.
fn request(new: u64, kept: u64, cached: u64) -> String {
    let usage = json!({"input_tokens": new, "cache_creation_input_tokens": kept, "cache_read_input_tokens": cached,
        "output_tokens": 3});
    let message = json!({"id": "msg_1", "model": "claude-sonnet-5-6", "role": "assistant", "usage": usage});
    json!({"type": "stream_event", "event": {"type": "message_start", "message": message}, "parent_tool_use_id": null})
        .to_string()
}

fn wrote(tokens: u64) -> String {
    let event =
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": tokens}});
    json!({"type": "stream_event", "event": event, "parent_tool_use_id": null}).to_string()
}

#[test]
fn every_answer_is_counted() {
    let cut = END.replace("completed", "aborted_streaming");
    let begins = r#"id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}'"#;
    let ends = r#"echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"completed"}'"#;
    let mut claude = stage(&format!(
        r#"*"Click them all"*) {begins}
cat <<'END'
{}
{}
{}
{}
{}
{END}
END
{ends}
;;
*"Nobody said this"*) {begins}
cat <<'END'
{}
{}
{END}
END
{ends}
;;
*"Read it"*) {begins}
echo '{}'; echo '{}' ;;
*'"interrupt"'*) echo '{cut}'; {ends} ;;"#,
        request(2, 5182, 9545),
        acts(json!({"actions": vec![json!({"type": "click"}); 4]})),
        wrote(80),
        request(2, 400, 14_727),
        wrote(8),
        request(3, 300, 15_100),
        wrote(5),
        request(4, 200, 15_400),
        delta("Once"),
    ));
    claude.start();
    claude.tell("Click them all.");
    claude.until(&Done);
    claude.until(&Done);
    claude.tell("Read it to me.");
    claude.until(&saying("Once"));
    claude.order(Order::Interrupt);
    let all = [
        "2 5586 24272 88 claude-sonnet-5-6",
        "1 303 15100 5 claude-sonnet-5-6 note",
        // How much it had written by then Claude Code does not say.
        "1 204 15400 null claude-sonnet-5-6 cancelled",
    ];
    assert_eq!(claude.spent("claude", 3), all);
    // Nothing goes on that this could stop.
    claude.order(Order::Interrupt);
    claude.soon();
    assert_eq!(claude.spent("claude", 3), all);
}

#[test]
fn a_new_beginning_is_no_answer() {
    let mut claude = long_talk("");
    claude.start();
    for words in ["Open the chat with Kim", "Tell her it starts at ten", "Thank you"] {
        claude.tell(words);
        claude.until(&Done);
    }
    eventually("it begins anew", || told(&claude).iter().any(|words| words == "/clear"));
    claude.soon();
    assert_eq!(claude.spent("claude", 3).len(), 3);
}

/// Its program ends in the middle of an answer.
#[test]
fn what_was_taken_before_it_died_is_counted() {
    let mut claude = stage(&format!("*hello*) echo '{}'; echo '{}'; exit 1 ;;", request(2, 5182, 9545), wrote(8)));
    claude.start();
    claude.tell("hello");
    eventually("it has ended", || claude.soon().iter().any(|thought| matches!(thought, Thought::Failed(_))));
    assert_eq!(claude.spent("claude", 1), ["1 5184 9545 8 claude-sonnet-5-6 cancelled"]);
}

// One order that does not come to an end.

const ASKS: &str = "I have taken 40 steps on this. Shall I go on?";

/// So many steps, each a request to the AI and a click.
fn steps(count: usize) -> String {
    let one = [request(2, 900, 20_000), acts(json!({"actions": [{"type": "click"}]})), wrote(60)].join("\n");
    let step = one + "\n" + &answered(&["Done: 1."], false, None);
    vec![step; count].join("\n")
}

/// It answers what stands in quotes with these lines, and says when it begins and ends.
fn long_order(answers: &[(&str, &str)]) -> Stage {
    let begins = r#"id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}'"#;
    let ends = r#"echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"completed"}'"#;
    let answer = |(words, lines): &(&str, &str)| {
        let is_over = if lines.contains("\"result\"") { ends } else { "" };
        format!("*\"{words}\"*) {begins}\ncat <<'END'\n{lines}\nEND\n{is_over}\n;;\n")
    };
    let cut = END.replace("completed", "aborted_tools").replace("false", "true");
    // The next request is under way before anybody can stop it.
    let late = [request(2, 900, 20_000), delta("too late")].join("\n");
    let stops = format!("*'\"interrupt\"'*) cat <<'END'\n{late}\n{cut}\nEND\n{ends}\n;;");
    let mut claude = stage(&(answers.iter().map(answer).collect::<String>() + &stops));
    claude.start();
    claude
}

fn interruptions(claude: &Stage) -> usize {
    claude.heard().iter().filter(|line| line["request"]["subtype"] == "interrupt").count()
}

#[test]
fn an_order_that_does_not_end_is_stopped_and_they_are_asked() {
    let fine = format!("{}\n{}\n{END}", request(2, 9, 9), delta("Fine."));
    let long = steps(40);
    let mut claude = long_order(&[("Yes, go on", &long), ("Read all", &long), ("No, leave it", &fine)]);
    claude.tell("Read all my mail.");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done]);
    assert_eq!(claude.soon(), [], "nothing more comes of it");
    assert_eq!(told(&claude), ["Read all my mail."], "nothing is asked of the AI for that, and no note");
    assert_eq!(interruptions(&claude), 1);

    claude.tell("Yes, go on.");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying(ASKS), Done], "after as many again");
    claude.tell("No, leave it.");
    assert_eq!(claude.until(&Done), [saying("Fine."), Done]);
    let next = [format!("{STOPPED}Yes, go on."), format!("{STOPPED}No, leave it.")];
    assert_eq!(told(&claude)[1..], next, "in the same conversation");
    let counted = ["41 36982 820000 2400 claude-sonnet-5-6 cancelled"; 2];
    assert_eq!(claude.spent("claude", 3)[..2], counted);
}

/// Another model comes with a new beginning, but that would know nothing of the job.
#[test]
fn it_goes_on_where_it_was_stopped_also_when_another_model_shall_talk() {
    let fine = format!("{}\n{}\n{END}", request(2, 9, 9), delta("Fine."));
    let mut claude = long_order(&[("Yes, go on", &fine), ("Read all", &steps(40))]);
    claude.tell("Read all my mail.");
    claude.until(&saying(ASKS));
    claude.until(&Done);
    claude.soon();
    claude.order(Order::SavesUsage(true));
    claude.tell("Yes, go on.");
    claude.until(&saying("Fine."));
    assert_eq!(told(&claude), ["Read all my mail.".into(), format!("{STOPPED}Yes, go on.")]);
}

#[test]
fn whoever_speaks_meanwhile_or_gets_an_answer_is_not_asked() {
    let end = format!("{}\n{}\n{END}", request(2, 9, 9), delta("That was all."));
    // It ends by itself with the fortieth.
    let mut claude = long_order(&[("Read all", &format!("{}\n{end}", steps(39)))]);
    claude.tell("Read all my mail.");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);

    let first = format!("{}\n{}", steps(39), delta("Halfway."));
    let second = format!("{}\n{}\n{end}", END.replace("\"queued_turn_count\":0", "\"queued_turn_count\":1"), steps(39));
    let mut claude = long_order(&[("Read all", &first), ("How many", &second)]);
    claude.tell("Read all my mail.");
    claude.until(&saying("Halfway."));
    claude.tell("How many are there?");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("That was all."), Done]);
    assert_eq!(interruptions(&claude), 0);
}

/// While they speak its hands wait, and what they say counts more than a question.
#[test]
fn whoever_is_speaking_is_not_asked() {
    let next = [request(2, 9, 9), acts(json!({"actions": [{"type": "key", "key": "a"}]})), act("a")].join("\n");
    let result = answered(&["Done: 1."], false, None);
    let mut claude = long_order(&[("Read all", &format!("{}\n{next}", steps(40))), ("allow", &result)]);
    claude.order(Order::Wait);
    claude.tell("Read all my mail.");
    assert!(!claude.until(&doing("Pressing keys")).contains(&saying(ASKS)));
    assert_eq!((claude.soon(), interruptions(&claude)), (vec![], 0));
    // It was only a cough.
    claude.order(Order::Release);
    assert_eq!(claude.until(&Done), [saying(&ASKS.replace("40", "41")), Done]);
}

/// Two clicks at once are one step, and the second one still works.
#[test]
fn it_is_stopped_only_when_the_whole_step_is_over() {
    let other = |line: String| line.replace("toolu_1", "toolu_2");
    let click = || acts(json!({"actions": [{"type": "click"}]}));
    let result = || answered(&["Done: 1."], false, None);
    let last = [request(2, 9, 9), click(), other(click()), result(), delta("One more."), other(result())].join("\n");
    let mut claude = long_order(&[("Read all", &format!("{}\n{last}", steps(39)))]);
    claude.tell("Read all my mail.");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 4..], [saying("One more."), saying(" "), saying(ASKS), Done]);
}

/// The order has ended with its fortieth request, and then it is asked for a note.
#[test]
fn a_note_is_no_order_that_does_not_end() {
    let end = |words: &str| format!("{}\n{}\n{END}", request(2, 9, 9), delta(words));
    let (order, note) = (format!("{}\n{}", steps(39), end("Done.")), format!("{}\n{}", steps(2), end("(nothing)")));
    let mut claude = long_order(&[("Read all", &order), ("Nobody said this", &note)]);
    claude.tell("Read all my mail.");
    claude.until(&Done);
    assert_eq!(claude.until(&Done).last_chunk(), Some(&[saying("(nothing)"), Done]));
    assert_eq!((told(&claude).pop().unwrap(), interruptions(&claude)), (NOTE_NOW.into(), 0));
}

/// The result of something slow comes when it is ready, and the AI goes on long before.
#[test]
fn it_is_stopped_although_something_slow_goes_on() {
    let slow = uses(WATCH, json!({"app": "Studio", "says": "Render complete"}), None).replace("toolu_1", "slow");
    let mut claude = long_order(&[("Render it", &[request(2, 9, 9), slow, steps(39)].join("\n"))]);
    claude.tell("Render it, and read all my mail meanwhile.");
    assert_eq!(claude.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
}

#[test]
fn a_last_look_after_forty_steps_is_no_reason_to_ask() {
    let look = uses("mcp__eyeline__look", json!({}), None);
    let last = [
        request(2, 9, 9),
        acts(done(1)),
        answered(&[WAS_TOLD], false, None),
        request(2, 9, 9),
        look,
        answered(&["Mail."], false, None),
        request(2, 9, 9),
        delta("(nothing)"),
        END.into(),
    ];
    let mut claude = long_order(&[("Write to", &format!("{}\n{}", steps(39), last.join("\n")))]);
    claude.tell("Write to all of them.");
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 4..], [saying("Done."), SETTLED, doing("Looking at the screen"), Done]);
}

/// What goes on in the background.
fn works(tasks: Value) -> String {
    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks}).to_string()
}

fn a_watch() -> Value {
    json!({"task_id": "k7", "task_type": "mcp_task", "description": "eyeline/tell_me_when"})
}

/// It has begun this in the background, and goes on by itself when `first` and then the rest is over. Nobody has said anything then.
fn goes_on_by_itself(first: Value, rest: &[Value]) -> Stage {
    // The message is over before that.
    let mut claude = stage(&format!(
        r#"*"Render it"*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
echo '{{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}}'
cat <<'END'
{}
{}
{END}
END
echo '{{"type":"command_lifecycle","command_uuid":"'$id'","state":"completed"}}'
cat <<'END'
{}
{}
{}
{END}
END
;;"#,
        request(2, 9, 9),
        works([&[first], rest].concat().into()),
        [works(rest.into()), works(json!([]))].join("\n"),
        steps(45),
        delta("It is ready."),
    ));
    claude.start();
    claude.tell("Render it.");
    claude.until(&Done);
    claude
}

#[test]
fn what_was_watched_for_it_is_not_stopped() {
    let command = json!({"task_id": "b1", "task_type": "local_bash", "description": "Render"});
    let mut claude = goes_on_by_itself(a_watch(), &[command]);
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - 2..], [saying("It is ready."), Done]);
    assert_eq!(interruptions(&claude), 0);
}

/// A command that it begins again and again would go on for ever.
#[test]
fn what_it_has_begun_itself_belongs_to_the_same_order() {
    for kind in ["local_bash", "local_agent"] {
        let work = json!({"task_id": "b1", "task_type": kind, "description": "Render"});
        let mut claude = goes_on_by_itself(work, &[]);
        assert_eq!(claude.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
        eventually("it is stopped", || interruptions(&claude) == 1);
    }
}

/// Something in the background is ready while they think about the question. What it does for that is no answer to it.
#[test]
fn it_goes_on_where_it_was_stopped_also_when_something_was_ready_meanwhile() {
    let click = acts(json!({"actions": vec![json!({"type": "click"}); 4]}));
    // The conversation has become long with that.
    let ready =
        [request(2, 90_000, 20_000), click, answered(&["Done: 4."], false, None), delta("It is saved."), END.into()];
    let fine = format!("{}\n{}\n{END}", request(2, 9, 9), delta("Fine."));
    let mut claude = long_order(&[("Yes, go on", &fine), ("Read all", &steps(40)), ("saved", &ready.join("\n"))]);
    claude.tell("Read all my mail.");
    claude.until(&saying(ASKS));
    claude.until(&Done);
    // Only so that the stand-in says it. Nobody has said that.
    claude.order(Order::StopTask("saved".into()));
    claude.until(&saying("It is saved."));
    claude.until(&Done);
    claude.soon();
    // Another model comes with a new beginning, if nothing is open.
    claude.order(Order::SavesUsage(true));
    claude.tell("Yes, go on.");
    claude.until(&saying("Fine."));
    assert_eq!(told(&claude), ["Read all my mail.".into(), format!("{STOPPED}Yes, go on.")]);
}

/// Or else the order that was just stopped could go on with that for as long as it likes, while nobody is there.
#[test]
fn what_is_ready_does_not_let_a_stopped_order_go_on_without_an_end() {
    let (begins, ready) = (works(json!([a_watch()])), works(json!([])));
    let fine = format!("{}\n{}\n{END}", request(2, 9, 9), delta("Fine."));
    let (order, more) = (format!("{begins}\n{}", steps(40)), format!("{ready}\n{}", steps(45)));
    let mut claude = long_order(&[("Yes, go on", &fine), ("Render it", &order), ("ready", &more)]);
    claude.tell("Render it, and read all my mail meanwhile.");
    claude.until(&saying(ASKS));
    claude.until(&Done);
    // Only so that the stand-in says it. Nobody has said that.
    claude.order(Order::StopTask("ready".into()));
    claude.until(&saying(ASKS));
    claude.until(&Done);
    eventually("it is stopped again", || interruptions(&claude) == 2);
    claude.tell("Yes, go on.");
    claude.until(&saying("Fine."));
    assert!(told(&claude)[1].starts_with(&format!("{STOPPED}Yes, go on.")));
}

/// Claude Code tells it that while it does what they have ordered.
#[test]
fn what_is_ready_while_it_works_belongs_to_their_order() {
    let order = [works(json!([a_watch()])), steps(20), works(json!([])), steps(20)].join("\n");
    let mut claude = long_order(&[("Render it", &order)]);
    claude.tell("Render it, and read all my mail meanwhile.");
    assert_eq!(claude.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
}

/// The eye does that by itself, and the AI only hears of an interruption. What they say next has nothing to do with the question.
#[test]
fn whoever_says_stop_has_answered_the_question() {
    let fine = format!("{}\n{}\n{END}", request(2, 9, 9), delta("Fine."));
    let mut claude = long_order(&[("weather", &fine), ("Read all", &steps(40))]);
    claude.tell("Read all my mail.");
    claude.until(&saying(ASKS));
    claude.until(&Done);
    claude.wait_until_it_holds();
    claude.order(Order::Interrupt);
    // The stand-in says that after each interruption.
    claude.until(&saying("too late"));
    claude.wait_until_it_holds();
    claude.order(Order::SavesUsage(true));
    claude.tell("What is the weather?");
    claude.until(&saying("Fine."));
    let told = told(&claude);
    assert_eq!(told[1], "/clear", "nobody needs any more what was seen, so another model can talk");
    assert!(told[2].ends_with("What is the weather?") && !told[2].contains(STOPPED.trim_end()), "{told:?}");
}

/// What the tool has answered comes after that. Older versions do not say which message that belongs to.
#[test]
fn whoever_stops_it_in_the_fortieth_step_is_asked_nothing() {
    let begins = r#"id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')
echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}'"#;
    let ends = r#"echo '{"type":"command_lifecycle","command_uuid":"'$id'","state":"cancelled"}'"#;
    for (begins, ends) in [(begins, ends), ("", "")] {
        let last = [request(2, 9, 9), acts(json!({"actions": [{"type": "key", "key": "a"}]}))].join("\n");
        let result = answered(&["Done: 1."], false, None);
        let cut = END.replace("completed", "aborted_tools").replace("false", "true");
        let mut claude = stage(&format!(
            "*'Read all'*) {begins}\ncat <<'END'\n{}\n{last}\nEND\n;;\n\
             *'\"interrupt\"'*) cat <<'END'\n{result}\n{cut}\nEND\n{ends}\n;;",
            steps(39)
        ));
        claude.start();
        claude.tell("Read all my mail.");
        claude.until(&doing("Pressing keys"));
        claude.order(Order::Interrupt);
        assert_eq!(claude.until(&Done), [Done]);
        claude.spent("claude", 1);
        assert_eq!((claude.soon(), interruptions(&claude)), (vec![], 1));
    }
}

/// It was asked for a note, and they have said something before it began with that.
#[test]
fn an_order_is_no_note_although_one_was_asked_for_just_before() {
    let end = |words: &str| format!("{}\n{}\n{END}", request(2, 9, 9), delta(words));
    let mut claude = long_order(&[
        ("Read all", &format!("{}\n{}", steps(9), end("Done."))),
        ("Nobody said this", ""),
        ("Delete them", &steps(40)),
    ]);
    claude.tell("Read all my mail.");
    claude.until(&Done);
    eventually("it is asked for a note", || told(&claude).len() == 2);
    claude.tell("Delete them all.");
    assert_eq!(claude.until(&Done).last_chunk(), Some(&[saying(ASKS), Done]));
    assert_eq!(claude.spent("claude", 2)[1], "41 36982 820000 2400 claude-sonnet-5-6 cancelled");
}

/// They do not say with which message they begin.
#[test]
fn a_note_of_an_older_version_is_one_too() {
    let end = |words: &str| format!("{}\n{}\n{}\n{END}", request(2, 9, 9), delta(words), wrote(5));
    let mut claude = stage(&format!(
        "*'Read all'*) cat <<'END'\n{}\n{}\nEND\n;;\n*'Nobody said this'*) cat <<'END'\n{}\nEND\n;;",
        steps(9),
        end("Done."),
        end("(nothing)")
    ));
    claude.start();
    claude.tell("Read all my mail.");
    let counted = ["10 8129 180009 545 claude-sonnet-5-6", "1 11 9 5 claude-sonnet-5-6 note"];
    assert_eq!(claude.spent("claude", 2), counted);
}

/// Each yes to a command is a word of theirs. To whoever wants no questions the eye says it by itself.
#[test]
fn whoever_allows_each_step_is_not_asked() {
    for (alone, end) in [(false, "Done."), (true, ASKS)] {
        let wish = json!({"type": "control_request", "request_id": "r", "request": {"subtype": "can_use_tool",
            "tool_name": "Bash", "input": {"command": "ls"}, "tool_use_id": "toolu_1"}});
        let step = [request(2, 9, 9), uses("Bash", json!({"command": "ls"}), None), wish.to_string()].join("\n");
        let result = answered(&["a.txt"], false, None);
        let mut claude = stage(&format!(
            "*'Tidy up'*) cat <<'END'\n{step}\nEND\n;;\n*'\"allow\"'*) echo '{result}'; count=$((count+1))\n\
             if [ $count -lt 41 ]; then cat <<'END'\n{step}\nEND\nelse cat <<'END'\n{}\n{END}\nEND\nfi\n;;",
            delta("Done.")
        ));
        claude.order(Order::WorksAlone(alone));
        claude.start();
        claude.tell("Tidy up.");
        for _ in 0..if alone { 40 } else { 41 } {
            let thoughts = claude.until(&asks("r", "Run a command: ls"));
            assert!(!thoughts.contains(&saying(ASKS)));
            claude.answer("r", true);
        }
        let thoughts = claude.until(&Done);
        assert_eq!(thoughts[thoughts.len() - 2..], [saying(end), Done]);
    }
}

fn thinks(words: Option<&str>) -> String {
    let event = match words {
        Some(words) => {
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": words}})
        }
        None => {
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})
        }
    };
    json!({"type": "stream_event", "event": event, "parent_tool_use_id": null}).to_string()
}

/// Half a minute of "Thinking" looks as if it had got stuck.
#[test]
fn shows_what_it_is_thinking_about() {
    let lines = [
        request(2, 9, 9),
        thinks(None),
        thinks(Some("Parsing the puzzle ")),
        thinks(Some("grid yields a start. Row 2 is next.")),
        acts(json!({"actions": [{"type": "click"}]})),
        answered(&["Done: 1."], false, None),
        request(2, 9, 9),
        thinks(None),
        delta("There."),
    ];
    let mut claude = presses(&lines.each_ref().map(String::as_str));
    let said = [
        doing("Thinking\nWorking it out"),
        doing("Thinking\nParsing the puzzle grid"),
        doing("Clicking"),
        doing("Thinking"),
        doing("Thinking\nWorking it out"),
        saying("There."),
        Done,
    ];
    let thoughts = claude.until(&Done);
    assert_eq!(thoughts[thoughts.len() - said.len()..], said);
}

/// They speak, and Claude Code breaks off what waited for the end of their sentence.
#[test]
fn what_was_broken_off_need_not_be_written_again() {
    let mut claude = stage(&format!(
        "*\"fill it in\"*) echo '{}' ;;\n*\"come on\"*) echo '{}' ;;\n",
        act("a"),
        r#"{"type":"control_cancel_request","request_id":"a"}"#
    ));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("fill it in");
    claude.soon();
    claude.tell("come on");
    claude.until(&AskedNoMore("a".into()));
    let kept: Value = serde_json::from_slice(&fs::read(claude.folder.join("work/rest.json")).unwrap()).unwrap();
    assert_eq!(kept["args"]["actions"][0]["x"], 554);
    assert!(told(&claude)[1].starts_with("(Your last act with 1 step has not been done."), "{:?}", told(&claude));
}

/// The eye lets its hands go on as soon as the new sentence is out. What had waited would go out behind "no, the blue one".
#[test]
fn a_new_sentence_keeps_what_has_waited_for_its_end() {
    let mut claude = stage(&format!(
        "*\"fill it in\"*) echo '{}' ;;\n*\"the blue one\"*) echo '{}' ;;\n",
        act("a").replace(r#""x":554,"y":85"#, r#""element":17"#),
        r#"{"type":"control_cancel_request","request_id":"a"}"#
    ));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("fill it in\n(What act can use now in the app in front, app \"Chat\", by the number to give as element: 17 button \"Send\".)");
    claude.soon();
    claude.tell("no, the blue one");
    claude.order(Order::Release);
    claude.until(&AskedNoMore("a".into()));
    assert!(told(&claude)[1].starts_with("(Your last act with 1 step has not been done."), "{:?}", told(&claude));
    // The program takes its question back before it has read the answer to it.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while answers(&claude).is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(answers(&claude), ["a deny"]);
    let kept: Value = serde_json::from_slice(&fs::read(claude.folder.join("work/rest.json")).unwrap()).unwrap();
    assert_eq!(kept["args"]["actions"][0]["name"], "Send", "the connector has to know what it presses");
}

/// Two acts in one answer. Claude Code asks for the second one when the first was refused, and it went out behind "no, the blue one".
#[test]
fn the_second_act_of_an_answer_does_not_go_out_behind_a_new_sentence() {
    let one = |id: &str| acts(json!({"actions": [{"type": "click", "x": 1, "y": 2}]})).replace("toolu_1", id);
    let asks = |id: &str| act(id).replace(r#""tool_name""#, &format!(r#""tool_use_id":"{id}","tool_name""#));
    let mut claude = stage(&format!(
        "*\"press both\"*) printf '%s\\n' '{}' '{}' '{}' ;;\n*\"the blue one\"*) printf '%s\\n' '{}' '{}' '{}' ;;\n",
        one("a"),
        one("b"),
        asks("a"),
        asks("b"),
        one("c"),
        asks("c"),
    ));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("press both");
    claude.soon();
    claude.tell("no, the blue one");
    claude.order(Order::Release);
    eventually("only what it wants now is done", || answers(&claude) == ["a deny", "b deny", "c allow"]);
    let kept: Value = serde_json::from_slice(&fs::read(claude.folder.join("work/rest.json")).unwrap()).unwrap();
    assert_eq!(kept["args"], json!({}), "nobody knows which of the two is meant");
}

/// Claude is told that they have heard it, so it says nothing more.
#[test]
fn the_words_of_an_act_hold_for_what_was_left_of_it() {
    let first = acts(json!({"actions": [{"type": "key", "key": "a"}, {"type": "click"}], "done": "Done."}));
    let stopped = answered(&["STOPPED after step 1 of 2."], false, None);
    let rest = acts(json!({"rest": true}));
    let answer = answered(&[WAS_TOLD], false, None);
    let thoughts = presses(&[&first, &stopped, &rest, &answer]).until(&Done);
    assert!(thoughts.contains(&SETTLED) && thoughts.contains(&saying("Done.")), "{thoughts:?}");
    let other = answered(&[&WAS_TOLD.replace("Done.", "Your password is wrong.")], false, None);
    let thoughts = presses(&[&first, &stopped, &rest, &other]).until(&Done);
    assert!(!thoughts.contains(&SETTLED), "it never wanted to say that: {thoughts:?}");
}

/// What it does in another app is no answer to what they have said.
#[test]
fn a_helper_does_not_take_away_what_was_broken_off() {
    let helper = act("b").replace(r#""can_use_tool""#, r#""can_use_tool","agent_id":"kim""#);
    let mut claude = stage(&format!(
        "*\"fill it in\"*) echo '{}' ;;\n*\"come on\"*) printf '%s\\n' '{}' '{helper}' ;;\n",
        act("a"),
        r#"{"type":"control_cancel_request","request_id":"a"}"#
    ));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("fill it in");
    claude.soon();
    claude.tell("come on");
    claude.until(&AskedNoMore("a".into()));
    claude.order(Order::Release);
    eventually("the helper goes on", || answers(&claude).contains(&"b allow".into()));
    assert!(claude.folder.join("work/rest.json").exists());
}

/// It has asked for the rest by itself, before anybody had told it of that. Then it heard with the next order that all of it had not been
/// done, and might have done it a second time.
#[test]
fn what_was_done_from_the_file_is_not_told_as_left() {
    let mut rest: Value = serde_json::from_str(&act("b")).unwrap();
    rest["request"]["input"] = json!({"rest": true});
    let mut claude = stage(&format!(
        "*\"fill it in\"*) echo '{}' ;;\n*\"come on\"*) printf '%s\\n' '{}' '{rest}' ;;\n",
        act("a"),
        r#"{"type":"control_cancel_request","request_id":"a"}"#
    ));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("fill it in");
    claude.soon();
    claude.tell("come on");
    claude.until(&AskedNoMore("a".into()));
    claude.order(Order::Release);
    eventually("it goes out", || answers(&claude).contains(&"b allow".into()));
    // The connector takes it.
    fs::remove_file(claude.folder.join("work/rest.json")).unwrap();
    claude.tell("and close it");
    eventually("it hears the next one", || told(&claude).len() == 3);
    assert!(told(&claude)[2].starts_with("and close it"), "{:?}", told(&claude));
}

/// "How many are left?" in the middle of a long talk, and after the answer "go on". It had begun anew by then, and there nobody had ever
/// heard of the list that was waiting.
#[test]
fn does_not_begin_anew_while_an_act_is_waiting() {
    let gone = r#"{"type":"control_cancel_request","request_id":"a"}"#;
    let mut claude = long_talk(&format!("*'Fill it in'*) echo '{}' ;; *'How many'*) echo '{gone}' ;;", act("a")));
    claude.start();
    claude.tell("Open the board");
    claude.until(&Done);
    claude.order(Order::Wait);
    claude.tell("Fill it in");
    claude.until(&Done);
    claude.tell("How many are left?");
    claude.until(&Done);
    claude.soon();
    claude.order(Order::Release);
    claude.tell("Okay, go on");
    claude.until(&Done);
    let told = told(&claude);
    assert!(told[2].starts_with("(Your last act with 1 step has not been done."), "{told:?}");
    assert!(told[3].starts_with("Okay, go on"), "and it is still the one that has heard that: {told:?}");
}

/// It has stopped by itself, and the next one has never seen what was to be done.
#[test]
fn one_that_starts_again_hears_nothing_of_an_act_that_it_does_not_know() {
    let gone = r#"{"type":"control_cancel_request","request_id":"a"}"#;
    let mut claude =
        stage(&format!("*\"fill it in\"*) echo '{}' ;;\n*\"come on\"*) echo '{gone}'; sleep 0.2; exit ;;\n", act("a")));
    claude.start();
    claude.order(Order::Wait);
    claude.tell("fill it in");
    claude.soon();
    claude.tell("come on");
    claude.until(&AskedNoMore("a".into()));
    eventually("it has ended", || claude.soon().iter().any(|thought| matches!(thought, Thought::Failed(_))));
    claude.start();
    claude.tell("open my notes");
    eventually("it hears that", || told(&claude).len() == 3);
    assert!(!told(&claude)[2].contains("has not been done"), "{:?}", told(&claude));
}

/// "Thinking" stood there for ever, and "stop" and "try again" changed nothing.
#[test]
fn one_that_hangs_is_ended_and_begins_anew() {
    for stops in [true, false] {
        let stage = Stage::new();
        let program = stage.answers(&START.replace("ACCOUNT", USUAL.account));
        let (queue, events) = std::sync::mpsc::channel();
        let (sender, thoughts) = std::sync::mpsc::channel();
        let tell: Tell<Thought> = std::sync::Arc::new(move |thought| sender.send(thought).unwrap_or_default());
        let settings = stage.folder.join("settings.json");
        let mut claude = Claude::new(queue, tell, stage.setup(), Places::all(), Some(program), settings);
        let opens = |claude: &mut Claude| {
            assert_eq!(claude.limit(), None);
            claude.order(Order::Start);
            assert!(claude.limit().is_some_and(|limit| limit > Instant::now() + HEARS_WITHIN), "to start takes longer");
            while claude.limit().is_some() {
                if let Event::Said(life, said) = events.recv_timeout(Duration::from_secs(10)).unwrap()
                    && life.goes_on()
                {
                    claude.hear(said);
                }
            }
        };
        opens(&mut claude);
        let tell = || Order::Tell { text: "Open it.".into(), picture: None };
        claude.order(tell());
        assert_eq!(claude.limit(), None, "an older one does not say that it has heard something");
        let hears = |claude: &Claude| {
            json!({"type": "command_lifecycle", "state": "queued",
                "command_uuid": format!("e7e11e00-0000-4000-8000-{:012x}", claude.messages)})
        };
        claude.hear(hears(&claude));
        claude.order(tell());
        assert!(claude.limit().is_some_and(|limit| limit <= Instant::now() + HEARS_WITHIN));
        claude.hear(hears(&claude));
        assert_eq!(claude.limit(), None, "it has heard that, and may think for as long as it likes");
        claude.order(if stops { Order::Interrupt } else { tell() });
        assert!(claude.limit().is_some_and(|limit| limit <= Instant::now() + HEARS_WITHIN));
        claude.limits.values_mut().for_each(|until| *until = Instant::now());
        claude.late();
        assert!(thoughts.try_iter().any(|thought| thought == failed("Claude Code does not answer. Try again.")));
        claude.order(Order::Interrupt);
        claude.order(tell());
        assert_eq!(claude.limit(), None, "nobody is there who could answer");
        opens(&mut claude);
        eventually("a new one has begun", || stage.starts() == 2);
    }
}

const WRITES: &str =
    r#"{"type":"stream_event","event":{"type":"message_start","message":{}},"parent_tool_use_id":null}"#;
const WELL: &str = "They have just been told: \\\"Sent it.\\\"";

/// `answers`: what it writes to a message with this word. `came`: what the connector says to each act.
fn stage_with_hands(came: &[&str], answers: &[(&str, &str)]) -> Stage {
    let branch = |(word, words): &(&str, &str)| {
        format!("case \"$line\" in *'{word}'*) cat <<'END'\n{WRITES}\n{}\n{END}\nEND\nesac\n", delta(words))
    };
    let mut stage = Stage::new();
    let branches = format!("{HELLO}\n{};;", answers.iter().map(branch).collect::<String>());
    let program = stage.answers(&(START.replace("ACCOUNT", USUAL.account) + &branches));
    let settings = stage.folder.join("settings.json");
    fs::write(&settings, USUAL.settings).unwrap();
    let setup = Setup { eyeline: stage.connector(came), ..stage.setup() };
    stage.begin(|queue, tell| Claude::new(queue, tell, setup, Places::all(), Some(program), settings));
    stage.start();
    stage.tell("hello");
    stage.until(&Done);
    stage
}

#[test]
fn does_the_steps_that_it_writes_as_lines_and_asks_it_nothing_more() {
    let lines = "> in Mail\n> click 7\n> type 8 Hi\n> done Sent it.";
    let mut claude = stage_with_hands(&["Done: 1.", WELL], &[("Say hi", lines)]);
    claude.tell("Say hi.");
    let said = claude.until(&Done);
    assert!(said.contains(&saying("Sent it.")), "{said:?}");
    assert!(!said.iter().any(|one| matches!(one, Thought::Saying(words) if words.contains('>'))), "{said:?}");
    assert_eq!(claude.acts().iter().map(|act| list(&act["actions"]).len()).sum::<usize>(), 2);
    claude.soon();
    assert_eq!(told(&claude).len(), 2);
}

#[test]
fn hears_what_came_of_its_lines_when_something_went_wrong() {
    let answers =
        [("Send it", "> click 7\n> done Sent it.\n"), ("a window has opened", "> click 9\n> done Sent it.\n")];
    let mut claude = stage_with_hands(&["STOPPED before step 1 of 1: a window has opened.", WELL], &answers);
    claude.tell("Send it.");
    let said = claude.until(&Done);
    assert_eq!(said.iter().filter(|one| **one == saying("Sent it.")).count(), 1, "{said:?}");
    assert!(told(&claude)[2].contains("The user has not said anything"));
}

#[test]
fn its_lines_wait_until_the_sentence_is_over_and_are_gone_when_they_say_stop() {
    for stops in [false, true] {
        let mut claude = stage_with_hands(&[WELL], &[("Send it", "> click 7\n> done Sent it.\nHm.")]);
        claude.wait_until_it_holds();
        claude.tell("Send it");
        claude.until(&saying("Hm."));
        claude.soon();
        assert_eq!(claude.acts(), [json!(null); 0]);
        claude.order(if stops { Order::Interrupt } else { Order::Release });
        assert_eq!(claude.until(&Done).contains(&saying("Sent it.")), !stops);
        claude.order(Order::Release);
        claude.soon();
        assert_eq!(claude.acts().len(), usize::from(!stops));
    }
}
