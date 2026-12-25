//! Against a stand-in for `claude` that answers with lines recorded from Claude Code 2.1.332.

use super::*;
use crate::briefing::{AT_ONCE, NOTE_NOW, as_said, asking};
use crate::testing::doing;
use crate::testing::*;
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
    let read = |words: &str, done: &str| super::told(&format!("{TOLD}{words}"), done);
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
    assert_eq!(claude.until(&Done), [saying("Done."), saying("A letter."), Done]);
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
