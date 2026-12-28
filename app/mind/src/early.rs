//! What is done for a sentence that may still go on: they are silent, and their words lack nothing. It has to be right whatever comes, so
//! it only opens or shows something. Whatever is typed, pressed as a key, sent, bought, deleted or kept waits until they have finished.

use crate::past::Past;
use parts::plain;
use parts::risky::is_risky;
use serde_json::{Map, Value};

/// An act that does no harm if they go on and mean something else. In doubt it does.
pub(crate) fn does_no_harm(act: &Value, past: &Past) -> bool {
    let Some(arguments) = act.as_object() else { return false };
    let about = ["actions", "app", "window", "watch", "done", "toolSummary", "toolAction"];
    let steps = act["actions"].as_array().map(Vec::as_slice).unwrap_or_default();
    has_only(arguments, &about) && !steps.is_empty() && steps.iter().all(|step| is_harmless(step, past))
}

fn is_harmless(step: &Value, past: &Past) -> bool {
    let Some(arguments) = step.as_object() else { return false };
    let has_only = |more: &[&str]| has_only(arguments, &[&["type", "app", "window"], more].concat());
    match step["type"].as_str() {
        Some("click") => {
            let meant = past.meant(step);
            has_only(&["name", "element", "role", "within", "button", "count"])
                && (step["button"].is_null() || step["button"] == "left")
                && (step["count"].is_null() || step["count"] == 1)
                && !meant.is_empty()
                && meant
                    .iter()
                    .all(|&(kind, name)| (step["role"].is_null() || step["role"] == kind) && only_shows(kind, name))
        }
        Some("scroll") => has_only(&["dx", "dy", "x", "y", "name", "element"]),
        Some("wait") => has_only(&["ms"]),
        Some("open_app") => has_only(&["name", "front"]),
        // A file can be a program, and another address can call somebody. Some pages do what they say as soon as they are opened.
        Some("open") => {
            let address = step["url"].as_str().unwrap_or_default().to_lowercase();
            has_only(&["url", "front"])
                && ["https://", "http://"].iter().any(|begin| address.starts_with(begin))
                && !stays(&address)
        }
        _ => false,
    }
}

/// The connector makes something of whatever else stands there, and nobody here knows what.
fn has_only(given: &Map<String, Value>, known: &[&str]) -> bool {
    given.keys().all(|name| known.contains(&name.as_str()))
}

/// A button can do anything, so it has to be called by what it shows, as in the engine's `orders/named.rs`. What an app or a page lists is
/// opened by a press, unless its name begins with something that is done. A switch or a box to tick is no name to go by at all.
fn only_shows(kind: &str, name: &str) -> bool {
    let words = plain(name);
    let shows = |word: &String| {
        SHOWN.contains(&word.as_str())
            || SHOWN.contains(&word.trim_end_matches('s'))
            || word.chars().all(|letter| letter.is_ascii_digit())
    };
    let is_shown = match kind {
        "link" | "row" | "tab" | "menu" => words.first().is_some_and(|first| !DOES.contains(&first.as_str())),
        "button" | "menuitem" => !words.is_empty() && words.iter().all(shows),
        _ => false,
    };
    is_shown && !stays(name) && !name.contains(['$', '€', '£', '¥', '₹', '₩', '₽', '₺', '₫', '₦', '₱', '฿', '৳'])
}

/// It sends, buys or deletes, others see it, or it changes something that stays so.
fn stays(name: &str) -> bool {
    is_risky(name) || plain(name).iter().any(|word| STAYS.contains(&word.as_str()))
}

/// Wherever it stands in a name. What sends, buys or deletes is in `is_risky`.
#[rustfmt::skip]
const STAYS: &[&str] = &[
    "like", "follow", "join", "vote", "react", "report", "request", "connect", "reserve", "add", "save", "move", "archive", "spam", "hang",
    "shut", "log", "turn", "switch", "enable", "disable", "on", "off", "mute", "unmute", "rename", "undo", "redo", "reload", "refresh",
];

/// The first word of what something does.
#[rustfmt::skip]
const DOES: &[&str] = &[
    "activate", "answer", "assign", "begin", "bid", "bookmark", "broadcast", "change", "check", "claim", "comment", "commit", "convert", "copy",
    "create", "crop", "deny", "detach", "dial", "disconnect", "dislike", "dismiss", "download", "downvote", "duplicate", "edit", "empty", "enrol",
    "enroll", "execute", "export", "favorite", "favourite", "flip", "force", "forget", "forward", "generate", "get", "go", "group", "hide",
    "ignore", "import", "insert", "lock", "lower", "make", "mark", "notify", "pair", "paste", "pin", "place", "push", "put", "raise", "rate",
    "reboot", "redeem", "register", "reject", "release", "render", "renew", "repost", "restore", "resume", "retry", "retweet", "revert", "roll",
    "rotate", "run", "scan", "schedule", "sell", "set", "sleep", "snooze", "spend", "star", "start", "stream", "swap", "sync", "tip", "trade",
    "unlink", "unlock", "unpair", "unpin", "unstar", "upgrade", "upvote", "use", "wipe",
];

