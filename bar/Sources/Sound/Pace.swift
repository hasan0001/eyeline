/// Somebody who speaks another language than their own, or thinks while they speak, pauses longer. It learns that from the pauses
/// after which they went on.
struct Pace: Equatable {
    private var pauses: [Double] = []

    mutating func goesOn(after pause: Double) {
        guard pause >= 0.25, pause < 4 else { return }
        pauses = (pauses + [pause]).suffix(30)
    }

    /// As long as nine of ten of their pauses, but never shorter than for anybody, and at most `most` times as long. A single long one
    /// says nothing, also when it knows only a few.
    func patience(_ usual: Double, most: Double = 1.7) -> Double {
        guard pauses.count >= 5 else { return usual }
        let long = pauses.sorted()[min(pauses.count * 9 / 10, pauses.count - 2)] + 0.15
        return min(max(usual, min(long, usual * most)), 2.8)
    }
}
