import AVFoundation
import AppKit
import Sound
import SwiftUI

/// Records how one person reads some lines, to find out which recogniser understands them best:
/// `--voice-sample LINES.txt FOLDER`. The sound comes from the same microphone as always and stays in that folder.
@MainActor final class VoiceSample: NSObject, ObservableObject, NSApplicationDelegate {
    @Published private(set) var at = -1
    @Published private(set) var level = 0.0
    @Published private(set) var trouble: String?
    let lines: [String]

    private let folder: URL
    private let room = Room()
    private var window: NSWindow?
    private var before: [RawSound] = [], take: [RawSound] = []
    private var floor: Float = -60, loudFor = 0.0, quietFor = 0.0

    init(lines: URL, folder: URL) throws {
        self.lines = try String(contentsOf: lines, encoding: .utf8).split(separator: "\n").map(String.init)
        self.folder = folder
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    var isOver: Bool { at >= lines.count }

    func applicationDidFinishLaunching(_: Notification) {
        let window = NSWindow(contentRect: .init(x: 0, y: 0, width: 760, height: 380), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.title = "Eyeline learns your voice"
        window.contentView = NSHostingView(rootView: VoiceSampleView(sample: self))
        window.isReleasedWhenClosed = false
        window.level = .floating
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        self.window = window
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { true }

    func begin() {
        at = 0
        Task {
            do {
                for try await sound in try await room.open() { hear(sound) }
            } catch {
                trouble = error.localizedDescription
            }
        }
    }

    func again() {
        guard at > 0 else { return }
        at -= 1
        (before, take) = ([], [])
    }

    func next() {
        guard at >= 0, !isOver else { return }
        write()
        (before, take, loudFor, quietFor) = ([], [], 0, 0)
        at += 1
        if isOver {
            room.close()
            NSSound(named: "Glass")?.play()
            Task {
                try? await Task.sleep(for: .seconds(3))
                NSApp.terminate(nil)
            }
        }
    }

    private func hear(_ sound: RawSound) {
        guard !isOver, !sound.samples.isEmpty else { return }
        let energy = sound.samples.reduce(0) { $0 + $1 * $1 } / Float(sound.samples.count)
        let loudness = 10 * log10(energy + 1e-10), seconds = Double(sound.samples.count) / sound.rate
        let isLoud = loudness > max(floor + 9, -55)
        floor = min(floor + 3 * Float(seconds), max(loudness, -70))
        level = Double(min(max((loudness + 60) / 40, 0), 1))
        loudFor += isLoud ? seconds : 0
        quietFor = isLoud ? 0 : quietFor + seconds
        if take.isEmpty, !isLoud {
            before = before.suffix(7) + [sound]
            loudFor = 0
        } else {
            if take.isEmpty { take = before }
            take.append(sound)
            // A click of the mouse is no speech.
            if quietFor > 1.2 { if loudFor > 0.25 { next() } else { (take, loudFor) = ([], 0) } }
        }
    }

    private func write() {
        guard let rate = take.first?.rate, let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1) else { return }
        let samples = take.flatMap(\.samples)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) else { return }
        buffer.frameLength = buffer.frameCapacity
        buffer.floatChannelData![0].update(from: samples, count: samples.count)
        let place = folder.appending(path: String(format: "me-%02d.wav", at + 1))
        do {
            let settings: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16]
            try AVAudioFile(forWriting: place, settings: settings).write(from: buffer)
        } catch {
            trouble = "This line could not be saved: \(error.localizedDescription)"
        }
    }
}

private struct VoiceSampleView: View {
    @ObservedObject var sample: VoiceSample
    private let ink = Color(red: 0.945, green: 0.965, blue: 0.969), teal = Color(red: 0.07, green: 0.6, blue: 0.65)

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(progress).font(.system(size: 15, weight: .medium)).foregroundStyle(ink.opacity(0.7)).monospacedDigit()
            Spacer()
            Text(line).font(.system(size: 34, weight: .semibold)).foregroundStyle(ink).fixedSize(horizontal: false, vertical: true)
            Spacer()
            HStack(spacing: 20) {
                if sample.at < 0 {
                    Button("Start") { sample.begin() }.keyboardShortcut(.defaultAction).controlSize(.extraLarge).buttonStyle(.borderedProminent)
                } else if !sample.isOver {
                    Capsule().fill(teal).frame(width: 20 + 180 * sample.level, height: 10).animation(.easeOut(duration: 0.08), value: sample.level)
                    Spacer()
                    Button("Read the last one again") { sample.again() }.disabled(sample.at == 0)
                    Button("Next") { sample.next() }.keyboardShortcut(.space, modifiers: [])
                }
            }
            .frame(height: 40).controlSize(.large).tint(teal)
        }
        .padding(40).frame(width: 760, height: 380, alignment: .leading)
        .background(Color(red: 0.07, green: 0.118, blue: 0.137)).environment(\.colorScheme, .dark)
    }

    private var progress: String {
        if let trouble = sample.trouble { return trouble }
        if sample.at < 0 { return "\(sample.lines.count) short lines, about two minutes. The recording stays on this Mac." }
        return sample.isOver ? "All lines are saved." : "\(sample.at + 1) of \(sample.lines.count). The next line comes by itself."
    }

    private var line: String {
        if sample.at < 0 { return "Read each line out loud, the way you always speak." }
        return sample.isOver ? "Done. Thank you!" : sample.lines[sample.at]
    }
}
