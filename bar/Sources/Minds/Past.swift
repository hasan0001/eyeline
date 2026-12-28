import Foundation

/// The words of a conversation, which Eyeline keeps itself.
///
/// Nearly all that a long conversation costs is what was seen in it, because every step reads it again. So the AI's program
/// begins anew now and then. It gets these words then: they are short, and nobody has to write a summary and wait for it.
struct Past {
    /// In tokens. When a conversation has grown by this much, reading it again at every step costs more than to begin anew.
    static let long = 12_000
    /// How the bar begins the list of what can be used in the app in front, which it writes under an order.
    static let controls = "\n(What act can use now"
    /// In letters: the newest part goes along word for word, a part before it in brief.
    static let whole = 6000, brief = 3000
    /// Of a text that it has typed, and of a sentence in brief.
    private static let typed = 300, gist = 90
    /// The eye tells no more letters of a name. One that is so long may go on, and say something else than it seems to.
    private static let cut = 50

    private struct Exchange {
        var person: String
        /// What the AI has said, and in square brackets what it has done.
        var ai = ""
    }

    private var all: [Exchange] = []
    /// What the numbers stand for that the AI gives for buttons and fields.
    private var names: [Int: String] = [:]
    /// Those that were told of with this order or since, as far as their names are known to the end: "link" and "Calendar".
    private var now: [Int: (kind: String, name: String)] = [:]
    /// The app in which it has done or looked at something last.
    private var app: String?

