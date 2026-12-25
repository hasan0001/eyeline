/// Words that are likely here. A piece of a word that leads to one of them gets a little ahead of the others: "tab" and
/// "tap" are often nearly as good, and only one of them is something to say to a Mac.
struct Hints: Sendable {
    /// What people say to this program. Tried with 200 recordings: more words, or more ahead, did harm.
    private static let usual = ["tab", "next tab", "folder", "paste", "screenshot", "desktop", "downloads", "scroll down", "scroll up", "click on", "open", "undo"]
    private static let begins: Float = 2, goesOn: Float = 3
    /// No piece gets further ahead than this.
    static let most = goesOn

    private let words: [[Character]]

    init(_ names: [String]) {
        words = (names + Self.usual).map { Array(" " + $0.lowercased()) }
    }

    func bonus(for piece: String, after text: String) -> Float {
        guard let first = piece.first, first == " " || first.isLetter else { return 0 }
        let new = Array(piece.lowercased()), last = Array(text.suffix(24).lowercased())
        var best: Float = 0
        for word in words {
            if first == " ", new.count > 1, word.starts(with: new) { best = max(best, new.count == word.count ? Self.goesOn : Self.begins) }
            for had in stride(from: min(last.count, word.count - 1), to: 1, by: -1)
            where word[had...].starts(with: new) && last.suffix(had).elementsEqual(word[..<had]) { return Self.goesOn }
        }
        return best
    }
}
