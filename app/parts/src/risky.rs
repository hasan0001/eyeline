//! What the eye never does by itself: it sends, buys, deletes, prints, records, ends or agrees to something. The AI hears it instead.

use crate::plain;

pub fn is_risky(text: &str) -> bool {
    let said = plain(text);
    let all = format!(" {} ", said.join(" "));
    let has = |words: &[&str]| said.iter().any(|word| words.contains(&word.as_str()));
    said.iter().any(|word| VERBS.contains(&word.as_str()) || GLUED.iter().any(|verb| word.starts_with(verb)))
        || PHRASES.iter().any(|phrase| all.contains(&format!(" {phrase} ")))
        // The "Forward" of a browser is harmless.
        || (has(&["forward"]) && has(MESSAGES))
}

const MESSAGES: &[&str] = &["message", "messages", "mail", "mails", "email", "emails"];

/// Its button may be clicked at once when somebody says just that. It ends nothing for good, or `sends`.
pub fn may_be_ordered(label: &str) -> bool {
    let harmless = ["reply", "done", "finish", "apply", "continue", "proceed", "cancel", "close"];
    sends(label) || harmless.contains(&plain(label).join(" ").as_str())
}

/// It sends what somebody has written, and nothing else: not "Send money".
pub fn sends(label: &str) -> bool {
    let all = ["send", "send now", "send message", "send email", "send mail", "send reply"];
    all.contains(&plain(label).join(" ").as_str())
}

#[rustfmt::skip]
const VERBS: &[&str] = &[
    // Sends or shows it to others.
    "send", "sends", "sending", "post", "publish", "submit", "tweet", "share", "invite", "reply", "deploy", "merge", "upload", "call",
    // Money.
    "buy", "pay", "purchase", "checkout", "order", "subscribe", "unsubscribe", "transfer", "withdraw", "donate", "book",
    // Gone afterwards.
    "delete", "remove", "erase", "trash", "bin", "discard", "clear", "reset", "format", "revoke", "deactivate", "overwrite", "replace",
    "uninstall", "eject",
    // Ends something.
    "close", "quit", "exit", "end", "leave", "stop", "abort", "cancel", "terminate", "kill", "interrupt", "restart", "logout", "signout",
    // Harms what there is between people.
    "block", "unfriend", "unfollow", "ban",
    // Agrees to something.
    "sign", "confirm", "approve", "authorize", "accept", "agree", "allow", "grant", "install", "update", "ok", "okay", "yes", "continue",
    "proceed", "done", "finish", "apply",
    // Cannot be taken back, or concerns whoever is heard.
    "print", "record",
    // Keys that do any of it.
    "enter", "return",
];
#[rustfmt::skip]
const PHRASES: &[&str] = &[
    "log out", "log off", "log in", "shut down", "check out", "dont save", "do not save", "hang up", "turn off", "switch off", "erase all",
    "start recording", "begin recording", "new recording", "resume recording",
];
const GLUED: &[&str] = &["send", "delete", "purchase", "checkout", "unsubscribe"];
