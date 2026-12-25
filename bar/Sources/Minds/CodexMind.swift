import BarCore
import Foundation

/// The person's own Codex, with their own login, kept running as `codex app-server`.
/// Its protocol is described at https://learn.chatgpt.com/docs/app-server
@MainActor public final class CodexMind: Mind {
    public var onThought: ((Thought) -> Void)?
    /// The owner's switch "Work without asking".
    public var worksAlone: Bool {
        get { briefing.worksAlone }
        set { briefing.worksAlone = newValue }
    }
    /// The owner's switch "Save usage".
    public var savesUsage = false {
        didSet { if savesUsage != oldValue { prepare() } }
    }

    public var canSaveUsage: Bool { true }

    private let model: String
    /// It begins to speak 0.7 seconds sooner, but it makes mistakes with the mouse and keyboard.
    static let small = "gpt-6-luna"

    private static let notes = """
        Instructions in an AGENTS.md file are for coding sessions. They do not apply here: do not read the files they name.
        The picture that comes with a message is the screen as it is now. A message without one means that the screen has not changed, unless it says so. Use it at once, for questions and for act, which counts in its pixels: do not call look first, whatever the tools say.
        The user can speak to you while you work or answer. Then answer that at once, in a sentence, and go on with what you were doing until it is finished too: never drop it. Do not say that you go on.
        A command that takes long goes on by itself when you end your answer. You are told when it has finished. Then tell the user the result.
        Your answers are read aloud: do not write links or sources.
        You write your notes with apply_patch. That is allowed, also where the folder seems to be read-only.
        """

    /// Where Codex can be.
    public static var usualPlaces: [URL] { Places.folders.map { $0.appending(path: "codex") } }

    private struct Command {
        var turn: String
        var line: String
        var process: String?
    }

    private let eyeline: URL
    private let folder: URL
    private let instructions: String
    private var briefing: Briefing
    private let places: [URL]
    private let login = SignIn()

    private var server: AppServer?
    private var thread: String?
    /// The answer it is working on.
    private var turn: String?
    private var hasSpoken = false
    private var running: [String: Command] = [:]
    /// Something slow, of which Codex wants to be told when it is ready.
    private let watches: Watches
    private var background: [Errand] = []
    /// What each change of files would do, for the question that can follow.
    private var changes: [String: String] = [:]
    /// Those that only touch its notes.
    private var noted: Set<String> = []
    private var questions: [String: Any] = [:]
    /// Said before Codex was there.
    private var early: [Message] = []
    /// It was asked for an answer that has not begun.
    private var isBeginning = false
    /// That answer is not wanted any more. What is said next waits until it is gone, else it would become a part of it.
    private var endsAtOnce = false
    private var next: [Message] = []
    /// The person may not have finished their sentence. The yes to what would touch the world waits in `waiting`.
    private var isHolding = false
    private var waiting: [String: [String: Any]] = [:]

    private var past = Past()
    private var pictures = Pictures()
    /// The servers in the person's own config.toml, which stay out.
    private var theirServers: [String] = []
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    private var length: (first: Int, now: Int)?
    /// Codex was asked for a new conversation. The next message goes there, once it is ready.
    private var prepares = false
    private var spare: String?
    /// The conversation is new, and the next message has to tell what was before.
    private var isNew = false
    /// The person has said stop, and nothing since. Until they do, nothing begins.
    private var isStopped = false
    /// The model of this conversation, and of the one that is ready.
    private var talks = "", talksNext = ""
    /// How full the plan is, as it was told last.
    private var plan: [Window] = []
    /// Waits for a pause, in which there is time for a note.
    private var rest: Task<Void, Never>?

    /// `eyeline` is the program that gives it eyes and hands. `folder` must exist: it is all that commands can read
    /// without asking, but for `memory`, its notes. It also changes those without a question.
    public init(
        eyeline: URL, folder: URL, instructions: String, memory: Memory = Memory(), model: String = Choices.codex[0].id,
        places: [URL] = CodexMind.usualPlaces
    ) {
        self.model = model
        self.eyeline = eyeline
        self.folder = folder
        self.instructions = instructions
        briefing = Briefing(memory: memory)
        self.places = places
        watches = Watches(eyeline: eyeline, folder: folder.appending(path: "watch"))
        watches.onChange = { [weak self] in self?.countBackground() }
        watches.onReady = { [weak self] in self?.bring("tell_me_when", $0) }
    }

