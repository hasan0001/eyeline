/// With the model of `OwnEar`. It hears the whole turn again each time, so a word can still become better with those after it.
@MainActor final class OwnTranscript: Transcript {
    private(set) var text = ""
    private(set) var isBengali = false
    private(set) var isUnsure = false
    var interest: () -> Interest = { .full }
    private(set) var isCaughtUp = false
    var onText: (() -> Void)?
    var onTrouble: (() -> Void)?

    private let ear: OwnEar
    private var reading: Task<Void, Never>?
    /// What was said before `sound`, and stays as it is.
    private var before = ""
    private var sound: [Float] = []
    private var loudness: [Float] = []
    /// So much of `sound` has been read, has to be read, and was there at the last `flush`.
    private var read = 0, wanted = 0, spoken = Int.max
    /// So much has gone from the beginning of `sound`.
    private var forgotten = 0

    /// New words while somebody speaks, this often.
    private static let step = 9_600
    /// A part this long is not heard again after a breath, and none can be longer than the model takes.
    private static let long = 144_000, longest = Parakeet.longest - 9_600

    init(_ ear: OwnEar) { self.ear = ear }

    func add(_ piece: Piece) {
        sound += piece.samples
        loudness.append(piece.loudness)
        if sound.count - read >= Self.step { want() }
    }

    func flush() {
        isCaughtUp = false
        spoken = sound.count
        want()
    }

    func finish() async {
        if read < sound.count { flush() }
        await reading?.value
    }

    func cancel() {
        onText = nil
        onTrouble = nil
        reading?.cancel()
    }

    /// Without any words it is also worth a moment more.
    var isInDoubt: Bool { reading != nil && (ear.isInDoubt || text.isEmpty) }
    var count: Int { forgotten + sound.count }

    func cut(to count: Int, quieterThan limit: Float) {
        var pieces = min((count - forgotten) / Slicer.size, loudness.count)
        // Three pieces more, for the end of the last word.
        while pieces > 3, loudness[pieces - 4..<pieces].allSatisfy({ $0 < limit }) { pieces -= 1 }
        let keep = pieces * Slicer.size
        guard keep > 0, keep < sound.count else { return }
        sound.removeLast(sound.count - keep)
        loudness.removeLast(loudness.count - keep / Slicer.size)
        // Its words may have been read already.
        if read > keep { read = 0 }
        if spoken != .max { spoken = min(spoken, keep) }
        want()
    }

    private func want() {
        wanted = sound.count
        if reading == nil { reading = Task { await write() } }
    }

    private func write() async {
        defer { reading = nil }
        while read < wanted, !Task.isCancelled {
            let isTooLong = sound.count > Self.longest
            let count = isTooLong ? quietest() : sound.count
            guard let words = await ear.read(Array(sound[..<count]), isWhole: count == spoken || isTooLong, interest: interest()) else {
                onTrouble?()
                return
            }
            guard !Task.isCancelled else { return }
            // Somebody else has been cut off meanwhile.
            guard count <= sound.count else { continue }
            text = [before, words.text].filter { !$0.isEmpty }.joined(separator: " ")
            isBengali = words.isBengali || (words.text.isEmpty && isBengali)
            isUnsure = words.isUnsure && before.isEmpty
            read = count
            if read >= spoken { isCaughtUp = true }
            if isTooLong || (read == spoken && read > Self.long) { forget(count) }
            onText?()
        }
    }

    /// The best place to cut in the last four seconds of what the model can take.
    private func quietest() -> Int {
        let last = Self.longest / Slicer.size
        return (last - 80..<last).min { loudness[$0] < loudness[$1] }! * Slicer.size
    }

    private func forget(_ count: Int) {
        before = text
        sound.removeFirst(count)
        loudness.removeFirst(count / Slicer.size)
        read = 0
        forgotten += count
        wanted = max(wanted - count, 0)
        if spoken != .max { spoken = max(spoken - count, 0) }
    }
}
