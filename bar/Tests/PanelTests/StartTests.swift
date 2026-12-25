import AppKit
import BarCore
import Testing
@testable import Panel

private let models = [Provider.Model(id: "claude-sonnet-5-6", name: "Sonnet 5.6"), .init(id: "claude-opus-5-6", name: "Opus 5.6"), .init(id: "claude-fable-5-2", name: "Fable 5.2"), .init(id: "claude-haiku-5-5", name: "Haiku 5.5")]
private let gpts = ["6.1 Terra", "6.3 Astra", "6.2 Astra", "6.2 Sol", "6.1 Sol", "6 Luna"].map { Provider.Model(id: "gpt-\($0)", name: "GPT-\($0)") }

/// Those that are named here are on this Mac. They come first, as `eyeline-mind list` gives them.
func providers(here: Set<String> = ["claude", "codex"]) -> [Provider] {
    let all = [
        ("claude", "Claude", "https://claude.com/claude-code", "Open the Terminal app, type claude, and log in."),
        ("codex", "ChatGPT", "https://chatgpt.com/codex", "Type codex login in the Terminal app."),
        ("opencode", "OpenCode", "https://opencode.ai", "Type opencode auth login in the Terminal app."),
        ("gemini", "Gemini", "https://geminicli.com", "Open the Terminal app, type gemini, and log in."),
        ("copilot", "GitHub Copilot", "https://github.com/features/copilot/cli", "Type copilot login in the Terminal app."),
        ("goose", "Goose", "https://goose-docs.ai", "Type goose configure in the Terminal app."),
        ("qwen", "Qwen Code", "https://qwenlm.github.io/qwen-code-docs/", "Open the Terminal app, type qwen, and log in."),
        ("kimi", "Kimi", "https://www.kimi.com/code", "Type kimi login in the Terminal app."),
    ].map { id, name, site, login in
        Provider(id: id, name: name, installed: here.contains(id), site: site, login: login,
                 models: id == "claude" ? models : id == "codex" ? gpts : [.init(id: "", name: "What is set in \(name)")])
    }
    return all.filter(\.installed) + all.filter { !$0.installed }
}

/// The real window, but never on the screen, and what the person decided in it.
@MainActor private final class Asked {
    let window: StartWindow
    var start: Start { window.start }
    var decided: [[String?]] = [], visited: [String] = [], looked: [String] = []
    var inUse = ["claude": "claude-opus-5-6"]

    init(_ all: [Provider] = providers()) {
        _ = NSApplication.shared
        var here: (() -> Asked?)?
        window = StartWindow(providers: all, modelInUse: { here?()?.inUse[$0] ?? "" }, onLookAt: { here?()?.looked.append($0) })
        here = { [weak self] in self }
        start.onUse = { [weak self] in self?.decided.append([$0, $1, $2]) }
        start.onVisit = { [weak self] in self?.visited.append($0.absoluteString) }
    }

    /// What VoiceOver finds.
    func parts() -> [Part] {
        func all(_ node: NSObject) -> [Part] {
            [Part(node: node)] + ((Part(node: node).ask("accessibilityChildren") as? [NSObject]) ?? []).flatMap(all)
        }
        NSApp.perform(NSSelectorFromString("accessibilitySetValue:forAttribute:"), with: true, with: "AXEnhancedUserInterface")
        window.window.contentView?.layoutSubtreeIfNeeded()
        return window.window.contentView.map(all) ?? []
    }

    func buttons() -> [String] { parts().filter(\.isButton).map(\.name) }

    func press(_ name: String) async throws {
        for _ in 0..<200 where !buttons().contains(name) { try await Task.sleep(for: .milliseconds(5)) }
        let button = try #require(parts().first { $0.isButton && $0.name == name }, "no \(name) in \(buttons())")
        button.node.perform(NSSelectorFromString("accessibilityPerformPress"))
    }

