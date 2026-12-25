import Foundation
import simd

/// What Eyeline has learnt about one person's eyes: from a reading of their face to a place on the screen.
///
/// It does not begin with nothing. Where somebody looks is how the head is turned plus how the eyes are turned in it, and how far
/// an eye is turned can be told from its iris. So there are two sums, across and down, and the lesson has to find little more than
/// how many heights of the screen one of them is. Who learns with a still head can move it later, and the other way round.
///
/// These are a few dozen numbers. No picture can be made from them. The same as `app/gaze/src/fit.rs`.
public struct GazeFit: Codable, Sendable, Equatable {
    /// They looked at a dot. `dot` is its place, 0 to 1 from the top left of the screen.
    public struct Sample: Codable, Sendable, Equatable {
        public var dot: SIMD2<Double>
        public var reading: FaceReading
        public init(dot: SIMD2<Double>, reading: FaceReading) { (self.dot, self.reading) = (dot, reading) }
    }

    /// How far their eyes are open when they look at the screen, and when they are closed.
    public var open: Double, closed: Double?
    /// How far beside the place they look at it usually is, in heights of the screen.
    public var error: Double
    /// How many heights the screen is wide.
    private var aspect: Double
    private var usual: Usual
    /// Of the signs, in the lesson.
    private var middle: SIMD4<Double>
    /// Heights to the right of the middle of the screen: a fixed part, and for each of the sum across, the sum down and yaw.
    private var across: SIMD4<Double>
    /// Heights below it: a fixed part, and for each of the sum down, the sum across and pitch.
    private var down: SIMD4<Double>
    /// Added at the end. It follows the person when they sit a little differently than when it was learnt.
    private var shift = SIMD2<Double>.zero

    /// The iris goes round the middle of the eyeball at 12 mm, and an eye is 29 mm wide: so many radians for one width of the eye.
    private static let eye = 2.4
    /// The iris lies a little in front of the corners of the eye, so turning the head moves it too, and a part of that turn is in it
    /// already.
    private static let head = 0.8
    /// How far the lesson may go away from all that, in heights of the screen for a radian. Each is a usual step and no limit.
    private static let trust = (across: SIMD4(3, 5, 0.3, 0.2), down: SIMD4(3, 5, 0.3, 0.4))
    /// People differ more from each other than one lesson may go away from it: so many times.
    private static let people = 1.8

    /// Eyes get narrower by themselves when they look down, and that is no blink: how far they are open there, when it is about 1
    /// in the middle of the screen. `down`: 0 to 1.
    static func opens(_ down: Double) -> Double { 1.15 - 0.35 * down }

    /// Are their eyes open, and not just closing or opening? `usually`: how far they are open in the middle of the screen.
    static func isOpen(_ open: Double, usually: Double, down: Double) -> Bool { open >= 0.7 * usually * opens(down) }

    static func middle(_ values: [Double]) -> Double { values.isEmpty ? 0 : values.sorted()[values.count / 2] }

    /// How they sat in the lesson, and what their irises did.
    private struct Usual: Codable, Sendable, Equatable {
        let left: SIMD2<Double>, right: SIMD2<Double>
        /// When the irises moved differently by more than this, one of them was found in the wrong place.
        let apart: SIMD2<Double>
        let yaw: Double, pitch: Double
        /// As it would be with the face straight to the camera.
        let span: Double

        init(_ readings: [FaceReading]) {
            func of(_ sign: (FaceReading) -> Double) -> Double { GazeFit.middle(readings.map(sign)) }
            let left = SIMD2(of { $0.left.iris.x }, of { $0.left.iris.y }), right = SIMD2(of { $0.right.iris.x }, of { $0.right.iris.y })
            let usually = SIMD2(of { abs($0.left.iris.x - left.x - $0.right.iris.x + right.x) }, of { abs($0.left.iris.y - left.y - $0.right.iris.y + right.y) })
            let yaw = of { $0.yaw }
            (self.left, self.right, self.yaw, pitch) = (left, right, yaw, of { $0.pitch })
            apart = simd_clamp(3.7 * usually, SIMD2(repeating: 0.03), SIMD2(repeating: 0.06))
            span = of { $0.span / cos($0.yaw - yaw) }
        }

