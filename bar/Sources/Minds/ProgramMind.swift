import BarCore
import Foundation

/// Every AI but Claude and Codex, through the program `eyeline-mind`, which lies beside this one. It finds the person's own
/// program and talks to it. Orders go in and thoughts come back as JSON, one value a line: `Order` and `Thought` in
/// `app/parts`. The source of the program is `app/mind`.
@MainActor public final class ProgramMind: Mind {
    public var onThought: ((Thought) -> Void)?
    /// The owner's switch "Work without asking".
    public var worksAlone = false { didSet { if worksAlone != oldValue { order(["works_alone": worksAlone]) } } }

    /// The small model does the talk. Only Antigravity's is known.
    public var savesUsage: Bool {
        get { saves }
        set {
            guard canSaveUsage, newValue != saves else { return }
            saves = newValue
            order(["saves_usage": saves])
        }
    }
    private var saves = false
    public let canSaveUsage: Bool

    private let program: URL?
    private let name: String
    private let arguments: [String]
    private let folder: URL
    private let memory: Memory
    private var child: Child?

    private var isReady = false
    /// It was told something, and has not finished its answer.
    private var isAnswering = false
    /// What each `hold` was for whose answer has not come. The answers come in the same order.
    private var asked: [Asked] = []
    /// What it said the last time when it was asked whether its hands can wait.
    private var canWait = false
    /// Told before the end of the sentence, while it is not certain yet that its hands wait.
    private var early: [Message] = []
    /// The person may not have finished their sentence.
    private var isHolding = false
    /// Waits for the end of the page on which they sign in.
    private var page: CheckedContinuation<Bool, Never>?

    private enum Asked {
        /// May it hear the beginning of a sentence?
        case hold
        /// Everything that came before this answer is older than an interruption.
        case fence
    }

    /// - Parameters:
    ///   - program: `eyeline-mind`. Nil: this app is not complete.
    ///   - provider: which AI, by the id in `eyeline-mind list`, or `program:` and a command line.
    ///   - name: what the person calls it.
    ///   - model: what its program calls it. Empty: whatever is set there.
    ///   - eyeline: the eyeline program, for its tools.
    ///   - folder: where it works, a folder of eyeline's own. Files anywhere else need the person's yes.
    ///   - memory: its notes, which it reads and writes without a question.
    public init(
        program: URL?, provider: String, name: String, model: String, eyeline: URL, folder: URL, memory: Memory = Memory()
    ) {
        (self.program, self.name, self.folder, self.memory) = (program, name, folder, memory)
        canSaveUsage = provider == "antigravity"
        arguments = ["run", provider] + (model.isEmpty ? [] : [model])
            + ["--eyeline", eyeline.path, "--folder", folder.path, "--memory", memory.folder.path]
    }

    public func start() {
        if child != nil { return order("start") }
        guard let program else {
            return think(.failed("Eyeline cannot use \(name): a part of Eyeline is missing. Please install Eyeline again."))
        }
        do {
            for folder in [folder, memory.folder] {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            }
            child = try Child(
                program, arguments: arguments, environment: ProcessInfo.processInfo.environment, folder: folder,
                onLine: { [weak self] in self?.hear($0) },
                endsItself: true, onEnd: { [weak self] in self?.end() })
        } catch {
            return think(.failed("\(name) could not be started. \(error.localizedDescription)"))
        }
        if worksAlone { order(["works_alone": true]) }
        if canSaveUsage, savesUsage { order(["saves_usage": true]) }
        order("start")
    }

    public func tell(_ message: Message) {
        // Its hands might not wait, and the sentence may go on.
        if isHolding, !canWait || asked.contains(.hold) { return early.append(message) }
        isAnswering = true
        var words = ["text": message.text]
        words["picture"] = message.picture?.base64EncodedString()
        order(["tell": words])
    }

    public func answer(id: String, allow: Bool) { order(["answer": ["id": id, "allow": allow] as [String: Any]]) }

    /// What is still on its way from the old answer must not be taken for the next one. So it is asked something to which it
    /// always answers, and until then nothing counts.
    public func interrupt() {
        (early, isHolding, isAnswering) = ([], false, false)
        if child != nil {
            order("interrupt")
            ask(.fence)
            order("release")
        }
        think(.done)
    }

