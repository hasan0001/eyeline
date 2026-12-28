import Testing
@testable import Sound

/// Feeds a turn pieces of 50 ms and collects what it decides, with the second at which it does.
private struct Person {
    var turn = Turn()
    var now = 0.0
    var steps: [(step: Turn.Step, at: Double)] = []

    mutating func hear(_ loudness: Float, for seconds: Double) {
        for _ in 0..<Int((seconds * 20).rounded()) {
            now += 0.05
            let step = turn.hear(loudness, for: 0.05)
            if step != .quiet && step != .speech { steps.append((step, now)) }
            if step == .breath { turn.isSettled = true }
            if step == .over { turn = Turn(after: turn) }
        }
    }

    mutating func speak(_ words: String, for seconds: Double = 1) {
        hear(-20, for: seconds)
        turn.words = words
    }

    /// How long after `end` the turn was over.
    func waited(since end: Double) -> Double? {
        steps.first { $0.step == .over }.map { ($0.at - end) }
    }
}

private func isNear(_ a: Double?, _ b: Double, within: Double = 0.11) -> Bool { a.map { abs($0 - b) < within } ?? false }

@Test(arguments: [
    // Nothing is missing.
    ("Open the second clip.", 0.6), ("What is this?", 0.6), ("Stop!", 0.6), ("Go back", 0.6),
    // It could be all.
    ("The second one", 1.2), ("Tell Ana that I am late.", 1.2),
    // More has to come.
    ("I think the second clip is too long, and", 2.2), ("Take the.", 2.2), ("It fails because...", 2.2), ("So, um,", 2.2),
    ("Open Notes and then", 2.2), ("Scroll down to", 2.2), ("Move it by twenty", 2.2), ("Write to K A", 2.2),
])
func waitsLongerWhenMoreHasToCome(words: String, patience: Double) {
    var person = Person()
    person.hear(-60, for: 1)
    person.speak(words)
    let end = person.now
    person.hear(-60, for: 3)
    #expect(isNear(person.waited(since: end), patience, within: 0.06))
}

/// A key, a chair or a breath after the last word: one piece that is loud, and nobody goes on.
@Test(arguments: [("Open the second clip.", 0.6), ("The second one", 1.2)], [0.2, 0.4, 0.5])
func aClickAfterTheLastWordDoesNotMakeThemWaitAgain(sentence: (words: String, patience: Double), click: Double) {
    var person = Person()
    person.hear(-60, for: 1)
    person.speak(sentence.words)
    let end = person.now
    person.steps = []
    person.hear(-60, for: click)
    person.hear(-20, for: 0.05)
    person.hear(-60, for: 3)
    #expect(isNear(person.waited(since: end), sentence.patience, within: 0.06))
    #expect(person.steps.map(\.step) == [.breath, .pause, .over])
}

@Test func whoeverGoesOnInTheLastMomentIsNotCutOff() {
    var person = Person()
    person.speak("Open the second clip.")
    person.hear(-60, for: 0.55)
    person.speak("Open the second clip and close it.", for: 0.1)
    #expect(person.steps.map(\.step) == [.begin, .breath, .pause, .resume])
}

@Test func aPauseToThinkDoesNotEndTheTurn() {
    var person = Person()
    person.speak("Move the")
    person.hear(-60, for: 1.4)
    person.speak("Move the second clip.")
    person.hear(-60, for: 2)
    #expect(person.steps.map(\.step) == [.begin, .breath, .pause, .resume, .breath, .pause, .over])
}

@Test func aBreathAndAPauseComeEarly() {
    var person = Person()
    person.speak("Tell Ana that I am late")
    let end = person.now
    person.hear(-60, for: 0.3)
    #expect(person.steps.map(\.step) == [.begin, .breath, .pause])
    #expect(isNear(person.steps[1].at - end, 0.15, within: 0.01) && isNear(person.steps[2].at - end, 0.25, within: 0.01))
}

