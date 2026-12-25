import Foundation

/// Writes names the way they are written. The recogniser knows "click up", not ClickUp.
struct Names {
    private let names: [(name: String, letters: [Character], words: Int)]

    init(_ names: [String]) {
        self.names = names.map { ($0, Self.letters($0), $0.split(separator: " ").count) }
    }

    func correct(_ text: String) -> String {
        var words = text.split(separator: " ").map(String.init)
        for (name, letters, count) in names {
            // One word more, for a name heard in pieces: "click up", "da Vinci resolve".
            for size in [count + 1, count] {
                var start = 0
                while start + size <= words.count {
                    let heard = words[start..<start + size]
                    let endsInside = heard.dropLast().contains { ".?!,".contains($0.last!) }
                    if !endsInside, Self.matches(heard, letters) {
                        let mark = heard.last!.reversed().prefix { !$0.isLetter && !$0.isNumber }.reversed()
                        words.replaceSubrange(start..<start + size, with: [name + mark])
                    }
                    start += 1
                }
            }
        }
        return words.joined(separator: " ")
    }

    private static func letters(_ text: String) -> [Character] {
        Array(text.folding(options: .diacriticInsensitive, locale: nil).lowercased().filter { $0.isLetter || $0.isNumber })
    }

    /// The same letters, or for a long name nearly the same ("premier pro"), and no word too many.
    private static func matches(_ heard: ArraySlice<String>, _ name: [Character]) -> Bool {
        let wrong = difference(letters(heard.joined()), name)
        guard wrong <= (name.count < 8 ? 0 : name.count / 7) else { return false }
        return wrong == 0 || heard.count == 1
            || (difference(letters(heard.dropFirst().joined()), name) >= wrong && difference(letters(heard.dropLast().joined()), name) >= wrong)
    }

    /// How many letters have to be added, left out or changed to get from one to the other.
    private static func difference(_ a: [Character], _ b: [Character]) -> Int {
        var row = Array(0...b.count)
        for (i, letter) in a.enumerated() {
            var diagonal = row[0]
            row[0] = i + 1
            for j in b.indices {
                let cost = min(row[j + 1] + 1, row[j] + 1, diagonal + (letter == b[j] ? 0 : 1))
                diagonal = row[j + 1]
                row[j + 1] = cost
            }
        }
        return row[b.count]
    }
}
