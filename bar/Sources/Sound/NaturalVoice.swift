import Foundation

/// The natural voice, Phonon by Gradium. It is a program of its own, `voice/` in this repository: a fault in it cannot end the
/// bar, and it ends when the bar does. Orders go in as lines, sound comes back in blocks. When it has nothing to say for a while,
/// it ends too, and starts again with the next sentence.
@MainActor final class NaturalVoice: VoiceMaker {
    var onMade: ((Made) -> Void)?

    private let program: URL, arguments: [String]
    private var process: Process?
    private var orders: Int32 = -1
    /// The numbers of the last sentence, of the last one that was dropped, and of those that wait.
    private var last: UInt32 = 0, dropped: UInt32 = 0
    private var waiting: [UInt32] = []
    /// When the program was last heard of.
    private var lastSign = ContinuousClock.now

    /// The voices beside the model. `defaults write dev.eyeline.bar voice miles` chooses one, from the next start on.
    static let speakers = ["easton", "miles", "trevor", "micah", "russell", "harper", "hadley", "marlowe", "zoey", "everly"]
    static func speaker(chosen: String?) -> String { chosen.map { $0.lowercased() }.flatMap { speakers.contains($0) ? $0 : nil } ?? speakers[0] }
    /// The first sentence of all takes a second when the model is not in memory. After this long something is wrong.
    var patience = Duration.seconds(4)

    /// The program beside this one, and the model.
    private static let program = Bundle.main.executableURL?.deletingLastPathComponent().appending(path: "eyeline-voice")
    private static var model: URL? { Models.folder("voice/phonon", with: "model.q8.gguf") }
    static var isHere: Bool {
        model != nil && program.map { FileManager.default.isReadableFile(atPath: $0.path(percentEncoded: false)) } == true
    }

    /// The natural voice, if it is on this Mac.
    static func find() -> NaturalVoice? {
        guard isHere, let program, let model else { return nil }
        return NaturalVoice(program: program, arguments: [
            model.path(percentEncoded: false), speaker(chosen: UserDefaults.standard.string(forKey: "voice")),
        ])
    }

    init(program: URL, arguments: [String]) {
        (self.program, self.arguments) = (program, arguments)
        start()
    }

    /// For the tests.
    var processNumber: Int32? { process?.processIdentifier }

    deinit {
        if orders >= 0 { Darwin.close(orders) }
    }

    func make(_ text: String) {
        if process == nil { start() }
        guard process != nil else { return fail() }
        last += 1
        if waiting.isEmpty { lastSign = .now }
        waiting.append(last)
        let line = String(text.map { $0.isNewline ? " " : $0 })
        order("say \(last) \(line)")
        look(after: patience)
    }

    func drop() {
        (dropped, waiting) = (last, [])
        order("hush")
    }

    private func start() {
        let process = Process(), input = Pipe(), output = Pipe()
        process.executableURL = program
        process.arguments = arguments
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return }
        self.process = process
        orders = dup(input.fileHandleForWriting.fileDescriptor)
        // `Process` keeps this one for as long as the program runs, and it would never see the end.
        try? input.fileHandleForWriting.close()
        // The program must see the end when the bar ends, and an order to a program that has ended must not end the bar.
        _ = fcntl(orders, F_SETFD, FD_CLOEXEC)
        _ = fcntl(orders, F_SETNOSIGPIPE, 1)
        let sound = output.fileHandleForReading
        let reader = Thread { [weak self] in
            while let (number, samples) = Self.block(from: sound) {
                DispatchQueue.main.async { self?.take(samples, of: number, from: process) }
            }
            DispatchQueue.main.async { self?.ended(process) }
        }
        reader.qualityOfService = .userInteractive
        reader.start()
    }

    /// The number of a sentence, the number of samples and the samples. No samples: the sentence is complete.
    nonisolated private static func block(from sound: FileHandle) -> (UInt32, [Float])? {
        guard let head = try? sound.read(upToCount: 8), head.count == 8 else { return nil }
        let (number, count) = head.withUnsafeBytes { ($0.loadUnaligned(as: UInt32.self), Int($0.loadUnaligned(fromByteOffset: 4, as: UInt32.self))) }
        guard count > 0 else { return (number, []) }
        guard let bytes = try? sound.read(upToCount: 4 * count), bytes.count == 4 * count else { return nil }
        return (number, [Float](unsafeUninitializedCapacity: count) { all, filled in
            bytes.copyBytes(to: UnsafeMutableRawBufferPointer(all))
            filled = count
        })
    }

    private func order(_ line: String) {
        let bytes = Array((line + "\n").utf8)
        // If this fails, the program has ended, and `ended` will be called.
        if process != nil { _ = write(orders, bytes, bytes.count) }
    }

    private func take(_ samples: [Float], of number: UInt32, from process: Process) {
        guard process === self.process, number > dropped else { return }
        lastSign = .now
        if !samples.isEmpty {
            onMade?(.sound(samples))
        } else if waiting.first == number {
            waiting.removeFirst()
            onMade?(.done)
        }
    }

    /// The program has ended by itself: it rests, or it is broken.
    private func ended(_ process: Process) {
        guard process === self.process else { return }
        if waiting.isEmpty { close() } else { fail() }
    }

    private func fail() {
        process?.terminate()
        close()
        (dropped, waiting) = (last, [])
        onMade?(.failed)
    }

    private func close() {
        process = nil
        if orders >= 0 { Darwin.close(orders) }
        orders = -1
    }

    private func look(after time: Duration) {
        Task { [weak self] in
            try? await Task.sleep(for: time)
            guard let self, !waiting.isEmpty, process != nil else { return }
            let rest = patience - (ContinuousClock.now - lastSign)
            if rest > .zero { look(after: rest) } else { fail() }
        }
    }
}
