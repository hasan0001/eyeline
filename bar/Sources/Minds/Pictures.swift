import Foundation

/// Which messages bring a picture of the screen. The AI reads each one again with every step it takes, as much as two pages
/// of text, and many sentences need none: "thank you", or an order that comes with the list of what can be used.
struct Pictures {
    /// The newest picture, if the AI has not got it.
    private var unseen: Data?
    /// The last one that it has got.
    private var seen: Data?

    static let changed = "\n(The screen looks different now. Call look if you have to see it for this.)"

    /// `picture`: nil when the screen still looks the same. Gives the picture that goes along, and what to add to the words.
    mutating func with(_ words: String, _ picture: Data?) -> (picture: Data?, note: String) {
        if let picture { unseen = picture }
        guard Self.needsPicture(words) else { return (nil, picture == nil ? "" : Self.changed) }
        defer { (seen, unseen) = (unseen ?? seen, nil) }
        return (unseen, "")
    }

    /// The AI does not remember what it has seen.
    mutating func areForgotten() { (unseen, seen) = (unseen ?? seen, nil) }

    /// When in doubt it does. Without one the AI can still look by itself, which takes it a second.
    static func needsPicture(_ message: String) -> Bool {
        let at = message.range(of: Past.controls)
        let words = (at.map { message[..<$0.lowerBound] } ?? message[...]).lowercased()
            .split { !$0.isLetter && !$0.isNumber }.map(String.init)
        guard at != nil else { return !words.allSatisfy(polite.contains) }
        // "Click that button", but not "tell him that it is ready".
        return words.indices.contains { pointing.contains(words[$0]) || (words[$0] == "that" && $0 + 2 >= words.count) }
    }

    /// What people say about something that they see and that has no name.
    private static let pointing: Set = [
        "this", "these", "those", "here", "there", "one", "ones", "first", "second", "third", "fourth", "last", "next", "previous",
        "other", "top", "bottom", "left", "right", "upper", "lower", "middle", "above", "below", "beside", "under", "corner", "red", "green",
        "blue", "yellow", "orange", "black", "white", "grey", "gray", "pink", "purple", "big", "bigger", "biggest", "small", "smaller",
        "smallest", "picture", "image", "photo", "icon", "thumbnail", "video", "logo", "arrow", "circle", "colour", "color", "drag", "crop",
    ]
    private static let polite: Set = [
        "thanks", "thank", "you", "okay", "ok", "good", "great", "fine", "nice", "perfect", "cool", "super", "awesome", "bye", "goodbye",
        "hello", "hi", "hey", "yes", "yeah", "yep", "no", "nope", "sure", "please", "alright", "eyeline", "very", "much", "so", "well", "job",
        "morning", "evening", "night", "never", "mind",
    ]
}