@Test func waitsForTheLastWordsOfASlowRecogniser() {
    var turn = Turn()
    var steps: [Turn.Step] = []
    func hear(_ loudness: Float, _ pieces: Int) { for _ in 0..<pieces { steps.append(turn.hear(loudness, for: 0.05)) } }
    hear(-20, 20)
    turn.words = "Go"
    hear(-60, 17)
    #expect(steps.contains(.breath) && !steps.contains(.pause) && !steps.contains(.over))
    turn.words = "Go back."
    turn.isSettled = true
    hear(-60, 1)
    #expect(steps.last == .over)
}

@Test func endsWhenOnlyTheMusicGoesOn() {
    var person = Person()
    person.speak("Make it louder.")
    let end = person.now
    person.hear(-20, for: 4)
    #expect(isNear(person.waited(since: end), 2.5))
}

@Test func givesUpOnMusicWithoutWords() {
    var person = Person()
    // A beat, so loud and quiet that it never becomes the sound of the person.
    for _ in 0..<60 {
        person.hear(-20, for: 0.2)
        person.hear(-60, for: 0.3)
    }
    #expect(person.steps.contains { $0.step == .over && $0.at < 12 })
}

@Test func getsUsedToAFanAndIgnoresAClick() {
    var person = Person()
    person.hear(-42, for: 12)
    person.steps = []
    person.hear(-42, for: 5)
    person.hear(-15, for: 0.05)
    person.hear(-42, for: 2)
    #expect(person.steps.isEmpty)
    person.hear(-20, for: 0.2)
    #expect(person.steps.map(\.step) == [.begin])
}

@Test func waitsLongerForSomebodyWhoPausesLonger() {
    var pace = Pace()
    for _ in 0..<4 { pace.goesOn(after: 0.9) }
    #expect(pace.patience(0.6) == 0.6, "it knows too little")
    pace.goesOn(after: 0.9)
    #expect(pace.patience(0.6) == 0.6 * 1.7 && isNear(pace.patience(1.2), 1.2, within: 0.001), "never twice as long, never shorter")
    for _ in 0..<30 { pace.goesOn(after: 0.3) }
    #expect(pace.patience(0.6) == 0.6, "they have become quicker")
}

@Test func learnsFromHavingCutSomebodyOff() {
    var person = Person()
    person.hear(-60, for: 1)
    for _ in 0..<6 {
        person.speak("The second one")
        person.hear(-60, for: 1.6)
        person.speak("Go back")
        person.hear(-60, for: 5)
    }
    person.steps = []
    person.speak("The second one")
    let end = person.now
    person.hear(-60, for: 3)
    #expect(isNear(person.waited(since: end), 1.75), "the pause of 1.6 seconds does not end it any more")

    var other = Person()
    for _ in 0..<6 {
        other.speak("Go back")
        other.hear(-60, for: 1.6)
    }
    #expect(other.turn.pace == Pace(), "those were sentences of their own")
}

/// Somebody who thinks while they speak. Each sentence waited two seconds then, also one for which nothing could go wrong.
@Test(arguments: [
    ("I need you to open the garden page.", 1.02), ("The second garden is nicer.", 1.62), ("The second one, and delete the others.", 2.04),
    ("Delete the album.", 2.04), ("I want to see the", 2.2),
])
func whoeverPausesLongWaitsOnlyWhereItMatters(words: String, patience: Double) {
    var person = Person()
    for _ in 0..<8 {
        person.speak("Take the")
        person.hear(-60, for: 2)
    }
    person.speak("Take the first garden.")
    person.hear(-60, for: 4)
    person.steps = []
    person.speak(words)
    let end = person.now
    person.hear(-60, for: 4)
    #expect(isNear(person.waited(since: end), patience, within: 0.06))
}

@Test func oneLongPauseAmongAFewSaysNothing() {
    var pace = Pace()
    for pause in [0.3, 1.9, 0.4, 0.5, 0.3, 0.4] { pace.goesOn(after: pause) }
    #expect(pace.patience(1.2) == 1.2)
    pace.goesOn(after: 1.9)
    #expect(isNear(pace.patience(1.2), 2.04, within: 0.001))
}