    public func stopTask(_ id: String) { order(["stop_task": id]) }

    public func signIn() async -> Bool {
        close(false)
        guard child != nil else { return false }
        return await withCheckedContinuation {
            page = $0
            order("sign_in")
        }
    }

    public func cancelSignIn() {
        if page != nil { order("cancel_sign_in") }
        close(false)
    }

    private func close(_ isIn: Bool) {
        page?.resume(returning: isIn)
        page = nil
    }

    /// Whether its hands can wait it says itself, which takes a moment, but this has to be answered at once. So the first
    /// time the answer is no, and from then on it is what it said the last time. Should that have changed, `tell` still keeps
    /// back what it is told until `release`: nothing is ever done before the end of the sentence.
    public func hold() -> Bool {
        // Half a sentence costs as much as a whole one.
        guard isReady, !isAnswering, asked.isEmpty, !savesUsage else { return false }
        ask(.hold)
        guard canWait else {
            order("release")
            return false
        }
        isHolding = true
        return true
    }

    public func release() {
        guard isHolding else { return }
        isHolding = false
        order("release")
        tellEarly()
    }

    public func stop() {
        child?.stop()
        child = nil
        (isReady, isAnswering, isHolding, canWait) = (false, false, false, false)
        (asked, early) = ([], [])
        close(false)
    }

    private func tellEarly() {
        let early = early
        self.early = []
        early.forEach(tell)
    }

    // MARK: - From the program

    private func hear(_ line: Data) {
        let said = try? JSONSerialization.jsonObject(with: line, options: .fragmentsAllowed)
        // One without anything to it is a word, every other one a dictionary with one entry.
        let (what, more) = (said as? [String: Any])?.first ?? (said as? String ?? "", "")
        let text = more as? String ?? ""
        switch what {
        case "holds":
            guard !asked.isEmpty else { return }
            let isFence = asked.removeFirst() == .fence
            if isFence { return }
            canWait = more as? Bool ?? false
            if canWait { tellEarly() }
        case "ready":
            isReady = true
            think(.ready)
        case "background":
            let errands = (more as? [[String: String]] ?? []).compactMap { one in
                one["id"].flatMap { id in one["name"].map { Errand(id: id, name: $0) } }
            }
            think(.background(errands))
        case "account":
            let account = more as? [String: Any]
            let name = account?["name"] as? String
            think(.account(name.map { Account(name: $0, isSmall: account?["is_small"] as? Bool ?? false) }))
        case "plan":
            let windows = (more as? [[String: Any]] ?? []).compactMap { one -> Window? in
                guard let hours = one["hours"] as? Int, let used = one["used"] as? Double else { return nil }
                return Window(hours: hours, used: used, until: one["until"] as? Double)
            }
            think(.plan(windows))
        case "asked_no_more": think(.askedNoMore(id: text))
        case "failed":
            fall(.failed(text))
            // With the reason why they are not signed in, which says more than that they are not.
            close(false)
        case "signed_out": fall(.signedOut)
        case "signed_in": close(more as? Bool ?? false)
        case _ where asked.contains(.fence): break
        case "saying": think(.saying(text))
        case "doing": think(.doing(text))
        case "asks":
            let question = more as? [String: Any]
            guard let id = question?["id"] as? String, let what = question?["what"] as? String else { return }
            think(.asks(id: id, what: what))
        case "done":
            isAnswering = false
            think(.done)
        default: break
        }
    }

    /// It goes on running, and `start` lets it try again.
    private func fall(_ why: Thought) {
        (isReady, isAnswering, isHolding, canWait, early) = (false, false, false, false, [])
        think(why)
    }

    private func end() {
        stop()
        think(.background([]))
        think(.failed("\(name) has stopped by itself. Try again. If it stops again, choose another AI in the menu."))
    }

    private func think(_ thought: Thought) { onThought?(thought) }

    // MARK: - To the program

    private func ask(_ what: Asked) {
        asked.append(what)
        order("hold")
    }

    private func order(_ order: Any) {
        // Only strings, yes and no, and dictionaries of them go in, and those never fail.
        child?.write(try! JSONSerialization.data(withJSONObject: order, options: [.fragmentsAllowed, .withoutEscapingSlashes]))
    }
}
