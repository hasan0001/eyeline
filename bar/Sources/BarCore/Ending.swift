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
        let command = said.drop { Self.before.contains($0) }
        guard let first = command.first else { self = .open; return }
        // "Delete this" is worth a moment longer. The AI has it already, so nobody waits for that.
        if Self.dictates.contains(first) || (Risky.isRisky(command.joined(separator: " ")) && !meansStop(text)) {
            self = .open
        } else if Self.commands.contains(first), command.count > 1 || Self.alone.contains(first) {
            self = .whole
        } else if Self.questions.contains(first), command.count > 2 {
            self = .whole
        } else {
            self = .open
        }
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
        "would", "will", "you", "alright", "well", "yes", "yeah", "let's",
    ]
    private static let commands: Set = [
        "open", "close", "click", "press", "tap", "hit", "scroll", "go", "switch", "show", "play", "pause", "send", "move", "copy", "paste",
        "undo", "redo", "select", "find", "search", "look", "start", "stop", "turn", "add", "mark", "put", "check", "post", "delete",
        "zoom", "launch", "bring", "take", "set", "save", "archive", "flag", "reload", "refresh", "keep", "continue",
    ]
    private static let alone: Set = ["copy", "undo", "redo", "paste", "play", "pause", "stop", "continue", "save", "reload", "refresh"]
    /// What follows these can be of any length.
    private static let dictates: Set = ["type", "write", "say", "tell", "answer", "reply", "dictate", "remember", "note"]
    private static let questions: Set = [
        "what", "what's", "who", "who's", "where", "where's", "when", "why", "how", "how's", "which", "whose", "is", "are", "was", "were",
        "do", "does", "did", "has", "have", "should", "can't", "isn't",
    ]
}
