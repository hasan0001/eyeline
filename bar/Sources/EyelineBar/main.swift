import AppKit
import Gaze
import Minds
import Sound

// For the one thing that no test can do: does the microphone hear the voice?
if CommandLine.arguments.contains("--check-sound") {
    // Not with `await` here: the program would then wait for itself, and nothing on the main thread would run any more.
    Task {
        do { try await checkSound() } catch { print("FAILED: \(error)") }
        exit(0)
    }
    RunLoop.main.run()
}
// What it understands of recordings, for example of somebody with an accent.
if let at = CommandLine.arguments.firstIndex(of: "--check-hearing") {
    Task {
        do { try await checkHearing(Array(CommandLine.arguments[(at + 1)...]), names: names) } catch { print("FAILED: \(error)") }
        exit(0)
    }
    RunLoop.main.run()
}
// Does the webcam work, and does it see eyes? It is on for three seconds.
if CommandLine.arguments.contains("--check-eyes") {
    Task {
        print(await checkEyes())
        exit(0)
    }
    RunLoop.main.run()
}
// And what does listening cost this Mac? It opens the microphone and plays nothing.
if CommandLine.arguments.contains("--check-load") {
    Task {
        do { try await checkLoad() } catch { print("FAILED: \(error)") }
        exit(0)
    }
    RunLoop.main.run()
}

// Whose voice does it follow? It learns that from recordings of one person.
if let at = CommandLine.arguments.firstIndex(of: "--learn-voice"), CommandLine.arguments.count > at + 1 {
    Task {
        do { print(try await learnVoice(folder: URL(filePath: CommandLine.arguments[at + 1]))) } catch { print("FAILED: \(error)") }
        exit(0)
    }
    RunLoop.main.run()
}

// How long does somebody wait for what they order? With the real AI, on the real screen.
if let at = CommandLine.arguments.firstIndex(of: "--check-orders"), CommandLine.arguments.count > at + 2 {
    Task {
        do {
            try await checkOrders(URL(filePath: CommandLine.arguments[at + 1]), folder: URL(filePath: CommandLine.arguments[at + 2]))
        } catch { print("FAILED: \(error)") }
        exit(0)
    }
    RunLoop.main.run()
}

// Which recogniser understands this person best? Their own voice decides.
if let i = CommandLine.arguments.firstIndex(of: "--voice-sample"), CommandLine.arguments.count > i + 2 {
    let sample = try VoiceSample(lines: URL(filePath: CommandLine.arguments[i + 1]), folder: URL(filePath: CommandLine.arguments[i + 2]))
    NSApplication.shared.setActivationPolicy(.regular)
    NSApplication.shared.delegate = sample
    NSApplication.shared.run()
}

/// `--mind codex`, `--mind claude` or another id of `eyeline-mind list`. It holds until another one is chosen.
let options = CommandLine.arguments, isCheck = options.contains("--check-start"), choices = Choices()
let wanted = options.firstIndex(of: "--mind").flatMap { options.dropFirst($0 + 1).first }
let isOther = wanted != nil && wanted != choices.mind
if isOther, let wanted { choices.use(wanted, name: nil) }

// One eye at a time: an open one stays if it has the same mind, and shows itself.
for other in NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
where other != .current {
    if !isOther {
        if !isCheck { Program.callOther() }
        exit(0)
    }
    other.terminate()
}

let program = Program(choices: choices, isCheck: isCheck)
NSApplication.shared.setActivationPolicy(.accessory)
NSApplication.shared.delegate = program
NSApplication.shared.run()
