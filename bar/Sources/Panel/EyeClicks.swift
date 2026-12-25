import AppKit
import BarCore
import Gaze
import simd

/// Clicking with the eyes. They look at something, which is marked, and close both eyes for half a second.
///
/// A webcam only knows roughly where somebody looks, usually within 2 to 4 cm. So nothing is ever clicked at a place: Eyeline
/// knows what can be clicked in the window, and marks the nearest of it. When several could be meant, or when it would be hard
/// to take back, these are shown large, and a second blink chooses.
@MainActor public final class EyeClicks {
    /// What can be clicked in the app in front.
    private let look: () async -> Things?
    private let press: (Thing) -> Void
    private let isRisky: (Thing) -> Bool
    private let screen: () -> CGRect
    let gaze: Gaze
    /// What was learnt has become better. It is worth keeping.
    public var onLearnt: ((GazeFit) -> Void)?

    let mark = GazeMark()
    private(set) var choice: GazeChoice?
    private var aim = Aim()
    private var things: [Int: Thing] = [:]
    private var targets: [Aim.Target] = []
    private var looked: ContinuousClock.Instant?
    private var looking: Task<Void, Never>?
    private var clicking: Task<Void, Never>?
    /// False in tests, where nothing may come onto the screen.
    var shows = true

    /// So old may the list be from which the mark is chosen. A click reads it anew. Each reading costs the app in front a little.
    private static let fresh = Duration.seconds(2)

    /// `screen`: the main display, as AppKit counts.
    public init(
        gaze: Gaze, screen: @escaping () -> CGRect = { NSScreen.screens.first?.frame ?? .zero }, look: @escaping () async -> Things?,
        isRisky: @escaping (Thing) -> Bool, press: @escaping (Thing) -> Void
    ) {
        (self.gaze, self.screen, self.look, self.isRisky, self.press) = (gaze, screen, look, isRisky, press)
        gaze.onLook = { [weak self] in self?.see($0) }
        gaze.onArmed = { [weak self] in self?.arm() }
        gaze.onClick = { [weak self] in self?.click($0) }
        gaze.onLost = { [weak self] in self?.clear() }
    }

    public var isOn: Bool { gaze.isOn }

    public func switchOn() { Task { await gaze.start() } }

    public func switchOff() {
        gaze.stop()
        clear()
        looking?.cancel()
        (things, targets, looked) = ([:], [], nil)
    }

    /// What is marked now. "Click this" means that.
    public var marked: Thing? { choice == nil ? aim.chosen.flatMap { things[$0.id] } : nil }

    /// How far beside it usually is, in points.
    var reach: Double { max(30, (gaze.fit?.error ?? 0.1) * screen().height) }

    private func clear() {
        aim.forget()
        mark.hide()
        choice?.close()
        choice = nil
    }

    // MARK: Looking

    private func see(_ place: SIMD2<Double>) {
        let point = point(place)
        if let choice { return choice.look(at: point) }
        if looked.map({ .now - $0 > Self.fresh }) ?? true { refresh() }
        let target = aim.look(at: point, targets, reach: reach)
        if shows { mark.show(target?.frame, eyes: point, height: screen().height) }
    }

    /// From the top left of the screen, in points.
    private func point(_ place: SIMD2<Double>) -> CGPoint { CGPoint(x: place.x * screen().width, y: place.y * screen().height) }

    private func refresh() {
        guard looking == nil else { return }
        looking = Task { [weak self] in
            await self?.read()
            self?.looking = nil
        }
    }

    private func read() async {
        let seen = await look()
        guard !Task.isCancelled else { return }
        looked = .now
        (targets, things) = Self.targets(seen, on: screen().size)
    }

    /// Where the things are on the screen. The list counts in pixels of the picture that the AI gets.
    static func targets(_ seen: Things?, on screen: CGSize) -> ([Aim.Target], [Int: Thing]) {
        guard let seen, let picture = seen.picture, picture.w > 0, picture.h > 0 else { return ([], [:]) }
        let wide = screen.width / picture.w, high = screen.height / picture.h
        let usable = seen.elements.filter { $0.enabled && $0.w > 0 && $0.h > 0 }
        let targets = usable.map { Aim.Target(id: $0.id, frame: CGRect(x: ($0.x - $0.w / 2) * wide, y: ($0.y - $0.h / 2) * high, width: $0.w * wide, height: $0.h * high)) }
        return (targets, Dictionary(usable.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }))
    }

    // MARK: Clicking

    private func arm() {
        guard choice != nil || aim.chosen != nil else { return }
        if shows { NSSound(named: "Tink")?.play() }
        mark.arm()
    }

    private func click(_ place: SIMD2<Double>) {
        let point = point(place)
        if let choice { return choose(choice.pick(at: point)) }
        clicking?.cancel()
        clicking = Task { [weak self] in
            // Something may have moved since.
            await self?.read()
            guard let self, !Task.isCancelled, gaze.isOn || !shows else { return }
            switch aim.click(at: point, targets, reach: reach) {
            case .nothing: break
            case .one(let target):
                guard let thing = things[target.id] else { return }
                if isRisky(thing) { return offer([target], for: place) }
                learn(place, target, trust: 0.1)
                press(thing)
            case .several(let some): offer(some, for: place)
            }
        }
    }

    /// Shows them large.
    private func offer(_ targets: [Aim.Target], for place: SIMD2<Double>) {
        let known = targets.compactMap { target in things[target.id].map { (target, $0) } }
        guard !known.isEmpty else { return }
        mark.hide()
        aim.forget()
        let choice = GazeChoice(known.map(\.1), on: screen(), reach: reach, shows: shows)
        choice.onClick = { [weak self] in self?.choose($0) }
        choice.onLeave = { [weak self] in self?.choose(nil) }
        self.choice = choice
        offered = (place, known.map(\.0))
    }

    private var offered: (place: SIMD2<Double>, targets: [Aim.Target])?

    private func choose(_ number: Int?) {
        guard let choice, let offered else { return }
        choice.close()
        (self.choice, self.offered) = (nil, nil)
        guard let number, let thing = things[offered.targets[number].id] else { return }
        // Now it is certain where they looked when they blinked first.
        learn(offered.place, offered.targets[number], trust: 0.35)
        press(thing)
        looked = nil
    }

    /// Who sits a little differently than in the beginning is followed.
    private func learn(_ place: SIMD2<Double>, _ target: Aim.Target, trust: Double) {
        guard var fit = gaze.fit, target.frame.width < 400, target.frame.height < 200 else { return }
        fit.correct(place, [target.frame.midX / screen().width, target.frame.midY / screen().height], trust: trust)
        gaze.fit = fit
        onLearnt?(fit)
    }
}
