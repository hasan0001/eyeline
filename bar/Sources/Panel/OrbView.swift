import AppKit
import BarCore

/// The orb with Eyeline's eye in it.
///
/// Its parts are pictures that are drawn once. All motion is Core Animation moving them, so that this program does nothing
/// while they move, and nothing at all is drawn while nothing changes. Do not go back to drawing the eye for each frame, and
/// never give a line a `dashPhase` that comes from a clock: the bar before this one counted it in seconds since 2001, and
/// Core Animation walks to it dash by dash. That took the window server 0.4 s for a single frame, so that it ran at 100 % of
/// a core for as long as the AI was thinking.
///
/// What is left is the number of pictures: each costs the window server a millisecond or more, and the screen may show 144
/// a second. So whatever goes on for long moves in steps, and what glides is over soon. `LoadTests` counts them.
@MainActor final class OrbView: NSView {
    static let size = Look.orb + 2 * Look.orbMargin

    /// The person has clicked on it: how often in a row.
    var onClick: (Int) -> Void = { _ in }
    var onDrag: (_ letGo: Bool) -> Void = { _ in }
    var makeMenu: () -> NSMenu? = { nil }
    var spoken: () -> (name: String, state: String, actions: [NSAccessibilityCustomAction]) = { ("", "", []) }

    private(set) var orb = Orb()
    private let ground = CALayer(), eye = CALayer(), lids = CALayer(), pupil = CALayer()
    private let bars = Drawing.bars.map { _ in CALayer() }
    private var looking: Task<Void, any Error>?
    private(set) var loudness = 0.0
    private var hold: CGPoint?
    private var isDragging = false

    /// Without motion, because the person wants it so.
    var isCalm = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { didSet { show(orb, again: true) } }

    init() {
        super.init(frame: CGRect(x: 0, y: 0, width: Self.size, height: Self.size))
        layer = CALayer()
        wantsLayer = true
        for part in [ground, eye] {
            part.frame = bounds
            layer?.addSublayer(part)
        }
        lids.frame = eye.bounds
        eye.addSublayer(lids)
        for part in [pupil] + bars { eye.addSublayer(part) }
        pupil.bounds = CGRect(x: 0, y: 0, width: Drawing.pupil, height: Drawing.pupil)
        for (bar, shape) in zip(bars, Drawing.bars) {
            bar.bounds = CGRect(x: 0, y: 0, width: 3, height: shape.height)
            bar.position = CGPoint(x: bounds.midX + shape.x, y: bounds.midY)
            bar.cornerRadius = 1.5
            bar.backgroundColor = .white
        }
        show(orb, again: true)
    }

    required init?(coder: NSCoder) { nil }

    deinit { looking?.cancel() }

    // MARK: What it shows

    func show(_ orb: Orb, again: Bool = false) {
        guard again || orb != self.orb else { return }
        let faceChanges = orb.face != self.orb.face
        self.orb = orb
        let scale = window?.backingScaleFactor ?? 2
        without {
            ground.contents = Drawing.ground(orb, scale)
            lids.contents = Drawing.lids(orb.face, scale)
            pupil.contents = Drawing.pupil(scale)
            for part in [ground, lids, pupil] { part.contentsScale = scale }
            pupil.isHidden = orb.face != .open && orb.face != .works
            bars.forEach { $0.isHidden = orb.face != .speaks }
            pupil.position = place(orb.face == .works ? Drawing.aside[0] : .zero)
            pupil.setAffineTransform(size(orb.face == .open ? loudness : 0))
        }
        if faceChanges || again { move(blinks: faceChanges) }
    }

    /// How loud the person speaks, 0 to 1. The pupil jumps there.
    func show(loudness: Double) {
        guard loudness != self.loudness else { return }
        self.loudness = loudness
        guard orb.face == .open else { return }
        without { pupil.setAffineTransform(size(loudness)) }
    }

    private func size(_ loudness: Double) -> CGAffineTransform {
        let size = 0.62 + 0.38 * loudness
        return CGAffineTransform(scaleX: size, y: size)
    }

    private func place(_ offset: CGPoint) -> CGPoint { CGPoint(x: bounds.midX + offset.x, y: bounds.midY + offset.y) }

    private func without(_ change: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        change()
        CATransaction.commit()
    }

