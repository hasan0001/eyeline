import AVFoundation
import BarCore

/// Says sentences aloud: with the natural voice if it is on this Mac, else with the best English voice of macOS.
@MainActor public final class Speaker: Voice {
    public var onSilence: (() -> Void)?

    private let room: Room
    private let natural: (any VoiceMaker)?
    private lazy var apple: any VoiceMaker = listening(to: AppleVoice())
    private var maker: any VoiceMaker { usesApple ? apple : natural ?? apple }
    private var usesApple = false
    /// How often the natural voice has failed. After the third time it stays away.
    private var failures = 0
    /// Sentences whose sound is not complete yet. The voice works on the first.
    private var sentences: [String] = []
    /// Pieces of sound that are still to be heard.
    private var pieces = 0
    /// Grows with `hush`. What comes in from before it is ignored.
    private var time = 0

    /// Whether the natural voice is on this Mac. Without it, the voice of macOS speaks.
    public static var hasNaturalVoice: Bool { NaturalVoice.isHere }
    /// The natural voices that can be chosen, and the one that speaks.
    public static var voices: [String] { hasNaturalVoice ? NaturalVoice.speakers : [] }
    public static var chosenVoice: String { NaturalVoice.speaker(chosen: UserDefaults.standard.string(forKey: "voice")) }

    public convenience init(room: Room) {
        self.init(room: room, natural: NaturalVoice.find())
    }

    init(room: Room, natural: (any VoiceMaker)?) {
        self.room = room
        self.natural = natural
        // Whichever will speak gets ready now, and the first sentence need not wait for it.
        if let natural { _ = listening(to: natural) } else { _ = apple }
    }

    private func listening(to maker: any VoiceMaker) -> any VoiceMaker {
        maker.onMade = { [weak self] in self?.take($0) }
        return maker
    }

    public func say(_ text: String) {
        room.wake()
        if sentences.isEmpty, pieces == 0 { usesApple = failures > 2 }
        sentences.append(text)
        maker.make(text)
    }

    public func hush() {
        time += 1
        sentences = []
        pieces = 0
        maker.drop()
        room.hush()
    }

    public func pause() { room.pause() }
    public func resume() { room.resume() }

    private func take(_ made: Made) {
        switch made {
        case .sound(let samples):
            pieces += 1
            room.play(samples) { [weak self, time] in
                DispatchQueue.main.async { self?.played(at: time) }
            }
        case .done:
            sentences.removeFirst()
            rest()
        case .failed:
            // The other voice says again what this one has not finished.
            failures += 1
            usesApple = true
            sentences.forEach(apple.make)
        }
    }

    private func played(at time: Int) {
        guard time == self.time else { return }
        pieces -= 1
        rest()
    }

    private func rest() {
        if sentences.isEmpty, pieces == 0 { onSilence?() }
    }
}

/// Turns sentences into sound, one after the other.
@MainActor protocol VoiceMaker: AnyObject {
    var onMade: ((Made) -> Void)? { get set }
    func make(_ text: String)
    /// Forgets every sentence. Nothing more comes of them.
    func drop()
}

enum Made {
    /// The next piece of sound, at `Room.rate`.
    case sound([Float])
    /// The first sentence is complete.
    case done
    /// No more comes, also not for the sentences that wait.
    case failed
}
