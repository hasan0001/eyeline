/// What was meant, out of what was said: without "uh", and without the words that somebody says twice while they think.
enum Tidy {
    static func text(_ text: String) -> String {
        var words = text.split(separator: " ").map(String.init)
        words.removeAll { fillers.contains(plain($0)) }
        // "In the in the morning", "say say that". Not "Next tab next tab": at the beginning, twice can mean twice.
        for size in 1...4 {
            var at = 1
            while at + 2 * size <= words.count {
                let first = words[at..<at + size], again = words[at + size..<at + 2 * size]
                if !endsSentence(words[at - 1]), !first.contains(where: endsSentence), first.map(plain) == again.map(plain),
                    size > 1 || !meantTwice(plain(words[at]))
                {
                    words.removeSubrange(at..<at + size)
                } else {
                    at += 1
                }
            }
        }
        // How the recognisers write "Open" when some people say it. No sentence begins like that.
        if words.count > 2, plain(words[0]) == "up", plain(words[1]) == "and", plain(words[2]) != "running" {
            words.replaceSubrange(0...1, with: ["Open"])
        }
        return words.joined(separator: " ")
    }

    private static let fillers: Set = ["uh", "um", "uhm", "umm", "erm"]
    private static let intensifiers: Set = ["very", "really", "so", "much", "far", "no", "yes", "bye", "ha", "long", "that", "had"]

    private static func meantTwice(_ word: String) -> Bool { intensifiers.contains(word) || word.contains(where: \.isNumber) || word.isEmpty }
    private static func plain(_ word: String) -> String { word.lowercased().filter { $0.isLetter || $0.isNumber || $0 == "'" } }
    private static func endsSentence(_ word: String) -> Bool { ".?!".contains(word.last ?? " ") }
}
