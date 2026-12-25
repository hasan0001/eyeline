import AppKit

/// Eyeline's own pointer, where Eyeline acts. The person's pointer stays theirs, so this one looks like nothing else: a teal
/// drop with an eye, whose tip is the place.
///
/// It is one small window that is moved, and not a layer in a window over the whole screen, which the window server would have
/// to put over everything else for as long as it is there. It is in no picture that the AI gets, since Eyeline leaves out all
/// windows of this program.
@MainActor final class HandCursor {
    static let side: CGFloat = 84
    /// How long it needs to get anywhere, and how long it stays after the last action.
    static let glide = 0.12
    static let stay = 1.5

    let window: NSPanel
    private let view = NSView(frame: CGRect(x: 0, y: 0, width: side, height: side))
    private let drop = CALayer(), ring = CALayer(), sign = CALayer()
    private var moving: Task<Void, Never>?
    private var leaving: Task<Void, any Error>?

    private(set) var isThere = false
    /// The place that the tip points at, in the desktop as AppKit counts it.
    private(set) var tip = CGPoint.zero
    private(set) var signs: Hand.Doing?
    /// False in tests, where nothing may come onto the screen.
    var orders = false
    var isCalm = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion

    init() {
        window = NSPanel(contentRect: view.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        window.title = "Eyeline: its pointer"
        window.level = .screenSaver
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        window.ignoresMouseEvents = true
        (window.isOpaque, window.hasShadow, window.backgroundColor) = (false, false, .clear)
        (window.hidesOnDeactivate, window.isReleasedWhenClosed, window.animationBehavior) = (false, false, .none)
        // Nothing to read here. What it does stands in the pill.
        view.setAccessibilityElement(false)
        view.layer = CALayer()
        view.wantsLayer = true
        for part in [ring, drop, sign] {
            part.frame = view.bounds
            part.contentsScale = 2
            view.layer?.addSublayer(part)
        }
        drop.contents = Drawing.drop(2)
        ring.contents = Drawing.ring(2)
        ring.opacity = 0
        window.contentView = view
    }

    /// `height`: of the main display, whose top left is where the engine counts from.
    func show(_ hand: Hand, height: CGFloat = NSScreen.screens.first?.frame.height ?? 0) {
        guard hand.doing != .still else {
            if isThere { leave(after: Self.stay) }
            return
        }
        guard let place = hand.place else { return }
        let goal = CGPoint(x: place.x, y: height - place.y)
        without { sign.contents = Drawing.sign(hand.doing, 2) }
        signs = hand.doing
        go(to: goal) { [weak self] in
            if hand.doing == .click { self?.ripple() }
        }
        // Long work ends with news of its own, unless the engine is gone.
        leave(after: [.type, .scroll, .drag].contains(hand.doing) ? 10 : Self.stay)
    }

    func hide() {
        moving?.cancel()
        leaving?.cancel()
        isThere = false
        window.orderOut(nil)
    }

    private func go(to goal: CGPoint, then: @escaping () -> Void) {
        moving?.cancel()
        guard isThere, !isCalm, goal != tip else {
            place(goal)
            if !isThere {
                isThere = true
                if orders { window.orderFrontRegardless() }
                view.layer?.removeAnimation(forKey: "fade")
            }
            return then()
        }
        view.layer?.removeAnimation(forKey: "fade")
        let start = tip, began = CACurrentMediaTime()
        moving = Task { [weak self] in
            while !Task.isCancelled {
                let part = min(1, (CACurrentMediaTime() - began) / Self.glide), eased = 1 - pow(1 - part, 3)
                self?.place(CGPoint(x: start.x + (goal.x - start.x) * eased, y: start.y + (goal.y - start.y) * eased))
                if part == 1 { return then() }
                try? await Task.sleep(for: .milliseconds(15))
            }
        }
    }

    private func place(_ tip: CGPoint) {
        self.tip = tip
        window.setFrameOrigin(CGPoint(x: (tip.x - Self.side / 2).rounded(), y: (tip.y - Self.side / 2).rounded()))
    }

    /// One short ring says that it has clicked.
    private func ripple() {
        let fade = CABasicAnimation(keyPath: "opacity"), grow = CABasicAnimation(keyPath: "transform.scale")
        (fade.fromValue, fade.toValue) = (1, 0)
        (grow.fromValue, grow.toValue) = (isCalm ? 1 : 0.35, 1)
        let both = CAAnimationGroup()
        (both.animations, both.duration) = ([fade, grow], 0.4)
        both.timingFunction = CAMediaTimingFunction(name: .easeOut)
        both.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
        ring.add(both, forKey: "ripple")
    }

    private func leave(after time: Double) {
        leaving?.cancel()
        leaving = Task { [weak self] in
            try await Task.sleep(for: .seconds(time))
            guard let self else { return }
            if !isCalm {
                let fade = CABasicAnimation(keyPath: "opacity")
                (fade.fromValue, fade.toValue, fade.duration) = (1, 0, 0.2)
                (fade.fillMode, fade.isRemovedOnCompletion) = (.forwards, false)
                view.layer?.add(fade, forKey: "fade")
                try await Task.sleep(for: .milliseconds(190))
            }
            hide()
        }
    }

    private func without(_ change: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        change()
        CATransaction.commit()
    }
}

/// Its pictures. The tip is at the centre.
@MainActor extension Drawing {
    private static let side = HandCursor.side
    private static let teal = CGColor.hex(0x0B7580), light = CGColor.hex(0x36B7C1)