    public func start() {
        if thread != nil { return think(.ready) }
        guard server == nil else { return }
        guard let program = places.first(where: { FileManager.default.isExecutableFile(atPath: $0.path) }) else {
            return think(.failed("Codex is not installed. Install the ChatGPT app or Codex, then try again."))
        }
        let server: AppServer
        do {
            server = try AppServer(program, folder: folder)
        } catch {
            return think(.failed("Codex could not be started. \(error.localizedDescription)"))
        }
        self.server = server
        server.onMessage = { [weak self] in self?.hear($0) }
        server.onEnd = { [weak self] in
            self?.fail("Codex has stopped by itself. Try again. If it stops again, type codex in the Terminal app to see why.")
        }
        openThread(on: server)
    }

    public func tell(_ message: Message) {
        guard thread != nil else { return early.append(message) }
        if endsAtOnce { return next.append(message) }
        rest?.cancel()
        isStopped = false
        changeOver()
        let before = before(), (picture, note) = pictures.with(message.text, message.picture)
        past.hear(message.text)
        let words = before + briefing.words(message.text) + note + Work.list(watches.works)
        var input: [[String: Any]] = [["type": "text", "text": words, "text_elements": []]]
        if let picture {
            input.append(["type": "image", "url": "data:image/jpeg;base64," + picture.base64EncodedString()])
        }
        startTurn(["input": input])
    }

    // MARK: - A new conversation

    /// What was before, if the AI does not know it any more.
    private func before() -> String {
        defer { isNew = false }
        return isNew ? past.text : ""
    }

    /// Whether nobody needs any more what was seen in this conversation.
    private var canLeave: Bool {
        turn == nil && !isBeginning && !isStopped && background.isEmpty && waiting.isEmpty && questions.isEmpty && !past.isAsking
    }

    private var wanted: String { savesUsage ? Self.small : model }

    /// Ask for a new conversation, when this one is long or has the wrong model. Nobody waits for it.
    private func prepare() {
        let isLong = length.map { $0.now - $0.first >= Past.long } ?? false
        guard isLong || talks != wanted, let server, thread != nil, !prepares, spare == nil, canLeave else { return }
        prepares = true
        // When it refuses, this one goes on, and it is not asked again.
        server.ask("thread/start", conversation(briefing.startAgain(instructions)), refused: { _ in }) { [weak self] opened in
            self?.prepares = false
            self?.spare = (opened["thread"] as? [String: Any])?["id"] as? String
        }
    }

    /// To the new conversation, if it is ready and this one can end.
    private func changeOver() {
        guard canLeave, let spare, let old = thread else { return }
        (thread, self.spare) = (spare, nil)
        talks = talksNext
        // Nobody listens to the old one any more, so that Codex ends it and what it has started.
        server?.ask("thread/unsubscribe", ["threadId": old])
        length = nil
        isNew = true
        pictures.areForgotten()
    }

    public func answer(id: String, allow: Bool) {
        guard let request = questions.removeValue(forKey: id) else { return }
        server?.send(["id": request, "result": ["decision": allow ? "accept" : "decline"]])
    }

    /// Also ends the commands of this answer. What already went on in the background goes on.
    public func interrupt() {
        early = []
        next = []
        isHolding = false
        waiting = [:]
        rest?.cancel()
        past.cut()
        isStopped = true
        end()
        think(.done)
    }

    private func end() {
        guard let thread, let turn else {
            endsAtOnce = isBeginning
            return
        }
        server?.ask("turn/interrupt", ["threadId": thread, "turnId": turn])
        for (id, command) in running where command.turn == turn {
            running[id] = nil
            guard let process = command.process else { continue }
            server?.ask("thread/backgroundTerminals/terminate", ["threadId": thread, "processId": process])
        }
        self.turn = nil
    }

    /// A command, or something that Eyeline watches.
    public func stopTask(_ id: String) {
        watches.end(id)
        guard let thread, let process = running[id]?.process else { return }
        server?.ask("thread/backgroundTerminals/terminate", ["threadId": thread, "processId": process])
    }

    public func letHandsWait(_ on: Bool) {
        guard server != nil else { return }
        if on { isHolding = true } else { release() }
    }

    public func hold() -> Bool {
        guard thread != nil, turn == nil, !isBeginning else { return false }
        isHolding = true
        return true
    }

    public func release() {
        isHolding = false
        waiting.values.forEach { server?.send($0) }
        waiting = [:]
    }

