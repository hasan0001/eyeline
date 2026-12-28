/// Which of the messages to Claude Code are still being answered. After an interruption, what is left of the old answer
/// can come later than the next message goes out, and must not be taken for the answer to that one.
struct Turns {
    /// Claude Code says something, asked or not.
    var isRunning = false
    private var open: Set<String> = []
    /// Interrupted, and not yet over.
    private var stale: Set<String> = []
    /// An answer of its own accord was interrupted.
    private var isOwnStale = false
    /// It says when it begins and ends with a message. Versions that do not cannot be asked early.
    private var isClear = false

    var isStale: Bool { !stale.isEmpty || isOwnStale }
    /// There is an answer that can end.
    var areThere: Bool { isRunning || !open.isEmpty || isStale }
    /// Nobody has said anything, and what it answers was ready in the background.
    var areItsOwn: Bool { open.isEmpty }
    /// Nothing that an interruption could hit.
    var areOver: Bool { isClear && open.isEmpty && !isRunning && !isStale }

    /// It says that it has got a message, as soon as it has.
    var areTold: Bool { isClear }

    mutating func tell(_ message: String) { open.insert(message) }

    /// A task in the background has ended. What came of it is told next.
    mutating func expectMore() { if isClear { isRunning = true } }

    mutating func interrupt() {
        guard isClear else { return open = [] }
        stale.formUnion(open)
        isOwnStale = isRunning && open.isEmpty
        open = []
    }

    /// Whatever is still said of these answers is for nobody: the next message has taken their place.
    mutating func letGo() { interrupt() }

    /// `state`: "queued", "started", "completed" or "cancelled".
    mutating func follow(_ message: String, _ state: String) {
        isClear = true
        switch state {
        case "completed", "cancelled":
            open.remove(message)
            stale.remove(message)
        case "started" where open.contains(message):
            // It takes one after the other, so those before are over.
            stale = []
            isOwnStale = false
        default: break
        }
    }

    /// An answer has ended. True when it was an interrupted one.
    mutating func end() -> Bool {
        defer {
            isRunning = false
            isOwnStale = false
            if !isClear { open = [] }
        }
        return isStale
    }
}
