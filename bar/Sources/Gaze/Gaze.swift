import Foundation
import Observation
import QuartzCore
import simd

/// Where somebody looks on the screen, by a common webcam.
///
/// The camera is on from `start` to `stop`. Its pictures stay in memory for the moment in which the eyes are looked for, and
/// are never kept or sent anywhere. What is kept is a `GazeFit`: numbers from which no picture can be made.
@MainActor @Observable public final class Gaze {
    public enum State: Equatable, Sendable {
        case off, starting
        case sees
        /// The camera is on, but there are no eyes in its picture.
        case blind
        /// macOS was told not to allow the camera.
        case refused
        /// There is none. As soon as one is plugged in, it goes on by itself.
        case noCamera
        /// There is one, but no picture comes from it. Another program may hold it.
        case silent
    }

    public private(set) var state = State.off
    /// 0 to 1 from the top left of the screen, and never beyond it. Nil when it is not known.
    public private(set) var place: SIMD2<Double>?
    public var fit: GazeFit? { didSet { blink = fit.map { Blink(open: $0.open, closed: $0.closed) } } }
    /// While it is there, it gets what the camera sees.
    public var lesson: Lesson?

    /// Their eyes rest on a place or go to another one. Comes with every picture.
    @ObservationIgnored public var onLook: ((SIMD2<Double>) -> Void)?
    /// Both eyes have been closed for long enough. It counts when they open.
    @ObservationIgnored public var onArmed: (() -> Void)?
    /// They meant to click, at the place where they looked before they closed their eyes.
    @ObservationIgnored public var onClick: ((SIMD2<Double>) -> Void)?

    /// The cameras to choose from.
    public private(set) var cameras: [CameraChoice] = []
    /// The one of them that is used, or would be.
    public private(set) var used: CameraChoice?
    /// The name of a camera that comes and goes. That is its cable, or a hub that gives it too little power.
    public private(set) var loose: String?
    /// Each time that a camera is opened it is another one, also for the mirror.
    public private(set) var turn = 0
    /// From `start` to `stop`, also while there is no camera.
    public private(set) var isOn = false
    /// The id of the camera that the person has chosen. While it is not there, another one is used.
    @ObservationIgnored public var wanted: String?
    /// Another camera is used from now on, or none.
    @ObservationIgnored public var onCamera: ((CameraChoice?) -> Void)?
    /// No more pictures come, or from another camera.
    @ObservationIgnored public var onLost: (() -> Void)?

    @ObservationIgnored private let list: any CameraList
    @ObservationIgnored private var present = Present()
    @ObservationIgnored private var camera: (any Source)?
    /// macOS has let us.
    @ObservationIgnored private var isAllowed = false
    @ObservationIgnored private var beat: Task<Void, any Error>?
    /// When the last picture came.
    @ObservationIgnored private var lastPicture = ContinuousClock.now
    /// A camera that is there shows something by then, and never stops for so long.
    static let patience = Duration.seconds(5)
    @ObservationIgnored private var steady = Steady()
    @ObservationIgnored private var blink: Blink?
    @ObservationIgnored private var lately: [(time: Double, place: SIMD2<Double>)] = []
    @ObservationIgnored private var shutSince: Double?
    @ObservationIgnored private var lastSeen = 0.0

    public convenience init(fit: GazeFit? = nil) { self.init(fit: fit, list: SystemCameras()) }

    init(fit: GazeFit? = nil, list: any CameraList) {
        (self.fit, self.list) = (fit, list)
        blink = fit.map { Blink(open: $0.open, closed: $0.closed) }
        list.onChange = { [weak self] in self?.look(gone: $0) }
    }

    public func start() async {
        guard !isOn else { return }
        (isOn, isAllowed, state) = (true, false, .starting)
        look()
        guard await list.mayUse() else {
            // Switched off again before they answered.
            if isOn { (isOn, state) = (false, .refused) }
            return
        }
        guard isOn, !isAllowed else { return }
        isAllowed = true
        open()
        beat?.cancel()
        beat = Task { [weak self] in
            while true {
                try await Task.sleep(for: .milliseconds(500))
                guard let self else { return }
                settle()
                // The person must not sit in front of a window in which nothing happens.
                if camera != nil, state != .silent, .now - lastPicture > Self.patience { lose(.silent) }
            }
        }
    }

    public func stop() {
        beat?.cancel()
        camera?.stop()
        camera = nil
        (isOn, isAllowed) = (false, false)
        (state, place, lesson) = (.off, nil, nil)
        forget()
    }

    // MARK: Which camera

    /// Looks which cameras there are. `gone`: the one that has just been lost.
    public func look(gone: String? = nil) {
        present.see(list.all(), gone: gone, at: CACurrentMediaTime())
        settle()
    }

    public func choose(_ id: String) {
        wanted = id
        settle()
    }

