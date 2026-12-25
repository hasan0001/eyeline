import Foundation
import simd
import Testing
@testable import Gaze

/// How they look at the dots, at those for checking, and later: the share of the way that the head does.
let ways: [(name: String, learns: Double, checks: Double, later: Double)] = [
    ("still, still", 0.03, 0.03, 0.03), ("still, later a little", 0.03, 0.03, 0.3), ("a little, a little", 0.3, 0.3, 0.3),
    ("turned, checked still", 0.9, 0.03, 0.03), ("turned, later still", 0.9, 0.9, 0.03), ("turned, later a little", 0.9, 0.9, 0.3),
    ("still, later turned", 0.03, 0.03, 0.9),
]

func middle(_ values: [Double]) -> Double { values.isEmpty ? .nan : values.sorted()[values.count / 2] }

struct Taken {
    /// How far it was beside at the dots for checking, how far it says it is, and how far it is later.
    let check: Double, says: Double, later: Double, verdict: Lesson.Verdict
    var isWronglyGood: Bool { verdict == .good && later > 0.13 }
}

/// How far beside it is after the lesson, at places that were never learnt, when they look for a second at each.
private func beside(_ sitter: inout Sitter, _ fit: GazeFit) -> Double {
    var steady = Steady(), misses: [Double] = []
    for _ in 0..<12 {
        let place = SIMD2(sitter.dice.between(0.04, 0.96), sitter.dice.between(0.04, 0.96))
        for picture in 0..<36 {
            let face = sitter.looks(at: place)
            guard GazeFit.isOpen(face.open, usually: fit.open, down: 0.5) else { continue }
            let at = steady.see(fit.place(face), at: sitter.time)
            if picture >= 18 { misses.append(simd_length((at - place) * [sitter.aspect, 1])) }
        }
    }
    return middle(misses)
}

@MainActor func learnt(_ seed: Int, learns: Double, checks: Double, later: Double, careless: Double = 0) -> Taken? {
    var sitter = Sitter(seed)
    (sitter.turns, sitter.turnsLater, sitter.careless, sitter.hears) = (learns, checks, careless, 0.7)
    let lesson = Lesson(aspect: sitter.aspect)
    _ = sitter.take(lesson)
    guard case .done(let verdict, let error) = lesson.page, let fit = lesson.fit, let first = GazeFit.learn(lesson.seen.learnt, aspect: sitter.aspect) else { return nil }
    // Learnt from the others only, in the middle of the four.
    let misses = Lesson.checks.map { dot in
        let places = lesson.seen.checked.filter { $0.dot == dot }.map { first.place($0.reading) }
        return simd_length((SIMD2(middle(places.map(\.x)), middle(places.map(\.y))) - dot) * [sitter.aspect, 1])
    }
    (sitter.turns, sitter.careless) = (later, 0)
    sitter.sitsDifferently(0.7)
    return Taken(check: middle(misses), says: error, later: beside(&sitter, fit), verdict: verdict)
}

/// For whoever works on this: `EYELINE_NUMBERS=1 swift test --filter howWell`.
@MainActor @Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_NUMBERS"] == "1")) func howWell() {
    let n = { (value: Double) in String(format: "%.3f", value) }
    for careless in [0, 0.05, 0.1] {
        print("they look \(careless) heights beside the dots: check, says, later, later for one in five")
        for (name, learns, checks, later) in ways {
            let all = (0..<100).compactMap { learnt($0, learns: learns, checks: checks, later: later, careless: careless) }
            let count = { (verdict: Lesson.Verdict) in all.count { $0.verdict == verdict } }
            print(
                name.padding(toLength: 22, withPad: " ", startingAt: 0), n(middle(all.map(\.check))), n(middle(all.map(\.says))), n(middle(all.map(\.later))),
                n(all.map(\.later).sorted()[all.count * 4 / 5]), " good", count(.good), "rough", count(.rough), "poor", count(.poor),
                " good, but more than 0.13:", all.count(where: \.isWronglyGood))
        }
    }
}