        /// The sums across and down, and how the head is turned.
        func signs(_ face: FaceReading) -> SIMD4<Double> {
            let turn = SIMD2(face.yaw - yaw, face.pitch - pitch)
            // Who has moved away from the screen turns less for the same way on it.
            let far = min(max(span * cos(turn.x) / max(face.span, 1e-6), 0.5), 2)
            let sum = far * (GazeFit.head * turn + GazeFit.eye * iris(face))
            return [sum.x, sum.y, turn.x, turn.y]
        }

        /// How far both irises have moved. Eyes move together: when one of them is far from the other one, it is an edge of glasses
        /// or a shadow, and the one that is nearer to where it usually is counts alone.
        private func iris(_ face: FaceReading) -> SIMD2<Double> {
            let left = face.left.iris - left, right = face.right.iris - right
            let both = min(max(3 - 2 * simd_length((left - right) / apart), 0), 1)
            let nearer = simd_length(left) <= simd_length(right) ? left : right
            return nearer + both * ((left + right) / 2 - nearer)
        }
    }

    /// What is known of one dot: its place in heights from the middle of the screen, and the middle of its signs.
    private struct Dot {
        let at: SIMD2<Double>, signs: SIMD4<Double>, isCheck: Bool
    }

    /// `aspect`: how many heights the screen is wide.
    public static func learn(_ samples: [Sample], aspect: Double) -> GazeFit? { learn(samples, checked: [], aspect: aspect) }

    /// Everything teaches, also what was only for checking. How good it is is told by guessing each dot from the others, and it is
    /// no better than at the dots for checking.
    static func learn(_ learnt: [Sample], checked: [Sample], aspect: Double) -> GazeFit? {
        let open = middle((learnt + checked).map(\.reading.open))
        var seen: [(dot: SIMD2<Double>, isCheck: Bool, readings: [FaceReading])] = []
        for (samples, isCheck) in [(learnt, false), (checked, true)] {
            for sample in samples where isOpen(sample.reading.open, usually: open, down: sample.dot.y) {
                if let known = seen.firstIndex(where: { $0.dot == sample.dot }) {
                    seen[known].readings.append(sample.reading)
                } else {
                    seen.append((sample.dot, isCheck, [sample.reading]))
                }
            }
        }
        seen.removeAll { $0.readings.count < 5 }
        guard seen.count >= 6 else { return nil }
        let usual = Usual(seen.flatMap(\.readings))
        let dots = seen.map { dot, isCheck, readings in
            let signs = readings.map(usual.signs)
            // The middle one, so that a glance elsewhere and a wrong find count nothing.
            return Dot(at: (dot - 0.5) * [aspect, 1], signs: SIMD4((0..<4).map { sign in middle(signs.map { $0[sign] }) }), isCheck: isCheck)
        }
        return GazeFit(dots, usual, aspect: aspect, open: open)
    }

    private init(_ dots: [Dot], _ usual: Usual, aspect: Double, open: Double) {
        let count = Double(dots.count), mean = dots.reduce(SIMD4<Double>.zero) { $0 + $1.signs } / count
        let rows = dots.map { Self.rows($0.signs - mean) }, x = dots.map(\.at.x), y = dots.map(\.at.y)
        // One dot at which they looked elsewhere counts less, and how much each may be beside is not known before.
        var weights = dots.map { _ in 1.0 }, noise = 0.05, misses: [Double] = []
        var across = Line(), down = Line()
        for _ in 0..<5 {
            across = Line(rows.map(\.across), x, weights, noise, Self.trust.across)
            down = Line(rows.map(\.down), y, weights, noise, Self.trust.down)
            misses = zip(across.misses, down.misses).map { hypot($0, $1) }
            let usually = max(Self.middle(misses), 0.03)
            noise = min(max(usually / 1.18, 0.03), 0.12)
            weights = misses.map { pow(min(2 * usually / max($0, 1e-9), 1), 2) }
        }
        let checks = zip(misses, dots).filter(\.1.isCheck).map(\.0)
        error = hypot(max(misses.reduce(0, +) / count, Self.middle(checks)), Self.people * Self.unsure(across, down, rows, aspect))
        (self.open, self.aspect, self.usual, middle, self.across, self.down) = (open, aspect, usual, mean, across.counts, down.counts)
    }

