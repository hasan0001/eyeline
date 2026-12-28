import Foundation

/// A sentence that the AI has got although the person may go on with it. What the AI makes of it waits here.
struct Draft {
    let text: String
    /// It has left. Before that, it waits for the picture.
    var isTold = false
    /// The AI has done something for it that does no harm.
    var hasActed = false
    private(set) var thoughts: [Thought] = []

    init(_ text: String) { self.text = text }

    /// The recogniser changes commas and capitals after the last word. And a "right?" or "please" behind it changes nothing: the AI need not
    /// begin anew, with one more picture.
    func isSame(as said: String) -> Bool {
        guard let added = added(by: said) else { return false }
        return added != "right" || said.trimmingCharacters(in: .whitespaces).hasSuffix("?")
    }

    /// It is, or can still become that with the next words or marks.
    func mayBeSame(as said: String) -> Bool { added(by: said) != nil }

    /// What stands behind it, when that says nothing. "Write to Kim." "Thank you." is a text, and "Press." "Okay." a button.
    private func added(by said: String) -> String? {
        let mine = words(text), all = words(said)
        guard all.starts(with: mine) else { return nil }
        let added = all.dropFirst(mine.count).joined(separator: " ")
        return added.isEmpty || (Self.tags.contains(added) && !canEnd(text, with: added) && !takesName(text)) ? added : nil
    }
    private static let tags: Set = ["right", "okay", "ok", "alright", "please", "thanks", "thank", "thank you", "yeah", "huh"]

    /// False for what has nothing to do with the sentence.
    mutating func keep(_ thought: Thought) -> Bool {
        switch thought {
        case .ready, .background, .failed, .signedOut, .account, .plan, .share, .wentOut: return false
        case .saying, .doing, .asks, .askedNoMore, .settled, .done:
            thoughts.append(thought)
            return true
        }
    }
}
