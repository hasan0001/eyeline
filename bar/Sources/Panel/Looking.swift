import BarCore
import Foundation
import Gaze

/// Clicking with the eyes, with everything around it: the switch, the minute of learning, and the file that keeps it.
@MainActor public final class Looking {
    let gaze: Gaze
    private let clicks: EyeClicks
    private let file: URL
    private(set) var lesson: LessonWindow?
    /// False in tests, where nothing may come onto the screen.
    var shows = true { didSet { clicks.shows = shows } }
    private var saving: Task<Void, any Error>?
    /// By the id of the camera. Each one stands elsewhere and sees their eyes differently.
    private var fits: [String: GazeFit]
    /// Keeps which camera they have chosen.
    private let settings: UserDefaults

    /// `file`: keeps a few dozen numbers about their eyes. No picture is ever written.
    public convenience init(conversation: Conversation, hands: EngineHands, file: URL) {
        self.init(gaze: Gaze(), file: file, look: { await hands.look() }, press: { [weak conversation] in conversation?.press($0) })
        conversation.follow { [weak clicks] in clicks?.marked }
    }

    init(gaze: Gaze, file: URL, settings: UserDefaults = .standard, look: @escaping () async -> Things?, press: @escaping (Thing) -> Void) {
        (self.gaze, self.file, self.settings) = (gaze, file, settings)
        fits = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: GazeFit].self, from: $0) } ?? [:]
        gaze.wanted = settings.string(forKey: "camera")
        clicks = EyeClicks(gaze: gaze, look: look, isRisky: Conversation.isRisky, press: press)
        clicks.onLearnt = { [weak self] in self?.keep($0) }
        gaze.onCamera = { [weak self] camera in self?.gaze.fit = camera.flatMap { self?.fits[$0.id] } }
    }

    /// For the menu. It is off after every start: a camera must not go on by itself.
    public var menu: BarPanel.Eyes {
        .init(
            isOn: gaze.isOn && lesson == nil, knows: !fits.isEmpty, toggle: { [weak self] in self?.toggle() },
            teach: { [weak self] in self?.teach() }, forget: { [weak self] in self?.forget() }, camera: { [weak self] in self?.cameras ?? .init("Camera", [], chosen: nil) { _ in } })
    }

    /// As in Zoom: all of them, with a tick at the one that is used.
    private var cameras: BarPanel.Choice {
        gaze.look()
        let all = gaze.cameras
        return .init("Camera", all.map(\.name), chosen: all.firstIndex { $0.id == gaze.used?.id }) { [weak self] in self?.choose(all[$0].id) }
    }

    private func choose(_ id: String) {
        settings.set(id, forKey: "camera")
        gaze.choose(id)
        // It does not know their eyes by this one yet.
        if gaze.isOn, lesson == nil, gaze.fit == nil { teach() }
    }

    private func forget() {
        lesson?.leave()
        clicks.switchOff()
        saving?.cancel()
        (fits, gaze.fit) = ([:], nil)
        try? FileManager.default.removeItem(at: file)
    }

    /// Opens the minute of learning at once.
    public func begin() { teach() }

    private func toggle() {
        // Its window is open: they look for it, and do not want to be rid of it.
        if let lesson { return lesson.comeForward() }
        if gaze.isOn { return clicks.switchOff() }
        gaze.look()
        if gaze.fit == nil { teach() } else { clicks.switchOn() }
    }

    private func teach() {
        if let lesson { return lesson.comeForward() }
        guard let window = LessonWindow(gaze: gaze) else { return }
        clicks.switchOff()
        lesson = window
        window.shows = shows
        window.onCamera = { [weak self] in self?.choose($0) }
        window.onUse = { [weak self] fit in
            self?.lesson = nil
            self?.gaze.fit = fit
            self?.keep(fit)
        }
        // Only for whoever works on this: numbers, and no picture.
        if let path = ProcessInfo.processInfo.environment["EYELINE_LESSON"] {
            window.onOver = { try? JSONEncoder().encode([$0.seen.learnt, $0.seen.checked]).write(to: URL(filePath: path)) }
        }
        window.onClose = { [weak self] in
            self?.lesson = nil
            self?.clicks.switchOff()
        }
        window.show()
    }

    private func keep(_ fit: GazeFit) {
        guard let camera = gaze.used else { return }
        fits[camera.id] = fit
        saving?.cancel()
        saving = Task { [file, fits] in
            try await Task.sleep(for: .seconds(1))
            try JSONEncoder().encode(fits).write(to: file, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        }
    }
}
