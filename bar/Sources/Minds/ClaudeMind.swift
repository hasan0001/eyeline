import BarCore
import Foundation

/// The user's own Claude Code, as one long conversation with one `claude` program.
/// The protocol: https://code.claude.com/docs/en/agent-sdk/typescript
@MainActor public final class ClaudeMind: Mind {
    public var onThought: ((Thought) -> Void)?
    /// When an answer gets how far, for the notes that tell what it waits for. Never what was said or seen.
    public var onMoment: ((String) -> Void)?
    /// The owner's switch "Work without asking".
    public var worksAlone: Bool {
        get { briefing.worksAlone }
        set { briefing.worksAlone = newValue }
    }
    /// The small model talks: the owner wants it, or the plan is small.
    public var savesUsage = false
    public var canSaveUsage: Bool { true }

    private let eyeline: URL
    private let folder: URL
    private var briefing: Briefing
    private let model: String
    private let claude: URL?
    private let login = SignIn()
    private let settings: URL
    private var child: Child?
    /// Something was said, and nothing has separated it yet from what is said next.
    private var midSentence = false
    /// Why the last answer failed, in Claude Code's own word.
    private var problem: String?
    private var turns = Turns()
    /// What the person is to be told when an `act` has finished their order, by the id of the tool. Eyeline's connector decides
    /// whether it has. `isNewest`: they have said nothing else since.
    private var closings: [String: (words: String, isNewest: Bool)] = [:]
    /// They have been told, and the AI has only had a last look since.
    private var isSettled = false
    /// The next message came during that look. What is still to come of the answer before counts for nothing.
    private var hasGoneOn = false
    /// The person may not have finished their sentence. What would touch the world waits in `waiting`.
    private var isHolding = false
    private var waiting: [Wish] = []
    /// What goes on in the background.
    private var works: [Work] = []
    /// What Eyeline watches for the AI until it is ready, by the id of the tool: in words, and whether it still keeps the AI
    /// waiting.
    private var watches: [String: (what: String, isInTheWay: Bool)] = [:]

    private var past = Past()
    private var pictures = Pictures()
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    private var length: (first: Int, now: Int)?
    /// The message that makes Claude Code begin anew, and whether it is at it.
    private var anew: (id: String, isAtIt: Bool)?
    /// It has begun anew, and the next message has to tell it what was before.
    private var isNew = false
    /// The person has said stop, and nothing since. Until they do, nothing begins.
    private var isStopped = false
    /// This version cannot begin anew.
    private var neverAnew = false
    /// When Claude Code last asked Claude, and whether it asks to keep only for the short time what it adds.
    private var asked: ContinuousClock.Instant?
    private var keepsShort = false
    /// The model that is in use.
    private var talks = ""
    /// How full the plan is, as it was told last.
    private var plan: [Window] = []
    /// Waits for a pause, in which there is time for a note.
    private var rest: Task<Void, Never>?

    /// In tokens: what is worth a new beginning after a pause, when all of it would have to be read as new.
    private static let cold = 4000
    /// How long Anthropic keeps what it has read: the instructions, and the conversation itself, which costs less that way.
    private static let kept = Duration.seconds(55 * 60), keptShort = Duration.seconds(290)
    static let small = "claude-haiku-5-5"

    /// - Parameters:
    ///   - eyeline: the eyeline program, for its tools.
    ///   - folder: where it works, a folder of eyeline's own. Files anywhere else need the person's yes.
    ///   - memory: its notes, which it reads and writes without a question.
    public convenience init(
        eyeline: URL, folder: URL, memory: Memory = Memory(), model: String = "claude-sonnet-5-6", claude: URL? = nil
    ) {
        self.init(
            eyeline: eyeline, folder: folder, memory: memory, model: model, claude: claude ?? Places.find("claude"),
            settings: .homeDirectory.appending(path: ".claude/settings.json"))
    }

    init(eyeline: URL, folder: URL, memory: Memory, model: String, claude: URL?, settings: URL) {
        self.eyeline = eyeline
        self.folder = folder
        briefing = Briefing(memory: memory)
        self.model = model
        self.claude = claude
        self.settings = settings
    }

