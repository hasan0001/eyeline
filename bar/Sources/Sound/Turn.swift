import BarCore
import Foundation

/// Follows one person speaking, by how loud it is and by the words so far, and decides when they have finished.
/// A turn can have pauses in it. Time is counted in seconds of sound.
struct Turn {
    enum Step: Equatable {
        /// Nobody speaks.
        case quiet
        /// Somebody begins.
        case begin
        case speech
        /// A short silence. `isSettled` has to become true when all words before it are known.
        case breath
        /// The person has paused, and all their words are known.
        case pause
        /// They go on after a breath or a pause.
        case resume
        /// They have finished.
        case over
    }

    private enum State { case idle, speaking, still, paused }

    var words = "" {
        // The recogniser goes on to change commas after the last word.
        didSet { if words.filter(\.isLetter) != oldValue.filter(\.isLetter) { sameWords = 0 } }
    }
    var isBengali = false
    /// All words before the breath are known.
    var isSettled = false
    var isStill: Bool { state == .still || state == .paused }
    var isIdle: Bool { state == .idle }
    var isPaused: Bool { state == .paused }

    private var state = State.idle
    /// The loudness of the room without speech, in decibels. Falls at once and rises slowly.
    private var floor: Float = -70
    private var loudFor = 0.0
    private var quietFor = 0.0
    private var sameWords = 0.0
    private var lastQuiet = 0.0
    /// How long it had been quiet when the turn before this one was over, if more words could have come.
    private var quietBefore: Double?
    /// How long this person pauses in the middle of a sentence.
    private(set) var pace = Pace()

    init() {}

    /// The next one in the same room.
    init(after last: Turn) {
        (floor, pace) = (last.floor, last.pace)
        if !last.words.isEmpty, last.isBengali ? !Bengali.isWhole(last.words) : Ending(of: last.words) != .whole { quietBefore = last.quietFor }
    }

    /// Louder than the room. Somebody who leans back is only 15 decibels louder.
    func isLoud(_ loudness: Float) -> Bool { loudness > max(floor + 8, -62) }

    /// `isOther`: this is somebody else, who counts as silence.
    mutating func hear(_ loudness: Float, for seconds: Double, isOther: Bool = false) -> Step {
        let loud = !isOther && isLoud(loudness)
        floor = min(floor + 3 * Float(seconds), max(loudness, -75))
        // After the last word a single loud piece is a key, a chair or a breath, and the silence goes on under it.
        let click = loudFor <= Self.click && state != .speaking ? loudFor : 0
        loudFor = loud ? loudFor + seconds : 0
        if !loud {
            quietFor += click + seconds
            lastQuiet = quietFor
        } else if state == .speaking || loudFor > Self.click {
            quietFor = 0
        }
        sameWords += seconds

        if state == .idle {
            guard loudFor > Self.click else { return .quiet }
            // It was cut off, and they go on. Next time it waits longer.
            if let quietBefore, quietBefore + lastQuiet < Self.soon { pace.goesOn(after: quietBefore + lastQuiet) }
            state = .speaking
            sameWords = 0
            return .begin
        }
        // Music or a fan can go on being loud after the last word, or without any.
        if sameWords >= (words.isEmpty ? 10 : 2.5) { return .over }
        if state == .speaking {
            guard quietFor > 0.14 else { return .speech }
            state = .still
            isSettled = false
            return .breath
        }
        if loudFor > Self.click {
            state = .speaking
            pace.goesOn(after: lastQuiet)
            return .resume
        }
        // The next piece tells whether they go on.
        if loud { return .quiet }
        // A recogniser that has nothing new to say may not say so.
        guard isSettled || quietFor > 0.99 else { return .quiet }
        if quietFor > pace.patience(Self.patience(after: words, isBengali: isBengali), most: most) - 0.01 { return .over }
        guard state == .still, quietFor > 0.24 else { return .quiet }
        state = .paused
        return .pause
    }

    /// Nobody says anything in so short a time.
    private static let click = 0.07

    /// Whoever speaks again after such a time has begun something new.
    private static let soon = 2.5

    /// How many seconds of silence after these words mean that the person has finished. Somebody who reads or looks for a
    /// word is easily quiet for 0.7 to 0.9 seconds, so only words that lack nothing get a short time.
    static func patience(after words: String, isBengali: Bool = false) -> Double {
        if isBengali { return Bengali.isWhole(words) ? 0.6 : 1.2 }
        return switch Ending(of: words) {
        case .whole: 0.6
        case .open: words.isEmpty ? 0.8 : 1.2
        case .hanging: 2.2
        }
    }

    /// So many times as long at most for somebody who pauses long. Nothing goes wrong for half a sentence that could be all: what they say
    /// then still belongs to it. But not where something could be sent, deleted or typed for it.
    private var most: Double {
        !isBengali && !words.isEmpty && Ending(of: words) == .open && Ending.needsNoCare(words) ? 1.35 : 1.7
    }
}
