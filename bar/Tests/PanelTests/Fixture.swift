import AppKit
import BarCore
import Testing
@testable import Panel

@MainActor final class Log: BarActions {
    var calls: [String] = []
    func toggleMicrophone() { calls.append("microphone") }
    func send(_ text: String) { calls.append("send \(text)") }
    func answer(_ question: BarState.Question, allow: Bool) { calls.append("\(question.id) \(allow)") }
    func setWorksAlone(_ on: Bool) { calls.append("alone \(on)") }
    func setSaving(_ saving: Saving) { calls.append("save \(saving)") }
    func stop() { calls.append("stop") }
    func stopTask(_ id: String) { calls.append("stop \(id)") }
    func retry() { calls.append("retry") }
    func signIn() { calls.append("sign in") }
    func cancelSignIn() { calls.append("cancel") }
    func quit() { calls.append("quit") }
}

/// Settings that never reach the disk.
final class Memory: UserDefaults {
    nonisolated(unsafe) private var kept: [String: Any] = [:]
    override func object(forKey name: String) -> Any? { kept[name] }
    override func array(forKey name: String) -> [Any]? { kept[name] as? [Any] }
    override func set(_ value: Any?, forKey name: String) { kept[name] = value }
    override func set(_ value: Bool, forKey name: String) { kept[name] = value }
    override func removeObject(forKey name: String) { kept[name] = nil }
}

/// The real panel, but never on the screen.
@MainActor struct Fixture {
    let state = BarState()
    let log = Log()
    let panel: BarPanel
    let defaults = Memory()

    init() {
        _ = NSApplication.shared
        (state.mode, state.hears, state.mind) = (.listening, true, "Claude")
        panel = BarPanel(state: state, actions: log, defaults: defaults)
        panel.prepare()
    }

    func settle(_ time: Duration = .milliseconds(300)) async throws {
        try await Task.sleep(for: time)
        windows.forEach { $0.contentView?.layoutSubtreeIfNeeded() }
    }

    /// Waits for something that has to come soon. The tests share one thread, so that a fixed time may be too short.
    func wait(_ line: Int = #line, until isSo: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(10)
        while !isSo() {
            try #require(ContinuousClock.now < deadline, "line \(line) waited in vain")
            try await Task.sleep(for: .milliseconds(5))
        }
        windows.forEach { $0.contentView?.layoutSubtreeIfNeeded() }
    }

    var windows: [FloatingPanel] { [panel.window] + panel.pieces.filter(\.isThere).map(\.window) }

    /// What VoiceOver finds, from the orb outwards.
    func parts() -> [Part] {
        func all(_ node: NSObject) -> [Part] {
            [Part(node: node)] + ((Part(node: node).ask("accessibilityChildren") as? [NSObject]) ?? []).flatMap(all)
        }
        // SwiftUI makes these parts only once an assistive app has asked for them.
        NSApp.perform(NSSelectorFromString("accessibilitySetValue:forAttribute:"), with: true, with: "AXEnhancedUserInterface")
        return windows.compactMap(\.contentView).flatMap(all)
    }

    var names: [String] { parts().map(\.name).filter { !$0.isEmpty } }

    func press(_ name: String) throws {
        let button = try #require(parts().first { $0.isButton && $0.name == name }, "no button \(name)")
        button.node.perform(NSSelectorFromString("accessibilityPerformPress"))
    }

    func choose(_ name: String) throws {
        let menu = panel.menu()
        let index = menu.indexOfItem(withTitle: name)
        try #require(index >= 0, "no \(name) in the menu")
        menu.performActionForItem(at: index)
    }
}

@MainActor struct Part {
    let node: NSObject

    func ask(_ name: String) -> Any? {
        let selector = NSSelectorFromString(name)
        return node.responds(to: selector) ? node.perform(selector)?.takeUnretainedValue() : nil
    }
    var isButton: Bool { ask("accessibilityRole") as? String == "AXButton" }
    var name: String { ask("accessibilityLabel") as? String ?? ask("accessibilityValue") as? String ?? "" }
}