    private func move(blinks: Bool) {
        looking?.cancel()
        for part in [eye, pupil] + bars { part.removeAllAnimations() }
        guard !isCalm else { return }
        if blinks {
            // The new look is there at once, and the lids open on it.
            let opens = CABasicAnimation(keyPath: "transform.scale.y")
            (opens.fromValue, opens.toValue, opens.duration) = (0.12, 1, 0.18)
            opens.timingFunction = CAMediaTimingFunction(name: .easeOut)
            opens.preferredFrameRateRange = Self.rate
            eye.add(opens, forKey: "blink")
        }
        switch orb.face {
        case .works: lookAround()
        case .speaks: for (index, bar) in bars.enumerated() { bar.add(Self.voice(index), forKey: "voice") }
        default: break
        }
    }

    /// The eye jumps from place to place, as eyes do. Between two jumps nothing is drawn.
    private func lookAround() {
        looking = Task { [weak self] in
            for step in 1... {
                try await Task.sleep(for: .milliseconds(step % 3 == 0 ? 1100 : 700))
                guard let self else { return }
                guard window?.occlusionState.contains(.visible) ?? true else { continue }
                look(at: Drawing.aside[step % Drawing.aside.count])
            }
        }
    }

    /// Three or four pictures for a jump, which is about how fast an eye is.
    func look(at offset: CGPoint) {
        let jump = CABasicAnimation(keyPath: "position")
        (jump.fromValue, jump.duration) = (pupil.position, 0.1)
        jump.preferredFrameRateRange = CAFrameRateRange(minimum: 24, maximum: 40, preferred: 30)
        without { pupil.position = place(offset) }
        pupil.add(jump, forKey: "jump")
    }

    /// Smooth enough for something this small.
    private static let rate = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)

    /// The bars jump all at the same time, eight times a second, as the lights of a level meter do.
    private static func voice(_ index: Int) -> CAAnimation {
        let steps = CAKeyframeAnimation(keyPath: "transform.scale.y")
        steps.values = voices[index]
        steps.calculationMode = .discrete
        (steps.duration, steps.repeatCount) = (Double(voices[index].count) / 8, .infinity)
        // They all begin with the same second, so that they need one picture for each step and not five.
        steps.beginTime = 1
        steps.fillMode = .backwards
        return steps
    }

    private static let voices = [
        [0.8, 1.3, 0.7, 1.0, 1.4, 0.8, 1.1, 0.6, 1.2, 0.9, 1.4, 0.7],
        [1.0, 0.7, 1.2, 0.8, 1.1, 0.6, 1.0, 1.25, 0.7, 1.1, 0.8, 0.6],
        [0.9, 1.1, 0.8, 1.15, 0.7, 1.05, 0.65, 1.0, 1.15, 0.75, 1.0, 0.8],
        [0.7, 1.0, 1.2, 0.65, 0.9, 1.2, 0.75, 1.1, 0.8, 1.2, 0.7, 1.0],
        [1.2, 0.8, 1.0, 1.4, 0.7, 1.1, 0.9, 0.7, 1.3, 0.8, 1.2, 1.0],
    ]

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        show(orb, again: true)
    }

    // MARK: The person's hand

    override func hitTest(_ point: CGPoint) -> NSView? {
        let point = superview.map { convert(point, from: $0) } ?? point
        return hypot(point.x - bounds.midX, point.y - bounds.midY) <= Look.orb / 2 ? self : nil
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.control), let menu = makeMenu() {
            NSMenu.popUpContextMenu(menu, with: event, for: self)
            return
        }
        (hold, isDragging) = (NSEvent.mouseLocation, false)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let hold else { return }
        let now = NSEvent.mouseLocation
        if hypot(now.x - hold.x, now.y - hold.y) > 3 { isDragging = true }
        if isDragging { onDrag(false) }
    }

    override func mouseUp(with event: NSEvent) {
        guard hold != nil else { return }
        hold = nil
        if isDragging { onDrag(true) } else { onClick(event.clickCount) }
    }

    override func menu(for event: NSEvent) -> NSMenu? { makeMenu() }

    // MARK: VoiceOver

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityLabel() -> String? { spoken().name }
    override func accessibilityValue() -> Any? { spoken().state }
    override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? { spoken().actions }

    override func accessibilityPerformPress() -> Bool {
        onClick(1)
        return true
    }

    override func accessibilityPerformShowMenu() -> Bool {
        makeMenu()?.popUp(positioning: nil, at: CGPoint(x: Look.orbMargin, y: 0), in: self) ?? false
    }
}
