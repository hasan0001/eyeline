/// Turns the sound of one turn into words, on this Mac.
@MainActor protocol Transcript: AnyObject {
    var text: String { get }
    /// `text` is Bengali, in Latin letters.
    var isBengali: Bool { get }
    /// `text` is so short and unclear that it can be a noise.
    var isUnsure: Bool { get }
    /// Asked before it goes to any length to understand something.
    var interest: () -> Interest { get set }
    /// It is finding out which language this is, and `text` comes a moment later.
    var isInDoubt: Bool { get }
    /// All words before the last `flush` are in `text`.
    var isCaughtUp: Bool { get }
    var onText: (() -> Void)? { get set }
    var onTrouble: (() -> Void)? { get set }
    func add(_ piece: Piece)
    /// Asks for the words of a sentence that has paused. It stays open for what follows.
    func flush()
    /// The turn is over. Comes back when `text` is all of it.
    func finish() async
    func cancel()
    /// So much sound it has been given.
    var count: Int { get }
    /// What came after this was somebody else, and what is quieter just before it.
    func cut(to count: Int, quieterThan loudness: Float)
}

extension Transcript {
    var isBengali: Bool { false }
    var isUnsure: Bool { false }
    var isInDoubt: Bool { false }
    var interest: () -> Interest {
        get { { .full } }
        set {}
    }
    var count: Int { 0 }
    func cut(to _: Int, quieterThan _: Float) {}
}
