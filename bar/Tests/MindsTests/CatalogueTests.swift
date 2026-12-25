import BarCore
import Foundation
import Testing

@testable import Minds

/// Settings that never reach the disk.
private final class Settings: UserDefaults {
    nonisolated(unsafe) var kept: [String: String] = [:]
    override func string(forKey name: String) -> String? { kept[name] }
    override func set(_ value: Any?, forKey name: String) { kept[name] = value as? String }
    override func removeObject(forKey name: String) { kept[name] = nil }
}

@MainActor @Suite(.timeLimit(.minutes(1))) struct CatalogueTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: "catalogue-\(UUID().uuidString)")

    private func catalogue(_ script: String) throws -> Catalogue {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return Catalogue(program: try standIn("eyeline-mind", in: folder, script: script))
    }

    private func answer(of catalogue: Catalogue, to question: () -> Void) async throws {
        var answers = 0
        catalogue.onAnswer = { answers += 1 }
        question()
        for _ in 0..<500 where answers == 0 { try await Task.sleep(for: .milliseconds(10)) }
        try #require(answers > 0)
    }

    private static let list = #"""
        [{"id":"claude","name":"Claude","installed":true,"site":"https://claude.com/claude-code","login":"Log in.",
        "models":[{"id":"claude-sonnet-5-6","name":"Sonnet 5.6"}]},
        {"id":"opencode","name":"OpenCode","installed":true,"site":"https://opencode.ai","login":"Type it.",
        "models":[{"id":"","name":"What is set in OpenCode"}]}]
        """#

    /// A program that answers only these words, so and with this end.
    private func ai(_ name: String, _ words: String, _ answer: String, end: Int = 0) throws -> URL {
        let own = folder.appending(path: name)
        try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        return try standIn(name, in: own, script: "[ \"$*\" = \"\(words)\" ] || exit 9\n[ -z \"$CLAUDECODE\" ] || exit 8\necho '\(answer)'\nexit \(end)")
    }

    @Test func findsAnotherAIThatTheyAreSignedInTo() async throws {
        defer { try? FileManager.default.removeItem(at: folder) }
        let isIn = try ai("codex", "login status", "Logged in using ChatGPT"), isOut = try ai("codex-out", "login status", "Not logged in", end: 1)
        let claude = try ai("claude", "auth status", #"{"loggedIn": true, "authMethod": "claude.ai"}"#)
        let claudeOut = try ai("claude-out", "auth status", #"{"loggedIn": false}"#)
        func other(_ mind: String, _ claude: URL?, _ codex: URL?) async -> String? {
            await Catalogue(program: nil, places: { ["claude": claude, "codex": codex][$0] ?? nil }).ready(besides: mind)?.name
        }
        #expect(await other("claude", claudeOut, isIn) == "ChatGPT")
        #expect(await other("claude", claudeOut, isOut) == nil)
        #expect(await other("codex", claude, isOut) == "Claude")
        #expect(await other("codex", claudeOut, isOut) == nil)
        #expect(await other("opencode", claudeOut, isIn) == "ChatGPT")
        #expect(await other("claude", nil, nil) == nil)

        // Antigravity is only known once `eyeline-mind` has answered.
        let agy = try ai("agy", "login --status", ""), agyOut = try ai("agy-out", "login --status", "", end: 1)
        let list = #"[{"id":"antigravity","name":"Antigravity","installed":true,"site":"","login":"","models":[]}]"#
        let mind = try standIn("eyeline-mind", in: folder, script: "echo '\(list)'")
        for (program, name) in [(agy, "Antigravity"), (agyOut, nil)] {
            let catalogue = Catalogue(program: mind, places: { $0 == "agy" ? program : nil })
            #expect(await catalogue.ready(besides: "claude") == nil)
            try await answer(of: catalogue) { catalogue.look() }
            #expect(await catalogue.ready(besides: "claude")?.name == name)
            #expect(await catalogue.ready(besides: "antigravity") == nil)
        }
    }

    @Test func theProgramOfTheAISignsIn() async throws {
        defer { try? FileManager.default.removeItem(at: folder) }
        let login = SignIn(limit: .milliseconds(400))
        #expect(await login.open(try ai("yes", "auth login", ""), ["auth", "login"]))
        #expect(await !login.open(try ai("no", "auth login", "", end: 1), ["auth", "login"]))
        #expect(await !login.open(folder.appending(path: "nothing"), []))
        // It waits for a code that nobody writes, until it is cancelled or the time is over.
        let waits = try standIn("waits", in: folder, script: "read -r code; echo $code")
        let start = ContinuousClock.now
        #expect(await !login.open(waits, []))
        #expect(ContinuousClock.now - start > .milliseconds(350))
        let long = SignIn(limit: .seconds(60))
        Task {
            try await Task.sleep(for: .milliseconds(100))
            long.cancel()
        }
        #expect(await !long.open(waits, []))
        #expect(ContinuousClock.now - start < .seconds(30), "whoever cancels does not wait")
    }

    @Test func knowsWhatTheProgramSays() async throws {
        defer { try? FileManager.default.removeItem(at: folder) }
        let catalogue = try catalogue(#"""
            case "$*" in
            list) cat <<'END'
            \#(Self.list)
            END
            ;;
            "models opencode") echo '[{"id":"","name":"What is set in OpenCode"},{"id":"a/one","name":"One"}]' ;;
            "models program:my-agent") echo '[{"id":"b/two","name":"Two"}]' ;;
            *) exit 2 ;;
            esac
            """#)
        // Before it has answered, the two that need no other program are there.
        #expect(catalogue.providers.map(\.id) == ["claude", "codex"])
        try await answer(of: catalogue) { catalogue.look() }
        #expect(catalogue.providers.map(\.name) == ["Claude", "OpenCode"])
        try await answer(of: catalogue) { catalogue.askModels(of: "opencode") }
        #expect(catalogue.providers[1].models.map(\.id) == ["", "a/one"])
        // Also of a program that is in no list.
        #expect(catalogue.models(of: "program:my-agent").isEmpty)
        try await answer(of: catalogue) { catalogue.askModels(of: "program:my-agent") }
        #expect(catalogue.models(of: "program:my-agent").map(\.id) == ["b/two"] && catalogue.models(of: "claude").count == 1)
        // They stay known when the list is asked again.
        try await answer(of: catalogue) { catalogue.look() }
        #expect(catalogue.providers[1].models.map(\.id) == ["", "a/one"])
    }

    @Test(arguments: ["exit 1", "echo '[]'", "echo '[{\"id\":'", ""]) func withoutAnAnswerTheTwoStay(script: String) async throws {
        defer { try? FileManager.default.removeItem(at: folder) }
        let catalogue = try catalogue(script)
        try await answer(of: catalogue) { catalogue.look() }
        #expect(catalogue.providers.map(\.id) == ["claude", "codex"])
        #expect(catalogue.providers.allSatisfy { $0.models.count > 3 && $0.site.hasPrefix("https://") && !$0.login.isEmpty })
    }

    @Test func withoutTheProgramToo() async throws {
        let catalogue = Catalogue(program: nil)
        try await answer(of: catalogue) { catalogue.look() }
        #expect(catalogue.providers.map(\.id) == ["claude", "codex"])
    }
}

@MainActor struct ChoicesTests {
    private let settings = Settings()

    @Test func whatWasChosenBeforeStillHolds() {
        let choices = Choices(settings)
        #expect(choices.mind == nil)
        settings.kept = ["mind": "claude"]
        #expect((choices.mind, choices.name, choices.model(of: "claude")) == ("claude", "Claude", "claude-sonnet-5-6"))
        settings.kept = ["mind": "claude", "claudeModel": "claude-opus-5-6", "codexModel": "gpt-6.2-sol"]
        #expect(choices.model(of: "claude") == "claude-opus-5-6")
        #expect(choices.model(of: "codex") == "gpt-6.2-sol")
        settings.kept = ["mind": "codex", "claudeModel": "claude-of-long-ago"]
        #expect((choices.name, choices.model(of: "claude")) == ("Codex", "claude-sonnet-5-6"))
    }

    @Test func eachAIHasItsOwnModel() {
        let choices = Choices(settings)
        choices.use("opencode", name: "OpenCode")
        choices.use(model: "a/one", of: "opencode")
        // One that only Codex itself has named.
        choices.use(model: "gpt-new", of: "codex")
        #expect((choices.mind, choices.name) == ("opencode", "OpenCode"))
        #expect(["opencode", "codex", "gemini"].map(choices.model) == ["a/one", "gpt-new", ""])
        #expect(settings.kept["codexModel"] == "gpt-new")
        // Chosen by `--mind`, where nobody says its name.
        choices.use("gemini", name: nil)
        #expect(choices.name == "Gemini")
    }

    @Test func aProgramOfOnesOwnHasTheNameOfItsFile() {
        let choices = Choices(settings)
        choices.use("program:/usr/local/bin/my-agent --acp", name: nil)
        #expect(choices.name == "my-agent")
        #expect(Choices.program(of: "program: '/My Apps/agent.sh' --acp") == "agent")
        #expect(Choices.program(of: "program:") == nil && Choices.program(of: "claude") == nil)
    }
}
