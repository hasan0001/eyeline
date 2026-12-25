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

    init(
        _ path: URL, arguments: [String], environment: [String: String], folder: URL,
        onLine: @escaping @MainActor (Data) -> Void, onEnd: @escaping @MainActor () -> Void
    ) throws {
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
            "-c", "read -r _; kill $0; sleep 5; kill -9 $0", String(program.processIdentifier),
        ]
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
