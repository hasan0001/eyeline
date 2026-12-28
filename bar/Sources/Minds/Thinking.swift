import BarCore

/// What an AI is thinking about, in a few words, for the person to read beside the eye. The same as `thought` in `app/mind/src/words.rs`.
struct Thinking {
    /// What it has told of its thoughts, and what the person reads of that.
    private var thought = "", shown = ""

    /// `more`: what comes next of its thoughts. Gives what the person is to read, when that is something new.
    mutating func goesOn(_ more: String) -> Thought? {
        thought += more
        let words = Self.words(thought)
        guard words != shown else { return nil }
        shown = words
        return .doing("\(Thought.thinking)\n\(words)")
    }

    /// Another thought begins, still in the same step.
    mutating func isAnother() { thought = "" }

    /// Only how the title of a thought or its first sentence begins, when that tells what it does, and never a name, a number or a
    /// quotation: thoughts are not written for anybody.
    static func words(_ thought: String) -> String {
        let marked = thought.components(separatedBy: "**")
        let title = marked.count > 2 && marked.count % 2 == 1 ? marked[marked.count - 2] : nil
        let last = thought.replacing(/\s+$/, with: "").components(separatedBy: "\n\n").last ?? ""
        let isWhole = last.contains { ".:".contains($0) } || thought.hasSuffix("\n\n")
        // "Checking". Whatever else comes first could be somebody's name.
        guard let words = title ?? (isWhole ? last : nil), let first = words.split(whereSeparator: \.isWhitespace).first, first.count > 4,
            first.hasSuffix("ing")
        else { return worksItOut }
        return beginning(words.trimmingCharacters(in: .whitespacesAndNewlines)) ?? worksItOut
    }

    private static let worksItOut = "Working it out"

    private static func beginning(_ words: String) -> String? {
        let marks: Set<Character> = [",", ".", ";", ":"]
        var short: [Substring] = []
        for word in words.split(separator: " ", omittingEmptySubsequences: false).prefix(4) {
            var plain = word
            while let last = plain.last, marks.contains(last) { plain.removeLast() }
            let isName = !short.isEmpty && plain.first?.isUppercase == true
            let isLong = short.reduce(plain.count) { $0 + $1.count + 1 } > 28
            if !plain.contains(where: \.isLetter) || !plain.allSatisfy({ $0.isLetter || $0 == "-" }) || isName || isLong || turns.contains(String(plain)) { break }
            short.append(plain)
            if plain.count < word.count { break }
        }
        // After a small word something would have to come.
        while let last = short.last, small.contains(last.lowercased()) { short.removeLast() }
        guard short.count > 1 else { return nil }
        let line = short.joined(separator: " ")
        return line.prefix(1).uppercased() + line.dropFirst()
    }

    private static let small: Set = [
        "the", "a", "an", "of", "for", "in", "on", "at", "by", "from", "with", "into", "as", "its", "their", "this", "these", "those", "my", "your",
    ]
    /// Here a new part of the sentence begins.
    private static let turns: Set = [
        "and", "or", "but", "that", "which", "while", "because", "before", "after", "then", "to", "is", "are", "was", "were", "if", "so", "since",
    ]
}
