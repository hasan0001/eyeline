/// Somebody who speaks another language than their own, or thinks while they speak, pauses longer. It learns that from the pauses
/// after which they went on.
struct Pace: Equatable {
    private var pauses: [Double] = []

    mutating func goesOn(after pause: Double) {
        guard pause >= 0.25, pause < 4 else { return }
        pauses = (pauses + [pause]).suffix(30)
    }

    /// As long as nine of ten of their pauses, but never shorter than for anybody, and at most as long again.
    func patience(_ usual: Double) -> Double {
        guard pauses.count >= 5 else { return usual }
        let long = pauses.sorted()[pauses.count * 9 / 10] + 0.15
        return min(max(usual, min(long, usual * 1.7)), 2.8)
    }
}
