import Foundation

/// Whether what was heard is the name of something. People say "in box", the button says "Inbox".
enum Likeness {
    /// Only letters and numbers, in small words: "Reply All…" is ["reply", "all"], "Clip 2" is ["clip", "2"].
    static func plain(_ text: String) -> [String] {
        text.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil).lowercased()
            .replacing("'", with: "").replacing("’", with: "").replacing("&", with: " and ")
            .split { !$0.isLetter && !$0.isNumber }.map { digits[String($0)] ?? String($0) }
    }

    static func isSame(_ heard: [String], _ name: [String]) -> Bool {
        !heard.isEmpty && heard.joined() == name.joined()
    }

    /// The same to the ear: "carla" and "Karla", "figman" and "Figma".
    static func soundsSame(_ heard: [String], _ name: [String]) -> Bool {
        let a = sound(heard.joined()), b = sound(name.joined())
        guard min(a.count, b.count) >= 4 else { return false }
        // Many people hardly say an S at the end: "Open note".
        return a == b || a + ["s"] == b || a == b + ["s"] || (min(a.count, b.count) >= 5 && isOneSlip(a, b))
    }

    /// Two spellings of one word: "colour" and "kolour".
    static func isSpelling(_ a: String, of b: String) -> Bool { a.count >= 4 && sound(a) == sound(b) }

    /// So alike that a person could mean one and be heard as the other: "File" and "Files", "Clip 1" and "Clip 2".
    static func isNear(_ a: [String], _ b: [String]) -> Bool {
        let a = Array(a.joined()), b = Array(b.joined())
        return a != b && (isOneSlip(a, b) || (min(a.count, b.count) >= 3 && a.filter(\.isLetter) == b.filter(\.isLetter)))
    }

    private static func sound(_ text: String) -> [Character] {
        var all: [Character] = []
        for letter in text.replacing("ph", with: "f").replacing("x", with: "ks").replacing("q", with: "k") {
            let heard: Character = letter == "c" ? "k" : letter == "z" ? "s" : letter == "y" ? "i" : letter
            if all.last != heard { all.append(heard) }
        }
        return all
    }

    /// One letter added, left out or changed.
    private static func isOneSlip(_ a: [Character], _ b: [Character]) -> Bool {
        let (short, long) = a.count <= b.count ? (a, b) : (b, a)
        guard long.count - short.count <= 1, short != long else { return false }
        let start = zip(short, long).prefix { $0 == $1 }.count
        return short.dropFirst(short.count == long.count ? start + 1 : start).elementsEqual(long.dropFirst(start + 1))
    }

    private static let digits = [
        "one": "1", "two": "2", "three": "3", "four": "4", "five": "5", "six": "6", "seven": "7", "eight": "8", "nine": "9", "ten": "10",
    ]
}
