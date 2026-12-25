import Foundation
import simd
@testable import Gaze

/// Always the same dice, so that a test does not fail by chance.
struct Dice: RandomNumberGenerator {
    var state: UInt64 = 42
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
    mutating func between(_ low: Double, _ high: Double) -> Double { Double.random(in: low..<high, using: &self) }
    /// Around zero, most within `wide`.
    mutating func noise(_ wide: Double) -> Double {
        let (a, b) = (Double.random(in: 1e-9..<1, using: &self), Double.random(in: 0..<1, using: &self))
        return wide * (-2 * log(a)).squareRoot() * cos(2 * .pi * b)
    }
}

/// An eye as a webcam shows it: soft, grainy, with the upper lid over the iris.
struct DrawnEye {
    var centre: SIMD2<Double>, radius = 9.5, width = 50.0, dark = 60.0, white = 175.0, grain = 4.0
    var glint = true, pupil = true

    static let size = 120

    func pixels(_ dice: inout Dice) -> [UInt8] {
        var out = [UInt8](repeating: 0, count: Self.size * Self.size)
        let middle = Double(Self.size) / 2
        for y in 0..<Self.size {
            for x in 0..<Self.size {
                var sum = 0.0
                for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] { sum += light(Double(x) + dx, Double(y) + dy, middle) }
                out[y * Self.size + x] = UInt8(min(max(sum / 4 + dice.noise(grain), 0), 255))
            }
        }
        return out
    }

    private func light(_ x: Double, _ y: Double, _ middle: Double) -> Double {
        let across = (x - middle) / (width / 2)
        guard abs(across) < 1 else { return 150 }
        let bow = 1 - across * across
        if y < middle - 7 * bow || y > middle + 8 * bow { return 150 }
        let at = hypot(x - centre.x - 0.5, y - centre.y - 0.5)
        if glint, hypot(x - centre.x - 3, y - centre.y + 2) < 1.6 { return 240 }
        if pupil, at < radius * 0.4 { return 25 }
        // The edge is about two pixels soft.
        let edge = min(max((at - radius) / 2 + 0.5, 0), 1)
        return dark + (white - dark) * edge
    }

    func found(_ dice: inout Dice, near: SIMD2<Double>? = nil, radius: Double? = nil) -> Iris? {
        let pixels = pixels(&dice)
        return pixels.withUnsafeBufferPointer {
            Iris.find(in: Grey(bytes: $0.baseAddress!, width: Self.size, height: Self.size, row: Self.size),
                      near: near ?? centre.rounded(.toNearestOrAwayFromZero), eye: width, radius: radius)
        }
    }
}

/// Somebody in front of a webcam, as far as the eyes show where they look. No real person: how strongly each fault shows is
/// assumed, and the noise of a picture is as in the first lesson that a real one took, on 25 December 2026. The same as
/// `app/gaze/src/reading/sitter.rs`.
///
/// Lengths are in centimetres. Across is to the right in the picture, which is to their left, and down is down.
struct Sitter {
    var dice: Dice
    var time = 0.0
    var aspect = 16.0 / 9
    /// How much of the way to a place the head does. The eyes do the rest.
    var turns = 0.0
    /// The same after they have closed their eyes in the lesson.
    var turnsLater = 0.0
    /// How often one iris is found in the wrong place, for each picture, and how often they blink, for each second.
    var wrong = 0.0, blinks = 0.0
    /// How far they look beside the place, in heights of the screen.
    var careless = 0.0
    /// 1: as in the real lesson.
    var noise = 0.7
    /// They hear the sound that lets them open their eyes, 0 to 1.
    var hears = 1.0
    var closes = true
    private var high = 30.0, camera = 1.0, lens = 0.8
    private var eyes: SIMD3<Double> = [0, 8, 57], lean = SIMD2<Double>.zero
    /// How far each iris goes with the eye, and where it is when the eye looks straight ahead: left and right.
    private var gain: [SIMD2<Double>] = [.one, .one], rest: [SIMD2<Double>] = [[-0.02, -0.03], [0.02, -0.03]]
    /// How much of a turn of the head shows in the irises.
    private var front: SIMD2<Double> = [0.1, 0.1], side = 0.0
    /// What the face finder makes of the turn of the head.
    private var says = SIMD2<Double>.one, off: SIMD2<Double> = [0, 0.1], bend = 0.0
    private var open = 0.3, lids = 0.8, weak = 0

