/// A sentence that the AI has got although the person may go on with it. What the AI makes of it waits here.
struct Draft {
    let text: String
    /// It has left. Before that, it waits for the picture.
    var isTold = false
    private(set) var thoughts: [Thought] = []

    init(_ text: String) { self.text = text }

    /// The recogniser changes commas and capitals after the last word.
    func isSame(as said: String) -> Bool { words(said) == words(text) }

    /// False for what has nothing to do with the sentence.
    mutating func keep(_ thought: Thought) -> Bool {
        switch thought {
        case .ready, .background, .failed, .signedOut, .account, .plan: return false
        case .saying, .doing, .asks, .askedNoMore, .settled, .done:
            thoughts.append(thought)
            return true
        }
    }
}
