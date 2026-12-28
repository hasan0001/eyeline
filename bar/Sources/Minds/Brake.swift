/// One order that never comes to an end would use up the person's plan while nobody looks. After so many steps they are asked whether
/// it shall go on, and the AI is not asked anything for that. `eyeline-mind` does the same: `app/mind/src/brake.rs`.
struct Brake {
    /// So many requests to the AI for one thing that they have said.
    static let most = 40

    /// For the AI, before the words with which they answer. It has not heard the question, only that it was stopped.
    static let stopped = """
        (Eyeline has stopped you here because this one order took so many steps, and has asked the user whether you shall go on. If \
        they say yes now, go on where you were, and do nothing twice.)\n\n
        """

    /// For the AI, before the news of something that is ready while they have not answered yet.
    static let unanswered = """
        (Eyeline has stopped your work on the last order because it took so many steps, and the user has not said yet whether you \
        shall go on. Do only what depends on this.)\n\n
        """

    /// Whether it shall go on.
    private enum Question {
        /// Nobody was asked, or the AI knows the answer.
        case none
        /// They have said nothing since.
        case open
        /// They have, and the AI has not worked on that yet.
        case answered
    }

    /// Since they have said something last.
    private var steps = 0
    /// What Eyeline has watched for the AI is ready, and nobody has said anything. That may take as long as it takes.
    private var isOff = false
    private var asked = Question.none

    /// They have said something, and it begins anew.
    mutating func heard() {
        (steps, isOff) = (0, false)
        if asked == .open { asked = .answered }
    }

    /// They have said yes or no to something that the AI wanted to do, so they are there.
    mutating func answered() { steps = 0 }

    /// The person or the eye has stopped the AI. To the question that is a no. But after an answer the eye only takes back what was not
    /// their whole sentence, and the question is open again.
    mutating func interrupted() { (steps, asked) = (0, asked == .answered ? .open : .none) }

    /// It goes on with something that was watched for it. But an order that was stopped must not go on for ever with that.
    mutating func letsGo() { isOff = !isAsking }

    /// The AI was asked once more.
    mutating func step() {
        if !isOff { steps += 1 }
        if asked == .answered { asked = .none }
    }

    /// Whether to ask them now, when a step is over. `isSettled`: they know already that it is done, and the AI only looks whether all
    /// is well. A question would be odd then, but it must not look for ever either.
    func isDue(isSettled: Bool = false) -> Bool { !isOff && steps >= (isSettled ? 2 * Self.most : Self.most) }

    /// What they are asked.
    mutating func question() -> String {
        defer { (steps, asked) = (0, .open) }
        return "I have taken \(steps) steps on this. Shall I go on?"
    }

    /// They were asked, and the AI does not know their answer yet.
    var isAsking: Bool { asked != .none }

    /// What goes before their next words.
    var before: String { isAsking ? Self.stopped : "" }

    /// What goes before something that is ready, when nobody has said anything.
    var beforeNews: String { asked == .open ? Self.unanswered : "" }
}
