import AppKit
import BarCore
import SwiftUI

/// The window of the first start, in which one chooses the AI. It is an ordinary window, with a place in the Dock for as long as
/// it is open, so that one finds it again after a visit to the browser.
@MainActor public final class StartWindow: NSObject, NSWindowDelegate {
    /// The person has decided: the id of the AI, its name if it is a known one, and the model.
    public var onUse: ((_ id: String, _ name: String?, _ model: String) -> Void)?
    /// The person has closed it.
    public var onClose: (() -> Void)?
    /// The list of AIs may be old: the person comes back to the window.
    public var onReturn: (() -> Void)?

    let start: Start
    let window: NSWindow
    private let host: NSHostingView<StartView>

    /// `modelInUse`: which model of an AI is used or would be. `onLookAt`: the person looks at the models of this AI.
    public init(providers: [Provider], modelInUse: @escaping (String) -> String, onLookAt: @escaping (String) -> Void) {
        start = Start(providers: providers)
        host = NSHostingView(rootView: StartView(start: start))
        host.sizingOptions = .intrinsicContentSize
        window = Asking(start)
        super.init()
        (start.modelInUse, start.onLookAt) = (modelInUse, onLookAt)
        start.onVisit = { NSWorkspace.shared.open($0) }
        start.onUse = { [weak self] id, name, model in
            self?.hide()
            self?.onUse?(id, name, model)
        }
        window.contentView = host
        window.delegate = self
        // Else the field for a command has the keys from the start, as if one had to write something there.
        window.initialFirstResponder = host
        fit()
        window.center()
    }

    public var isOpen: Bool { window.isVisible }

    public func show() {
        NSApp.setActivationPolicy(.regular)
        NSApp.mainMenu = Self.menu()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    public func know(_ providers: [Provider]) {
        start.know(providers)
        fit()
    }

    /// As large as its first page. The title stays where it is.
    private func fit() {
        host.layoutSubtreeIfNeeded()
        let size = window.frameRect(forContentRect: CGRect(origin: .zero, size: host.fittingSize)).size
        guard size != window.frame.size else { return }
        window.setFrame(CGRect(x: window.frame.minX, y: window.frame.maxY - size.height, width: size.width, height: size.height), display: true)
    }

    private func hide() {
        window.orderOut(nil)
        NSApp.mainMenu = nil
        NSApp.setActivationPolicy(.accessory)
    }

    public func windowShouldClose(_: NSWindow) -> Bool {
        hide()
        onClose?()
        return false
    }

    public func windowDidBecomeKey(_: Notification) { onReturn?() }

    /// These keys come from the menu bar, and the eye has none otherwise.
    private static func menu() -> NSMenu {
        let bar = NSMenu()
        func add(_ name: String, _ items: [(String, Selector, String)]) {
            let menu = NSMenu(title: name), item = NSMenuItem()
            for (name, action, key) in items { menu.addItem(NSMenuItem(title: name, action: action, keyEquivalent: key)) }
            item.submenu = menu
            bar.addItem(item)
        }
        add("Eyeline", [("Quit Eyeline", #selector(NSApplication.terminate), "q")])
        add("Edit", [
            ("Undo", Selector(("undo:")), "z"), ("Cut", #selector(NSText.cut), "x"), ("Copy", #selector(NSText.copy), "c"),
            ("Paste", #selector(NSText.paste), "v"), ("Select All", #selector(NSText.selectAll), "a"),
        ])
        add("Window", [("Close", #selector(NSWindow.performClose), "w")])
        return bar
    }
}

/// Which AI is used is for the person to say: what an AI does through eyeline does not count.
private final class Asking: NSWindow {
    private let start: Start

    init(_ start: Start) {
        self.start = start
        super.init(contentRect: CGRect(x: 0, y: 0, width: StartView.width, height: 440), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        title = "Eyeline"
        titlebarAppearsTransparent = true
        backgroundColor = NSColor(name: nil) { NSColor(Look(dark: $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua, contrast: false, opaque: true).surface) }
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
    }

    override func sendEvent(_ event: NSEvent) {
        if isByEyeline(event) || (event.type == .keyDown && goes(event)) { return }
        super.sendEvent(event)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        isByEyeline(event) || super.performKeyEquivalent(with: event)
    }

    /// The keys that lead through the window, also while somebody writes in the field.
    private func goes(_ event: NSEvent) -> Bool {
        // While letters are being put together, these keys belong to that.
        if (firstResponder as? NSTextView)?.hasMarkedText() == true { return false }
        let held = event.modifierFlags.intersection([.command, .control, .option, .shift])
        let key: Start.Key? = switch (event.specialKey, event.charactersIgnoringModifiers, held) {
        case (.tab, _, []), (.downArrow, _, []): .next
        case (.backTab, _, _), (.tab, _, .shift), (.upArrow, _, []): .previous
        case (.carriageReturn, _, []), (.enter, _, []): .enter
        case (_, " ", []): .space
        case (_, "\u{1b}", []): .escape
        default: nil
        }
        return key.map(start.press) ?? false
    }
}
