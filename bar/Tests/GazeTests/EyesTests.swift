import CoreGraphics
import Foundation
import simd
import Testing
@testable import Gaze

@Test func theMarkRestsWhileTheEyesRest() {
    var dice = Dice(), steady = Steady(), places: [SIMD2<Double>] = []
    for step in 0..<90 {
        places.append(steady.see([0.5 + dice.noise(0.02), 0.5 + dice.noise(0.02)], at: Double(step) / 30))
    }
    let end = places.suffix(45), middle = end.reduce(.zero, +) / 45
    let shake = (end.map { simd_length_squared($0 - middle) }.reduce(0, +) / 45).squareRoot()
    #expect(shake < 0.012, "\(shake), and 0.028 without it")
}

@Test func theMarkFollowsAJumpWithinAQuarterOfASecond() {
    var steady = Steady()
    for step in 0..<30 { _ = steady.see([0.2, 0.2], at: Double(step) / 30) }
    var place = SIMD2<Double>.zero
    for step in 30..<38 { place = steady.see([0.8, 0.7], at: Double(step) / 30) }
    #expect(simd_length(place - [0.8, 0.7]) < 0.08, "\(place)")
}

@Test func aWrongFindForAMomentDoesNotMoveTheMark() {
    var steady = Steady()
    for step in 0..<60 {
        let place = steady.see([(30..<32).contains(step) ? 0.8 : 0.4, 0.5], at: Double(step) / 30)
        #expect(abs(place.x - 0.4) < 1e-9, "\(place) at \(step)")
    }
}

/// The eyes are shut for so long, and 30 pictures a second are looked at.
private func news(shut: Double, open: Double = 0.3, closed: Double? = 0.1, shutTo: Double = 0.1) -> [Blink.News] {
    var blink = Blink(open: open, closed: closed), news: [Blink.News] = []
    for step in 0..<120 {
        let time = Double(step) / 30
        if let one = blink.see((1..<(1 + shut)).contains(time) ? shutTo : open, at: time) { news.append(one) }
    }
    return news
}

@Test func onlyALongBlinkIsAClick() {
    #expect(news(shut: 0.1) == [])
    #expect(news(shut: 0.3) == [], "a slow blink")
    #expect(news(shut: 0.6) == [.armed, .click])
    #expect(news(shut: 1.2) == [.armed, .click])
    #expect(news(shut: 2.5) == [.armed], "they rest their eyes")
}

@Test func lookingDownIsNoBlink() {
    #expect(news(shut: 0.8, shutTo: 0.2) == [])
    #expect(news(shut: 0.8, closed: nil, shutTo: 0.2) == [])
    #expect(news(shut: 0.8, closed: nil) == [.armed, .click], "also when closed eyes were not learnt")
}

/// At the lower edge of the screen their eyes were 0.091 to 0.118 open, usually 0.15, and shut 0.07. That may not click.
@Test func theEyesOfTheFirstRealLessonBlinkOnlyWhenShut() {
    var blink = Blink(open: 0.152, closed: 0.068), time = 0.0
    func see(_ all: [Double]) -> [Blink.News] { all.compactMap { time += 1 / 30; return blink.see($0 / 1000, at: time) } }
    let below = [118.0, 100, 106, 102, 114, 104, 104, 113, 109, 102, 113, 92, 91, 98, 98, 101, 99, 107, 116, 113, 107, 114]
    #expect(see(below + below + below) == [])
    #expect(see((0..<19).map { $0.isMultiple(of: 2) ? 61 : 76 } + [120, 130, 140]) == [.armed, .click])
}

@Test func whoLeavesDoesNotClick() {
    var blink = Blink(open: 0.3, closed: 0.1)
    _ = blink.see(0.1, at: 0)
    _ = blink.see(0.1, at: 0.5)
    blink.forget()
    #expect(blink.see(0.3, at: 0.6) == nil)
    #expect(!blink.isShut)
}

private func target(_ id: Int, _ x: Double, _ y: Double, _ w: Double = 80, _ h: Double = 26) -> Aim.Target {
    .init(id: id, frame: CGRect(x: x - w / 2, y: y - h / 2, width: w, height: h))
}

@Test func theNearestThingIsMarkedAndKept() {
    var aim = Aim()
    let two = [target(1, 200, 100), target(2, 330, 100)]
    #expect(aim.look(at: CGPoint(x: 230, y: 120), two, reach: 80)?.id == 1)
    // A little nearer to the other one: it does not jump at once.
    #expect(aim.look(at: CGPoint(x: 270, y: 120), two, reach: 80)?.id == 1)
    #expect(aim.look(at: CGPoint(x: 320, y: 120), two, reach: 80)?.id == 2)
    #expect(aim.look(at: CGPoint(x: 900, y: 700), two, reach: 80) == nil)
    #expect(aim.chosen == nil)
}

@Test func aClickIsOnlySureWhenNothingElseIsNear() {
    let aim = Aim(), far = [target(1, 200, 100), target(2, 900, 100)], close = [target(1, 200, 100), target(2, 200, 135), target(3, 290, 100)]
    #expect(aim.click(at: CGPoint(x: 220, y: 130), far, reach: 90) == .one(far[0]))
    #expect(aim.click(at: CGPoint(x: 1500, y: 900), far, reach: 90) == .nothing)
    guard case .several(let some) = aim.click(at: CGPoint(x: 205, y: 104), close, reach: 90) else { Issue.record("one of three was taken"); return }
    #expect(some.first?.id == 1 && some.count == 3)
    #expect(aim.click(at: CGPoint(x: 205, y: 104), close, reach: 12) == .one(close[0]), "with a better camera")
}

@Test func aThingOnTopOfALargeOneComesFirst() {
    let page = target(1, 600, 400, 1100, 700), button = target(2, 300, 200)
    var aim = Aim()
    #expect(aim.look(at: CGPoint(x: 310, y: 205), [page, button], reach: 60)?.id == 2)
}
