import Observation

/// What the bar shows. Only `Conversation` changes it.
@MainActor @Observable public final class BarState {
    public enum Mode: Sendable, Equatable {
        /// The AI is being started.
        case waking
        /// The microphone is off.
        case muted
        case listening
        case thinking
        case speaking
        /// It waits for the person's yes or no to `question`.
        case asking
    }

    public struct Question: Sendable, Equatable {
        public var id: String
        public var text: String

        public init(id: String, text: String) {
            self.id = id
            self.text = text
        }
    }

    public var mode = Mode.waking
    /// The microphone is on. It can be on in every mode but `muted`.
    public var hears = false
    /// 0 to 1.
    public var level: Float = 0
    /// What the person says or said last.
    public var heard = ""
    /// What the AI says or said last.
    public var reply = ""
    /// What the AI does now, or empty.
    public var doing = ""
    /// For so many seconds it has been thinking, as soon as that is worth telling. Else 0.
    public var thinksFor = 0
    public var question: Question?
    /// The question has only just appeared. A click now was meant for what was there before.
    public var questionIsNew = false
    /// The owner's switch "Work without asking": every question of the AI is answered with yes.
    public var worksAlone = false
    public var usage = Usage()
    /// The owner's choice, and whether there is a small model to choose.
    public var saving = Saving.automatic
    public var canSaveUsage = false
    /// The person talks to somebody else, and only what is said to its name counts.
    public var isAside = false
    /// And that is because another app has the microphone too, as in a call.
    public var isInCall = false
    /// Something was just said that did not sound as if it was for Eyeline. They can say its name.
    public var isUnsure = false
    /// What goes on in the background.
    public var tasks: [Errand] = []
    /// What went wrong, for the person to read.
    public var problem: String?
    /// Whether the problem is that they are signed out of their AI.
    public var signIn = SignIn.no
    public enum SignIn: Sendable {
        case no, needed
        /// The page is open in their browser.
        case waiting
    }
    /// The AI that answers: "Claude" or "Codex".
    public var mind = ""

    public init() {}
}

/// What the person can do on the bar.
@MainActor public protocol BarActions: AnyObject {
    func toggleMicrophone()
    /// Typed instead of spoken.
    func send(_ text: String)
    func answer(_ question: BarState.Question, allow: Bool)
    func setWorksAlone(_ on: Bool)
    func setSaving(_ saving: Saving)
    /// From now on listen only to its name, or to everything again.
    func setAside(_ on: Bool)
    /// Stop speaking and stop what the AI does now.
    func stop()
    /// End this one in the background, and let everything else go on.
    func stopTask(_ id: String)
    /// Start the AI again after a problem.
    func retry()
    /// Open the page of the AI where the person signs in, and go on when they have.
    func signIn()
    func cancelSignIn()
    /// It knows how some of the person's own words were carried out, and does it without the AI.
    var hasLearnt: Bool { get }
    func forgetHabits()
    func quit()
}

extension BarActions {
    public func setWorksAlone(_: Bool) {}
    public func setSaving(_: Saving) {}
    public func setAside(_: Bool) {}
    public func stopTask(_: String) {}
    public func signIn() {}
    public func cancelSignIn() {}
    public var hasLearnt: Bool { false }
    public func forgetHabits() {}
}
