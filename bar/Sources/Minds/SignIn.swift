import Foundation

/// Lets the AI's own program sign the person in. It opens its page in their browser, waits there for their yes, and keeps the
/// login itself. Eyeline sees no password and no key. Who is signed in to the page already has only to approve it.
@MainActor final class SignIn {
    private var program: Process?
    /// A page that nobody has answered for so long is closed long ago.
    private let limit: Duration

    init(limit: Duration = .seconds(600)) { self.limit = limit }

    /// True when they have signed in.
    func open(_ url: URL, _ words: [String]) async -> Bool {
        cancel()
        let program = Process(), input = Pipe()
        program.executableURL = url
        program.arguments = words
        program.environment = Self.environment(for: url)
        // Some ask for a code, for a browser on another computer. It stays open, and nobody writes one.
        program.standardInput = input
        program.standardOutput = FileHandle.nullDevice
        program.standardError = FileHandle.nullDevice
        self.program = program
        let end = Task { [limit] in
            try await Task.sleep(for: limit)
            program.terminate()
        }
        defer { end.cancel() }
        let isDone = await withCheckedContinuation { answer in
            program.terminationHandler = { answer.resume(returning: $0.terminationReason == .exit && $0.terminationStatus == 0) }
            do { try program.run() } catch {
                program.terminationHandler = nil
                answer.resume(returning: false)
            }
        }
        withExtendedLifetime(input) {}
        if self.program === program { self.program = nil }
        return isDone
    }

    func cancel() {
        if let program, program.isRunning { program.terminate() }
        program = nil
    }

    /// From a terminal inside Claude Code come variables that make another one behave as its child, with its login. And programs
    /// from npm look for node, which an app started from the Finder does not find.
    nonisolated static func environment(for program: URL) -> [String: String] {
        var environment = ProcessInfo.processInfo.environment
            .filter { !$0.key.hasPrefix("CLAUDE") && !$0.key.hasPrefix("ANTHROPIC") }
        environment["PATH"] = "\(program.deletingLastPathComponent().path):\(environment["PATH"] ?? "/usr/bin:/bin"):/opt/homebrew/bin"
        return environment
    }
}
