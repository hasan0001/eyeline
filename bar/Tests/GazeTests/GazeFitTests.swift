import Foundation
import simd
import Testing
@testable import Gaze

private let dots: [SIMD2<Double>] = [
    [0.5, 0.5], [0.06, 0.08], [0.94, 0.08], [0.94, 0.92], [0.06, 0.92], [0.5, 0.08], [0.94, 0.5], [0.5, 0.92], [0.06, 0.5],
    [0.28, 0.29], [0.72, 0.29], [0.72, 0.71], [0.28, 0.71],
]
private let others: [SIMD2<Double>] = [[0.2, 0.2], [0.8, 0.35], [0.35, 0.8], [0.62, 0.6]]

private func learn(_ sitter: inout Sitter) -> GazeFit {
    GazeFit.learn(sitter.setUp(dots), aspect: sitter.aspect)!
}

/// How far beside places that were not learnt, in heights of the screen.
private func miss(_ fit: GazeFit, _ sitter: inout Sitter) -> Double {
    others.map { place in
        // Not what it sees in a blink.
        let seen = sitter.setUp([place]).map(\.reading).filter { GazeFit.isOpen($0.open, usually: fit.open, down: place.y) }.map(fit.place)
        return simd_length((SIMD2(middle(seen.map(\.x)), middle(seen.map(\.y))) - place) * [sitter.aspect, 1])
    }.reduce(0, +) / Double(others.count)
}

/// Of twenty people, in the middle.
private func usualMiss(_ learns: (inout Sitter) -> Void, later: (inout Sitter) -> Void = { _ in }) -> Double {
    middle((0..<20).map { seed in
        var sitter = Sitter(seed)
        learns(&sitter)
        let fit = learn(&sitter)
        later(&sitter)
        return miss(fit, &sitter)
    })
}

@Test func itLearnsWhereSomebodyLooks() {
    var sitter = Sitter()
    let fit = learn(&sitter), miss = miss(fit, &sitter)
    // On a screen of 30 cm height this is 1.5 cm.
    #expect(miss < 0.05, "\(miss)")
    #expect(fit.error < 0.08, "\(fit.error)")
}

/// Somebody did that in the first real lesson: the head went to each dot, and later only the eyes moved. It was half of the
/// screen beside.
@Test func whoTurnsTheHeadWhileLearningCanKeepItStillLater() {
    let miss = usualMiss { $0.turns = 0.9 } later: { $0.turns = 0 }
    #expect(miss < 0.13, "\(miss)")
}

@Test func whoKeepsTheHeadStillWhileLearningCanMoveItLater() {
    let little = usualMiss { $0.turns = 0 } later: { $0.turns = 0.3 }, much = usualMiss { $0.turns = 0 } later: { $0.turns = 0.9 }
    #expect(little < 0.08 && much < 0.14, "\(little) \(much)")
}

@Test func anIrisInTheWrongPlaceDoesLittleHarm() {
    let without = usualMiss { $0.wrong = 0 }, with = usualMiss { $0.wrong = 0.15 }
    #expect(with < without + 0.03, "\(without) without, \(with) with")
    // One picture, long after the lesson: the left iris jumps by an eighth of the eye, which is a third of the screen.
    var sitter = Sitter()
    sitter.noise = 0.3
    let fit = learn(&sitter), seen = sitter.setUp([[0.4, 0.6]], pictures: 1)[0].reading
    for beside in [-0.13, 0.13, -0.2] {
        var wrong = seen
        wrong.left.iris.x += beside
        #expect(abs(fit.place(wrong).x - fit.place(seen).x) < 0.05, "\(beside)")
    }
}

@Test func whatItSaysAboutItselfIsHonest() {
    for (noise, careless) in [(0.5, 0.0), (1, 0), (2, 0.03)] {
        let worse = (0..<20).count { seed in
            var sitter = Sitter(seed)
            (sitter.noise, sitter.careless) = (noise, careless)
            let fit = learn(&sitter)
            sitter.careless = 0
            return miss(fit, &sitter) > 1.6 * fit.error + 0.01
        }
        #expect(worse <= 2, "\(worse) of 20 are much further beside than it says, with a noise of \(noise)")
    }
}

/// Their eyes were hardly moved in the lesson, so nobody can know how well it goes when they are.
@Test func whoTurnedTheHeadIsNotToldThatAllIsWell() {
    func says(_ turns: Double) -> Double {
        middle((0..<20).map { seed in
            var sitter = Sitter(seed)
            sitter.turns = turns
            return learn(&sitter).error
        })
    }
    let still = says(0), turned = says(0.9)
    #expect(still < 0.08 && turned > 1.4 * still, "\(still) \(turned)")
}

