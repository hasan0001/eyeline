/// Whether the one who speaks now is the owner, from looks at their voice. The longer the piece, the surer a look: with 1.2
/// seconds, the right voice mostly gets 0.3 to 0.8, and another one less than 0.3.
struct Whose: Equatable {
    enum Answer { case unknown, owner, other }

    private(set) var answer = Answer.unknown
    /// It was the owner at some time, whoever goes on now.
    private(set) var wasOwner = false
    /// The likest look so far.
    private(set) var best: Float = -1
    private var against = 0.0

    init(isOther: Bool = false) { answer = isOther ? .other : .unknown }

    /// Below this it is somebody else.
    static let other: Float = 0.18
    private static func owner(_ seconds: Double) -> Float { seconds < 0.85 ? 0.25 : 0.3 }

    mutating func look(_ likeness: Float, seconds: Double) {
        best = max(best, likeness)
        if likeness >= Self.owner(seconds) {
            (answer, against, wasOwner) = (.owner, 0, true)
        } else if likeness < Self.other {
            against += seconds < 0.85 ? 0.5 : 1
            // The owner is not given up as quickly: a cough, or a word at the same time.
            if against >= (answer == .owner ? 2 : 1.5) { answer = .other }
        } else {
            against = max(against - 0.5, 0)
        }
    }

    /// They have called Eyeline by its name, or their voice cannot be looked at.
    mutating func trust() { (answer, wasOwner) = (.owner, true) }

    /// A sentence is over that was too short to be sure. `isAsLoud`: as the owner usually is.
    func mayBeOwner(isAsLoud: Bool) -> Bool { wasOwner || (answer == .unknown && best >= (isAsLoud ? 0.12 : 0.22)) }
}