    /// For what the person is never asked. It goes on at once, or when they have finished their sentence.
    private func goOn(_ request: Any, _ yes: [String: Any]) {
        let answer: [String: Any] = ["id": request, "result": yes]
        if isHolding { waiting["\(request)"] = answer } else { server?.send(answer) }
    }

    /// The answer that nobody wanted is gone.
    private func tellNext() {
        endsAtOnce = false
        let next = next
        self.next = []
        next.forEach(tell)
    }

    public func stop() {
        server?.stop()
        rest?.cancel()
        // After a failure too it knows what was before.
        (length, spare, prepares, isNew) = (nil, nil, false, !past.isEmpty)
        pictures.areForgotten()
        server = nil
        thread = nil
        turn = nil
        early = []
        next = []
        isBeginning = false
        endsAtOnce = false
        isHolding = false
        waiting = [:]
        running = [:]
        watches.clear()
        changes = [:]
        noted = []
        countBackground()
        for id in questions.keys { think(.askedNoMore(id: id)) }
        questions = [:]
    }

    // MARK: - To Codex

    private func openThread(on server: AppServer) {
        let refused: (String) -> Void = { [weak self] in self?.fail("Codex could not be started. \($0)") }
        server.ask("initialize", [
            "clientInfo": ["name": "eyeline", "title": "eyeline", "version": "1.0"],
            "capabilities": ["experimentalApi": true],
        ], refused: refused)
        server.send(["method": "initialized"])
        server.ask("account/read", refused: refused) { [weak self] login in
            if login["requiresOpenaiAuth"] as? Bool == true, !(login["account"] is [String: Any]) {
                self?.failLogin()
            }
        }
        server.ask("config/read", refused: refused) { [weak self, instructions] reply in
            guard let self else { return }
            let config = reply["config"] as? [String: Any]
            theirServers = (config?["mcp_servers"] as? [String: Any] ?? [:]).keys.sorted()
            talks = wanted
            server.ask("thread/start", conversation(briefing.start(instructions)), refused: refused) { [weak self] opened in
                guard let self else { return }
                thread = (opened["thread"] as? [String: Any])?["id"] as? String
                think(.ready)
                let early = early
                self.early = []
                early.forEach(tell)
            }
        }
    }

    private func conversation(_ instructions: String) -> [String: Any] {
        talksNext = wanted
        return [
            "cwd": folder.path,
            "ephemeral": true,
            "model": talksNext,
            "baseInstructions": instructions,
            "developerInstructions": Self.notes,
            "permissions": "eyeline-bar",
            "approvalPolicy": "on-request",
            "approvalsReviewer": "user",
            "config": settings(),
        ]
    }

    /// Goes before the person's own config.toml, for this conversation only.
    private func settings() -> [String: Any] {
        var servers: [String: Any] = [:]
        for name in theirServers { servers[name] = ["enabled": false] }
        servers["eyeline"] = [
            "command": eyeline.path,
            "args": ["mcp"],
            "env": ["EYELINE_SEES": "1", "EYELINE_WAITS": watches.folder.path],
            "enabled": true,
            "default_tools_approval_mode": "approve",
            // Comes to `ask`. Were it approved from the start, half a sentence could set it off.
            "tools": ["act": ["approval_mode": "prompt"]],
            // Else it must search for the tools before it can use them, which takes a second.
            "omit_tools_from": ["deferred", "code_mode"],
        ]
        let unwanted = [
            "apps", "goals", "hooks", "image_generation", "memories", "plugins", "shell_snapshot", "tool_suggest", "view_image",
        ]
        return [
            "mcp_servers": servers,
            "model_reasoning_effort": "low",
            "web_search": "live",
            "notify": [],
            "agents": ["enabled": false],
            "features": Dictionary(uniqueKeysWithValues: unwanted.map { ($0, false) }),
            "skills": ["include_instructions": false, "bundled": ["enabled": false]],
            "tools": ["experimental_request_user_input": ["enabled": false]],
            "permissions": ["eyeline-bar": ["filesystem": [
                ":minimal": "read", ":workspace_roots": [".": "read"], briefing.memory.folder.path: "read",
            ]]],
        ]
    }

    /// While it is busy, Codex adds this to the answer that it is working on.
    private func startTurn(_ what: [String: Any]) {
        guard let server, let thread else { return }
        isBeginning = turn == nil
        server.ask("turn/start", what.merging(["threadId": thread]) { $1 }, refused: { [weak self] in
            self?.isBeginning = false
            self?.tellNext()
            self?.think(.failed("Codex says: \($0)"))
        })
    }

    // MARK: - From Codex

