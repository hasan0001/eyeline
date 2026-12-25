import Foundation

/// Cuts an answer that arrives in pieces into sentences, so that the first one is spoken before the last one is written.
/// When the first sentence is a long one, its beginning goes out as a clause: nobody has to wait for the end. A short one stays
/// whole, because a voice that does not know how a sentence goes on cannot speak it well.
struct Sentences {
    private var waiting = ""
    private var isFirst = true

    /// The sentences that are complete now.
    mutating func add(_ piece: String) -> [String] {
        var complete: [String] = []
        for character in piece {
            let ends = character.isWhitespace && (character.isNewline || Self.isEnd(waiting))
            if ends {
                complete += take()
            } else if character.isWhitespace, isFirst, let clause = clause() {
                complete.append(clause)
            } else {
                waiting.append(character)
            }
        }
        return complete
    }

    /// The first clause, when one is complete. The words after it go on waiting.
    private mutating func clause() -> String? {
        let words = Self.spoken(waiting).split(separator: " ").map(String.init)
        guard let last = words.last else { return nil }
        var clause = words, rest = ""
        if last.allSatisfy({ "-–—".contains($0) }) {
            clause.removeLast()
            guard clause.count > 3 else { return nil }
        } else if ",;—".contains(last.last!) {
            // Too few words to be said by themselves, or the first names of several: "Ana, Tom and Lee".
            guard words.count > 3 else { return nil }
        } else if words.count > 8, Self.breaths.contains(last.lowercased()) {
            rest = clause.removeLast() + " "
        } else {
            return nil
        }
        guard clause.contains(where: { $0.contains(where: \.isLetter) }) else { return nil }
        waiting = rest
        isFirst = false
        // With a comma the voice stays up: there is more to come.
        return clause.joined(separator: " ").trimmingCharacters(in: ["-", "–", "—", ",", ";"]) + ","
    }

    /// What is left, as the last sentence. What comes next begins anew.
    mutating func rest() -> [String] {
        defer { isFirst = true }
        return take()
    }

    private mutating func take() -> [String] {
        defer { waiting = "" }
        let sentence = Self.spoken(waiting)
        guard sentence.contains(where: { $0.isLetter || $0.isNumber }) else { return [] }
        isFirst = false
        return [sentence]
    }

    /// A speaker can draw breath before these.
    private static let breaths: Set = [
        "and", "but", "because", "so", "or", "if", "when", "while", "that", "which", "who", "where", "with", "without", "for", "from", "about",
        "into", "after", "before", "until", "since", "though", "then", "as",
    ]

    private static let shortForms: Set = ["mr.", "mrs.", "ms.", "dr.", "st.", "vs.", "e.g.", "i.e.", "etc.", "no."]

    private static func isEnd(_ text: String) -> Bool {
        let text = text.drop { $0.isWhitespace }.reversed().drop { "\"')]*”’".contains($0) }
        guard let mark = text.first, ".!?…:".contains(mark) else { return false }
        let word = String(text.prefix { !$0.isWhitespace }.reversed()).lowercased()
        // "1." begins a list, it ends no sentence.
        return !shortForms.contains(word) && !word.dropLast().allSatisfy(\.isNumber)
    }

    /// Without the marks that are for the eye only.
    private static func spoken(_ text: String) -> String {
        text.filter { !"*`#_".contains($0) }.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }
}