    public func start() {
        if child != nil { return think(.ready) }
        guard let claude else {
            return think(.failed("Claude Code is not on this Mac. Get it at claude.com/claude-code and log in."))
        }
        guard let denied = denied() else {
            return think(.failed("Your Claude Code settings cannot be read, so it is not clear what you forbid it."))
        }
        midSentence = false
        problem = nil
        turns = Turns()
        (closings, isSettled, hasGoneOn) = ([:], false, false)
        isHolding = false
        (waiting, works, watches) = ([], [], [:])
        // After a failure too it knows what was before.
        (length, anew, isNew, isStopped) = (nil, nil, !past.isEmpty, false)
        (asked, keepsShort) = (nil, false)
        pictures.areForgotten()
        rest?.cancel()
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            child = try Child(
                claude, arguments: arguments(denied), environment: environment(claude), folder: folder,
                onLine: { [weak self] in self?.hear($0) },
                onEnd: { [weak self] in
                    self?.fail("Claude Code stopped by itself. If that happens again, type claude update in Terminal.")
                })
        } catch {
            return think(.failed("Claude Code could not be started. \(error.localizedDescription)"))
        }
        send(["type": "control_request", "request_id": "start", "request": ["subtype": "initialize"]])
    }

    public func tell(_ message: Message) {
        onMoment?("asked")
        rest?.cancel()
        isStopped = false
        takeModel()
        let idle = asked.map { ContinuousClock.now - $0 }
        if let idle, idle > Self.keptShort, canBeginAnew(Self.cold), turns.areOver { beginAnew() }
        keep(short: idle.map { $0 < Self.kept } ?? false)
        if isSettled {
            // The answer before is over for them, and its last words must not become the first ones of the next.
            turns.letGo()
            past.ended()
            briefing.ended(well: true, isAll: works.isEmpty)
            (isSettled, hasGoneOn) = (false, true)
        }
        for tool in closings.keys { closings[tool]?.isNewest = false }
        briefing.saves = savesUsage
        let before = before(), (picture, note) = pictures.with(message.text, message.picture)
        past.hear(message.text)
        // "now" from a human: a tool that is running goes on in the background, and Claude hears this at once.
        // With `client_composed` it would be cut off instead (2.1.332).
        // What somebody types is never a command to Claude Code itself.
        let words = message.text.hasPrefix("/") ? "The user says: " + message.text : message.text
        tell(before + briefing.words(words) + note + Work.list(works), picture, priority: "now")
    }

    // MARK: - A new beginning

    /// What was before, if the AI does not know it any more.
    private func before() -> String {
        guard isNew else { return "" }
        isNew = false
        return briefing.anew() + past.text
    }

    /// Whether the conversation has grown by `most` tokens, and nobody needs what was seen in it any more.
    private func canBeginAnew(_ most: Int) -> Bool {
        guard let length, length.now - length.first >= most else { return false }
        return !neverAnew && !isStopped && anew == nil && works.isEmpty && waiting.isEmpty && !past.isAsking
    }

    /// Claude Code forgets the conversation, but not its instructions. This takes half a second and asks no AI.
    private func beginAnew() {
        anew = (tell("/clear", priority: "now"), false)
        isNew = true
        pictures.areForgotten()
    }

    /// What is added to a conversation is read again within seconds or not at all, and costs less when it is kept for five
    /// minutes only. The instructions are kept for an hour, so they have to be sent before that.
    private func keep(short: Bool) {
        guard keepsShort != short else { return }
        keepsShort = short
        ask(["subtype": "apply_flag_settings", "settings": ["promptCacheTtl": short ? "5m" : "1h"]])
    }

    private var wanted: String { savesUsage ? Self.small : model }

    /// The model that does the talk. Every model reads the whole conversation as new, so the change comes with a new
    /// beginning, and waits while something is open.
    private func takeModel() {
        guard child != nil, talks != wanted else { return }
        if length != nil {
            guard canBeginAnew(0), turns.areOver else { return }
            beginAnew()
        }
        talks = wanted
        ask(["subtype": "set_model", "model": talks])
    }

    /// How long the conversation is: `usage` tells what Claude has read for this step.
    private func measure(_ usage: [String: Any]) {
        let now = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"]
            .reduce(0) { $0 + (usage[$1] as? Int ?? 0) }
        asked = .now
        length = (length?.first ?? now, now)
    }

    /// It comes by itself with the first answer and with every percent. Nothing of it comes without a plan.
    private func readPlan(_ windows: [String: Any]) {
        let plan = [("five_hour", 5), ("seven_day", 7 * 24)].compactMap { name, hours -> Window? in
            guard let window = windows[name] as? [String: Any], let used = window["utilization"] as? Double else { return nil }
            // It is a part of one, in floating point: 0.57 is 56.99999999999999.
            return Window(hours: hours, used: (used * 1000).rounded() / 10, until: window["resetsAt"] as? Double)
        }
        guard !plan.isEmpty, plan != self.plan else { return }
        self.plan = plan
        think(.plan(plan))
    }

    @discardableResult
    private func tell(_ words: String, _ picture: Data? = nil, priority: String) -> String {
        var content: [[String: Any]] = [["type": "text", "text": words]]
        if let picture {
            let source = ["type": "base64", "media_type": "image/jpeg", "data": picture.base64EncodedString()]
            content.insert(["type": "image", "source": source], at: 0)
        }
        let id = UUID().uuidString.lowercased()
        turns.tell(id)
        send([
            "type": "user", "uuid": id, "priority": priority, "origin": ["kind": "human"],
            "parent_tool_use_id": NSNull(), "message": ["role": "user", "content": content],
        ])
        return id
    }

    public func answer(id: String, allow: Bool) {
        answer(id, allow ? ["behavior": "allow"] : ["behavior": "deny", "message": "The user said no."])
    }

    private func answer(_ id: String, _ answer: [String: Any]) {
        send([
            "type": "control_response",
            "response": ["subtype": "success", "request_id": id, "response": answer],
        ])
    }

    public func interrupt() {
        isHolding = false
        waiting = []
        for tool in watches.keys { watches[tool]?.isInTheWay = false }
        turns.interrupt()
        (closings, isSettled, hasGoneOn) = ([:], false, false)
        rest?.cancel()
        past.cut()
        isStopped = true
        midSentence = false
        ask(["subtype": "interrupt", "cancel_queued": true])
        think(.done)
    }

    public func stopTask(_ id: String) { ask(["subtype": "stop_task", "task_id": id]) }

    public func letHandsWait(_ on: Bool) {
        guard child != nil else { return }
        if on { isHolding = true } else { release() }
    }

    /// While it saves, nothing goes out before the sentence is over: half a sentence costs as much as a whole one.
    public func hold() -> Bool {
        guard child != nil, turns.areOver, !savesUsage else { return false }
        isHolding = true
        return true
    }

    public func release() {
        isHolding = false
        waiting.forEach(allow)
        waiting = []
    }

    /// What the AI wants to do and the person is never asked for. It goes on at once, or when they have finished their sentence.
    private func goOn(_ wish: Wish) {
        if isHolding { waiting.append(wish) } else { allow(wish) }
    }

    private func allow(_ wish: Wish) {
        var answer: [String: Any] = ["behavior": "allow"]
        // A watch of the conversation itself belongs to no task, so that it goes on when only the words are stopped.
        if wish.tool == "mcp__eyeline__act" || (wish.tool == Self.watching && wish.agent != nil) {
            // Not the AI but Claude Code says who it is. The engine gives each app to one of them at a time, and ends the
            // watch of a task with the task.
            let work = works.first { $0.id == wish.agent }
            answer["updatedInput"] = wish.input.merging(["task": [
                "id": wish.agent ?? "", "name": work?.name ?? "", "running": works.map(\.id),
            ]]) { $1 }
        }
        self.answer(wish.id, answer)
        if wish.tool == Self.watching, wish.agent == nil { letGo(wish) }
    }

    /// The AI would sit and wait for what Eyeline watches. A message makes Claude Code move that to the background, unless
    /// it was ready at once.
    private func letGo(_ wish: Wish) {
        watches[wish.toolUse] = (Work.watch(wish.input), true)
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            guard watches[wish.toolUse]?.isInTheWay == true, child != nil else { return }
            tell(goesOn, priority: "now")
        }
    }

    private func ask(_ request: [String: Any]) {
        send(["type": "control_request", "request_id": UUID().uuidString, "request": request])
    }

    public func stop() {
        rest?.cancel()
        child?.stop()
        child = nil
    }

    // MARK: - What Claude Code is started with

    /// These come to `goOn`. Were they allowed from the start, half a sentence could set them off.
    private static let free: Set = ["mcp__eyeline__act", watching, "WebSearch", "Agent", "TaskStop"]
    private static let watching = "mcp__eyeline__tell_me_when"

    private func arguments(_ denied: [String]) -> [String] {
        let server: [String: Any] = [
            "command": eyeline.path, "args": ["mcp"], "env": ["EYELINE_SEES": "1", "EYELINE_WAITS": "1", "EYELINE_TELLS": "1"],
            "alwaysLoad": true,
        ]
        let agent: [String: Any] = [
            "description": """
                Does one job of many steps on its own while you go on: in an app that nobody else uses meanwhile, or \
                research, files and commands. It knows only what you tell it.
                """,
            "prompt": helper(worksAlone: worksAlone), "background": true, "model": "inherit",
            "disallowedTools": ["mcp__eyeline__open_bar", "mcp__eyeline__watch", "mcp__eyeline__wait_for_change"],
        ]
        talks = wanted
        return [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages",
            "--verbose", "--model", talks, "--fallback-model", "sonnet", "--effort", "low",
            "--system-prompt", briefing.start(instructions(for: .claude(helpers: Self.helpers))) + "\n\nThe user's home folder is \(NSHomeDirectory()).",
            // Nothing of the user's own setup but what it forbids. Nothing said or seen is kept on disk but its notes.
            "--setting-sources", "", "--settings",
            json(["permissions": [
                "deny": denied, "ask": ["WebSearch", "Agent", "TaskStop"],
                "allow": ["Read(/\(briefing.memory.folder.path)/**)"],
            ]]),
            "--strict-mcp-config", "--mcp-config", json(["mcpServers": ["eyeline": server]]),
            "--no-session-persistence",
            "--agents", json(["background": agent]),
            "--tools", "Agent,Bash,Read,Edit,Write,WebSearch,WebFetch,TaskStop",
            // To find a file or a folder by its name changes nothing, and is no reason for a question.
            "--allowedTools", "mcp__eyeline__look", "mcp__eyeline__elements", "mcp__eyeline__watch",
            "mcp__eyeline__wait_for_change", "Bash(mdfind:*)",
            "--permission-prompt-tool", "stdio",
        ]
    }

    private func environment(_ claude: URL) -> [String: String] {
        var environment = SignIn.environment(for: claude)
        environment["CLAUDE_CODE_DISABLE_AUTO_MEMORY"] = "1"
        environment["CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS"] = "1"
        environment["CLAUDE_CODE_STARTUP_FAILURE_RESULTS"] = "1"
        environment["CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS"] = String(Self.helpers)
        // Nobody waits minutes for a spoken answer: after five seconds without a connection it says so.
        environment["CLAUDE_CODE_MAX_RETRIES"] = "3"
        // Every message brings a picture. A long conversation is slower, and the summary takes six seconds.
        environment["CLAUDE_CODE_AUTO_COMPACT_WINDOW"] = "200000"
        return environment
    }

    /// So many jobs with many steps go on in the background at once. They run in the one Claude Code that is there, but each
    /// uses an app, and a small computer has little room for apps that work at the same time.
    static let helpers = ProcessInfo.processInfo.physicalMemory > 8 << 30 && ProcessInfo.processInfo.activeProcessorCount > 4 ? 3 : 2

    /// What the user forbids Claude Code everywhere. Their path rules count from the folder they work in or from
    /// their settings, so here they are made to hold for every folder. Nil when the settings cannot be read.
    private func denied() -> [String]? {
        guard FileManager.default.fileExists(atPath: settings.path) else { return [] }
        guard let data = try? Data(contentsOf: settings),
            let all = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return nil }
        let rules = (all["permissions"] as? [String: Any])?["deny"] as? [String] ?? []
        return rules.flatMap { rule -> [String] in
            guard let (_, tool, path) = rule.wholeMatch(of: /(Read|Edit|Write)\((.+)\)/)?.output,
                !path.hasPrefix("//"), !path.hasPrefix("~")
            else { return [rule] }
            if path.hasPrefix("/") { return ["\(tool)(~/.claude\(path))"] }
            return [rule, "\(tool)(//**/\(path.trimmingPrefix("./").trimmingPrefix("**/")))"]
        }
    }

    // MARK: - What Claude Code says

    private func hear(_ line: Data) {
        guard let said = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return }
        let id = said["request_id"] as? String ?? ""
        switch said["type"] as? String {
        case "control_response":
            guard let response = said["response"] as? [String: Any], response["request_id"] as? String == "start"
            else { return }
            let account = (response["response"] as? [String: Any])?["account"] as? [String: Any]
            if account?["tokenSource"] as? String == "none" { return failLogin() }
            think(.account(Account(claude: account?["subscriptionType"] as? String)))
            think(.ready)
        case "control_request":
            let request = said["request"] as? [String: Any] ?? [:]
            let tool = request["tool_name"] as? String ?? "", input = request["input"] as? [String: Any] ?? [:]
            let wish = Wish(
                id: id, tool: tool, input: input, toolUse: request["tool_use_id"] as? String ?? "", agent: request["agent_id"] as? String)
            // From an answer that was interrupted: it wants to do what nobody has said. What works in the background goes on.
            if turns.isStale, wish.agent == nil { return answer(id: id, allow: false) }
            if let at = works.firstIndex(where: { $0.id == wish.agent }) { works[at].doing = Work.step(tool, input) }
            if Self.free.contains(tool) || (["Edit", "Write"].contains(tool) && isNote(input)) { return goOn(wish) }
            think(.asks(id: id, what: Self.question(tool, input)))
        case "control_cancel_request":
            waiting.removeAll { $0.id == id }
            think(.askedNoMore(id: id))
        case "command_lifecycle":
            let message = said["command_uuid"] as? String ?? "", state = said["state"] as? String ?? ""
            turns.follow(message, state)
            guard anew?.id == message else { return }
            anew = ["completed", "cancelled"].contains(state) ? nil : (message, state == "started")
            // It still knows everything. A version that cannot begin anew is not asked again.
            if anew == nil, length != nil {
                isNew = false
                neverAnew = neverAnew || state == "completed"
            }
        case "conversation_reset": length = nil
        case "rate_limit_event":
            readPlan((said["rate_limit_info"] as? [String: Any])?["unifiedWindows"] as? [String: Any] ?? [:])
        case "stream_event" where (said["event"] as? [String: Any])?["type"] as? String == "message_start":
            if !(said["parent_tool_use_id"] is String) {
                measure(((said["event"] as? [String: Any])?["message"] as? [String: Any])?["usage"] as? [String: Any] ?? [:])
            }
            if !turns.isStale { turns.isRunning = true }
        case "stream_event" where !turns.isStale:
            turns.isRunning = true
            stream(said["event"] as? [String: Any] ?? [:])
        case "assistant" where said["parent_tool_use_id"] is NSNull && !turns.isStale:
            problem = said["error"] as? String ?? problem
            let content = (said["message"] as? [String: Any])?["content"] as? [[String: Any]] ?? []
            for tool in content where tool["type"] as? String == "tool_use" {
                let name = tool["name"] as? String ?? "", input = tool["input"] as? [String: Any] ?? [:]
                onMoment?("begins \(name.replacing("mcp__eyeline__", with: ""))\(input["script"] is String ? " by script" : "")")
                if !isNote(input) { past.did(name, input) }
                if !Self.looks.contains(name) { isSettled = false }
                if name == "mcp__eyeline__act", let id = tool["id"] as? String { closings[id] = (input["done"] as? String).map { ($0, true) } }
                switch name {
                case "mcp__eyeline__act": briefing.did((input["actions"] as? [Any])?.count ?? 1)
                case "Bash", "Edit", "Write": if !isNote(input) { briefing.did(1) }
                default: break
                }
                think(.doing(isNote(input) ? name == "Read" ? "Reading its notes" : "Making a note" : Self.doing(name, input)))
            }
        case "user":
            let content = (said["message"] as? [String: Any])?["content"] as? [[String: Any]] ?? []
            for tool in content.compactMap({ $0["tool_use_id"] as? String }) { watches[tool]?.isInTheWay = false }
            if !(said["parent_tool_use_id"] is String), !content.isEmpty { onMoment?("has done it") }
            for result in content where !(said["parent_tool_use_id"] is String) {
                if result["is_error"] as? Bool == true { past.failed() }
                let parts = (result["content"] as? [[String: Any]] ?? []).map { $0["text"] as? String ?? "" }
                parts.forEach { past.read($0) }
                settle(result, parts)
            }
        case "system":
            switch said["subtype"] as? String {
            case "background_tasks_changed":
                let tasks = (said["tasks"] as? [[String: Any]] ?? []).filter(Work.counts)
                let still = Set(tasks.compactMap { $0["task_id"] as? String }), before = works.map(\.errand)
                // What came of the one that ended is told next, without being asked.
                if tasks.isEmpty || works.contains(where: { !still.contains($0.id) }) { turns.expectMore() }
                works.removeAll { !still.contains($0.id) }
                works += tasks.compactMap(Work.init).filter { new in !works.contains { $0.id == new.id } }
                if works.map(\.errand) != before { think(.background(works.map(\.errand))) }
            case "task_started":
                guard let at = works.firstIndex(where: { $0.id == said["task_id"] as? String }) else { return }
                if let watch = watches[said["tool_use_id"] as? String ?? ""] {
                    works[at].name = watch.what
                    think(.background(works.map(\.errand)))
                }
            case "status" where said["status"] as? String == "requesting":
                turns.isRunning = true
            case "status" where said["status"] as? String == "compacting" && !turns.isStale:
                think(.doing("Sorting its memory"))
            case "api_retry" where !turns.isStale:
                think(.doing("Trying to reach Claude"))
            default: break
            }
        case "result":
            end(said)
        default: break
        }
    }

    /// The person hears at once that it is done, and not only when the AI has seen it and said so, which takes it seconds.
    private func settle(_ result: [String: Any], _ parts: [String]) {
        guard let done = (result["tool_use_id"] as? String).flatMap({ closings.removeValue(forKey: $0) }), result["is_error"] as? Bool != true,
            !turns.isStale, let words = parts.lazy.compactMap({ Self.told($0, of: done.words) }).first
        else { return }
        if midSentence { think(.saying(" ")) }
        midSentence = false
        past.say(words + " ")
        think(.saying(words))
        // Or else what they have said meanwhile would count as done.
        guard done.isNewest else { return }
        isSettled = true
        think(.settled)
    }

    /// What the person has been told, by a part of an answer of the connector that says nothing else first. It is just what the AI
    /// wanted to say, whatever words of the screen stand in there.
    static func told(_ part: String, of done: String) -> String? {
        guard part.hasPrefix(hasTold) else { return nil }
        let rest = part.dropFirst(hasTold.count)
        guard let quoted = rest.prefixMatch(of: /"(?:[^"\\]|\\.)*"/)?.output, let words = try? JSONDecoder().decode(String.self, from: Data(quoted.utf8)) else { return nil }
        let inOneLine = { (text: String) in text.split(whereSeparator: \.isWhitespace).joined(separator: " ") }
        return !inOneLine(words).isEmpty && inOneLine(words) == inOneLine(done) ? inOneLine(words) : nil
    }
    private static let hasTold = "They have just been told: "

    /// These change nothing.
    private static let looks: Set = ["mcp__eyeline__look", "mcp__eyeline__elements", "mcp__eyeline__watch", "mcp__eyeline__wait_for_change", "Read"]

    private func isNote(_ input: [String: Any]) -> Bool {
        (input["file_path"] as? String).map(briefing.memory.holds) ?? false
    }

    private func stream(_ event: [String: Any]) {
        switch event["type"] as? String {
        case "content_block_start" where midSentence:
            midSentence = false
            past.say(" ")
            think(.saying(" "))
        case "content_block_delta":
            guard let text = (event["delta"] as? [String: Any])?["text"] as? String else { return }
            if !midSentence { onMoment?("speaks") }
            midSentence = true
            past.say(text)
            think(.saying(text))
        default: break
        }
    }

    private func end(_ result: [String: Any]) {
        let wasStale = turns.end()
        (closings, isSettled) = ([:], false)
        onMoment?("is over")
        // Nobody has said that, so nobody waits for an answer.
        if anew?.isAtIt == true { return }
        // The next message has cut this answer short, and its own answer follows.
        if result["queued_turn_count"] as? Int ?? 0 > 0 { return }
        midSentence = false
        if wasStale, hasGoneOn { return }
        defer { problem = nil }
        let cutShort = (result["terminal_reason"] as? String)?.hasPrefix("aborted") == true
        let failed = result["is_error"] as? Bool == true
        let isWell = !failed && !cutShort && !wasStale
        if isWell { past.ended() }
        briefing.ended(well: isWell, isAll: works.isEmpty)
        guard failed, !cutShort else {
            if wasStale { return }
            think(.done)
            if isWell, canBeginAnew(Past.long) { beginAnew() }
            if !isStopped, works.isEmpty, briefing.wantsNote { noteInAPause() }
            return
        }
        if result["startup_failure_reason"] is String {
            return fail("Claude Code could not start. Open Terminal, type claude, and see what it says.")
        }
        switch problem {
        case "authentication_failed", "oauth_org_not_allowed": failLogin()
        case "rate_limit", "billing_error":
            let reason = (result["result"] as? String ?? "").replacing(" · ", with: ", ")
            think(.failed("Claude cannot go on now. \(reason)"))
        default:
            think(.failed(
                result["api_error_status"] is Int
                    ? "Claude has trouble answering. Try again in a moment."
                    : "Claude cannot be reached. Check the internet connection."))
        }
    }

    private func noteInAPause() {
        rest?.cancel()
        rest = Task { [weak self] in
            try? await Task.sleep(for: Briefing.quiet)
            guard let self, !Task.isCancelled, child != nil else { return }
            // "later": behind what the person may be saying at this moment.
            tell(before() + briefing.note(), priority: "later")
        }
    }

    private func failLogin() {
        stop()
        works = []
        think(.background([]))
        think(.signedOut)
    }

    public func signIn() async -> Bool {
        guard let claude else { return false }
        return await login.open(claude, ["auth", "login"])
    }

    public func cancelSignIn() { login.cancel() }

    /// For what needs a new start.
    private func fail(_ reason: String) {
        stop()
        works = []
        think(.background([]))
        think(.failed(reason))
    }

    private func think(_ thought: Thought) { onThought?(thought) }

    private func send(_ message: [String: Any]) { child?.write(Data(json(message).utf8)) }
}