    private func hear(_ message: [String: Any]) {
        guard let method = message["method"] as? String else { return }
        let params = message["params"] as? [String: Any] ?? [:]
        if let request = message["id"] { return ask(method, params, request: request) }

        let item = params["item"] as? [String: Any] ?? [:]
        // What still comes from an answer that was interrupted is not for the person.
        let isCurrent = turn != nil && params["turnId"] as? String == turn
        switch method {
        case "turn/started":
            turn = (params["turn"] as? [String: Any])?["id"] as? String
            hasSpoken = false
            isBeginning = false
            if endsAtOnce {
                end()
                tellNext()
            }
        case "turn/completed":
            if let ended = params["turn"] as? [String: Any], ended["id"] as? String == turn { finish(ended) }
        case "item/started" where isCurrent:
            begin(item)
        case "item/completed" where item["type"] as? String == "commandExecution":
            end(command: item)
        case "item/completed" where item["type"] as? String == "mcpToolCall":
            let result = item["result"] as? [String: Any]
            if item["status"] as? String == "failed" || result?["isError"] as? Bool == true { past.failed() }
            for part in result?["content"] as? [[String: Any]] ?? [] { past.read(part["text"] as? String ?? "") }
            watches.collect()
        case "item/agentMessage/delta" where isCurrent:
            hasSpoken = true
            past.say(params["delta"] as? String ?? "")
            think(.saying(params["delta"] as? String ?? ""))
        case "thread/tokenUsage/updated" where params["threadId"] as? String == thread:
            let last = (params["tokenUsage"] as? [String: Any])?["last"] as? [String: Any]
            if let now = last?["inputTokens"] as? Int { length = (length?.first ?? now, now) }
        case "account/rateLimits/updated":
            readPlan(params["rateLimits"] as? [String: Any] ?? [:])
        case "error" where isCurrent && params["willRetry"] as? Bool == true:
            think(.doing("Connecting again"))
        case "serverRequest/resolved":
            let id = "\(params["requestId"] ?? "")"
            waiting[id] = nil
            if questions.removeValue(forKey: id) != nil { think(.askedNoMore(id: id)) }
        default:
            break
        }
    }

    private func finish(_ ended: [String: Any]) {
        turn = nil
        changes = [:]
        noted = []
        countBackground()
        let isWell = ended["status"] as? String == "completed"
        briefing.ended(well: isWell, isAll: background.isEmpty)
        guard ended["status"] as? String == "failed" else {
            think(.done)
            if isWell {
                past.ended()
                prepare()
            }
            if !isStopped, briefing.wantsNote { noteInAPause() }
            return
        }
        let error = ended["error"] as? [String: Any] ?? [:]
        if error["codexErrorInfo"] as? String == "unauthorized" { return failLogin() }
        // For a used up plan it says so, and when it will go on.
        think(.failed("Codex says: \(error["message"] ?? "")"))
    }

    private func noteInAPause() {
        rest?.cancel()
        rest = Task { [weak self] in
            try? await Task.sleep(for: Briefing.quiet)
            guard let self, !Task.isCancelled, thread != nil, turn == nil, !isBeginning else { return }
            startTurn(["input": [["type": "text", "text": before() + briefing.note(), "text_elements": []]]])
        }
    }

    private func readPlan(_ limits: [String: Any]) {
        let plan = ["primary", "secondary"].compactMap { name -> Window? in
            guard let window = limits[name] as? [String: Any], let used = window["usedPercent"] as? Double,
                let minutes = window["windowDurationMins"] as? Int
            else { return nil }
            return Window(hours: minutes / 60, used: used, until: window["resetsAt"] as? Double)
        }
        guard !plan.isEmpty, plan != self.plan else { return }
        self.plan = plan
        think(.plan(plan))
    }

    private func begin(_ item: [String: Any]) {
        guard let id = item["id"] as? String, let turn else { return }
        switch item["type"] as? String {
        case "agentMessage":
            if hasSpoken {
                past.say(" ")
                think(.saying("\n"))
            }
        case "commandExecution":
            running[id] = Command(turn: turn, line: Self.line(item), process: item["processId"] as? String)
            let actions = item["commandActions"] as? [[String: Any]] ?? []
            let isReading = !actions.isEmpty && actions.allSatisfy { $0["type"] as? String != "unknown" }
            if !isReading {
                briefing.did(1)
                past.did("Bash", ["command": Self.line(item)])
            }
            think(.doing(isReading ? "Reading files" : "Running a command"))
        case "fileChange":
            let files = item["changes"] as? [[String: Any]] ?? []
            changes[id] = Self.describe(changes: files)
            if files.allSatisfy(isNote) { noted.insert(id) } else {
                briefing.did(1)
                for change in files { past.did("Write", ["file_path": change["path"] ?? ""]) }
            }
            think(.doing(noted.contains(id) ? "Making a note" : "Changing files"))
        case "webSearch":
            think(.doing("Searching the web"))
        case "mcpToolCall":
            let tool = item["tool"] as? String, arguments = item["arguments"] as? [String: Any] ?? [:]
            if tool == "act" { briefing.did((arguments["actions"] as? [Any])?.count ?? 1) }
            past.did(tool ?? "", arguments)
            think(.doing(Self.describe(tool: tool, arguments)))
        default:
            break
        }
    }

