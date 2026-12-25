import AppKit
import QuartzCore

/// Shows what their eyes rest on: a teal line around it, or a faint dot where nothing can be clicked.
@MainActor final class GazeMark {
    let window: NSPanel
    private let line = CAShapeLayer()
    private static let margin: CGFloat = 8
    private(set) var frame: CGRect?
    private var leaving: Task<Void, any Error>?

    init() {
        window = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        window.title = "Eyeline: where you look"
        window.level = .screenSaver
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        window.ignoresMouseEvents = true
        (window.isOpaque, window.hasShadow, window.backgroundColor) = (false, false, .clear)
        (window.hidesOnDeactivate, window.isReleasedWhenClosed, window.animationBehavior) = (false, false, .none)
        let view = NSView()
        view.setAccessibilityElement(false)
        view.wantsLayer = true
        view.layer?.addSublayer(line)
        (line.lineWidth, line.fillColor) = (3, nil)
        line.shadowOpacity = 0.45
        line.shadowRadius = 2
        line.shadowOffset = .zero
        window.contentView = view
    }

    /// `target` and `eyes` in points from the top left of the main display, which is `height` high.
    func show(_ target: CGRect?, eyes: CGPoint, height: CGFloat) {
        let place = target ?? CGRect(x: eyes.x - 9, y: eyes.y - 9, width: 18, height: 18)
        // The dot follows the eyes. A line around a thing is only drawn when it is another thing.
        guard place != frame || !window.isVisible else { return }
        frame = place
        let around = place.insetBy(dx: -Self.margin, dy: -Self.margin)
        window.setFrame(CGRect(x: around.minX, y: height - around.maxY, width: around.width, height: around.height), display: false)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let inside = CGRect(origin: .zero, size: around.size).insetBy(dx: Self.margin - 3, dy: Self.margin - 3)
        line.path = CGPath(roundedRect: inside, cornerWidth: min(8, inside.width / 2), cornerHeight: min(8, inside.height / 2), transform: nil)
        if target == nil { line.path = CGPath(ellipseIn: inside, transform: nil) }
        line.strokeColor = CGColor.hex(0x19B5C4, target == nil ? 0.45 : 1)
        line.fillColor = CGColor.hex(0x19B5C4, target == nil ? 0.15 : 0.1)
        CATransaction.commit()
        window.orderFrontRegardless()
    }

    /// Their eyes are closed for long enough: it fills, and is clicked when they open them.
    func arm() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        line.fillColor = CGColor.hex(0x19B5C4, 0.45)
        CATransaction.commit()
        frame = nil
    }

    func hide() {
        frame = nil
        window.orderOut(nil)
    }
}
