/// How a sentence stands when the person pauses after these words. It goes by the words alone: the recogniser puts a full
/// stop at every pause.
public enum Ending: Sendable, Equatable {
    /// A command or a question that lacks nothing.
    case whole
    /// It could be all, or not.
    case open
    /// More has to come: "and", "to", a number, a name that is being spelled.
    case hanging

    public init(of text: String) {
        let said = words(text)
        guard let last = said.last else { self = .open; return }
        let mark = text.last { !$0.isWhitespace }
        if [",", "-", "…"].contains(mark) || text.hasSuffix("...") || Self.leadOn.contains(last) || Self.isCounting(said) {
            self = .hanging
            return
        }
        let command = Self.order(in: said)
        guard let first = command.first else {
            // "Can you", and then they think.
            self = last == "you" && ["can", "could", "would", "will"].contains(said.dropLast().last) ? .hanging : .open
            return
        }
        // "I need", "I want you".
        if Self.leads.contains(where: { $0[0].hasPrefix("i") && $0.count > command.count && $0.starts(with: command) }) {
            self = .hanging
            return
        }
        // "Delete this" is worth a moment longer. The AI has it already, so nobody waits for that.
        let isText = Self.dictates.contains(first) || (first == "create" && Self.givesWords(command))
        if isText || (Risky.isRisky(command.joined(separator: " ")) && !meansStop(text)) {
            self = .open
        } else {
            // "Two are left. Click on them." The last part can be the order as well as the first.
            let last = text.split { ".!?".contains($0) }.map { Self.order(in: words(String($0))) }.last { !$0.isEmpty } ?? []
            self = Self.isWhole(command) || (Self.isWhole(last) && Self.needsNoCare(text)) ? .whole : .open
        }
    }

    private static func isWhole(_ command: ArraySlice<String>) -> Bool {
        guard let first = command.first else { return false }
        return commands.contains(first) && (command.count > 1 || alone.contains(first)) || (questions.contains(first) && command.count > 2)
    }

    /// Nothing in it sends, buys or deletes anything, and nothing is typed for it word by word. Whoever has not finished yet loses nothing
    /// when something is done for such words.
    public static func needsNoCare(_ text: String) -> Bool {
        let said = order(in: words(text))
        return !Risky.isRisky(said.joined(separator: " ")) && dictates.isDisjoint(with: said) && !givesWords(said)
    }

    /// "Create a note that says milk", and they may think about what else it says.
    private static func givesWords(_ order: ArraySlice<String>) -> Bool {
        order.contains { ["says", "saying", "called", "named", "titled"].contains($0) }
    }

    /// Without what people say before a command: "All right, now I need you to open the mail."
    private static func order(in said: [String]) -> ArraySlice<String> {
        var left = said[...]
        while let first = left.first {
            if let lead = leads.first(where: { left.starts(with: $0) }) { left = left.dropFirst(lead.count) } else if before.contains(first) {
                left = left.dropFirst()
            } else {
                break
            }
        }
        return left
    }

    /// A number, or letters one by one: "seven", "K A".
    private static func isCounting(_ said: [String]) -> Bool {
        let last = said.last!
        if last.allSatisfy(\.isNumber) || numbers.contains(last) { return true }
        return last.count == 1 && last != "i" && last != "a" && said.dropLast().last?.count == 1
    }

    /// Words that hardly anybody ends a thought with.
    private static let leadOn: Set = [
        "a", "about", "after", "also", "an", "and", "are", "as", "at", "because", "before", "but", "by", "called", "does", "for", "from",
        "hey", "his", "her", "i", "if", "into", "is", "its", "like", "maybe", "my", "named", "of", "onto", "or", "our", "saying", "so",
        "than", "that's", "the", "their", "then", "these", "those", "to", "uh", "um", "was", "were", "when", "which", "while", "with",
        "without", "your", "very", "every", "each", "first", "second", "third",
    ]
    private static let numbers: Set = [
        "zero", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty", "thirty",
        "forty", "fifty", "hundred", "thousand",
    ]
    /// What people say before a command.
    static let before: Set = [
        "okay", "ok", "hey", "please", "eyeline", "claude", "codex", "now", "just", "um", "uh", "so", "and", "then", "can", "could",
        "would", "will", "you", "alright", "well", "yes", "yeah", "let's", "no", "right", "great", "nice",
    ]
    private static let leads = [
        ["all", "right"], ["got", "it"], ["i", "need", "you", "to"], ["i", "want", "you", "to"], ["i'd", "like", "you", "to"], ["i", "need", "to"],
        ["i", "want", "to"], ["i'd", "like", "to"], ["go", "ahead", "and"], ["help", "me", "to"], ["help", "me"], ["try", "to"],
    ]
    private static let commands: Set = [
        "open", "close", "click", "press", "tap", "hit", "scroll", "go", "switch", "show", "play", "pause", "send", "move", "copy", "paste",
        "undo", "redo", "select", "find", "search", "look", "start", "stop", "turn", "add", "mark", "put", "check", "post", "delete",
        "zoom", "launch", "bring", "take", "set", "save", "archive", "flag", "reload", "refresh", "keep", "continue", "create", "solve",
        "choose", "pick", "use", "download", "read", "run", "skip", "sort", "hide", "explain", "summarize", "view", "visit", "watch",
    ]
    private static let alone: Set = ["copy", "undo", "redo", "paste", "play", "pause", "stop", "continue", "save", "reload", "refresh"]
    /// What follows these can be of any length.
    private static let dictates: Set = ["type", "write", "say", "tell", "answer", "reply", "dictate", "remember", "note", "translate"]
    private static let questions: Set = [
        "what", "what's", "who", "who's", "where", "where's", "when", "why", "how", "how's", "which", "whose", "is", "are", "was", "were",
        "do", "does", "did", "has", "have", "should", "can't", "isn't",
    ]
}
