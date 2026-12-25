use super::*;
use std::process;

/// What OpenCode is told when the person has these settings.
fn permission(settings: &str) -> Option<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = env::temp_dir().join(format!("eye-agents-{}-{}", process::id(), COUNT.fetch_add(1, SeqCst)));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("opencode.jsonc"), settings).unwrap();
    let ours = opencode_settings(&folder);
    fs::remove_dir_all(folder).unwrap();
    let mut ours: Value = serde_json::from_str(&ours?).unwrap();
    Some(ours["permission"].take())
}

#[test]
fn opencode_asks_and_what_the_person_forbids_stays_forbidden() {
    let ours = permission("{}").unwrap();
    assert_eq!(
        (&ours["*"], &ours["eyeline_act"], &ours["eyeline_look"]),
        (&json!("ask"), &json!("ask"), &json!("allow"))
    );

    let theirs = r#"{
        // What they have written, with comments
        "$schema": "https://opencode.ai/config.json", /* and an address */
        "permission": {
            "bash": {"*": "allow", "git push *": "deny", "echo \"//\"": "deny",},
            "webfetch": "deny",
            "edit": "allow",
        },
    }"#;
    let ours = permission(theirs).unwrap();
    assert_eq!(ours["bash"], json!({"git push *": "deny", "echo \"//\"": "deny"}));
    assert_eq!(ours["webfetch"], "deny");
    // What they allow it elsewhere is asked here.
    assert_eq!(ours["edit"], Value::Null);
    assert_eq!(ours["*"], "ask");

    let newer = r#"{"permissions": [{"action": "shell", "resource": "rm *", "effect": "deny"},
        {"action": "edit", "effect": "deny"}, {"action": "read", "resource": "*", "effect": "allow"}]}"#;
    let ours = permission(newer).unwrap();
    assert_eq!((&ours["shell"], &ours["edit"]), (&json!({"rm *": "deny"}), &json!("deny")));
}

#[test]
fn opencode_does_not_start_without_knowing_what_is_forbidden() {
    assert_eq!(permission(r#"{"permission": {"bash": "deny""#), None);
}

#[test]
fn a_program_of_the_persons_own_is_a_command_line() {
    let own = with("program:'/My Apps/my-agent.sh' --acp").unwrap();
    assert_eq!((own.name.as_str(), own.program.as_str()), ("my-agent", "/My Apps/my-agent.sh"));
    assert_eq!(own.arguments, ["--acp"]);
    assert!(with("program:").is_none() && with("nothing").is_none());
    assert_eq!(with("goose").unwrap().name, "Goose");
}
