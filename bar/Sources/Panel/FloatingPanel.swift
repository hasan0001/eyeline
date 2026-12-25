import AppKit
import SwiftUI

/// A window that lies on top of all others and leaves the focus where it is. Only the one that the person types in may take
/// the keyboard, and it gives it back by leaving the screen.
final class FloatingPanel: NSPanel {
    private let types: Bool

    init(_ name: String, _ view: NSView, types: Bool = false) {
        self.types = types
        super.init(contentRect: view.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        title = name
        level = .statusBar
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = true
        isReleasedWhenClosed = false
        animationBehavior = .none
        allowsToolTipsWhenApplicationIsInactive = true
        contentView = view
    }

    override var canBecomeKey: Bool { types }
    override var canBecomeMain: Bool { false }

    /// The program has no menu bar, which is where these keys come from in other apps.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if super.performKeyEquivalent(with: event) { return true }
        guard event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock) == .command else { return false }
        let action: Selector? = switch event.charactersIgnoringModifiers {
        case "x": #selector(NSText.cut)
        case "c": #selector(NSText.copy)
        case "v": #selector(NSText.paste)
        case "a": #selector(NSText.selectAll)
        case "z": Selector(("undo:"))
        default: nil
        }
        return action.map { NSApp.sendAction($0, to: nil, from: self) } ?? false
    }

    override func sendEvent(_ event: NSEvent) {
        if !isByEyeline(event) { super.sendEvent(event) }
    }
}

/// What the orb offers belongs to the person: an AI that clicks through eyeline must not press Allow for them.
func isByEyeline(_ event: NSEvent) -> Bool {
    guard let source = event.cgEvent?.getIntegerValueField(.eventSourceUnixProcessID), source > 0 else { return false }
    var path = [UInt8](repeating: 0, count: Int(MAXPATHLEN) * 4)
    let length = proc_pidpath(pid_t(source), &path, UInt32(path.count))
    return String(decoding: path.prefix(Int(max(0, length))), as: UTF8.self).hasSuffix("/eyeline")
}

/// The first click counts, although the app is not in front.
final class FirstClickView: NSHostingView<AnyView> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
