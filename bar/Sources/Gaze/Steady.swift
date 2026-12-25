import Foundation
import simd

/// Holds the place still while the eyes rest, and follows at once when they jump.
///
/// The eyes tremble, the webcam adds its own noise, and now and then an iris is found in the wrong place. So it takes the middle
/// one of the last few places, and then the "1 euro" filter: the slower it moves, the more it is smoothed.
struct Steady {
    /// In turns per second, and how much faster it follows with speed.
    var rest = 0.7, follow = 6.0
    /// Five pictures of a good webcam. Half of it is how much later it follows.
    static let glance = 0.15
    private var lately: [(time: Double, place: SIMD2<Double>)] = []
    private var last: (time: Double, place: SIMD2<Double>, speed: SIMD2<Double>)?

    mutating func see(_ place: SIMD2<Double>, at time: Double) -> SIMD2<Double> {
        lately = lately.filter { (0..<Self.glance).contains(time - $0.time) } + [(time, place)]
        let place = SIMD2(GazeFit.middle(lately.map(\.place.x)), GazeFit.middle(lately.map(\.place.y)))
        guard let last, time > last.time, time - last.time < 0.5 else {
            self.last = (time, place, .zero)
            return place
        }
        let gone = time - last.time
        func share(_ turns: Double) -> Double { 1 / (1 + 1 / (2 * .pi * turns * gone)) }
        let speed = last.speed + share(1.5) * ((place - last.place) / gone - last.speed)
        let new = last.place + share(rest + follow * simd_length(speed)) * (place - last.place)
        self.last = (time, new, speed)
        return new
    }

    mutating func forget() { (lately, last) = ([], nil) }
}

/// Tells a blink that is meant from the ones that everybody does all the time.
///
/// Those take 0.1 to 0.3 s. Who closes both eyes for about half a second means it, and who closes them for longer rests.
struct Blink: Equatable {
    static let meant = 0.4...1.4

    enum News: Equatable {
        /// They have been closed for long enough. It counts as soon as they open.
        case armed
        /// It was meant.
        case click
    }

    /// Between open and closed, so that it does not flicker.
    private let shuts: Double, opens: Double
    private var since: Double?
    private var isArmed = false
    /// The eyes are shut, or have only just been. What a reading says about the place is wrong then.
    private(set) var isShut = false

    /// `closed`: nil when that was not learnt.
    init(open: Double, closed: Double?) {
        let closed = min(closed ?? open * 0.4, open * 0.75)
        // Looking at the bottom of the screen makes the eyes narrower by a third, and that must not click.
        let narrow = max(open * 0.68, (open + closed) / 2)
        shuts = closed + (narrow - closed) * 0.5
        opens = closed + (narrow - closed) * 0.65
    }

    mutating func see(_ open: Double, at time: Double) -> News? {
        guard let since else {
            isShut = open < shuts
            if isShut { self.since = time }
            return nil
        }
        let gone = time - since
        if open > opens {
            defer { (self.since, isArmed, isShut) = (nil, false, false) }
            return Self.meant.contains(gone) ? .click : nil
        }
        guard !isArmed, gone >= Self.meant.lowerBound else { return nil }
        isArmed = true
        return .armed
    }

    /// The face is gone.
    mutating func forget() { (since, isArmed, isShut) = (nil, false, false) }
}
