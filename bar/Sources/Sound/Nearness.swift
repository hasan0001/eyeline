/// Tells the person at the microphone from a film or from others in the room, by how loud they arrive there. It learns that
/// from the sentences that were for Eyeline and those that were not. In doubt it is the person: they lean back, and whisper.
struct Nearness {
    private var person: [Float] = [], others: [Float] = []
    /// So many far ones came one after the other. Perhaps the microphone is another one now.
    private var refused = 0

    private static let remembered = 20

    /// `loudness` in decibels.
    mutating func learn(_ loudness: Float, isPerson: Bool) {
        if isPerson {
            person = (person + [loudness]).suffix(Self.remembered)
            refused = 0
        } else {
            others = (others + [loudness]).suffix(Self.remembered)
        }
    }

    /// Quieter than this is somebody else. Nil: nobody knows yet.
    var limit: Float? {
        guard person.count >= 4 else { return nil }
        let sorted = person.sorted(), usual = sorted[sorted.count / 2], quiet = sorted[sorted.count / 10]
        let far = others.sorted()
        // Between both, but never where the person has been.
        let between = far.count >= 2 ? (usual + far[far.count / 2]) / 2 : -.infinity
        return min(max(between, usual - 18), quiet - 2)
    }

    func isFar(_ loudness: Float) -> Bool { limit.map { loudness < $0 } ?? false }

    /// A far one was not listened to. After some in a row everything begins anew, so that nobody has to shout.
    mutating func refuse() {
        refused += 1
        if refused >= 6 { self = Nearness() }
    }
}