/// What a button shows when it is called so, where it leads to, and the words that stand beside it.
#[rustfmt::skip]
const SHOWN: &[&str] = &[
    "about", "account", "activity", "agenda", "album", "all", "analytics", "app", "article", "artist", "back", "calendar", "cart",
    "categories", "category", "channel", "chat", "collapse", "contact", "customer", "dashboard", "detail", "document", "documentation", "draft",
    "event", "expand", "faq", "favorites", "favourites", "file", "find", "first", "folder", "gallery", "game", "groups", "help", "history",
    "home", "image", "inbox", "info", "information", "invoice", "last", "library", "libraries", "main", "map", "member", "menu", "message",
    "more", "music", "newer", "news", "next", "note", "notification", "older", "open", "option", "overview", "page", "participant", "pause",
    "people", "photo", "picture", "play", "playlist", "preference", "previous", "product", "profile", "project", "score", "search", "see",
    "setting", "show", "sidebar", "song", "statistic", "summary", "support", "task", "team", "the", "timeline", "user", "video", "view",
    "weather", "wishlist", "your",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_opens_or_shows_something_does_no_harm() {
        let mut past = Past::default();
        let long = "a".repeat(50);
        past.hear(&format!(
            "Go on.\n(What act can use now in the app in front, app \"Garden\", by the number to give as element: 1 button \"Next\" | 2 button \
             \"Send\" | 3 link \"{long}\" | 4 button \"Like\" | 6 link \"Calendar\", focused | 7 tab \"Second garden\" | 8 button \"Delete album\" \
             | 9 checkbox \"Dark page\" | 10 button \"Repost\" | 11 button \"Go live\" | 12 button \"Löschen\" | 13 link \"Repost\" | 14 link \
             \"Roses | Delete all\" | 15 link \"The \"rose\" delete\" | 16 button \"€3.99\" | 17 button \"✓\" | 18 row \"Kim\" | 19 button \"Songs\". So \
             do not call elements first; name the app too.)\n(And in Notes, which is not in front: 20 row \"Roses in May\". With these name app \
             \"Notes\".)"
        ));
        let act = |step: Value| json!({"actions": [step], "app": "Garden", "done": "Done."});
        for step in [
            json!({"type": "click", "name": "Calendar"}),
            json!({"type": "click", "name": "second garden", "role": "tab", "within": 3}),
            json!({"type": "click", "element": 1}),
            json!({"type": "click", "element": 1, "name": "Next", "role": "button"}),
            json!({"type": "click", "element": 18}),
            json!({"type": "click", "element": 19}),
            json!({"type": "click", "element": 20, "app": "Notes"}),
            json!({"type": "scroll", "dy": 10}),
            json!({"type": "open_app", "app": "Notes", "front": true}),
            json!({"type": "open", "url": "https://garden.example/list", "front": true}),
            json!({"type": "wait", "ms": 300}),
        ] {
            assert!(does_no_harm(&act(step.clone()), &past), "{step}");
        }
        for step in [
            json!({"type": "click", "name": "Send"}),
            json!({"type": "click", "name": "€3.99"}),
            json!({"type": "click", "name": "Delete album"}),
            json!({"type": "click", "name": "Like"}),
            json!({"type": "click", "name": "✓"}),
            json!({"type": "click", "element": 2}),
            json!({"type": "click", "element": 2, "name": "Next"}),
            // Its name goes on, and nobody has told of the other one.
            json!({"type": "click", "element": 3}),
            json!({"type": "click", "element": 5}),
            json!({"type": "click", "element": 5, "name": "Next"}),
            json!({"type": "click", "element": "one", "name": "Next"}),
            // The connector would press "Delete album" for it, and so it would for another kind.
            json!({"type": "click", "name": "Album"}),
            json!({"type": "click", "name": "Calendar", "role": "button"}),
            // It changes something, others see it at once, or nobody here can read it.
            json!({"type": "click", "element": 9}),
            json!({"type": "click", "element": 10}),
            json!({"type": "click", "element": 11}),
            json!({"type": "click", "element": 12}),
            json!({"type": "click", "element": 13}),
            // Its name holds what stands around the others.
            json!({"type": "click", "element": 14}),
            json!({"type": "click", "element": 15}),
            json!({"type": "click", "x": 10, "y": 20}),
            json!({"type": "click", "name": "Next", "x": 10, "y": 20}),
            json!({"type": "click", "name": "Next", "button": "right"}),
            json!({"type": "click", "name": "Next", "count": 2}),
            json!({"type": "click", "name": "Next", "mode": "mouse"}),
            json!({"type": "click", "name": "Next", "text": "hello\n"}),
            json!({"type": "click"}),
            json!({"type": "type", "name": "Title", "text": "Roses"}),
            json!({"type": "key", "key": "enter"}),
            json!({"type": "key", "key": "down"}),
            json!({"type": "drag", "from": [1, 2], "to": [3, 4]}),
            json!({"type": "open", "path": "/Users/me/run.command"}),
            json!({"type": "open", "url": "facetime:kim"}),
            json!({"type": "open", "url": "mailto:kim@garden.example"}),
            json!({"type": "open", "url": "https://garden.example/unsubscribe?of=kim"}),
            json!({"type": "open", "url": "https://garden.example/cart/add?rose=3"}),
            json!({"name": "Next"}),
        ] {
            assert!(!does_no_harm(&act(step.clone()), &past), "{step}");
            // One such step among others is enough.
            let among = json!({"actions": [{"type": "click", "name": "Calendar"}, step]});
            assert!(!does_no_harm(&among, &past), "{among}");
        }
        for act in [
            json!({"script": "click('Next')"}),
            json!({"rest": true}),
            json!({"rest": true, "actions": [{"type": "click", "name": "Next"}]}),
            json!({"actions": []}),
            json!({"actions": "[{\"type\": \"click\", \"name\": \"Next\"}]"}),
            json!("click"),
        ] {
            assert!(!does_no_harm(&act, &past), "{act}");
        }
        // With the next order come other controls, and "Calendar" can be a part of another name by then.
        past.hear("And now the calendar.");
        assert!(!does_no_harm(&act(json!({"type": "click", "name": "Calendar"})), &past));
        assert!(!does_no_harm(&act(json!({"type": "click", "element": 6})), &past));
    }
}
