import BarCore
import Foundation

/// What is done for a sentence that may still go on: they are silent, and their words lack nothing. It has to be right whatever comes, so
/// it only opens or shows something. Whatever is typed, pressed as a key, sent, bought, deleted or kept waits until they have finished.
/// The same as `app/mind/src/early.rs`.
enum Early {
    /// An act that does no harm if they go on and mean something else. In doubt it does.
    static func doesNoHarm(_ act: [String: Any], _ past: Past) -> Bool {
        guard hasOnly(act, ["actions", "app", "window", "watch", "done", "toolSummary", "toolAction"]) else { return false }
        guard let steps = act["actions"] as? [[String: Any]], !steps.isEmpty else { return false }
        return steps.allSatisfy { isHarmless($0, past) }
    }

    private static func isHarmless(_ step: [String: Any], _ past: Past) -> Bool {
        let hasOnly = { (more: Set<String>) in Self.hasOnly(step, more.union(["type", "app", "window"])) }
        switch step["type"] as? String {
        case "click":
            let meant = past.meant(step)
            return hasOnly(["name", "element", "role", "within", "button", "count"])
                && (step["button"] == nil || step["button"] as? String == "left") && (step["count"] == nil || step["count"] as? Int == 1)
                && !meant.isEmpty
                && meant.allSatisfy { (step["role"] == nil || step["role"] as? String == $0.kind) && onlyShows($0.kind, $0.name) }
        case "scroll": return hasOnly(["dx", "dy", "x", "y", "name", "element"])
        case "wait": return hasOnly(["ms"])
        case "open_app": return hasOnly(["name", "front"])
        // A file can be a program, and another address can call somebody. Some pages do what they say as soon as they are opened.
        case "open":
            let address = (step["url"] as? String ?? "").lowercased()
            return hasOnly(["url", "front"]) && ["https://", "http://"].contains(where: address.hasPrefix) && !stays(address)
        default: return false
        }
    }

    /// The connector makes something of whatever else stands there, and nobody here knows what.
    private static func hasOnly(_ given: [String: Any], _ known: Set<String>) -> Bool { known.isSuperset(of: given.keys) }

    /// A button can do anything, so it has to be called by what it shows, as in the engine's `orders/named.rs`. What an app or a page lists
    /// is opened by a press, unless its name begins with something that is done. A switch or a box to tick is no name to go by at all.
    private static func onlyShows(_ kind: String, _ name: String) -> Bool {
        let words = Risky.words(of: name)
        let shows = { (word: String) in
            let one = String(word.reversed().drop { $0 == "s" }.reversed())
            return shown.contains(word) || shown.contains(one) || word.allSatisfy { ("0"..."9").contains($0) }
        }
        let isShown =
            switch kind {
            case "link", "row", "tab", "menu": words.first.map { !does.contains($0) } ?? false
            case "button", "menuitem": !words.isEmpty && words.allSatisfy(shows)
            default: false
            }
        return isShown && !stays(name) && !name.contains(where: "$€£¥₹₩₽₺₫₦₱฿৳".contains)
    }

    /// It sends, buys or deletes, others see it, or it changes something that stays so.
    private static func stays(_ name: String) -> Bool { Risky.isRisky(name) || !stays.isDisjoint(with: Risky.words(of: name)) }

    /// Wherever it stands in a name. What sends, buys or deletes is in `Risky`.
    private static let stays: Set = [
        "like", "follow", "join", "vote", "react", "report", "request", "connect", "reserve", "add", "save", "move", "archive", "spam", "hang",
        "shut", "log", "turn", "switch", "enable", "disable", "on", "off", "mute", "unmute", "rename", "undo", "redo", "reload", "refresh",
    ]
    /// The first word of what something does.
    private static let does: Set = [
        "activate", "answer", "assign", "begin", "bid", "bookmark", "broadcast", "change", "check", "claim", "comment", "commit", "convert", "copy",
        "create", "crop", "deny", "detach", "dial", "disconnect", "dislike", "dismiss", "download", "downvote", "duplicate", "edit", "empty", "enrol",
        "enroll", "execute", "export", "favorite", "favourite", "flip", "force", "forget", "forward", "generate", "get", "go", "group", "hide",
        "ignore", "import", "insert", "lock", "lower", "make", "mark", "notify", "pair", "paste", "pin", "place", "push", "put", "raise", "rate",
        "reboot", "redeem", "register", "reject", "release", "render", "renew", "repost", "restore", "resume", "retry", "retweet", "revert", "roll",
        "rotate", "run", "scan", "schedule", "sell", "set", "sleep", "snooze", "spend", "star", "start", "stream", "swap", "sync", "tip", "trade",
        "unlink", "unlock", "unpair", "unpin", "unstar", "upgrade", "upvote", "use", "wipe",
    ]
    /// What a button shows when it is called so, where it leads to, and the words that stand beside it.
    private static let shown: Set = [
        "about", "account", "activity", "agenda", "album", "all", "analytics", "app", "article", "artist", "back", "calendar", "cart",
        "categories", "category", "channel", "chat", "collapse", "contact", "customer", "dashboard", "detail", "document", "documentation", "draft",
        "event", "expand", "faq", "favorites", "favourites", "file", "find", "first", "folder", "gallery", "game", "groups", "help", "history",
        "home", "image", "inbox", "info", "information", "invoice", "last", "library", "libraries", "main", "map", "member", "menu", "message",
        "more", "music", "newer", "news", "next", "note", "notification", "older", "open", "option", "overview", "page", "participant", "pause",
        "people", "photo", "picture", "play", "playlist", "preference", "previous", "product", "profile", "project", "score", "search", "see",
        "setting", "show", "sidebar", "song", "statistic", "summary", "support", "task", "team", "the", "timeline", "user", "video", "view",
        "weather", "wishlist", "your",
    ]
}