    private func settle() {
        let now = CACurrentMediaTime(), steady = present.steady(at: now), loose = present.loose(at: now)
        if cameras != steady { cameras = steady }
        if self.loose != loose { self.loose = loose }
        // A real one shows a person. What a program shows is anybody's guess, but better than nothing.
        let best = steady.first { $0.id == wanted } ?? steady.first { !$0.isVirtual } ?? steady.first
        guard best != used else { return }
        used = best
        onCamera?(best)
        if isAllowed { open() }
    }

    private func open() {
        camera?.stop()
        camera = nil
        turn += 1
        guard let used else { return lose(.noCamera) }
        lose(.starting)
        lastPicture = .now
        let camera = list.open(used) { [turn] reading in
            let now = reading?.time ?? CACurrentMediaTime()
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated { if self?.turn == turn { self?.see(reading, at: now) } }
            }
        }
        self.camera = camera
        Task {
            do {
                try await camera.start()
                // Switched off, or another one chosen, before it was ready.
                if self.camera !== camera { camera.stop() }
            } catch { if self.camera === camera { lose(.silent) } }
        }
    }

    private func lose(_ now: State) {
        (state, place) = (now, nil)
        forget()
        onLost?()
    }

    /// What the camera sees, as in a mirror.
    public func mirror() -> CALayer? { camera?.mirror() }

    fileprivate func begin() { state = .starting }

    private func forget() {
        steady.forget()
        blink?.forget()
        (lately, shutSince) = ([], nil)
    }

    /// `time`: of the picture, in seconds.
    func see(_ face: FaceReading?, at time: Double) {
        guard state != .off else { return }
        lastPicture = .now
        lesson?.see(face, at: time)
        guard let face else {
            // A single picture without a face is nothing.
            guard time - lastSeen > 0.4 else { return }
            (state, place) = (.blind, nil)
            return forget()
        }
        (state, lastSeen) = (.sees, time)
        guard lesson == nil, let fit else { return }
        let wasShut = blink?.isShut == true, news = blink?.see(face.open, at: time), isShut = blink?.isShut == true
        if isShut, !wasShut { shutSince = time }
        switch news {
        case .armed: onArmed?()
        case .click: if let meant = before(shutSince ?? time) { onClick?(meant) }
        case nil: break
        }
        // While the lids come down and go up, the eyes seem to look elsewhere.
        guard !isShut, !wasShut else { return }
        let now = simd_clamp(steady.see(fit.place(face), at: time), .zero, .one)
        place = now
        lately = lately.filter { time - $0.time < 2 } + [(time, now)]
        onLook?(now)
    }

    /// Where they looked shortly before this time.
    private func before(_ time: Double) -> SIMD2<Double>? {
        let then = lately.filter { (0.1...0.5).contains(time - $0.time) }.map(\.place)
        guard !then.isEmpty else { return lately.last?.place }
        return [then.map(\.x).sorted()[then.count / 2], then.map(\.y).sorted()[then.count / 2]]
    }
}

extension Gaze {
    /// For tests: as if a camera were on.
    func pretend() { begin() }
}

/// Does the webcam work, and does it see eyes? The camera is on for so many seconds, and only numbers come of it.
@MainActor public func checkEyes(for seconds: Double = 3) async -> String {
    let gaze = Gaze()
    gaze.look()
    let names = "cameras: " + (gaze.cameras.isEmpty ? "none" : gaze.cameras.map { $0.name + ($0.isVirtual ? " (of a program)" : "") }.joined(separator: ", "))
    guard let used = gaze.used else { return names }
    guard await SystemCameras().mayUse() else { return names + "\nmacOS does not allow it" }
    return names + "\n\(used.name): " + (await check(used, for: seconds))
}

@MainActor private func check(_ choice: CameraChoice, for seconds: Double) async -> String {
    final class Count: @unchecked Sendable {
        private let lock = NSLock()
        private var all: [FaceReading?] = []
        func add(_ one: FaceReading?) { lock.withLock { all.append(one) } }
        var seen: [FaceReading?] { lock.withLock { all } }
    }
    let count = Count(), camera = Camera(choice) { count.add($0) }
    do { try await camera.start() } catch { return "it does not open" }
    try? await Task.sleep(for: .seconds(seconds))
    camera.stop()
    let eyes = count.seen.compactMap(\.self)
    guard let last = eyes.last else { return "pictures: \(count.seen.count) in \(seconds) s, no eyes in them" }
    func shake(_ of: (FaceReading) -> Double) -> Double {
        let steps = zip(eyes, eyes.dropFirst()).map { abs(of($1) - of($0)) }.sorted()
        return steps.isEmpty ? 0 : steps[steps.count / 2]
    }
    let n = { (value: Double) in String(format: "%.4f", value) }
    return "pictures: \(count.seen.count) in \(seconds) s, eyes in \(eyes.count), \(Int(last.span * 1280)) pixels apart, open \(n(last.open)), "
        + "from one picture to the next: iris \(n(shake { ($0.left.iris.x + $0.right.iris.x) / 2 })) across, \(n(shake { ($0.left.iris.y + $0.right.iris.y) / 2 })) up and down"
}
