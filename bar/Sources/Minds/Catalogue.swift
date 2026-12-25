import BarCore
import Foundation

/// Which AIs there are, which of them are on this Mac, and which models they have. The program `eyeline-mind` beside this one
/// knows, and it is only asked in the background. Until it has answered, or without it, there are the two that need no
/// `eyeline-mind`.
@MainActor public final class Catalogue {
    public private(set) var providers: [Provider]
    /// Called with every answer, also with one that brings nothing new.
    public var onAnswer: (() -> Void)?

    private let program: URL?
    private let places: (String) -> URL?
    /// What an AI's own program has said about its models. The list knows only the usual ones.
    private var models: [String: [Provider.Model]] = [:]
    private var isLooking = false
    private var asking: Set<String> = []

    /// Beside this program, or nil when this app is not complete.
    public static let mindProgram = Bundle.main.executableURL?.deletingLastPathComponent().appending(path: "eyeline-mind")
        .existing

    public convenience init(program: URL? = Catalogue.mindProgram) { self.init(program: program, places: Places.find) }

    /// `places`: where the programs of the AIs are.
    init(program: URL?, places: @escaping (String) -> URL?) {
        (self.program, self.places) = (program, places)
        providers = Self.usual
    }

    /// All that are known of an AI, also of one that is in no list.
    public func models(of id: String) -> [Provider.Model] { models[id] ?? providers.first { $0.id == id }?.models ?? [] }

    /// Looks again which AIs are on this Mac.
    public func look() {
        guard !isLooking else { return }
        isLooking = true
        Task {
            let found: [Provider]? = await ask("list")
            isLooking = false
            providers = found.flatMap { $0.isEmpty ? nil : $0 } ?? Self.usual
            for (id, models) in models { put(models, for: id) }
            onAnswer?()
        }
    }

    /// Asks the program of an AI for its models, which can take some seconds. It sends nothing to the AI. The models of
    /// Claude are all known.
    public func askModels(of id: String) {
        guard id != "claude", models[id] == nil, asking.insert(id).inserted else { return }
        Task {
            let found: [Provider.Model]? = await ask("models", id)
            asking.remove(id)
            guard let found, !found.isEmpty else { return }
            models[id] = found
            put(found, for: id)
            onAnswer?()
        }
    }

    /// Another AI that the person is signed in to, so that it can go on at once. It asks only their programs, and nothing goes to an AI.
    public func ready(besides mind: String) async -> Provider? {
        let all = [
            ("claude", "claude", ["auth", "status"]), ("codex", "codex", ["login", "status"]),
            ("antigravity", "agy", ["login", "--status"]),
        ]
        for (id, name, words) in all where id != mind {
            guard let provider = (providers + Self.usual).first(where: { $0.id == id }), let program = places(name),
                let said = await output(of: program, words, within: .seconds(10), in: SignIn.environment(for: program))
            else { continue }
            // Claude Code says it in JSON. The others end with an error when nobody is signed in.
            if id != "claude" || (try? JSONDecoder().decode(Login.self, from: said))?.loggedIn == true { return provider }
        }
        return nil
    }
    private struct Login: Decodable { var loggedIn: Bool }

    private func put(_ models: [Provider.Model], for id: String) {
        if let index = providers.firstIndex(where: { $0.id == id }) { providers[index].models = models }
    }

    private func ask<Answer: Decodable & Sendable>(_ words: String...) async -> Answer? {
        guard let program, let answer = await output(of: program, words, within: .seconds(20)) else { return nil }
        return try? JSONDecoder().decode(Answer.self, from: answer)
    }

    private static var usual: [Provider] {
        [
            Provider(
                id: "claude", name: "Claude", installed: Places.find("claude") != nil, site: "https://claude.com/claude-code",
                login: opens, models: Choices.claude),
            Provider(
                id: "codex", name: "ChatGPT", installed: Places.find("codex") != nil, site: "https://chatgpt.com/codex",
                login: opens, models: Choices.codex),
        ]
    }
    private static let opens = "Eyeline opens the page for that."
}

extension URL {
    fileprivate var existing: URL? { FileManager.default.isExecutableFile(atPath: path) ? self : nil }
}

/// What a program writes until it ends. Nil when it fails or takes longer.
private func output(
    of program: URL, _ arguments: [String], within limit: Duration, in environment: [String: String]? = nil
) async -> Data? {
    let process = Process(), output = Pipe()
    if let environment { process.environment = environment }
    process.executableURL = program
    process.arguments = arguments
    process.standardInput = FileHandle.nullDevice
    process.standardOutput = output
    process.standardError = FileHandle.nullDevice
    process.qualityOfService = .utility
    guard (try? process.run()) != nil else { return nil }
    let end = Task {
        try await Task.sleep(for: limit)
        process.terminate()
    }
    defer { end.cancel() }
    return await withCheckedContinuation { answer in
        Thread.detachNewThread {
            let all = try? output.fileHandleForReading.readToEnd()
            process.waitUntilExit()
            answer.resume(returning: process.terminationStatus == 0 ? all : nil)
        }
    }
}