    static func drop(_ scale: CGFloat) -> CGImage? {
        picture(CGSize(width: side, height: side), scale) { context in
            // A circle with one corner, at the top left. The corner is the tip.
            let radius: CGFloat = 12, middle = CGPoint(x: side / 2 + 13.5, y: side / 2 - 13.5)
            let shape = CGMutablePath()
            shape.move(to: CGPoint(x: side / 2, y: side / 2))
            shape.addLine(to: CGPoint(x: middle.x + 1.5, y: middle.y + radius))
            shape.addArc(center: middle, radius: radius, startAngle: .pi / 2 - 0.12, endAngle: .pi + 0.12, clockwise: true)
            shape.closeSubpath()

            context.setLineJoin(.round)
            context.saveGState()
            context.setShadow(offset: CGSize(width: 0, height: -1 * scale), blur: 4 * scale, color: .hex(0x000000, 0.45))
            context.addPath(shape)
            context.setStrokeColor(.white)
            context.setLineWidth(4)
            context.setFillColor(teal)
            context.drawPath(using: .fillStroke)
            context.restoreGState()
            context.saveGState()
            context.addPath(shape)
            context.clip()
            let colours = [light, teal] as CFArray
            context.drawLinearGradient(CGGradient(colorsSpace: nil, colors: colours, locations: [0, 1])!, start: CGPoint(x: middle.x - 8, y: middle.y + 12),
                                       end: CGPoint(x: middle.x + 4, y: middle.y - 8), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
            context.restoreGState()

            context.saveGState()
            context.translateBy(x: middle.x, y: middle.y)
            let eye = CGMutablePath()
            eye.move(to: CGPoint(x: -8, y: 0))
            eye.addQuadCurve(to: CGPoint(x: 8, y: 0), control: CGPoint(x: 0, y: 9.5))
            eye.addQuadCurve(to: CGPoint(x: -8, y: 0), control: CGPoint(x: 0, y: -9.5))
            context.addPath(eye)
            context.setFillColor(.white)
            context.fillPath()
            context.setFillColor(.hex(0x063F46))
            context.fillEllipse(in: CGRect(x: -4.3, y: -1.6, width: 5, height: 5))
            context.restoreGState()
        }
    }

    static func ring(_ scale: CGFloat) -> CGImage? {
        picture(CGSize(width: side, height: side), scale) { context in
            let circle = CGRect(x: 0, y: 0, width: side, height: side).insetBy(dx: 12, dy: 12)
            for (width, colour) in [(CGFloat(6), CGColor.hex(0xFFFFFF, 0.9)), (3, teal)] {
                context.setStrokeColor(colour)
                context.setLineWidth(width)
                context.strokeEllipse(in: circle)
            }
        }
    }

    /// A tiny sign beside the drop for what cannot be seen from its place alone. A click has its ring.
    static func sign(_ doing: Hand.Doing, _ scale: CGFloat) -> CGImage? {
        let name: String? = switch doing {
        case .type: "keyboard"
        case .key: "command"
        case .scroll: "arrow.up.arrow.down"
        case .drag: "arrow.up.and.down.and.arrow.left.and.right"
        case .open: "arrow.up.forward.app"
        case .click, .still: nil
        }
        let style = NSImage.SymbolConfiguration(pointSize: 9, weight: .bold).applying(.init(paletteColors: [.white]))
        guard let name, let symbol = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(style) else { return nil }
        return picture(CGSize(width: side, height: side), scale) { context in
            let plate = CGRect(x: side / 2 + 20, y: side / 2 - 36, width: 18, height: 18)
            context.setFillColor(.white)
            context.fillEllipse(in: plate.insetBy(dx: -1.5, dy: -1.5))
            context.setFillColor(.hex(0x0A1215))
            context.fillEllipse(in: plate)
            let fit = min(1, 12 / max(symbol.size.width, symbol.size.height))
            let size = CGSize(width: symbol.size.width * fit, height: symbol.size.height * fit)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            symbol.draw(in: CGRect(x: plate.midX - size.width / 2, y: plate.midY - size.height / 2, width: size.width, height: size.height))
            NSGraphicsContext.restoreGraphicsState()
        }
    }
}
