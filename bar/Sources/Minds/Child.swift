import Foundation

/// A program that never outlives this one, also when this one crashes or is killed.
@MainActor final class Child {
    private let program = Process()
    /// Waits for its input to end, which happens however this program ends, and then ends the child.
    private let guardian = Process()
    private let lifeline = Pipe()
    private let input = Pipe()
    private let writing = DispatchQueue(label: "eyeline.mind.input")
    private var reading: Task<Void, Never>?
    private let endsItself: Bool

    init(
        _ path: URL, arguments: [String], environment: [String: String], folder: URL,
        onLine: @escaping @MainActor (Data) -> Void, endsItself: Bool = false, onEnd: @escaping @MainActor () -> Void
    ) throws {
        self.endsItself = endsItself
        let output = Pipe()
        program.executableURL = path
        program.arguments = arguments
        program.environment = environment
        program.currentDirectoryURL = folder
        program.standardInput = input
        program.standardOutput = output
        program.standardError = FileHandle.nullDevice
        // Writing to a program that is gone must fail, not end this one.
        _ = fcntl(input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)
        try program.run()

        guardian.executableURL = URL(filePath: "/bin/sh")
        guardian.arguments = [
            // With a $1 it ends when its input does, and has something to do before that.
            "-c", "read -r _; [ $1 ] && for _ in $(seq 40); do kill -0 $0 || exit; sleep 0.1; done; kill $0; sleep 5; kill -9 $0",
            String(program.processIdentifier),
        ] + (endsItself ? ["itself"] : [])
        guardian.standardInput = lifeline
        guardian.standardOutput = FileHandle.nullDevice
        guardian.standardError = FileHandle.nullDevice
        do {
            try guardian.run()
        } catch {
            program.terminate()
            throw error
        }

        let lines = Self.lines(of: output.fileHandleForReading)
        reading = Task { [guardian] in
            for await line in lines {
                if Task.isCancelled { return }
                onLine(line)
            }
            if Task.isCancelled { return }
            guardian.terminate()
            onEnd()
        }
    }

    func write(_ line: Data) {
        writing.async { [handle = input.fileHandleForWriting] in
            try? handle.write(contentsOf: line + Data("\n".utf8))
        }
    }

    /// Ends the program and everything it started. Nothing more is heard from it.
    func stop() {
        reading?.cancel()
        if endsItself { writing.async { [handle = input.fileHandleForWriting] in try? handle.close() } }
        try? lifeline.fileHandleForWriting.close()
    }

    private nonisolated static func lines(of handle: FileHandle) -> AsyncStream<Data> {
        AsyncStream { lines in
            Thread.detachNewThread {
                var rest = Data()
                while case let piece = handle.availableData, !piece.isEmpty {
                    rest += piece
                    while let end = rest.firstIndex(of: UInt8(ascii: "\n")) {
                        lines.yield(rest[..<end])
                        rest = Data(rest[(end + 1)...])
                    }
                }
                lines.finish()
            }
        }
    }
}

/// What a program was told and has not said yet that it has heard. One that hangs says nothing, whatever it is told. The same as
/// `limits` in `app/mind`.
@MainActor final class Hearing {
    /// So long it may take to say so, whatever it is at.
    var within = Duration.seconds(10)
    /// And so long until it has started. Some look for updates first, or start a server.
    static let startsWithin = Duration.seconds(60)

    var onSilence: (() -> Void)?
    private var open: [String: Task<Void, Never>] = [:]

    func expect(_ name: String, within time: Duration? = nil) {
        open[name]?.cancel()
        open[name] = Task { [weak self, time = time ?? within] in
            // Not the time in which the computer was asleep.
            try? await Task.sleep(for: time, clock: .suspending)
            guard !Task.isCancelled, let self else { return }
            forget()
            onSilence?()
        }
    }

    func heard(_ name: String) { open.removeValue(forKey: name)?.cancel() }

    func expects(_ name: String) -> Bool { open[name] != nil }

    func forget() {
        open.values.forEach { $0.cancel() }
        open = [:]
    }
}
