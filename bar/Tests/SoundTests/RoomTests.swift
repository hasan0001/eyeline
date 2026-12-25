import AVFoundation
import BarCore
import Synchronization
import Testing
@testable import Sound

/// Rooms full of people, made of recordings: `EYELINE_ROOMS=FOLDER` with wav files. `EYELINE_ANYBODY=1` listens to all voices.
@MainActor @Suite(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_ROOMS"] != nil)) struct RoomTests {
    @Test func hearsItsOwnerInACrowd() async throws {
        let folder = URL(filePath: ProcessInfo.processInfo.environment["EYELINE_ROOMS"]!)
        let isAnybody = ProcessInfo.processInfo.environment["EYELINE_ANYBODY"] != nil
        let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "wav" }.sorted { $0.path() < $1.path() }
        let ear = OwnEar.find(names: ["Eyeline", "DaVinci Resolve", "ClickUp"])
        for _ in 0..<60 where await ear?.prepare() == false {}
        let log = FileManager.default.temporaryDirectory.appending(path: "\(UUID()).log")
        let rooms = files.map { file in
            Task { try await hear(file, ear, isAnybody ? nil : Owner.find(learns: false), file.lastPathComponent == "room-14.wav" ? HearingNotes(log) : nil) }
        }
        let before = Self.processor
        for room in rooms { print(try await room.value) }
        print(String(format: "ROOM processor %.1f s for %d rooms", Self.processor - before, rooms.count))
        if let text = try? String(contentsOf: log, encoding: .utf8) { print(text) }
    }

    private static var processor: Double {
        var use = rusage()
        getrusage(RUSAGE_SELF, &use)
        return Double(use.ru_utime.tv_sec + use.ru_stime.tv_sec) + Double(use.ru_utime.tv_usec + use.ru_stime.tv_usec) / 1e6
    }

    private func hear(_ file: URL, _ ear: OwnEar?, _ owner: Owner?, _ notes: HearingNotes?) async throws -> String {
        let samples = Array((Owner.samples(of: file) ?? []).prefix(16_000 * 44)), tape = Room16()
        let listener = Listener(microphone: tape, names: ["Eyeline", "DaVinci Resolve", "ClickUp"], ear: ear, owner: owner, notes: notes)
        var lines: [String] = [], shown = 0
        listener.onHeard = {
            switch $0 {
            case .said(let text), .guess(let text): lines.append(String(format: "%5.1f s  ", Double(tape.at) / 16_000) + text)
            case .words: shown += 1
            case .failed(let why): lines.append("FAILED " + why)
            case .level, .knowsOwner: break
            }
        }
        try await listener.open()
        try await tape.play(samples)
        listener.close()
        return "ROOM \(file.lastPathComponent)\(owner == nil ? " anybody" : "") words \(shown)\n" + lines.map { "ROOM   " + $0 }.joined(separator: "\n")
    }
}

private final class Room16: Microphone {
    private let place = Mutex(0)
    var at: Int { place.withLock { $0 } }
    private let sound = AsyncThrowingStream<RawSound, any Error>.makeStream()
    func open() async throws -> AsyncThrowingStream<RawSound, any Error> { sound.stream }
    func close() { sound.continuation.finish() }

    /// As fast as people speak.
    func play(_ samples: [Float]) async throws {
        let start = ContinuousClock.now
        for (i, from) in stride(from: 0, to: samples.count, by: 800).enumerated() {
            place.withLock { $0 = from }
            sound.continuation.yield(RawSound(samples: Array(samples[from..<min(from + 800, samples.count)]), rate: 16_000))
            try await Task.sleep(until: start + .milliseconds(50 * (i + 1)))
        }
    }
}