/// Something that the AI, or one of its helpers in the background, wants to do.
private struct Wish {
    var id: String
    var tool: String
    var input: [String: Any]
    var toolUse: String
    /// The id of the task in the background that wants it.
    var agent: String?
}

/// Something that goes on in the background.
struct Work {
    var id: String
    var name: String
    var began = ContinuousClock.now
    /// Its last step, for the AI to tell when it is asked.
    var doing = ""

    init?(_ task: [String: Any]) {
        guard let id = task["task_id"] as? String else { return nil }
        (self.id, name) = (id, task["description"] as? String ?? "")
        // What it waits for is told right after this.
        if name.hasSuffix("tell_me_when") { name = "Waiting" }
    }

    init(id: String, name: String) { (self.id, self.name) = (id, name) }

    var errand: Errand { Errand(id: id, name: name) }

    /// A step that went to the background only because the person spoke is over in a moment.
    static func counts(_ task: [String: Any]) -> Bool {
        let name = task["description"] as? String ?? ""
        return task["ambient"] as? Bool != true && (task["task_type"] as? String != "mcp_task" || name.hasSuffix("tell_me_when"))
    }

    static func watch(_ input: [String: Any]) -> String {
        let app = input["app"] as? String ?? ""
        if let words = input["says"] as? String { return "Waiting until \(app) says \u{201C}\(words)\u{201D}" }
        if let words = input["gone"] as? String { return "Waiting until \(app) no longer says \u{201C}\(words)\u{201D}" }
        let file = (input["file"] as? NSString)?.abbreviatingWithTildeInPath
        return "Waiting for " + (file.map { "the file \($0)" } ?? app)
    }

