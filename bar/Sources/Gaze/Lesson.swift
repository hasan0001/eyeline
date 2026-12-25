import Foundation
import Observation
import simd

/// Eyeline learns the eyes of one person: they look at dots, close their eyes once, and look at a few more dots that show how
/// well it went. About 40 seconds. The same as `app/gaze/src/lesson.rs`.
@MainActor @Observable public final class Lesson {
    public enum Page: Equatable, Sendable {
        /// They look at this dot. `filled`: 0 to 1, how much of it is known.
        case dot(SIMD2<Double>, filled: Double)
        case closeEyes
        /// How far beside it is, in heights of the screen.
        case done(Verdict, error: Double)
        /// The eyes could not be learnt.
        case failed
    }

    public enum Verdict: Equatable, Sendable {
        case good
        /// It works with large buttons and with the choice of several.
        case rough
        case poor

        init(_ error: Double) { self = error <= 0.09 ? .good : error <= 0.17 ? .rough : .poor }
    }

    /// The whole screen, the corners first: the eyes find the way from one to the next by themselves.
    static let dots: [SIMD2<Double>] = [
        [0.5, 0.5], [0.06, 0.08], [0.5, 0.08], [0.94, 0.08], [0.72, 0.29], [0.28, 0.29], [0.06, 0.5], [0.28, 0.71], [0.06, 0.92],
        [0.5, 0.92], [0.72, 0.71], [0.94, 0.92], [0.94, 0.5],
    ]
    /// They come after a pause, and tell how well it went.
    static let checks: [SIMD2<Double>] = [[0.78, 0.18], [0.2, 0.4], [0.62, 0.6], [0.36, 0.84]]

    /// The eyes need so long to get to a dot, and what they see on the way teaches something wrong.
    static let arrives = 0.7
    /// So long when there is something to read under it.
    static let reads = 2.5
    static let pictures = 22
    /// When closed eyes are measured, and when they may open again.
    static let closes = 1.0..<2.2
    /// Who has turned the head by so much has not moved only the eyes, in radians.
    static let turned = 0.16

    public private(set) var page: Page = .dot(dots[0], filled: 0)
    /// It cannot see their eyes at the moment. It waits.
    public private(set) var isBlind = false
    /// What was learnt, once it is done.
    public private(set) var fit: GazeFit?
    /// What was seen at the dots, and at those that were only for checking: numbers, for finding out how it could be better.
    public var seen: (learnt: [GazeFit.Sample], checked: [GazeFit.Sample]) { (learnt, checked) }
    /// They may open their eyes, and cannot see that: a sound for them. It comes again each second until they do.
    @ObservationIgnored public var onOpen: (() -> Void)?

    @ObservationIgnored private let aspect: Double
    private var step = 0
    @ObservationIgnored private var began: Double?
    @ObservationIgnored private var gathered: [GazeFit.Sample] = []
    @ObservationIgnored private var learnt: [GazeFit.Sample] = []
    @ObservationIgnored private var checked: [GazeFit.Sample] = []
    /// How far their eyes were open lately while they looked at dots, also in a blink, as it would be in the middle of the screen.
    @ObservationIgnored private var opens: [Double] = []
    /// How far they were open while they should have been closed.
    @ObservationIgnored private var shut: [Double] = []
    @ObservationIgnored private var lastSeen: Double?
    /// They are to open their eyes. `half`: how far they are open at least when they are not shut. `since`: they are open for so long.
    @ObservationIgnored private var waits: (half: Double, since: Double?)?
    /// When they are told next that they may.
    @ObservationIgnored private var tells = 0.0
    /// How the head was turned at the first dot.
    @ObservationIgnored private var head: SIMD2<Double>?
    private var keepsStill = true
    @ObservationIgnored private var reminded = 0

    public init(aspect: Double) { self.aspect = aspect }

    public var isOver: Bool {
        switch page {
        case .done, .failed: true
        default: false
        }
    }

    /// How much of the whole is done, 0 to 1.
    public var progress: Double {
        isOver ? 1 : Double(step) / Double(Self.dots.count + 1 + Self.checks.count)
    }