    /// A key as the window gets it. `source` is the program that has pressed it, or 0 for the keyboard.
    func key(_ code: CGKeyCode, shift: Bool = false, from source: pid_t = 0) throws {
        let key = try #require(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true))
        key.flags = shift ? .maskShift : []
        key.setIntegerValueField(.eventSourceUnixProcessID, value: Int64(source))
        window.window.sendEvent(try #require(NSEvent(cgEvent: key)))
    }
}

private let tab: CGKeyCode = 48, enter: CGKeyCode = 36, escape: CGKeyCode = 53, space: CGKeyCode = 49, down: CGKeyCode = 125, up: CGKeyCode = 126

@MainActor @Suite(.timeLimit(.minutes(1))) struct StartTests {
    @Test func twoClicksAreEnough() async throws {
        let fixture = Asked()
        #expect(fixture.buttons().prefix(3) == ["Claude", "ChatGPT", "Get OpenCode at opencode.ai"])
        try await fixture.press("ChatGPT")
        #expect(fixture.decided.isEmpty && fixture.looked == ["codex"])
        try await fixture.press("Use")
        #expect(fixture.decided == [["codex", "ChatGPT", "gpt-6.1 Terra"]])
    }

    @Test func theModelThatIsInUseIsTheOneThatIsMarked() async throws {
        let fixture = Asked()
        try await fixture.press("Claude")
        #expect(fixture.start.model == "claude-opus-5-6")
        try await fixture.press("Haiku 5.5")
        try await fixture.press("Back")
        try await fixture.press("Claude")
        #expect(fixture.start.model == "claude-opus-5-6", "it was not used")
        try await fixture.press("Sonnet 5.6, a good start")
        try await fixture.press("Use")
        #expect(fixture.decided == [["claude", "Claude", "claude-sonnet-5-6"]])
    }

    @Test func withoutModelsNothingIsAsked() async throws {
        let fixture = Asked(providers(here: ["claude", "opencode"]))
        try await fixture.press("OpenCode")
        #expect(fixture.decided == [["opencode", "OpenCode", ""]])
    }

    @Test func othersAreAClickAway() async throws {
        let fixture = Asked(providers(here: []))
        #expect(!fixture.buttons().contains("Claude"))
        try await fixture.press("Get OpenCode at opencode.ai")
        #expect(fixture.visited == ["https://opencode.ai"] && fixture.decided.isEmpty)
        // It has been installed meanwhile.
        fixture.window.know(providers(here: ["opencode"]))
        try await fixture.press("OpenCode")
        #expect(fixture.decided.count == 1)
        // Whatever the list says, only a page of the web is opened.
        fixture.start.get(Provider(id: "x", name: "X", installed: false, site: "file:///bin/sh", login: "", models: []))
        #expect(fixture.visited.count == 1)
    }

    @Test func aProgramOfOnesOwnCanBeNamed() async throws {
        let fixture = Asked()
        fixture.start.useLine()
        #expect(fixture.decided.isEmpty)
        fixture.start.line = " /opt/my-agent --acp "
        try await fixture.press("Use")
        #expect(fixture.decided == [["program:/opt/my-agent --acp", nil, ""]])
    }

    @Test func theKeysAreEnough() throws {
        let fixture = Asked()
        for code in [tab, tab, tab, up, enter] { try fixture.key(code) }
        #expect(fixture.start.chosen?.id == "codex")
        for code in [down, down, down, up] { try fixture.key(code) }
        #expect(fixture.start.model == "gpt-6.2 Astra")
        try fixture.key(escape)
        #expect(fixture.start.chosen == nil)
        // Backwards from the start is the end.
        try fixture.key(tab, shift: true)
        #expect(fixture.start.focus == .line)
        for code in [up, space] { try fixture.key(code) }
        #expect(fixture.visited == ["https://www.kimi.com/code"])
        for code in [tab, tab, enter, enter] { try fixture.key(code) }
        #expect(fixture.decided == [["claude", "Claude", "claude-opus-5-6"]])
    }

    @Test func whatIsWrittenIsUsedWithTheEnterKey() throws {
        let fixture = Asked()
        fixture.start.line = "my-agent"
        try fixture.key(enter)
        #expect(fixture.decided == [["program:my-agent", nil, ""]])
    }

    /// Which AI sees the screen is for the person to say.
    @Test func theAICannotChoose() throws {
        let eyeline = try Process.run(eyelineStandIn(), arguments: [])
        defer { eyeline.terminate() }
        let fixture = Asked()
        for code in [tab, enter, enter] { try fixture.key(code, from: eyeline.processIdentifier) }
        #expect(fixture.start.focus == nil && fixture.start.chosen == nil && fixture.decided.isEmpty)
    }

    @Test func aLongListOfModelsFits() async throws {
        var all = providers()
        all[0].models = (0..<300).map { .init(id: "m\($0)", name: "Model \($0)") }
        let fixture = Asked(all), size = fixture.window.window.frame.size
        fixture.inUse["claude"] = "m200"
        try await fixture.press("Claude")
        #expect(fixture.start.model == "m200")
        fixture.window.know(all)
        #expect(fixture.window.window.frame.size == size, "nothing jumps")
        // More of them are known now, and what was marked stays marked.
        all[0].models.append(.init(id: "new", name: "New"))
        fixture.window.know(all)
        #expect(fixture.start.model == "m200" && fixture.start.chosen?.models.count == 301)
        // The AI is gone from this Mac's list.
        fixture.window.know(Array(all.dropFirst()))
        #expect(fixture.start.chosen == nil)
    }
}

/// `BAR_PICTURES=<folder> swift test --filter startPictures`
@Test(.enabled(if: ProcessInfo.processInfo.environment["BAR_PICTURES"] != nil), arguments: ["light", "dark", "contrast-dark"])
@MainActor func startPictures(look: String) async throws {
    let folder = URL(filePath: ProcessInfo.processInfo.environment["BAR_PICTURES"]!)
    let appearance: NSAppearance.Name = look.hasSuffix("dark") ? .darkAqua : .aqua
    let scenes: [(String, [Provider], (Start) -> Void)] = [
        ("ai", providers(), { _ in }),
        ("many", providers(here: ["claude", "codex", "opencode"]), { $0.line = "my-agent --acp"; _ = $0.press(.next); _ = $0.press(.next) }),
        ("nothing", providers(here: []), { _ = $0.press(.next) }),
        ("two", Array(providers().prefix(2)), { _ in }),
        ("model", providers(), { $0.choose($0.here[0]) }),
        ("models", providers(), { $0.choose($0.here[1]); _ = $0.press(.next) }),
        ("hundreds", providers().map { var one = $0; one.models = (0..<300).map { .init(id: "\($0)", name: "Model \($0)") }; return one }, { $0.modelInUse = { _ in "200" }; $0.choose($0.here[0]) }),
        ("two-models", Array(providers().prefix(2)), { $0.choose($0.here[1]) }),
    ]
    for (name, all, set) in scenes {
        let window = StartWindow(providers: all, modelInUse: { _ in "" }, onLookAt: { _ in })
        set(window.start)
        let size = try #require(window.window.contentView).frame.size
        let view = StartView(start: window.start).environment(\._colorSchemeContrast, look.hasPrefix("contrast") ? .increased : .standard)
        let picture = try await Offscreen.image(view, size, appearance, wait: .milliseconds(300))
        let png = try #require(NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:]))
        try png.write(to: folder.appending(path: "start-\(name)-\(look).png"))
    }
}