    /// What `act` is to do, each with the app that stands beside them all, unless it names its own.
    static func actions(_ input: [String: Any]) -> [[String: Any]] {
        let app = (input["app"] as? String).map { ["app": $0] } ?? [:]
        return (input["actions"] as? [[String: Any]] ?? []).map { $0.merging(app) { own, _ in own } }
    }

    @MainActor static func step(_ tool: String, _ input: [String: Any]) -> String {
        let app = actions(input).lazy.compactMap { $0["app"] as? String }.first ?? input["app"] as? String
        return ClaudeMind.doing(tool, input) + (app.map { " in \($0)" } ?? "")
    }

    /// For the AI, with what the person says. Nothing when nothing goes on.
    static func list(_ works: [Work]) -> String {
        guard !works.isEmpty else { return "" }
        let all = works.map { work in
            let doing = work.doing.isEmpty ? "" : ", last step: \(work.doing)"
            return "\(work.name), for \(Int((.now - work.began) / .seconds(1))) seconds\(doing) (task_id \(work.id))"
        }
        return "\n(In the background now: \(all.joined(separator: "; ")).)"
    }
}

// MARK: - In words for the person

extension ClaudeMind {
    static func doing(_ tool: String, _ input: [String: Any]) -> String {
        switch tool {
        case "mcp__eyeline__look": "Looking at the screen"
        case "mcp__eyeline__watch": "Watching the screen"
        case "mcp__eyeline__elements": "Looking for the right button"
        case "mcp__eyeline__wait_for_change": "Waiting for the screen to change"
        case watching: "Watching until it is ready"
        case "mcp__eyeline__act": input["script"] is String ? "Working it out" : steps(Work.actions(input))
        case "WebSearch": "Searching the web"
        case "WebFetch": "Reading a web page"
        case "Read": "Reading a file"
        case "Edit", "Write": "Writing a file"
        case "Bash": "Running a command"
        case "Agent": "Starting a task in the background"
        case "TaskStop": "Stopping a task"
        default: "Working"
        }
    }

