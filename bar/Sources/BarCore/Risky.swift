/// What the bar never does by itself: it sends, buys, deletes, prints, records, ends or agrees to something. The AI hears it instead.
public enum Risky {
    public static func isRisky(_ text: String) -> Bool {
        let said = Likeness.plain(text), all = " " + said.joined(separator: " ") + " "
        return !verbs.isDisjoint(with: said) || phrases.contains { all.contains(" \($0) ") }
            || said.contains { word in glued.contains { word.hasPrefix($0) } }
            // The "Forward" of a browser is harmless.
            || (said.contains("forward") && !messages.isDisjoint(with: said))
    }

    /// Its button may be clicked at once when somebody says just that. It ends nothing for good, or `sends`.
    static func mayBeOrdered(_ label: String) -> Bool {
        sends(label) || ["reply", "done", "finish", "apply", "continue", "proceed", "cancel", "close"].contains(plain(label))
    }

    /// It sends what somebody has written, and nothing else: not "Send money".
    static func sends(_ label: String) -> Bool {
        ["send", "send now", "send message", "send email", "send mail", "send reply"].contains(plain(label))
    }

    /// "Reply All…" is ["reply", "all"].
    public static func words(of label: String) -> [String] { Likeness.plain(label) }

    private static func plain(_ label: String) -> String { Likeness.plain(label).joined(separator: " ") }

    private static let verbs: Set = [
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
    ]
    private static let messages: Set = ["message", "messages", "mail", "mails", "email", "emails"]
    private static let phrases = [
        "log out", "log off", "log in", "shut down", "check out", "dont save", "do not save", "hang up", "turn off", "switch off", "erase all",
        "start recording", "begin recording", "new recording", "resume recording",
    ]
    private static let glued = ["send", "delete", "purchase", "checkout", "unsubscribe"]
}