    /// What counts across and what counts down.
    private typealias Row = (across: SIMD4<Double>, down: SIMD4<Double>)

    private static func rows(_ signs: SIMD4<Double>) -> Row { ([1, signs[0], signs[1], signs[2]], [1, signs[1], signs[0], signs[3]]) }

    /// How much more it may be beside when they move the head otherwise than in the lesson. Who turned the head to every dot has
    /// not shown what the eyes do, and must not be told that all is well.
    private static func unsure(_ across: Line, _ down: Line, _ rows: [Row], _ aspect: Double) -> Double {
        func doubt(_ rows: [Row]) -> Double { rows.reduce(0) { $0 + across.doubt($1.across) + down.doubt($1.down) } / Double(rows.count) }
        let (a, b, c, d) = (across.counts[1], across.counts[2], down.counts[2], down.counts[1]), whole = a * d - b * c
        guard abs(whole) >= 1e-3 else { return 1 }
        func there(head: Double) -> Double {
            doubt((0..<25).map { spot in
                let x = (0.2 * Double(spot % 5) - 0.4) * aspect - across.counts[0], y = 0.2 * Double(spot / 5) - 0.4 - down.counts[0]
                let u = (d * x - b * y) / whole, v = (a * y - c * x) / whole
                return ([1, u, v, head * u], [1, v, u, head * v])
            })
        }
        return max(max(there(head: 0), there(head: 0.4)) - doubt(rows), 0).squareRoot()
    }

    /// One direction: what each sign counts, and how unsure that is.
    private struct Line {
        var counts = SIMD4<Double>.zero
        private var doubts = simd_double4x4()
        /// How far beside each dot it would be if that dot had not been learnt.
        var misses: [Double] = []

        init() {}

        /// Least squares, held back by `trust`, which also makes sure that there is an answer.
        init(_ rows: [SIMD4<Double>], _ goals: [Double], _ weights: [Double], _ noise: Double, _ trust: SIMD4<Double>) {
            var table = simd_double4x4(diagonal: 1 / (trust * trust)), goal = SIMD4<Double>.zero
            for ((row, at), weight) in zip(zip(rows, goals), weights) {
                let share = weight / (noise * noise)
                goal += share * at * row
                table += simd_double4x4(columns: (share * row.x * row, share * row.y * row, share * row.z * row, share * row.w * row))
            }
            doubts = table.inverse
            counts = doubts * goal
            misses = zip(zip(rows, goals), weights).map { [self] one, weight in
                (one.1 - simd_dot(one.0, counts)) / max(1 - weight * doubt(one.0) / (noise * noise), 0.05)
            }
        }

        func doubt(_ row: SIMD4<Double>) -> Double { simd_dot(row, doubts * row) }
    }

    /// Where they look, 0 to 1 from the top left of the screen. It can lie beyond the edge.
    public func place(_ face: FaceReading) -> SIMD2<Double> {
        let row = Self.rows(usual.signs(face) - middle)
        return 0.5 + SIMD2(simd_dot(row.across, across) / aspect, simd_dot(row.down, down)) + shift
    }

    /// They have looked at `real` when it took them to look at `guess`. `trust`: 0 to 1, how sure that is.
    public mutating func correct(_ guess: SIMD2<Double>, _ real: SIMD2<Double>, trust: Double) {
        let limit = SIMD2(repeating: 0.25)
        shift = simd_clamp(shift + trust * (real - guess), -limit, limit)
    }
}