    private static func steps(_ actions: [[String: Any]]) -> String {
        var steps: [String] = []
        for action in actions {
            let step: String? =
                switch action["type"] as? String {
                case "click": "clicking"
                case "type": "typing"
                case "key": "pressing keys"
                case "scroll": "scrolling"
                case "drag": "dragging"
                case "open_app": "opening \(action["app"] as? String ?? "an app")"
                case "open": action["url"] is String ? "opening a page" : "opening a file"
                default: nil
                }
            if let step, step != steps.last { steps.append(step) }
        }
        let line = steps.joined(separator: ", ")
        return line.isEmpty ? "Using the mouse" : line.prefix(1).uppercased() + line.dropFirst()
    }

    static func question(_ tool: String, _ input: [String: Any]) -> String {
        let file = NSString(string: input["file_path"] as? String ?? "").abbreviatingWithTildeInPath
        switch tool {
        case "Bash":
            let purpose = (input["description"] as? String).map { " (\($0))" } ?? ""
            return "Run a command\(purpose): \(input["command"] as? String ?? "")"
        case "Read": return "Read the file \(file)"
        case "Edit":
            let old = shortened(input["old_string"] as? String ?? ""), new = shortened(input["new_string"] as? String ?? "")
            let all = input["replace_all"] as? Bool == true ? " everywhere" : ""
            return "Change the file \(file). Replace\(all):\n\(old)\nwith:\n\(new)"
        case "Write": return "Write the file \(file):\n\(shortened(input["content"] as? String ?? ""))"
        case "WebFetch": return "Open the web page \(input["url"] as? String ?? "")"
        default: return "Use the tool \(tool)"
        }
    }
}

private func json(_ value: [String: Any]) -> String {
    // Only strings, numbers, lists and dictionaries go in, and those never fail.
    String(decoding: try! JSONSerialization.data(withJSONObject: value, options: .withoutEscapingSlashes), as: UTF8.self)
}
