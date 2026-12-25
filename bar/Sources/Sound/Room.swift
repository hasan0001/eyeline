import AVFoundation
import CoreAudio

/// The microphone and the speakers of this Mac in one engine. macOS then knows what the voice plays and takes it out
/// of what the microphone hears. Everything private belongs to `queue`.
public final class Room: Microphone, @unchecked Sendable {
    /// The voice has this many samples a second, always: a player for another number would need a new engine.
    static let rate = 24_000.0
    static let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1)!

    private let queue = DispatchQueue(label: "eyeline.sound", qos: .userInteractive)
    private let makeEngine: @Sendable () -> AVAudioEngine
    /// Echo is only taken out while the voice speaks. All day long it would cost a quarter of a core (M4, see `checkLoad`),
    /// and without it listening costs 1 to 6 %. The microphone is about 10 dB quieter then, and no sound is lost in between.
    private let isLight: Bool
    private var echoRest = EchoRest()
    private var engine: AVAudioEngine?
    private var player = AVAudioPlayerNode()
    /// The node that hears, while the microphone is open.
    private var input: AVAudioInputNode?
    /// Whether macOS takes the voice out of the microphone's sound. If it cannot, the ears are shut while the voice speaks.
    private var cancelsEcho = false
    private var hearing: AsyncThrowingStream<RawSound, any Error>.Continuation?
    /// What is still to be played, the piece that plays now first.
    private var waiting: [Utterance] = []
    /// The voice is silent in the middle of a word, until it goes on.
    private var isPaused = false

    private var lastSound = DispatchTime.now()
    private var shutUntil = DispatchTime.now()
    private var watch: DispatchSourceTimer?
    private var changed: (any NSObjectProtocol)?
    private var next: DispatchWorkItem?
    private var failures = 0

    public convenience init() {
        self.init(isLight: UserDefaults.standard.object(forKey: "lightListening") as? Bool ?? true)
    }

    convenience init(isLight: Bool) {
        self.init(isLight: isLight, makeEngine: { AVAudioEngine() })
        for device in [kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDefaultOutputDevice] {
            var address = AudioObjectPropertyAddress(
                mSelector: device, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
            AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, queue) { [weak self] _, _ in
                self?.rebuild(after: 0.3)
            }
        }
    }

    init(isLight: Bool = false, makeEngine: @escaping @Sendable () -> AVAudioEngine) {
        self.isLight = isLight
        self.makeEngine = makeEngine
    }

    // MARK: Microphone

    public func open() async throws -> AsyncThrowingStream<RawSound, any Error> {
        guard await AVAudioApplication.requestRecordPermission() else {
            throw Trouble(
                "Eyeline Bar may not use the microphone. Open System Settings > Privacy & Security > Microphone, "
                    + "turn on Eyeline Bar, then switch the microphone on again.")
        }
        let (sound, hearing) = AsyncThrowingStream<RawSound, any Error>.makeStream()
        return try await withCheckedThrowingContinuation { done in
            queue.async { [self] in
                self.hearing?.finish()
                self.hearing = hearing
                do {
                    try build()
                    keepWatch()
                    done.resume(returning: sound)
                } catch {
                    shut()
                    done.resume(throwing: error as? Trouble ?? Trouble("The microphone could not be started. Unplug it, plug it in again and try once more."))
                }
            }
        }
    }

    public func close() {
        queue.async { [self] in
            guard hearing != nil else { return }
            shut()
        }
    }

    /// For `checkSound`.
    var takesVoiceOut: Bool { queue.sync { cancelsEcho } }

    /// Lets go of the microphone. The voice goes on without it.
    private func shut() {
        hearing?.finish()
        hearing = nil
        watch?.cancel()
        watch = nil
        takeDown()
        if !waiting.isEmpty { rebuild(after: 0) }
    }

    private func heard(_ sound: RawSound) {
        var sound = sound
        sound.isCleaned = cancelsEcho && input?.isVoiceProcessingBypassed == false
        if echoRest.hear(sound.samples, rate: sound.rate), sound.isCleaned { takeEchoOut(false) }
        lastSound = .now()
        failures = 0
        if !cancelsEcho, !waiting.isEmpty { shutUntil = .now() + 0.4 }
        if cancelsEcho || .now() > shutUntil { hearing?.yield(sound) }
    }

    /// The engine can stop without a word, for example after sleep. Then no more sound comes.
    private func keepWatch() {
        let watch = DispatchSource.makeTimerSource(queue: queue)
        watch.schedule(deadline: .now() + 2, repeating: 2, leeway: .seconds(1))
        watch.setEventHandler { [weak self] in
            guard let self, next == nil, .now() > lastSound + 3 else { return }
            rebuild(after: 0)
        }
        watch.resume()
        self.watch = watch
    }

    // MARK: Speakers

    /// Something will be said soon. Starting the engine takes about a tenth of a second.
    func wake() {
        queue.async { [self] in
            restSoon()
            echoRest.voiceBegins()
            takeEchoOut(true)
            guard engine == nil, next == nil else { return }
            try? build()
        }
    }

    /// Plays this after what is waiting.
    func play(_ samples: [Float], played: @escaping @Sendable () -> Void) {
        guard let buffer = Self.buffer(samples, rate: Self.rate) else { return played() }
        let utterance = Utterance(buffer: buffer, played: played)
        queue.async { [self] in
            waiting.append(utterance)
            echoRest.voiceBegins()
            takeEchoOut(true)
            if engine?.isRunning == true {
                schedule(utterance)
                if !player.isPlaying, !isPaused { player.play() }
            } else if next == nil {
                rebuild(after: 0)
            }
        }
    }

    /// Silence at once. What was waiting is forgotten, and its `played` is not called.
    func hush() {
        queue.async { [self] in
            waiting = []
            isPaused = false
            if engine != nil { player.stop() }
            isSilentNow()
        }
    }

    func pause() {
        queue.async { [self] in
            isPaused = true
            if engine != nil { player.pause() }
        }
    }

    func resume() {
        queue.async { [self] in
            isPaused = false
            if engine?.isRunning == true { player.play() }
        }
    }

    static func buffer(_ samples: [Float], rate: Double) -> AVAudioPCMBuffer? {
        guard !samples.isEmpty, let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
            let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count))
        else { return nil }
        buffer.frameLength = buffer.frameCapacity
        buffer.floatChannelData![0].update(from: samples, count: samples.count)
        return buffer
    }

    private func schedule(_ utterance: Utterance) {
        player.scheduleBuffer(utterance.buffer, completionCallbackType: .dataRendered) { [weak self] _ in
            self?.queue.async { [weak self] in self?.finished(utterance) }
        }
    }

    private func finished(_ utterance: Utterance) {
        // Pieces that were thrown away, by `hush` or with an old engine, report too.
        guard waiting.first === utterance else { return }
        waiting.removeFirst()
        utterance.played()
        if waiting.isEmpty { isSilentNow() }
    }

    private func isSilentNow() {
        echoRest.voiceEnds(latency: engine?.outputNode.presentationLatency ?? 0)
        restSoon()
    }

    /// Without the microphone the engine runs only while there is something to say. With it, `echoRest` is mostly sooner.
    private func restSoon() {
        queue.asyncAfter(deadline: .now() + 3) { [weak self] in
            guard let self, waiting.isEmpty else { return }
            if hearing == nil { takeDown() } else { takeEchoOut(false) }
        }
    }

    private func takeEchoOut(_ isOn: Bool) {
        guard isLight, cancelsEcho, let input, input.isVoiceProcessingBypassed == isOn else { return }
        input.isVoiceProcessingBypassed = !isOn
    }

    // MARK: Engine

    private func build() throws {
        takeDown()
        do {
            try build(cancellingEcho: hearing != nil)
        } catch where hearing != nil {
            takeDown()
            try build(cancellingEcho: false)
        }
        lastSound = .now()
    }

    private func build(cancellingEcho: Bool) throws {
        let engine = makeEngine()
        self.engine = engine
        cancelsEcho = cancellingEcho
        if hearing != nil {
            let input = engine.inputNode
            if cancellingEcho {
                try input.setVoiceProcessingEnabled(true)
                // Leave the sound of other apps as loud as macOS allows.
                input.voiceProcessingOtherAudioDuckingConfiguration = .init(enableAdvancedDucking: true, duckingLevel: .min)
            }
            self.input = input
            guard input.outputFormat(forBus: 0).channelCount > 0, input.outputFormat(forBus: 0).sampleRate > 0 else {
                throw Trouble("No microphone was found. Plug one in, then switch the microphone on again.")
            }
            input.installTap(onBus: 0, bufferSize: 2_400, format: nil) { [weak self] buffer, _ in
                // With echo cancelling there are more channels than the microphone has. The first is the clean one.
                guard let channel = buffer.floatChannelData?[0] else { return }
                let samples = Array(UnsafeBufferPointer(start: channel, count: Int(buffer.frameLength)))
                let sound = RawSound(samples: samples, rate: buffer.format.sampleRate)
                self?.queue.async { [weak self] in
                    if self?.engine === engine { self?.heard(sound) }
                }
            }
        }
        player = AVAudioPlayerNode()
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: Self.format)
        engine.prepare()
        try engine.start()
        changed = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
        ) { [weak self] _ in self?.rebuildIfStopped() }
        waiting.forEach(schedule)
        if !isPaused { player.play() }
        if hearing != nil, waiting.isEmpty { isSilentNow() }
    }

    private func takeDown() {
        if let changed { NotificationCenter.default.removeObserver(changed) }
        changed = nil
        input?.removeTap(onBus: 0)
        input = nil
        engine?.stop()
        engine = nil
    }

    /// macOS stops the engine when a device goes away or changes.
    private func rebuildIfStopped() {
        queue.async { [self] in
            if engine?.isRunning == false { rebuild(after: 0.3) }
        }
    }

    /// Starts again with the devices of now. A new device needs a moment before it works.
    private func rebuild(after seconds: Double) {
        next?.cancel()
        let work = DispatchWorkItem { [weak self] in
            self?.next = nil
            self?.rebuild()
        }
        next = work
        queue.asyncAfter(deadline: .now() + seconds, execute: work)
    }

    private func rebuild() {
        guard hearing != nil || !waiting.isEmpty else { return takeDown() }
        failures += 1
        guard failures < 7 else { return giveUp() }
        do {
            try build()
            if hearing == nil { failures = 0 }
        } catch {
            rebuild(after: 1)
        }
    }

    private func giveUp() {
        failures = 0
        waiting.forEach { $0.played() }
        waiting = []
        hearing?.finish(throwing: Trouble("The microphone stopped working. Check that it is plugged in, then switch it on again."))
        shut()
    }
}

/// A piece of the voice.
private final class Utterance: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer
    let played: @Sendable () -> Void

    init(buffer: AVAudioPCMBuffer, played: @escaping @Sendable () -> Void) {
        (self.buffer, self.played) = (buffer, played)
    }
}