    // From here on: what they do at the moment.
    private var target: SIMD2<Double> = [0.5, 0.5], looks: SIMD2<Double> = [0.5, 0.5], gaze: SIMD2<Double> = [0.5, 0.5]
    private var since = 0.0, sway = SIMD2<Double>.zero, head = SIMD2<Double>.zero
    private var slow = [Double](repeating: 0, count: 7)
    private var blink: (since: Double, long: Double)?
    private var lost: (side: Int, beside: Double, until: Double)?
    private var shut = 0.0

    private static let picture = 1.0 / 30

    /// Without any fault but the noise of a common webcam.
    init() {
        dice = Dice()
        head = way(to: [0.5, 0.45], from: eyes)
    }

    /// Somebody else for each number, with all the faults that people and webcams have.
    init(_ number: Int) {
        var d = Dice(state: UInt64(number) * 7919 + 1)
        high = d.between(19, 34)
        eyes = [d.noise(3), high * 0.3 + 2 + d.noise(2.5), min(max(high * d.between(1.6, 2.6), 42), 75)]
        let both = d.noise(0.08), up = d.noise(0.12)
        aspect = [1.6, 16.0 / 9, 1.5][Int(d.between(0, 3))]
        wrong = [0, 0.02, 0.08, 0.2][Int(d.between(0, 4))]
        (blinks, noise) = (d.between(0.15, 0.35), 1)
        (camera, lens) = (d.between(0.5, 4), d.between(0.65, 0.95))
        gain = [0, 1].map { _ in [1 + both + d.noise(0.12), 1 + up + d.noise(0.08)] }
        rest = [0, 1].map { _ in [d.noise(0.02), d.noise(0.025) - 0.03] }
        (front, side) = ([d.between(0, 0.2), d.between(0, 0.2)], d.noise(0.08))
        says = [1 + d.noise(0.12), min(max(0.85 + d.noise(0.2), 0.4), 1.3)]
        (off, bend) = ([d.noise(0.05), 0.1 + d.noise(0.08)], d.noise(0.25))
        (open, lids, weak) = (d.between(0.13, 0.33), d.between(0.7, 1.4), d.between(0, 1) < 0.5 ? 1 : 0)
        dice = d
        head = way(to: [0.5, 0.45], from: eyes)
    }

    /// They lean back, or sit down again. 1 is a common change.
    mutating func sitsDifferently(_ much: Double) {
        eyes += much * SIMD3(dice.noise(1.5), dice.noise(0.9), dice.noise(2))
        lean += much * SIMD2(dice.noise(0.05), dice.noise(0.05))
    }

    /// The direction from the eyes to a place on the screen.
    private func way(to place: SIMD2<Double>, from eyes: SIMD3<Double>) -> SIMD2<Double> {
        let across = (0.5 - place.x) * aspect * high - eyes.x, down = camera + place.y * high - eyes.y
        return [atan2(across, eyes.z), atan2(down, hypot(across, eyes.z))]
    }