@Test func blinksWhileLearningDoNoHarm() {
    let miss = usualMiss { $0.blinks = 1 } later: { $0.blinks = 0 }
    #expect(miss < 0.075, "\(miss)")
}

@Test func lookingElsewhereAtOneDotDoesLittleHarm() throws {
    var sitter = Sitter()
    var samples = sitter.setUp(dots)
    // At the lower right they still look at the middle.
    for (at, reading) in zip(samples.indices.filter { samples[$0].dot == [0.94, 0.92] }, samples.prefix(24).map(\.reading)) { samples[at].reading = reading }
    let miss = miss(try #require(GazeFit.learn(samples, aspect: sitter.aspect)), &sitter)
    #expect(miss < 0.08, "\(miss)")
}

/// Some cameras, and OBS, show a mirror.
@Test func aMirroredPictureIsNoProblem() throws {
    func mirrored(_ face: FaceReading) -> FaceReading {
        var face = face
        (face.left, face.right) = (face.right, face.left)
        (face.left.iris.x, face.right.iris.x, face.yaw, face.place.x) = (-face.left.iris.x, -face.right.iris.x, -face.yaw, 1 - face.place.x)
        return face
    }
    var sitter = Sitter()
    sitter.noise = 0
    let samples = sitter.setUp(dots, pictures: 8).map { GazeFit.Sample(dot: $0.dot, reading: mirrored($0.reading)) }
    let fit = try #require(GazeFit.learn(samples, aspect: sitter.aspect)), place = fit.place(mirrored(sitter.setUp([[0.2, 0.3]], pictures: 1)[0].reading))
    #expect(simd_length(place - [0.2, 0.3]) < 0.05, "\(place)")
}

@Test func tooFewDotsTeachNothing() {
    var sitter = Sitter()
    #expect(GazeFit.learn(sitter.setUp(Array(dots.prefix(5))), aspect: 16 / 9) == nil)
    #expect(GazeFit.learn([], aspect: 16 / 9) == nil)
}

@Test func itFollowsWhenThePersonSitsDifferently() {
    var sitter = Sitter()
    sitter.noise = 0
    var fit = learn(&sitter)
    // Everything is a little lower and further left than before.
    func wrong(_ dot: SIMD2<Double>) -> SIMD2<Double> { fit.place(sitter.setUp([dot], pictures: 1)[0].reading) + [-0.06, 0.05] }
    for dot in others + others + others { fit.correct(wrong(dot), dot, trust: 0.4) }
    let left = simd_length(others.map { wrong($0) - $0 }.reduce(.zero, +) / Double(others.count))
    #expect(left < 0.03, "\(left)")
    // One wild correction cannot throw it off the screen.
    fit.correct([0, 0], [9, 9], trust: 1)
    #expect(simd_length(wrong([0.5, 0.5]) - [0.5, 0.5]) < 0.5)
}

@Test func whatWasLearntCanBeKept() throws {
    var sitter = Sitter(3)
    let fit = learn(&sitter), again = try JSONDecoder().decode(GazeFit.self, from: JSONEncoder().encode(fit)), face = sitter.looks(at: [0.3, 0.3])
    #expect(simd_length(again.place(face) - fit.place(face)) < 1e-9)
}

/// What a real person did, as `EYELINE_LESSON` keeps it: `EYELINE_NUMBERS=file swift test --filter aRealLesson`.
@Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_NUMBERS"]?.hasSuffix(".json") == true)) func aRealLesson() throws {
    let file = URL(filePath: ProcessInfo.processInfo.environment["EYELINE_NUMBERS"]!)
    let seen = try JSONDecoder().decode([[GazeFit.Sample]].self, from: Data(contentsOf: file)), fit = try #require(GazeFit.learn(seen[0], aspect: 1.6))
    print("learnt: \(fit.error), with the checks: \(GazeFit.learn(seen[0], checked: seen[1], aspect: 1.6)?.error ?? .nan)")
    for dot in Set(seen[1].map(\.dot)) {
        let all = seen[1].filter { $0.dot == dot }, open = all.filter { GazeFit.isOpen($0.reading.open, usually: middle(seen[0].map(\.reading.open)), down: dot.y) }
        let places = open.map { fit.place($0.reading) }
        print("\(dot): \(open.count) of \(all.count) with open eyes, at \(middle(places.map(\.x))) \(middle(places.map(\.y)))")
    }
}
