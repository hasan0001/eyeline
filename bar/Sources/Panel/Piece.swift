import AppKit
import SwiftUI

/// Something that hangs from the orb for a while: the pill, a card, the field or a caption. Each has a window of its own that
/// is just as large as what it shows, so that it covers nothing else.
@MainActor final class Piece {
    let window: FloatingPanel
    let host = FirstClickView(rootView: AnyView(EmptyView()))
    private(set) var isThere = false
    private var leaving: Task<Void, any Error>?
    /// Without the space for its shadow.
    private(set) var frame = CGRect.zero

    private let room: CGSize?

    init(_ name: String, room: CGSize? = nil, types: Bool = false) {
        self.room = room
        window = FloatingPanel(name, host, types: types)
        window.ignoresMouseEvents = room != nil
        // The panel sets the size itself.
        host.sizingOptions = .intrinsicContentSize
    }

    /// Puts it where `place` says for its size. `orders` is false in tests, where nothing may come onto the screen. One with
    /// `room` has to know its size, since its window does not tell.
    func show(_ view: some View, size: CGSize? = nil, orders: Bool, fades: Bool, place: (CGSize) -> CGRect) {
        leaving?.cancel()
        let margin = Look.margin
        if let room, let size {
            frame = place(size)
            host.rootView = AnyView(view.frame(width: room.width + 2 * margin, height: room.height + 2 * margin))
            move(CGRect(x: (frame.midX - room.width / 2).rounded(), y: (frame.midY - room.height / 2).rounded(), width: room.width, height: room.height))
        } else {
            host.rootView = AnyView(view)
            let size = host.fittingSize
            frame = place(CGSize(width: (size.width - 2 * margin).rounded(), height: (size.height - 2 * margin).rounded()))
            move(frame)
        }
        if !isThere, fades { fade(from: 0, to: 1, 0.12) } else { host.layer?.removeAnimation(forKey: "fade") }
        isThere = true
        if orders, !window.isVisible { window.orderFrontRegardless() }
    }

    private func move(_ frame: CGRect) {
        let whole = frame.insetBy(dx: -Look.margin, dy: -Look.margin)
        if window.frame.size == whole.size { window.setFrameOrigin(whole.origin) } else { window.setFrame(whole, display: true) }
    }

    func hide(fades: Bool) {
        guard isThere else { return }
        isThere = false
        // A window that has the keyboard gives it back by leaving, so it must not linger.
        guard fades, !window.isKeyWindow else { return leave() }
        fade(from: 1, to: 0, 0.15)
        leaving = Task { [weak self] in
            try await Task.sleep(for: .milliseconds(140))
            guard let self, !isThere else { return }
            leave()
        }
    }

    private func leave() {
        window.orderOut(nil)
        host.rootView = AnyView(EmptyView())
    }

    private func fade(from: Float, to: Float, _ time: Double) {
        let fade = CABasicAnimation(keyPath: "opacity")
        (fade.fromValue, fade.toValue, fade.duration) = (from, to, time)
        (fade.fillMode, fade.isRemovedOnCompletion) = (.forwards, to == 1)
        host.layer?.add(fade, forKey: "fade")
    }
}