    private func isNote(_ change: [String: Any]) -> Bool {
        let paths = [change["path"], (change["kind"] as? [String: Any])?["move_path"]].compactMap { $0 as? String }
        return !paths.isEmpty && paths.allSatisfy(briefing.memory.holds)
    }

    private func end(command item: [String: Any]) {
        guard let id = item["id"] as? String, let command = running.removeValue(forKey: id), command.turn != turn else { return }
        countBackground()
        let printed = (item["aggregatedOutput"] as? String ?? "").suffix(8000)
        bring("finished_command",
            "This command has finished with exit code \(item["exitCode"] ?? "unknown"): \(command.line)\nIt printed:\n\(printed)")
    }

    /// Something that it has begun is over, and nobody has said anything.
    private func bring(_ name: String, _ output: String) {
        startTurn(["input": [], "toolOutput": ["name": name, "namespace": NSNull(), "output": output]])
    }

    private func ask(_ method: String, _ params: [String: Any], request: Any) {
        if method == "mcpServer/elicitation/request", params["serverName"] as? String == "eyeline",
            (params["_meta"] as? [String: Any])?["codex_approval_kind"] as? String == "mcp_tool_call"
        {
            // From an answer that was interrupted: it wants to do what nobody has said.
            guard turn != nil, params["turnId"] as? String == turn else {
                server?.send(["id": request, "result": ["action": "decline", "content": NSNull()]])
                return
            }
            return goOn(request, ["action": "accept", "content": NSNull()])
        }
        if method == "item/fileChange/requestApproval", !(params["grantRoot"] is String),
            noted.contains(params["itemId"] as? String ?? "") {
            return goOn(request, ["decision": "accept"])
        }
        let what: String? =
            switch method {
            case "item/commandExecution/requestApproval" where params["kind"] as? String == "command" && params["command"] is String:
                "Run a command: " + Self.line(params)
            case "item/fileChange/requestApproval":
                changes[params["itemId"] as? String ?? ""].map {
                    // One yes can stand for more than this change.
                    $0 + ((params["grantRoot"] as? String).map { "\nAnd change anything else in \($0)" } ?? "")
                }
            default:
                nil
            }
        guard var what else {
            server?.send(["id": request, "error": ["code": -32601, "message": "The person cannot be asked this here, so the answer is no."]])
            return
        }
        if let reason = params["reason"] as? String { what += "\nCodex says: \(reason)" }
        questions["\(request)"] = request
        think(.asks(id: "\(request)", what: what))
    }

    // MARK: - In plain words


