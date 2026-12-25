import CoreAudio
import Foundation

/// Whether another app has a microphone open, such as Discord or Zoom in a call, or one that takes dictation. Then what the
/// person says is for that one. macOS tells it when that changes, so it costs nothing meanwhile, and it hears nothing of it.
@MainActor public final class Calls {
    public var onChange: ((Bool) -> Void)?

    private var isOn = false
    /// What macOS said last. It says the same several times, which must not begin the wait anew.
    private var last = false
    private var turning: Task<Void, Never>?
    private var programs: SoundPrograms?
    private let begins: Duration, ends: Duration

    /// A call begins with a short try of the microphone, and goes through other devices without having ended.
    init(begins: Duration = .milliseconds(300), ends: Duration = .seconds(2)) { (self.begins, self.ends) = (begins, ends) }

    public convenience init() { self.init(begins: .milliseconds(300)) }

    public func start() {
        programs = SoundPrograms { [weak self] isListening in Task { @MainActor in self?.others(listen: isListening) } }
    }

    func others(listen: Bool) {
        guard listen != last else { return }
        last = listen
        turning?.cancel()
        guard listen != isOn else { return }
        turning = Task {
            try? await Task.sleep(for: listen ? begins : ends)
            guard !Task.isCancelled else { return }
            isOn = listen
            onChange?(listen)
        }
    }

    /// Eyeline itself does not count, nor do those parts of macOS that wait for "Siri" or for a command all day.
    nonisolated static func counts(_ program: String, _ pid: pid_t) -> Bool {
        pid != getpid() && !program.hasPrefix("dev.eyeline.") && !waitsAllDay.contains(program)
    }

    private nonisolated static let waitsAllDay: Set = [
        "com.apple.CoreSpeech", "com.apple.corespeechd", "com.apple.assistantd", "com.apple.Siri", "com.apple.accessibility.heard",
        "com.apple.universalaccessd", "com.apple.SpeechRecognitionCore.speechrecognitiond", "com.apple.SpeechRecognitionCore.brokerd",
    ]
}

/// Every program that has to do with sound, as Core Audio knows them.
private final class SoundPrograms: @unchecked Sendable {
    private let queue = DispatchQueue(label: "eyeline.calls", qos: .utility)
    private let tell: @Sendable (Bool) -> Void
    /// Of these it is told when they begin or end to listen.
    private var known: Set<AudioObjectID> = []
    private static let system = AudioObjectID(kAudioObjectSystemObject)

    init(tell: @escaping @Sendable (Bool) -> Void) {
        self.tell = tell
        queue.async { [self] in
            follow(Self.system, kAudioHardwarePropertyProcessObjectList)
            look()
        }
    }

    private func follow(_ object: AudioObjectID, _ what: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) {
        var address = Self.address(what)
        address.mScope = scope
        AudioObjectAddPropertyListenerBlock(object, &address, queue) { [weak self] _, _ in self?.look() }
    }

    private func look() {
        let all = Self.all()
        for new in Set(all).subtracting(known) {
            // macOS has a property for whether a program listens, but never tells when it changes (27.3). It does tell when the
            // program begins with any sound, and when its microphones change, also while it plays something already.
            follow(new, kAudioProcessPropertyIsRunning)
            follow(new, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput)
        }
        known = Set(all)
        tell(all.contains { one in
            Self.value(of: one, kAudioProcessPropertyIsRunningInput, UInt32(0)) == 1
                && Calls.counts(Self.name(of: one), Self.value(of: one, kAudioProcessPropertyPID, pid_t(0)) ?? 0)
        })
    }

    private static func all() -> [AudioObjectID] {
        var address = address(kAudioHardwarePropertyProcessObjectList), size = UInt32(0)
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr else { return [] }
        var all = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &all) == noErr else { return [] }
        return Array(all.prefix(Int(size) / MemoryLayout<AudioObjectID>.size))
    }

    private static func name(of program: AudioObjectID) -> String {
        value(of: program, kAudioProcessPropertyBundleID, nil as Unmanaged<CFString>?).flatMap { $0 }?.takeRetainedValue() as String? ?? ""
    }

    private static func value<T>(of object: AudioObjectID, _ what: AudioObjectPropertySelector, _ empty: T) -> T? {
        var address = address(what), value = empty, size = UInt32(MemoryLayout<T>.size)
        return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr ? value : nil
    }

    private static func address(_ what: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: what, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    }
}
