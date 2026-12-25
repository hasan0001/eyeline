import Foundation
import simd
import Testing
@testable import Gaze

/// Somebody with a common webcam.
private func sitter() -> Sitter {
    var sitter = Sitter()
    sitter.blinks = 0.25
    return sitter
}

@MainActor private func isDot(_ lesson: Lesson, _ place: SIMD2<Double>) -> Bool {
    if case .dot(place, _) = lesson.page { true } else { false }
}

@MainActor @Test func aLessonTeachesTheEyesInLessThanAMinute() throws {
    var sitter = sitter()
    let lesson = Lesson(aspect: sitter.aspect), time = sitter.take(lesson)
    #expect(time < 45, "\(time) s")
    guard case .done(let verdict, let error) = lesson.page else { Issue.record("\(lesson.page)"); return }
    #expect(verdict == .good, "\(error)")
    let fit = try #require(lesson.fit), closed = try #require(fit.closed)
    #expect(closed < 0.17 && fit.open > 0.25)
    #expect(lesson.seen.learnt.count == 13 * 22 && lesson.seen.checked.count == 4 * 22)
}

@MainActor @Test func itWaitsForSomebodyWhoLooksAway() throws {
    let lesson = Lesson(aspect: 16 / 9)
    lesson.see(nil, at: 0)
    lesson.see(nil, at: 1)
    #expect(lesson.isBlind && lesson.page == .dot(Lesson.dots[0], filled: 0))
    var sitter = sitter()
    let other = Lesson(aspect: sitter.aspect)
    _ = sitter.take(other, away: 5..<12)
    #expect(try #require(other.fit).error < 0.09 && !other.isBlind)
}

@MainActor @Test func whoKeepsTheEyesOpenTeachesNothingAboutBlinks() throws {
    var sitter = sitter()
    sitter.closes = false
    let lesson = Lesson(aspect: sitter.aspect)
    _ = sitter.take(lesson)
    #expect(try #require(lesson.fit).closed == nil)
}

@MainActor @Test func aBadCameraIsToldHonestly() {
    for seed in 0..<10 {
        var sitter = Sitter(seed)
        sitter.noise = 12
        let lesson = Lesson(aspect: sitter.aspect)
        _ = sitter.take(lesson)
        if case .done(.good, let error) = lesson.page { Issue.record("\(error)") }
    }
}

/// Somebody does a lesson, and `open` says how far their eyes are open at each time. Gives when they were told to open them.
@MainActor private final class Watched {
    let lesson: Lesson
    var sitter: Sitter
    private var told: [Double] = [], began = 0.0

    init(_ sitter: Sitter = Sitter()) {
        (self.sitter, lesson) = (sitter, Lesson(aspect: sitter.aspect))
        lesson.onOpen = { [weak self] in self.map { $0.told.append($0.sitter.time - $0.began) } }
    }

    @discardableResult func look(_ seconds: Double, open: (Double) -> Double = { _ in 1 }) -> [Double] {
        (began, told) = (sitter.time, [])
        while sitter.time - began < seconds {
            var at = SIMD2(0.5, 0.5)
            if case .dot(let place, _) = lesson.page { at = place }
            var face = sitter.looks(at: at)
            let share = open(sitter.time - began)
            face.left.open *= share
            face.right.open *= share
            lesson.see(face, at: sitter.time)
        }
        return told
    }

    func look(until page: () -> Bool) { while !page() { look(0.03) } }
}

/// In the first real lesson the eyes were half shut at the start of each dot for checking, and one was over before they opened.
@MainActor @Test func itWaitsUntilTheEyesAreOpenAgain() throws {
    let one = Watched(), lesson = one.lesson
    one.look { lesson.page == .closeEyes }
    let told = one.look(6) { _ in 0.4 }
    #expect(lesson.page == .closeEyes)
    // At once, and then each second: 2.2, 3.2, 4.2 and 5.2.
    #expect(told.count == 4 && abs(told[0] - 2.2) < 0.1 && zip(told, told.dropFirst()).allSatisfy { abs($1 - $0 - 1) < 0.1 }, "\(told)")
    // They open slowly.
    #expect(one.look(1) { min(0.4 + $0, 1) }.count <= 1 && isDot(lesson, Lesson.checks[0]), "\(lesson.page)")
    #expect(abs(try #require(lesson.fit?.closed) - 0.12) < 0.015)
}

/// Some face models lose a face with closed eyes. Nobody can read then that it waits.
@MainActor @Test func closedEyesThatAreNotFoundDoNotStopIt() {
    let one = Watched(), lesson = one.lesson
    one.look { lesson.page == .closeEyes }
    var told = 0
    lesson.onOpen = { told += 1 }
    for _ in 0..<90 {
        _ = one.sitter.looks(at: [0.5, 0.5], shut: 1)
        lesson.see(nil, at: one.sitter.time)
    }
    #expect(told == 1, "in three seconds")
    one.look(0.5)
    #expect(isDot(lesson, Lesson.checks[0]) && lesson.fit != nil && lesson.fit?.closed == nil)
}

