import AppKit
import BarCore
import Minds
import Panel
import Sound

/// The program: the eye, and the window in which one chooses its AI, which comes first when nothing has been chosen yet.
@MainActor final class Program: NSObject, NSApplicationDelegate {
    private let choices: Choices
    private let isCheck: Bool
    private let catalogue = Catalogue()
    private var eye: Eye?
    private var window: StartWindow?

    /// The first window waits so long for the list of AIs, so that it does not change under the eyes of the person.
    private static let waits = Duration.milliseconds(1500)
    /// The AI gets the first seconds for itself.
    private static let asksModelsAfter = Duration.seconds(5)

    /// `isCheck`: it only looks whether everything starts.
    init(choices: Choices, isCheck: Bool) {
        (self.choices, self.isCheck) = (choices, isCheck)
        super.init()
        catalogue.onAnswer = { [weak self] in self?.know() }
    }

    func applicationDidFinishLaunching(_: Notification) {
        if isCheck { return check() }
        DistributedNotificationCenter.default().addObserver(
            self, selector: #selector(comeForward), name: Self.again, object: nil, suspensionBehavior: .deliverImmediately)
        catalogue.look()
        if let mind = choices.mind { return open(mind) }
        Task {
            try? await Task.sleep(for: Self.waits)
            if eye == nil, window == nil { choose() }
        }
    }

    private func open(_ mind: String) {
        let eye = Eye(choices: choices, mind: mind)
        eye.conversation.onQuit = { NSApp.terminate(nil) }
        eye.panel.choices = { [weak self] in self?.menu() ?? [] }
        eye.conversation.onSignedOut = { [weak self] in self?.offerOther() }
        eye.panel.page = Engine().showPage
        eye.panel.show()
        self.eye = eye
        eye.conversation.begin(isMuted: CommandLine.arguments.contains("--muted"))
        if CommandLine.arguments.contains("--teach-eyes") { eye.looking.begin() }
        Task {
            try? await Task.sleep(for: Self.asksModelsAfter)
            catalogue.askModels(of: mind)
        }
    }

    private func check() {
        let eye = Eye(choices: choices, mind: choices.mind ?? "claude")
        eye.panel.show()
        self.eye = eye
        Task {
            await eye.check { NSApp.windows.filter(\.isVisible).map(\.frame) }
            exit(0)
        }
    }

    // MARK: Which AI

    /// Opens the window in which one chooses it.
    private func choose() {
        let window = window ?? StartWindow(
            providers: catalogue.providers, modelInUse: choices.model(of:), onLookAt: catalogue.askModels(of:))
        self.window = window
        window.onUse = { [weak self] id, name, model in self?.use(id, name, model) }
        window.onReturn = { [weak self] in self?.catalogue.look() }
        // Without an AI there is nothing that could go on.
        window.onClose = { [weak self] in
            self?.window = nil
            if self?.eye == nil { NSApp.terminate(nil) }
        }
        window.show()
    }

    private func know() {
        if let window { window.know(catalogue.providers) } else if eye == nil { choose() }
    }

    private func use(_ mind: String, _ name: String?, _ model: String) {
        window = nil
        let isNew = mind != choices.mind || model != choices.model(of: mind)
        choices.use(mind, name: name)
        choices.use(model: model, of: mind)
        if eye == nil { open(mind) } else if isNew { startAgain() }
    }

    /// Which AI, which of its models, and the voice.
    private func menu() -> [BarPanel.Choice] {
        let mind = choices.mind ?? "", model = choices.model(of: mind), voices = Speaker.voices
        var ais = catalogue.providers.filter { $0.installed || $0.id == mind }
        // A program of the person's own is in no list, nor is any other one before the list is there.
        if !ais.contains(where: { $0.id == mind }) {
            ais.append(Provider(id: mind, name: choices.name, installed: true, site: "", login: "", models: []))
        }
        var models = catalogue.models(of: mind)
        if !model.isEmpty, !models.contains(where: { $0.id == model }) { models.append(.init(id: model, name: model)) }
        return [
            .init("AI", ais.map(\.name), chosen: ais.firstIndex { $0.id == mind }, more: { [weak self] in self?.choose() }) { [weak self] in
                self?.choices.use(ais[$0].id, name: ais[$0].name)
                self?.startAgain()
            },
            .init("Model", models.map(\.name), chosen: models.firstIndex { $0.id == model }) { [weak self] in
                self?.choices.use(model: models[$0].id, of: mind)
                self?.startAgain()
            },
            .init("Voice", voices.map(\.capitalized), chosen: voices.firstIndex(of: Speaker.chosenVoice)) { [weak self] in
                UserDefaults.standard.set(voices[$0], forKey: "voice")
                self?.startAgain()
            },
        ].filter { !$0.isEmpty }
    }

    /// They are signed out of their AI. If they are signed in to another one, a click is enough to go on with that.
    private func offerOther() {
        eye?.panel.offer(nil) {}
        Task {
            guard let mind = choices.mind, let other = await catalogue.ready(besides: mind) else { return }
            eye?.panel.offer(other.name) { [weak self] in
                self?.choices.use(other.id, name: other.name)
                self?.startAgain()
            }
        }
    }

    /// The eye starts again with what has been chosen, which takes a second.
    private func startAgain() {
        let start = Process()
        start.executableURL = URL(filePath: "/bin/sh")
        // It waits for this one to end, because there is only one eye at a time.
        start.arguments = [
            "-c", "while kill -0 $1 2>/dev/null; do sleep 0.05; done; exec /usr/bin/open -g -n \"$2\"", "sh",
            String(ProcessInfo.processInfo.processIdentifier), Bundle.main.bundlePath,
        ]
        guard (try? start.run()) != nil else { return }
        eye?.conversation.quit()
    }

    // MARK: Opened again while it runs

    private static let again = Notification.Name((Bundle.main.bundleIdentifier ?? "eyeline-bar") + ".again")

    /// Calls the eye that is open already.
    static func callOther() {
        DistributedNotificationCenter.default().postNotificationName(again, object: nil, deliverImmediately: true)
        // It leaves with the next turn of the loop.
        RunLoop.main.run(until: .now + 0.2)
    }

    func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows _: Bool) -> Bool {
        comeForward()
        return false
    }

    @objc private func comeForward() {
        if let window { window.show() } else if let eye { eye.panel.comeForward() }
    }
}
