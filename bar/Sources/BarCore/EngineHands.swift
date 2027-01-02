import AppKit

/// Simple things on the screen, done by Eyeline's engine.
@MainActor public final class EngineHands: Hands {
    private let engine: URL
    private let token: () -> String?
    private let session: URLSession
    /// How long an engine may take to start. `EngineScreen` starts it as soon as somebody speaks.
    private let patience: Duration
    private var known: [String] = []
    private var lookedForApps = ContinuousClock.now
    /// Where the engine keeps what it has learnt.
    private let routines: URL?
    /// An older engine does not know the question what it knows. Until then it is not asked again, unless a new one has started.
    private var isOldUntil: ContinuousClock.Instant?
    private let oldFor: Duration

    /// `token` is read anew each time, since a new engine may have a new one.
    public init(
        engine: URL, token: @escaping () -> String?, session: URLSession = EngineScreen.forgetful, patience: Duration = .seconds(3),
        routines: URL? = nil, oldFor: Duration = .seconds(60)
    ) {
        self.engine = engine
        self.patience = patience
        (self.routines, self.oldFor) = (routines, oldFor)
        self.token = token
        self.session = session
        findApps()
        // Until the program ends, as this object.
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { if let self, self.staysReady { self.getReady() } }
        }
    }

    public var staysReady = false { didSet { if staysReady { getReady() } } }

    /// Slack or a browser needs two seconds before it tells what can be clicked.
    public func getReady() {
        var request = URLRequest(url: engine.appending(path: "wake"), timeoutInterval: 2)
        request.httpMethod = "POST"
        Task { [request] in _ = try? await ask(request) }
    }

    /// Somebody may have installed one since.
    public var apps: [String] {
        if .now - lookedForApps > .seconds(300) { findApps() }
        return known
    }

    private func findApps() {
        lookedForApps = .now
        Task { known = await Task.detached(priority: .utility) { Apps.installed() }.value }
    }

    public var front: String? {
        let app = NSWorkspace.shared.frontmostApplication
        return app?.bundleIdentifier ?? app?.localizedName
    }

    public func folders(named name: String) async -> [Folder] { await Folders.find(name) }

    public var nameInFront: String? { NSWorkspace.shared.frontmostApplication?.localizedName }

    public func look() async -> Things? { await look(at: nil) }

    public func look(in app: String) async -> Things? { await look(at: app) }

    private func look(at app: String?) async -> Things? {
        // The same size as the picture that the AI gets, so that both speak of the same places.
        let size = URLQueryItem(name: "preset", value: "claude"), named = app.map { [URLQueryItem(name: "app", value: $0)] } ?? []
        let place = engine.appending(path: "elements").appending(queryItems: [size] + named)
        guard let (status, body) = try? await ask(URLRequest(url: place, timeoutInterval: 2)), status == 200 else { return nil }
        return try? JSONDecoder().decode(Things.self, from: body)
    }

    public func handled(within time: Duration) async -> [Handled]? {
        struct Answer: Decodable { var done: [Handled] }
        let place = engine.appending(path: "done").appending(queryItems: [.init(name: "within", value: String(Int(time / .milliseconds(1))))])
        guard let (status, body) = try? await ask(URLRequest(url: place, timeoutInterval: 2)), status == 200 else { return nil }
        return (try? JSONDecoder().decode(Answer.self, from: body))?.done
    }

    public func act(_ deed: Deed, in app: String?) async -> Outcome {
        // What ends the work before it has to be there first, or this ends too.
        _ = await halting?.value
        // An app that has to start first takes its time. Several steps can have waits between them.
        let steps: [String]? = if case .steps(let steps) = deed { steps } else { nil }
        let request = post("act", Self.action(deed, app), limit: steps == nil ? 15 : 60)
        guard let (status, body) = try? await ask(request) else { return .failed("Eyeline does not answer.") }
        let answer = try? JSONDecoder().decode(Answer.self, from: body)
        if status == 200 { return .done(byMouse: (answer?.by ?? answer?.did?.first?.by) == "mouse") }
        let reason = answer?.error ?? ""
        // It was stopped because the screen looks different than it should. Whoever can see it goes on from there.
        let outcome = answer?.look == true ? .failed(reason) : Self.refusal(status, reason)
        guard let steps, case .failed(let why) = outcome else { return outcome }
        return .failed(Self.howFar(steps, answer?.did?.count ?? 0, why))
    }

    /// For the AI, which goes on from there.
    private static func howFar(_ steps: [String], _ did: Int, _ why: String) -> String {
        let left = steps.dropFirst(did).joined(separator: ", ")
        return "\(min(did, steps.count)) of \(steps.count) steps were done, then: \(why)" + (left.isEmpty || left.count > 600 ? "" : " Not done: [\(left)]")
    }

    // MARK: What the engine knows without the AI

    public func order(_ text: String, isOver: Bool) async -> Known? {
        // What is learnt or forgotten belongs to what was said before.
        await telling?.value
        if let isOldUntil, .now < isOldUntil { return nil }
        let request = post("order", ["text": text, "front": front ?? NSNull(), "is_over": isOver, "presses": true], limit: 1)
        guard let (status, body) = try? await ask(request, patience: .zero) else { return nil }
        if status == 404 || status == 405 { isOldUntil = .now + oldFor }
        guard status == 200 else { return nil }
        return Self.known(body)
    }

    public func clearStep(of text: String) async -> Order? {
        await telling?.value
        if let isOldUntil, .now < isOldUntil { return nil }
        let request = post("order", ["text": text, "front": front ?? NSNull(), "is_over": false, "presses": true, "flows": true], limit: 1)
        guard let (status, body) = try? await ask(request, patience: .zero), status == 200 else { return nil }
        return Self.known(body)?.order
    }

    private static func known(_ body: Data) -> Known? {
        guard let said = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] else { return nil }
        // One line, and not a long one, whatever is in it.
        let hint = (said["hint"] as? String ?? "").split(whereSeparator: \.isNewline).joined(separator: " ").prefix(500)
        var known = Known(isMore: said["more"] as? Bool == true, hint: String(hint))
        let steps = (said["steps"] as? [[String: Any]] ?? []).compactMap {
            (try? JSONSerialization.data(withJSONObject: $0, options: [.sortedKeys, .withoutEscapingSlashes])).map { String(decoding: $0, as: UTF8.self) }
        }
        guard !steps.isEmpty else { return known }
        var doing = said["doing"] as? String ?? "", done = said["done"] as? String ?? ""
        if done == nothingMore {
            // It was pressed before they had finished, and that was right. Nobody has to read or hear that nothing is left.
            (doing, done) = ("", "")
        } else {
            (doing, done) = (doing.isEmpty ? "Doing it" : doing, done.isEmpty ? "carried out what was known" : done)
        }
        known.order = Order(steps: steps, doing: doing, done: done, rest: said["rest"] as? String ?? "", asksAgain: said["again"] as? Bool == true)
        return known
    }
    /// In the words of `src/orders.rs`.
    private static let nothingMore = "nothing more"

    public func learn(_ text: String, reply: String) {
        tell("order/learn", ["text": text, "reply": reply]) { [weak self] body in
            let answer = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any]
            if answer?["learnt"] as? Bool == true { self?.isLearnt = true }
        }
    }

    public func wrong(all: Bool) {
        if all { isLearnt = false }
        tell("order/wrong", all ? ["all": true] : [:])
    }

    public var hasLearnt: Bool {
        guard !isLearnt, let routines else { return isLearnt }
        // The jobs that the AI has carried out lie beside its notes: `app/mind/src/skills.rs`.
        let skills = routines.deletingLastPathComponent().appending(path: "memory/skills")
        return [routines, skills].contains { FileManager.default.fileExists(atPath: $0.path) }
    }
    /// Since the start.
    private var isLearnt = false

    /// They arrive in the order in which they were said, and before the next question.
    private var telling: Task<Void, Never>?

    private func tell(_ path: String, _ what: [String: Any], then: ((Data) -> Void)? = nil) {
        if let isOldUntil, .now < isOldUntil { return }
        let request = post(path, what, limit: 0.5), before = telling
        telling = Task {
            await before?.value
            if let (status, body) = try? await ask(request, patience: .zero), status == 200 { then?(body) }
        }
    }

    private func post(_ path: String, _ body: [String: Any], limit: TimeInterval) -> URLRequest {
        var request = URLRequest(url: engine.appending(path: path), timeoutInterval: limit)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try? JSONSerialization.data(withJSONObject: body)
        return request
    }

    /// Halts and lifts arrive in the order in which they were said.
    private var halting: Task<Bool, Never>?

    public func halt(_ what: Halt) {
        switch what {
        case .talk: tell(["task": ""])
        case .everything: tell([:])
        case .task(let id): tell(["task": id])
        }
    }

    public func lift() async -> Bool {
        let everything = tell(["off": true]), talk = tell(["task": "", "off": true])
        let lifted = await (everything.value, talk.value)
        return lifted.0 && lifted.1
    }

    /// What was going on stays stopped, and only what begins from now on is free.
    public func breakOff() async -> Bool {
        // Somebody waits for these two.
        tell(["task": ""], limit: 0.25)
        return await tell(["task": "", "off": true], limit: 0.25).value
    }

    /// An older engine does not know it, and has nothing that would end.
    public func theySpeak() {
        var request = URLRequest(url: engine.appending(path: "changes/end"), timeoutInterval: 0.5)
        request.httpMethod = "POST"
        Task { [request] in _ = try? await ask(request, patience: .zero) }
    }

    @discardableResult private func tell(_ halt: [String: Any], limit: TimeInterval = 0.5) -> Task<Bool, Never> {
        let request = post("halt", halt, limit: limit), before = halting
        let now = Task {
            _ = await before?.value
            do {
                _ = try await ask(request, patience: .zero)
                return true
            } catch {
                // Without an engine there is nothing to stop, and a new one knows of no stop.
                return (error as? URLError)?.code == .cannotConnectToHost
            }
        }
        halting = now
        return now
    }

    private struct Answer: Decodable {
        struct Did: Decodable { var by: String? }
        var by: String?
        var did: [Did]?
        var error: String?
        var look: Bool?
    }

    private func ask(_ request: URLRequest, patience: Duration? = nil) async throws -> (Int, Data) {
        var request = request
        request.setValue("Eyeline Bar", forHTTPHeaderField: "X-Eyeline-Client")
        // The AI has a session of its own. The keys of one do not follow the clicks of the other.
        request.setValue("bar", forHTTPHeaderField: "X-Eyeline-Session")
        let deadline = ContinuousClock.now + (patience ?? self.patience)
        while true {
            // A new engine may have a new token.
            request.setValue(token().map { "Bearer \($0)" }, forHTTPHeaderField: "Authorization")
            do {
                let (body, answer) = try await session.data(for: request)
                return ((answer as? HTTPURLResponse)?.statusCode ?? 0, body)
            } catch let error as URLError where error.code == .cannotConnectToHost {
                // Whoever answers next is a new engine.
                isOldUntil = nil
                guard .now < deadline else { throw error }
                // Nobody was there, so nothing has been done yet.
                try await Task.sleep(for: .milliseconds(50))
            }
        }
    }

    private static func action(_ deed: Deed, _ app: String?) -> [String: Any] {
        var action: [String: Any]
        switch deed {
        case .openApp(let name): return ["type": "open_app", "app": name, "front": true]
        case .openFolder(let path): return ["type": "open", "path": path, "front": true]
        case .click(let thing): return ["type": "click", "element": thing.id]
        case .scroll(let steps): action = ["type": "scroll", "dy": steps]
        case .key(let key, let held): action = ["type": "key", "key": key, "modifiers": held]
        case .type(let text): action = ["type": "type", "text": text]
        case .steps(let steps): return ["actions": steps.compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) }]
        }
        action["app"] = app
        return action
    }

    private static let control = "System Settings, Privacy & Security, System & App Protection Override"

    /// What only the person can change is told to them. For the rest, the AI may find another way.
    private static func refusal(_ status: Int, _ reason: String) -> Outcome {
        switch status {
        // In the words of `src/quiet/ax.rs` and `src/input/driver.rs`.
        case _ where reason.contains("the apps that its owner chose"):
            .refused("macOS lets me use only the apps that you chose. You can add this one in \(control).")
        case _ where reason.contains("System & App Protection Override"):
            .refused("macOS does not let me click or type yet. Please switch on Eyeline in \(control).")
        case 423: .refused("Eyeline is paused.")
        case 403 where reason.contains("paused"): .refused("Eyeline is paused.")
        case 403: .refused("I may not click or type yet. You can allow it in Eyeline's window, which a right click on me opens.")
        case 409 where reason.contains("password"): .refused("That is a password field, so please type it yourself.")
        case 409 where reason.contains("the owner"): .refused("You are busy there, so I left it alone.")
        default: .failed(reason.isEmpty ? "It did not work." : reason)
        }
    }
}