    mutating func hear(_ words: String) {
        now = [:]
        // The bar's doubt about a sentence is no part of what they said.
        let words = words.firstRange(of: "\n(This does not sound like an order.").map { String(words[..<$0.lowerBound]) } ?? words
        // The numbers of the controls are old by the next order. Those in the app that they name come after the others, or alone.
        let there = words.firstRange(of: #/\n\(And in [^\n]{1,80}, which is not in front: /#)
        let at = [words.range(of: Self.controls), there].compactMap { $0?.lowerBound }.min() ?? words.endIndex
        for line in words[at...].split(separator: "\n") {
            if let list = line.range(of: ": ") { learn(line[list.upperBound...].components(separatedBy: " | ")) }
        }
        all.append(Exchange(person: Self.inOneLine(String(words[..<at]))))
        if all.count > 200 { all.removeFirst() }
    }

    /// What a tool has answered: a list of what can be pressed, or that the engine has stopped it because something went wrong.
    mutating func read(_ answer: String) {
        if answer.hasPrefix("STOPPED") { return failed() }
        learn(answer.components(separatedBy: "\n").dropFirst())
    }

    /// `controls`: such as `17 button "Archive"`.
    private mutating func learn(_ controls: some Sequence<String>) {
        if names.count > 2000 { names = [:] }
        for control in controls {
            let parts = control.split(separator: " ", maxSplits: 2)
            guard parts.count == 3, let number = Int(parts[0]) else { continue }
            // In quotes, and what follows them does not belong to it. In the AI's own lists there are none.
            let isQuoted = parts[2].hasPrefix("\""), name = isQuoted ? parts[2].dropFirst().prefix { $0 != "\"" } : parts[2]
            names[number] = Self.start(String(name), Self.gist)
            // A name can hold what stands between two of them, or quotes of its own.
            var more = parts[2][name.endIndex...]
            if more.hasPrefix("\", focused") { more = more.dropFirst("\", focused".count) } else { more = more.dropFirst() }
            let isWhole = !isQuoted || name.endIndex < parts[2].endIndex && (more.isEmpty || more.hasPrefix("."))
            now[number] = isWhole && name.count < Self.cut ? (String(parts[1]), String(name)) : nil
        }
    }

    /// Kind and name of what this step can mean by its number and its name, of all that was told of with this order. The connector
    /// presses "Delete album" for "album" when nothing else is called so, and nobody here knows of that.
    func meant(_ step: [String: Any]) -> [(kind: String, name: String)] {
        let number = step["element"] as? Int, name = (step["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let isRead = (step["element"] == nil || number != nil) && (step["name"] == nil || name != nil)
        guard isRead, number != nil || name != nil else { return [] }
        return now.filter { (number == nil || number == $0.key) && (name == nil || name == $0.value.name.lowercased()) }.map(\.value)
    }

    /// The same act with the name beside each number. The eye tells the AI of controls that the connector never hears of, and from a
    /// rest that one presses none that has no name.
    func named(_ act: [String: Any]) -> [String: Any] {
        guard let steps = act["actions"] as? [[String: Any]] else { return act }
        let named = steps.map { step in
            guard step["name"] == nil, let number = step["element"] as? Int, let name = names[number], name.count < Self.cut else { return step }
            return step.merging(["name": name]) { $1 }
        }
        return act.merging(["actions": named]) { $1 }
    }

    mutating func say(_ words: String) {
        if all.isEmpty { hear("") }
        all[all.count - 1].ai += words
    }

    /// `tool`: as the AI's program calls it. `input`: what the AI gives it.
    mutating func did(_ tool: String, _ input: [String: Any]) {
        let actions = input["actions"] as? [[String: Any]] ?? []
        app = input["app"] as? String ?? actions.compactMap { $0["app"] as? String }.last ?? app
        if let what = done(tool, input), !what.isEmpty { say(" [\(what)] ") }
    }

    /// What it did last was refused, or went wrong.
    mutating func failed() { say(" [that did not work] ") }

    /// The person has cut it short. Of a sentence that had not come to anything nothing stays: they say it again, whole.
    mutating func cut() {
        guard let last = all.last else { return }
        if Self.inOneLine(last.ai).isEmpty { all.removeLast() } else { say(" [the user interrupted you here]") }
    }

    /// An answer is over. What was not meant for the AI is no part of the conversation.
    mutating func ended() {
        guard let last = all.last else { return }
        let said = Self.inOneLine(last.ai.replacing("(nothing)", with: ""))
        if said.isEmpty { all.removeLast() } else { all[all.count - 1].ai = said }
    }

    /// The AI has asked something since it did something last, and waits for the answer.
    var isAsking: Bool { all.last?.ai.components(separatedBy: "]").last?.contains("?") ?? false }

    var isEmpty: Bool { all.isEmpty }

    /// For the AI, before the first message after a new beginning.
    var text: String {
        var lines: [String] = [], size = 0
        for one in all.reversed() {
            let isWhole = size < Self.whole
            let cut = { (words: String) in isWhole ? words : Self.start(words, Self.gist) }
            let line = "User: \(cut(one.person))\nYou: \(cut(one.ai))"
            size += line.count
            if size > Self.whole + Self.brief, !lines.isEmpty {
                lines.append("(What was before that is left out.)")
                break
            }
            lines.append(line)
        }
        if lines.isEmpty { return "" }
        if let app { lines.insert("The last app that this was about: \(app).", at: 0) }
        return """
            (This conversation goes on. Until now it went like this, with what you did in square brackets. What you saw is \
            gone, so look again where you need it.
            \(lines.reversed().joined(separator: "\n"))
            What follows is new.)


            """
    }

    /// So that nothing in it looks like somebody else's words.
    private static func inOneLine(_ words: String) -> String { words.split(whereSeparator: \.isWhitespace).joined(separator: " ") }

    private static func start(_ words: String, _ most: Int) -> String {
        words.count <= most ? words : words.prefix(most) + "…"
    }

    /// What the AI did, so that it can do it again or undo it. Nil for what it only looked at.
    private func done(_ tool: String, _ input: [String: Any]) -> String? {
        func of(_ name: String) -> String { Self.inOneLine(Self.start(input[name] as? String ?? "", Self.typed)) }
        func file() -> String { ((input["file_path"] as? String ?? "") as NSString).abbreviatingWithTildeInPath }
        switch tool {
        case "mcp__eyeline__act", "act":
            if input["script"] is String { return "by a script" + ((input["app"] as? String).map { " in " + $0 } ?? "") + ": " + of("script") }
            let left = Rest.wantsRest(input) ? ["what was left of the act before"] : []
            return (Work.actions(input).compactMap(step) + left).joined(separator: ", ")
        case "mcp__eyeline__tell_me_when", "tell_me_when": return Work.watch(input)
        case "Bash": return "ran: " + of("command")
        case "Edit", "Write": return "wrote " + file()
        case "Read": return "read " + file()
        case "WebSearch": return "searched the web for \"\(of("query"))\""
        case "WebFetch": return "read " + of("url")
        case "Agent": return "gave to a helper: " + of("description")
        case "TaskStop": return "stopped a task"
        default: return nil
        }
    }

    /// Those of a board or a table that it has filled with one step, as it has written them.
    private static func rows(_ given: Any) -> String {
        let written = { (row: Any) in (try? JSONSerialization.data(withJSONObject: row, options: .fragmentsAllowed)) ?? Data() }
        let row = { (row: Any) in row as? String ?? String(decoding: written(row), as: UTF8.self) }
        return (given as? [Any]).map { $0.map(row).joined(separator: " / ") } ?? row(given)
    }

    private func step(_ action: [String: Any]) -> String? {
        let app = (action["app"] as? String).map { " in " + $0 } ?? ""
        let what =
            if let name = action["name"] as? String { " \"\(name)\"" } else if let number = action["element"] as? Int {
                names[number].map { " \"\($0)\"" } ?? " element \(number)"
            } else if let x = action["x"] as? NSNumber, let y = action["y"] as? NSNumber { " at \(x), \(y)" } else { "" }
        switch action["type"] as? String {
        case "click": return (action["count"] as? Int == 2 ? "double click" : "click") + what + app
        case "type" where action["rows"] != nil:
            return "fill cells with \"\(Self.inOneLine(Self.start(Self.rows(action["rows"] as Any), Self.typed)))\"" + app
        case "type": return "type \"\(Self.inOneLine(Self.start(action["text"] as? String ?? "", Self.typed)))\"" + app
        case "key":
            let held = action["modifiers"] as? [String] ?? []
            return "press " + (held + [action["key"] as? String ?? ""]).joined(separator: "+") + app
        case "scroll": return ((action["dy"] as? Int ?? 0) < 0 ? "scroll up" : "scroll down") + app
        case "open_app": return "open " + (action["app"] as? String ?? "an app")
        case "open":
            let path = (action["path"] as? String).map { ($0 as NSString).abbreviatingWithTildeInPath }
            return "open " + (path ?? action["name"] as? String ?? "")
        case "drag": return "drag from \(action["from"] ?? "") to \(action["to"] ?? "")" + app
        default: return nil
        }
    }
}