@MainActor @Test func halfShutEyesFillNoDot() {
    let one = Watched(), lesson = one.lesson
    one.look { isDot(lesson, Lesson.dots[1]) }
    one.look(2) { _ in 0.55 }
    #expect(lesson.page == .dot(Lesson.dots[1], filled: 0))
    one.look(1)
    #expect(isDot(lesson, Lesson.dots[2]))
}

@MainActor @Test func whoSquintsLaterIsNotWaitedForAllDay() {
    let one = Watched(), lesson = one.lesson
    one.look { lesson.page == .closeEyes }
    one.look(2.5) { _ in 0.4 }
    // Less than before, but not shut.
    one.look(25) { _ in 0.66 }
    #expect(lesson.isOver, "\(lesson.page)")
}

/// Eyes get narrower by themselves when they look down, and that must count.
@Test func lookingDownIsNotHalfShut() {
    // As in the first real lesson.
    for (open, down) in [(0.092, 0.92), (0.104, 0.71), (0.17, 0.08)] { #expect(GazeFit.isOpen(open, usually: 0.15, down: down)) }
    for (half, down) in [(0.09, 0.18), (0.09, 0.4), (0.08, 0.6), (0.07, 0.84)] { #expect(!GazeFit.isOpen(half, usually: 0.15, down: down)) }
}

@MainActor @Test func whoTurnsTheHeadIsToldAgainAndHasTimeToRead() {
    func read(_ turns: Double) -> [Double] {
        var sitter = sitter(), read: [Double] = []
        sitter.turns = turns
        let one = Watched(sitter), lesson = one.lesson
        while !lesson.isOver {
            let before = one.sitter.time
            one.look { !lesson.saysToKeepStill }
            if one.sitter.time > before { read.append(one.sitter.time - before) }
            one.look(0.03)
        }
        return read
    }
    let still = read(0.05), turned = read(0.9)
    #expect(still.count == 1 && still[0] > 2.4, "at the first dot: \(still)")
    #expect(turned.count == 3 && turned.allSatisfy { $0 > 2.4 }, "\(turned)")
}

/// Whatever the head does. And nobody may be told that it is good, and then click beside.
@MainActor @Test func itWorksWithAStillHeadAndWithOneThatMoves() {
    var good = 0, wrong = 0
    for (name, learns, checks, later) in ways {
        let all = (0..<15).compactMap { learnt($0, learns: learns, checks: checks, later: later) }
        let check = middle(all.map(\.check)), beside = middle(all.map(\.later))
        #expect(check < (learns == checks ? 0.07 : 0.14), "\(name): \(check) in the check")
        #expect(beside < (abs(checks - later) < 0.5 ? 0.08 : 0.14), "\(name): \(beside) later")
        // Who was asked to keep the head still, did, and turns it all the way later, does not count here.
        guard later < 0.5 else { continue }
        good += all.count { $0.verdict == .good }
        wrong += all.count(where: \.isWronglyGood)
    }
    #expect(good >= 35 && wrong <= 1, "\(wrong) of \(good)")
}

@MainActor private func learnt(_ sitter: inout Sitter) throws -> Gaze {
    let lesson = Lesson(aspect: sitter.aspect)
    _ = sitter.take(lesson)
    let gaze = Gaze(fit: try #require(lesson.fit))
    gaze.pretend()
    return gaze
}

@MainActor @Test func aLongBlinkClicksWhereTheyLookedBefore() throws {
    var sitter = Sitter(), clicks: [SIMD2<Double>] = [], armed = 0
    let gaze = try learnt(&sitter), began = sitter.time
    gaze.onClick = { clicks.append($0) }
    gaze.onArmed = { armed += 1 }
    for step in 0..<120 { gaze.see(sitter.looks(at: [0.7, 0.3], shut: (60..<78).contains(step) ? 1 : 0), at: sitter.time - began) }
    #expect(armed == 1 && clicks.count == 1)
    #expect(simd_length(try #require(clicks.first) - [0.7, 0.3]) < 0.09, "\(clicks)")
}

@MainActor @Test func withoutAFaceNothingIsKnown() throws {
    var sitter = Sitter()
    let gaze = try learnt(&sitter)
    for step in 0..<30 { gaze.see(sitter.looks(at: [0.5, 0.5]), at: Double(step) / 30) }
    #expect(gaze.place != nil && gaze.state == .sees)
    gaze.see(nil, at: 1.1)
    #expect(gaze.place != nil, "one picture is nothing")
    gaze.see(nil, at: 1.6)
    #expect(gaze.place == nil && gaze.state == .blind)
}

@MainActor @Test func theTestsNeverSwitchTheCameraOn() throws {
    var sitter = Sitter()
    #expect(try !learnt(&sitter).isOn)
}