    /// The next picture, while they look at a place. `shut`: 1 when they keep their eyes closed.
    mutating func looks(at place: SIMD2<Double>, shut wanted: Double = 0) -> FaceReading {
        time += Self.picture
        if place != target {
            (target, since) = (place, time)
            sway = 0.8 * sway + min(noise, 1) * SIMD2(dice.noise(0.012), dice.noise(0.012))
            looks = place + SIMD2(dice.noise(0.008 * noise + careless), dice.noise(0.008 * noise + careless))
        }
        // It takes them a quarter of a second to jump there, and they do not see it with closed eyes.
        if time - since >= 0.25, shut < 0.7 { gaze = looks }
        let straight = way(to: [0.5, 0.45], from: eyes)
        head += 0.25 * (straight + lean + turns * (way(to: gaze, from: eyes) - straight) + sway - head)
        let turned = head - straight, now = eyes + SIMD3(10 * sin(turned.x), 6 * sin(turned.y), 0)
        let eye = way(to: gaze, from: now) - head, seen = head - SIMD2(atan2(-now.x, now.z), atan2(-now.y, now.z))
        let shut = lids(wanted)
        for (at, wide) in [0.004, 0.004, 0.004, 0.004, 0.03, 0.005, 0.008].enumerated() { slow[at] = 0.946 * slow[at] + dice.noise(wide * 0.32 * noise) }
        func one(_ which: Int, _ dice: inout Dice) -> FaceReading.Eye {
            let hidden = shut > 0.3 ? 0.03 : 0, shows = front + [which == 0 ? side : -side, 0]
            let moved = (gain[which] * 12 / 29 * SIMD2(sin(eye.x), sin(eye.y)) + shows * SIMD2(tan(seen.x), tan(seen.y))) / cos(seen.x)
            let grain = SIMD2(slow[2 * which] + dice.noise((0.011 + hidden) * noise), slow[2 * which + 1] + dice.noise((0.009 + hidden) * noise) + 0.1 * shut)
            let narrow = min(max(1 - lids * (eye.y + 0.5 * turned.y), 0.45), 1.5)
            return .init(iris: moved + rest[which] + grain, open: open * narrow * (1 + slow[4] + dice.noise(0.04 * noise)) * (1 - 0.62 * shut))
        }
        var both = [one(0, &dice), one(1, &dice)]
        if lost == nil, dice.between(0, 1) < wrong {
            // The wrong place lies beside the eye, and is taken for the iris for a picture or for some.
            lost = (dice.between(0, 1) < 0.8 ? weak : 1 - weak, dice.between(0.1, 0.16) * (dice.between(0, 1) < 0.5 ? 1 : -1), time + dice.between(0, 0.2))
        }
        if let one = lost {
            both[one.side].iris.x += one.beside
            if time >= one.until { lost = nil }
        }
        let yaw = says.x * seen.x + off.x + slow[5] + dice.noise(0.01 * noise)
        let pitch = says.y * seen.y + off.y + bend * seen.x * seen.x + slow[6] + dice.noise(0.015 * noise)
        return FaceReading(
            time: time, left: both[0], right: both[1], yaw: yaw, pitch: pitch, roll: dice.noise(0.01),
            place: [0.5 + lens * now.x / now.z, 0.5 + lens * now.y / now.z * 16 / 9 * 0.6],
            span: lens * 6.3 / now.z * cos(seen.x) * (1 + dice.noise(0.008 * noise)))
    }

    /// How far their eyes are shut now: a blink of 0.1 to 0.3 s, or for as long as they want. They do not open at once.
    private mutating func lids(_ wanted: Double) -> Double {
        if blink == nil, dice.between(0, 1) < blinks * Self.picture { blink = (time, dice.between(0.12, 0.28)) }
        shut += min(max(wanted - shut, -0.08), 0.25)
        guard let blink else { return shut }
        if time - blink.since > blink.long + 0.1 { self.blink = nil }
        return max(shut, min(1.3 * exp(-pow((time - blink.since) / (blink.long / 2) - 1, 4)), 1))
    }

    /// They have arrived at each place, and so many pictures are taken there.
    mutating func setUp(_ dots: [SIMD2<Double>], pictures: Int = 24) -> [GazeFit.Sample] {
        dots.flatMap { dot in
            for _ in 0..<20 { _ = looks(at: dot) }
            return (0..<pictures).map { _ in GazeFit.Sample(dot: dot, reading: looks(at: dot)) }
        }
    }

    /// They do what a lesson asks for: how long it took. They close their eyes when they are told to, and open them when they have
    /// heard the sound. `away`: when they are not in the picture.
    @MainActor mutating func take(_ lesson: Lesson, away: Range<Double> = 0..<0) -> Double {
        final class Ear { var sounds = 0 }
        let began = time, ear = Ear()
        var opens: Double?, asked: Double?, target = SIMD2(0.5, 0.5), heard = 0
        lesson.onOpen = { ear.sounds += 1 }
        while !lesson.isOver, time - began < 300 {
            var isShut = false
            if case .dot(let place, _) = lesson.page { target = place } else {
                if asked == nil { asked = time }
                isShut = closes && time - asked! > 0.4 && time < opens ?? .infinity
            }
            let face = looks(at: target, shut: isShut ? 1 : 0)
            lesson.see(away.contains(time - began) ? nil : face, at: time)
            if ear.sounds > heard {
                heard = ear.sounds
                if opens == nil, dice.between(0, 1) < hears { (opens, turns) = (time + dice.between(0.3, 0.7), turnsLater) }
            }
        }
        return time - began
    }
}