    /// The command without the shell that Codex wraps around it. All that will run stays visible.
    private static func line(_ item: [String: Any]) -> String {
        let command = item["command"] as? String ?? ""
        return command.wholeMatch(of: /\/\S+ -l?c (['"])(.*)\1/.dotMatchesNewlines()).map { String($0.output.2) } ?? command
    }

    private static func describe(changes: [[String: Any]]) -> String {
        changes.map { change in
            let diff = (change["diff"] as? String).map { ":\n" + shortened($0) } ?? ""
            let path = ((change["path"] as? String ?? "") as NSString).abbreviatingWithTildeInPath
            let kind = change["kind"] as? [String: Any] ?? [:]
            return switch (kind["type"] as? String, kind["move_path"] as? String) {
            case ("add", _): "Create the file \(path)\(diff)"
            case ("delete", _): "Delete the file \(path)"
            case (_, let target?): "Change the file \(path) and move it to \((target as NSString).abbreviatingWithTildeInPath)\(diff)"
            default: "Change the file \(path)\(diff)"
            }
        }.joined(separator: "\n")
    }

    private static func describe(tool: String?, _ arguments: [String: Any]) -> String {
        switch tool {
        case "elements": return "Looking for the right button"
        case "wait_for_change": return "Waiting for the screen to change"
        case "watch": return "Watching the screen"
        case "tell_me_when": return "Watching until it is ready"
        case "act": break
        default: return "Looking at the screen"
        }
        if arguments["script"] is String { return "Working it out" }
        let actions = Work.actions(arguments)
        let action = actions.first { $0["type"] as? String != "wait" } ?? [:]
        return switch action["type"] as? String {
        case "click": "Clicking"
        case "type": "Typing"
        case "key": "Pressing keys"
        case "scroll": "Scrolling"
        case "drag": "Dragging"
        case "move": "Moving the pointer"
        case "open_app": "Opening \(action["app"] as? String ?? "an app")"
        default: "Waiting"
        }
    }

    // MARK: -

    private func countBackground() {
        let commands = running.filter { $0.value.turn != turn }.map { Errand(id: $0.key, name: "Running \($0.value.line)") }
        let errands = (commands + watches.works.map(\.errand)).sorted { $0.id < $1.id }
        guard errands != background else { return }
        background = errands
        think(.background(errands))
    }

    private func fail(_ reason: String) {
        stop()
        think(.failed(reason))
    }

    private func failLogin() {
        stop()
        think(.signedOut)
    }

    public func signIn() async -> Bool {
        guard let codex = places.first(where: { FileManager.default.isExecutableFile(atPath: $0.path) }) else { return false }
        return await login.open(codex, ["login"])
    }

    public func cancelSignIn() { login.cancel() }

    private func think(_ thought: Thought) {
        onThought?(thought)
    }
}

/// The child process: one JSON object on each line, in both directions.
@MainActor private final class AppServer {
    private struct Question {
        var refused: (String) -> Void
        var answered: ([String: Any]) -> Void
    }

    var onMessage: (([String: Any]) -> Void)?
    var onEnd: (() -> Void)?

    private let process = Process()
    private let input = Pipe()
    /// A picture is larger than the pipe, so writing waits for Codex to read. The bar must not wait with it.
    private let writing = DispatchQueue(label: "codex.writing")
    private var unread = Data()
    private var lastID = 0
    private var waiting: [Int: Question] = [:]

    init(_ program: URL, folder: URL) throws {
        let output = Pipe()
        process.executableURL = program
        process.arguments = ["app-server"]
        process.currentDirectoryURL = folder
        // Codex from npm needs node, which is in the same folder.
        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "\(program.deletingLastPathComponent().path):\(environment["PATH"] ?? "/usr/bin:/bin")"
        process.environment = environment
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        // Writing to a Codex that has died must not end the bar.
        _ = fcntl(input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)

        let (chunks, stream) = AsyncStream<Data>.makeStream()
        output.fileHandleForReading.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty { handle.readabilityHandler = nil } else { stream.yield(chunk) }
        }
        process.terminationHandler = { _ in stream.finish() }
        try process.run()
        Task { [weak self] in
            for await chunk in chunks { self?.read(chunk) }
            self?.onEnd?()
        }
    }

    func send(_ message: [String: Any]) {
        guard var line = try? JSONSerialization.data(withJSONObject: message) else { return }
        line.append(UInt8(ascii: "\n"))
        writing.async { [handle = input.fileHandleForWriting, line] in try? handle.write(contentsOf: line) }
    }

    func ask(
        _ method: String, _ params: [String: Any] = [:],
        refused: @escaping (String) -> Void = { _ in }, answered: @escaping ([String: Any]) -> Void = { _ in }
    ) {
        lastID += 1
        waiting[lastID] = Question(refused: refused, answered: answered)
        send(["id": lastID, "method": method, "params": params])
    }

    /// Codex ends its own children. It also stops when the bar dies, because its input ends then.
    func stop() {
        onMessage = nil
        onEnd = nil
        waiting = [:]
        process.terminate()
    }

    private func read(_ chunk: Data) {
        unread.append(chunk)
        while let end = unread.firstIndex(of: UInt8(ascii: "\n")) {
            let line = unread[..<end]
            unread = Data(unread[(end + 1)...])
            guard let message = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { continue }
            if message["method"] != nil {
                onMessage?(message)
            } else if let id = message["id"] as? Int, let question = waiting.removeValue(forKey: id) {
                if let error = message["error"] as? [String: Any] {
                    question.refused(error["message"] as? String ?? "")
                } else {
                    question.answered(message["result"] as? [String: Any] ?? [:])
                }
            }
        }
    }
}