    /// They should read under this dot that they keep the head still and move only their eyes: at the first one, and once more when
    /// they have turned it. It waits until they have read it, and then the words go away, or they would look at those.
    public var saysToKeepStill: Bool {
        if keepsStill, case .dot(_, filled: 0) = page { true } else { false }
    }

    /// `time`: now, in seconds, also when there is no reading.
    public func see(_ face: FaceReading?, at time: Double) {
        guard !isOver else { return }
        if began == nil { began = time }
        isBlind = face == nil && time - (lastSeen ?? began!) > 0.4
        if face != nil { lastSeen = time }
        if waits != nil { return wait(face?.open, time) }
        // Also when it does not find closed eyes: they cannot read that it waits.
        if step == Self.dots.count { return close(face, time) }
        if let face { return look(face, time - began!) }
        // What was seen while they turned away does not count.
        if isBlind { (began, gathered) = (time, []) }
    }

    private var dot: SIMD2<Double> { step < Self.dots.count ? Self.dots[step] : Self.checks[step - Self.dots.count - 1] }

    private func look(_ face: FaceReading, _ gone: Double) {
        let dot = dot
        opens.append(face.open / GazeFit.opens(dot.y))
        // Ten seconds. Who begins to squint is not waited for much longer.
        if opens.count > 300 { opens.removeFirst() }
        // Closed eyes say nothing about the place, and half closed ones something wrong.
        guard gone >= (keepsStill ? Self.reads : Self.arrives), GazeFit.isOpen(face.open, usually: GazeFit.middle(opens), down: dot.y) else { return }
        gathered.append(.init(dot: dot, reading: face))
        page = .dot(dot, filled: Double(gathered.count) / Double(Self.pictures))
        guard gathered.count >= Self.pictures else { return }
        watchTheHead()
        if step < Self.dots.count { learnt += gathered } else { checked += gathered }
        next()
    }

    private func watchTheHead() {
        let now = SIMD2(GazeFit.middle(gathered.map(\.reading.yaw)), GazeFit.middle(gathered.map(\.reading.pitch)))
        if head == nil { head = now }
        keepsStill = simd_length(now - head!) > Self.turned && reminded < 2
        if keepsStill { reminded += 1 }
    }

    private func close(_ face: FaceReading?, _ time: Double) {
        let gone = time - began!
        if gone >= Self.closes.lowerBound, let face { shut.append(face.open) }
        guard gone >= Self.closes.upperBound else { return }
        onOpen?()
        tells = time + 1
        guard var fit = GazeFit.learn(learnt, aspect: aspect) else { return page = .failed }
        // Who did not close them has taught nothing about it.
        let usually = GazeFit.middle(shut)
        fit.closed = shut.count >= 5 && usually < 0.75 * fit.open ? usually : nil
        self.fit = fit
        let closed = fit.closed ?? 0.4 * fit.open
        waits = (closed + 0.35 * (fit.open - closed), nil)
    }

    /// Until their eyes are open. They may have missed the sound, and nobody sees a dot with closed eyes.
    private func wait(_ open: Double?, _ time: Double) {
        if let half = waits?.half, let open, open >= half {
            let since = waits?.since ?? time
            waits?.since = since
            // Some open them less far than before.
            if time - since >= 1 || (time - since >= 0.1 && GazeFit.isOpen(open, usually: GazeFit.middle(opens), down: 0.5)) {
                waits = nil
                return next()
            }
        } else {
            waits?.since = nil
        }
        guard time >= tells else { return }
        onOpen?()
        tells = time + 1
    }

    private func next() {
        (step, began, gathered) = (step + 1, nil, [])
        switch step {
        case Self.dots.count: page = .closeEyes
        case Self.dots.count + 1 + Self.checks.count: finish()
        default: page = .dot(dot, filled: 0)
        }
    }

    private func finish() {
        let closed = fit?.closed
        fit = GazeFit.learn(learnt, checked: checked, aspect: aspect)
        fit?.closed = closed
        page = fit.map { .done(.init($0.error), error: $0.error) } ?? .failed
    }
}
