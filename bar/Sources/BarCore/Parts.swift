import Foundation

/// What the microphone hears.
public enum Heard: Sendable, Equatable {
    /// How loud it is now, 0 to 1. Comes about 20 times a second.
    case level(Float)
    /// The sentence so far. Later ones replace it.
    case words(String)
    /// The person has finished speaking: the whole of what they said.
    case said(String)
    /// The same, but the words are not sure. The AI may make sense of them, and nothing is done for them without it.
    case guess(String)
    /// Listening ended by itself, with the reason for the person to read.
    case failed(String)
    /// They have found out by themselves whose Eyeline it is, and listen only to them from now on. Comes once.
    case knowsOwner
}

/// How a sentence goes on, for what cannot wait until it has ended.
public enum Flow: Sendable, Equatable {
    /// Somebody begins to speak, or goes on after a breath. There are no words yet.
    case begins
    /// A short breath. These are all the words so far.
    case breath(String)
    /// A pause in which the sentence could have ended.
    case pause(String)
}

@MainActor public protocol Ears: AnyObject {
    var onHeard: ((Heard) -> Void)? { get set }
    var onFlow: ((Flow) -> Void)? { get set }
    /// Start to listen. Asks for the microphone the first time.
    func open() async throws
    func close()
    /// Whether this sentence was for Eyeline, or somebody else's in the room. So they learn whom to listen to.
    func learn(_ sentence: String, wasForEyeline: Bool)
}

/// For ears that only hear whole sentences.
extension Ears {
    public func learn(_: String, wasForEyeline _: Bool) {}

    public var onFlow: ((Flow) -> Void)? {
        get { nil }
        set {}
    }
}

@MainActor public protocol Voice: AnyObject {
    /// Called when everything has been said, not after `hush`.
    var onSilence: (() -> Void)? { get set }
    /// Say this after what is still waiting to be said.
    func say(_ sentence: String)
    /// Stop in the middle of the word and forget the rest.
    func hush()
    /// Be silent in the middle of the word, until `resume` goes on with it or `hush` forgets it.
    func pause()
    func resume()
}

/// What the person said, with the screen as it was at that moment.
public struct Message: Sendable, Equatable {
    public var text: String
    /// A JPEG of the screen, or nil when it has not changed since the last one.
    public var picture: Data?

    public init(text: String, picture: Data? = nil) {
        self.text = text
        self.picture = picture
    }
}

/// What the AI does.
public enum Thought: Sendable, Equatable {
    /// It is there and can be spoken to.
    case ready
    /// The next piece of its answer, in the middle of a word or not.
    case saying(String)
    /// What it does now, in the words in which every AI tells of it: "Clicking". After a line break comes how this AI calls it, see
    /// `known` and `shown`. "Thinking" with such words is no step: it only says what it is thinking about.
    case doing(String)
    /// It wants to do something that needs the person's yes. It waits for `answer`.
    case asks(id: String, what: String)
    /// The question with this id no longer needs an answer.
    case askedNoMore(id: String)
    /// Everything that goes on in the background now.
    case background([Errand])
    /// What they pay for, when their program tells it. It comes before the first answer.
    case account(Account?)
    /// How full the person's plan is, when their program tells it. Everything that uses the plan counts, not only the eye.
    case plan([Window])
    /// How much of it was Eyeline itself. Nil where nobody knows it.
    case share(Share?)
    /// The order is carried out and they have been told so. The AI may still have a last look by itself, until `done`. When it
    /// gets another message before that, nothing more comes of this answer.
    case settled
    /// It has finished this answer.
    case done
    /// It cannot go on, with the reason for the person to read. `start` tries again.
    case failed(String)
    /// It cannot go on because the person is signed out of it. `signIn` opens the page where they sign in.
    case signedOut
    /// Something was done before `release`, see `letHarmlessOut`. What they say now goes on with that.
    case wentOut

    /// How every AI says that it is thinking.
    public static let thinking = "Thinking"
    /// Of what `doing` says, the words that are the same for every AI.
    public static func known(_ doing: String) -> String { doing.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? doing }
    /// Of what `doing` says, the words that the person reads.
    public static func shown(_ doing: String) -> String { doing.split(separator: "\n", maxSplits: 1).last.map(String.init) ?? doing }
}

/// A time for which a plan holds, and how much of it is used.
public struct Window: Sendable, Equatable, Codable {
    /// 5, or 168 for a week.
    public var hours: Int
    /// In percent.
    public var used: Double
    /// When it is free again, in seconds since 1970.
    public var until: Double?

    public init(hours: Int, used: Double, until: Double?) { (self.hours, self.used, self.until) = (hours, used, until) }
}

/// About how much of one week of the person's plan Eyeline itself has used, in percent, reckoned from its own tokens.
public struct Share: Sendable, Equatable {
    public var today: Double
    /// Today and the six days before.
    public var week: Double

    public init(today: Double, week: Double) { (self.today, self.week) = (today, week) }
}

/// Something that goes on in the background while the AI talks and works on.
public struct Errand: Sendable, Equatable, Identifiable, Decodable {
    public var id: String
    /// For the person: "Write to Kim".
    public var name: String

    public init(id: String, name: String) { (self.id, self.name) = (id, name) }
}

/// An AI harness that the person already uses, such as Claude Code or Codex, with their own login.
@MainActor public protocol Mind: AnyObject {
    var onThought: ((Thought) -> Void)? { get set }
    func start()
    /// Also while it is still busy: then it hears this in the middle of its work.
    func tell(_ message: Message)
    func answer(id: String, allow: Bool)
    /// Stop what it does now, also what waits for `release`, and hold back no longer. Nothing more comes from that answer but
    /// `done`, at once. It stays ready.
    func interrupt()
    /// They have said stop, and not only gone on with their sentence: nobody wants any more what was ready before that.
    func forget()
    /// End this one in the background, and let everything else go on.
    func stopTask(_ id: String)
    func stop()
    /// From now on it may think, look and answer, but its hands wait for `release`: the person may not have finished their
    /// sentence. False when it is busy or cannot wait. Then it must not be told anything early.
    func hold() -> Bool
    /// The person has finished. What waits goes on at once.
    func release()
    /// They have been silent for a moment, and their words lack nothing. While its hands wait, what does no harm and is easily taken back
    /// goes out all the same: a page is opened, a link is pressed. False: they speak again. `letHandsWait` and `release` end it too.
    func letHarmlessOut(_ on: Bool)
    /// The person wants no questions: the bar says yes to all of them.
    var worksAlone: Bool { get set }
    /// The small model is used instead of the chosen one. It counts from the next sentence on.
    var savesUsage: Bool { get set }
    /// Eyeline knows a small model for it.
    var canSaveUsage: Bool { get }
    /// The person speaks while it works: what it wants to do next waits until they have finished, and it has heard them.
    func letHandsWait(_ on: Bool)
    /// Opens the page of this AI in the person's browser, where they sign in or only approve it if they are signed in there. True
    /// when they have. `start` is still needed.
    func signIn() async -> Bool
    /// They have thought better of it: `signIn` comes back with false.
    func cancelSignIn()
}

extension Mind {
    public func forget() {}
    public func stopTask(_: String) {}
    public func letHandsWait(_: Bool) {}
    public func signIn() async -> Bool { false }
    public func cancelSignIn() {}
    public func hold() -> Bool { false }
    public func release() {}
    public func letHarmlessOut(_: Bool) {}
    public var worksAlone: Bool {
        get { false }
        set {}
    }
    public var savesUsage: Bool {
        get { false }
        set {}
    }
    public var canSaveUsage: Bool { false }
}

/// An AI that Eyeline can use, as `eyeline-mind list` writes it.
public struct Provider: Sendable, Equatable, Decodable {
    public struct Model: Sendable, Equatable, Decodable {
        /// What the AI's program calls it. Empty: whatever is set in that program.
        public var id: String
        /// For the person: "Opus 5.6".
        public var name: String

        public init(id: String, name: String) { (self.id, self.name) = (id, name) }
    }

    /// "claude", "codex", "opencode". It stays the same for ever, because it is kept in the settings.
    public var id: String
    /// For the person: "Claude", "ChatGPT", "OpenCode".
    public var name: String
    /// Its program is on this Mac.
    public var installed: Bool
    /// Where one gets it.
    public var site: String
    /// What to do to log in, in one plain sentence.
    public var login: String
    /// The first one is used when nothing is chosen.
    public var models: [Model]

    public init(id: String, name: String, installed: Bool, site: String, login: String, models: [Model]) {
        (self.id, self.name, self.installed) = (id, name, installed)
        (self.site, self.login, self.models) = (site, login, models)
    }
}

/// The screen as the AI gets to see it.
public enum Sight: Sendable, Equatable {
    /// A JPEG.
    case picture(Data)
    /// Nothing worth a new picture has changed since the last one.
    case same
    /// It cannot be seen, with the reason for the person to read.
    case failed(String)
}

@MainActor public protocol Screen: AnyObject {
    /// It will be needed in a moment.
    func warm()
    /// The same, and why it cannot be seen, if the person has to do something about that.
    func trouble() async -> String?
    func now() async -> Sight
    /// The AI has not seen the last picture, or no longer knows it. The next one is a whole one again.
    func forget()
}

extension Screen {
    public func trouble() async -> String? {
        warm()
        return nil
    }
}

/// One thing on the screen that can be clicked. `x` and `y` are its middle, in pixels of the picture that the AI sees.
public struct Thing: Sendable, Equatable, Decodable {
    public var id: Int
    /// "button", "link", "tab", "field" and so on.
    public var role: String
    public var label: String
    public var value: String?
    public var x: Double, y: Double, w: Double, h: Double
    public var enabled: Bool
    public var focused: Bool

    public init(
        id: Int, role: String, label: String, value: String? = nil, x: Double = 0, y: Double = 0, w: Double = 0, h: Double = 0,
        enabled: Bool = true, focused: Bool = false
    ) {
        (self.id, self.role, self.label, self.value) = (id, role, label, value)
        (self.x, self.y, self.w, self.h, self.enabled, self.focused) = (x, y, w, h, enabled, focused)
    }
}

/// What can be clicked in the app in front.
public struct Things: Sendable, Equatable, Decodable {
    public struct Picture: Sendable, Equatable, Decodable {
        public var w: Double, h: Double
        public init(w: Double, h: Double) { (self.w, self.h) = (w, h) }
    }

    public var app: String
    public var window: String?
    public var elements: [Thing]
    /// How large the picture is in whose pixels they are.
    public var picture: Picture?
    /// The app was so slow, or has so much, that there may be more.
    private var partial: Bool?
    var isPartial: Bool { partial == true || elements.count >= 250 }

    public init(app: String, window: String? = nil, elements: [Thing], picture: Picture? = nil) {
        (self.app, self.window, self.elements, self.picture) = (app, window, elements, picture)
    }

    /// The field that has the keyboard. The engine calls more than that focused: the chosen tab of a browser too.
    var field: Thing? {
        elements.first { $0.focused && ["field", "text", "textarea", "editor", "combobox"].contains($0.role) }
    }

    /// The person is in a field, and something is written there.
    var hasDraft: Bool { !(field?.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
}

/// One thing that the AI did with its hands, as the engine tells it. Never the text that it typed.
public struct Handled: Sendable, Equatable, Decodable {
    /// "click", "key", "type" and so on.
    public var doing: String
    public var app: String
    /// What was clicked, when it has a name.
    public var role: String?, label: String?
    public var key: String?, modifiers: [String]?
    public var worked: Bool

    public init(_ doing: String, app: String, role: String? = nil, label: String? = nil, key: String? = nil, modifiers: [String]? = nil, worked: Bool = true) {
        (self.doing, self.app, self.role, self.label) = (doing, app, role, label)
        (self.key, self.modifiers, self.worked) = (key, modifiers, worked)
    }
}

/// What the engine knows to do for some words without the AI: built in, or learnt from what the AI did for them before.
public struct Order: Sendable, Equatable {
    /// What `/act` of the engine takes, each step as JSON.
    public var steps: [String]
    /// "Opening Garden Plans", for the bar.
    public var doing: String
    /// "opened the folder /Users/me/Garden Plans", for the AI. Empty when nothing was left to do.
    public var done: String
    /// The words at the end that these steps do not deal with. They are for the AI.
    public var rest: String
    /// Or for the engine again, as soon as these steps are done and it can see the next screen.
    public var asksAgain: Bool

    public init(steps: [String], doing: String, done: String, rest: String = "", asksAgain: Bool = false) {
        (self.steps, self.doing, self.done, self.rest, self.asksAgain) = (steps, doing, done, rest, asksAgain)
    }
}

/// What the engine says to some words. Neither `isMore` nor an `order`: it does not know them.
public struct Known: Sendable, Equatable {
    /// With the next words they could become an order, or another one.
    public var isMore = false
    public var order: Order?
    /// One line for the AI, which may help it with what is left.
    public var hint = ""

    public init(isMore: Bool = false, order: Order? = nil, hint: String = "") { (self.isMore, self.order, self.hint) = (isMore, order, hint) }
}

/// What the bar can do by itself.
public enum Deed: Sendable, Equatable {
    case openApp(String)
    case openFolder(String)
    case click(Thing)
    /// Steps of 40 pixels, positive down.
    case scroll(Int)
    case key(String, [String] = [])
    case type(String)
    /// The steps of an `Order`, all at once.
    case steps([String])
}

public enum Outcome: Sendable, Equatable {
    /// `byMouse`: it needed the person's own mouse or keyboard for it.
    case done(byMouse: Bool)
    /// The person has not allowed it, or is busy there. The reason is for them to hear.
    case refused(String)
    /// It did not work. The AI may find another way.
    case failed(String)
}

/// Does simple things on the screen at once, without the AI.
/// What a "stop" ends at once, also in the middle of a click or a text.
public enum Halt: Equatable, Sendable {
    /// What the person and the AI talk about. The tasks in the background go on.
    case talk
    case everything
    case task(String)
}

@MainActor public protocol Hands: AnyObject {
    /// The apps on this Mac, by name.
    var apps: [String] { get }
    /// The bundle id of the app in front, or its name.
    var front: String? { get }
    /// Somebody may speak at any time. The app in front gets ready to be looked at.
    var staysReady: Bool { get set }
    /// Somebody begins to speak.
    func getReady()
    /// What can be clicked now. Costs the app in front some work, so only for somebody who speaks of it.
    func look() async -> Things?
    /// The same in an app that is not in front, by its name. Nil when it does not run.
    func look(in app: String) async -> Things?
    /// The name of the app in front, as the person calls it.
    var nameInFront: String? { get }
    /// The folders with this name, the likeliest first.
    func folders(named name: String) async -> [Folder]
    /// `app` is where it is meant to happen.
    func act(_ deed: Deed, in app: String?) async -> Outcome
    /// What the AI has done in this time up to now, but not its helpers in the background. Nil when nobody knows.
    func handled(within time: Duration) async -> [Handled]?
    /// Whether the engine knows what to do for these words. Does nothing yet. `isOver`: nothing more comes after them. Nil when
    /// nobody can say, which is never worth a wait.
    func order(_ text: String, isOver: Bool) async -> Known?
    /// The first step of what they are still saying, if nothing that comes can change it. Does nothing yet.
    func clearStep(of text: String) async -> Order?
    /// The AI has carried out the words that `order` was asked for last, said this at the end, and nobody has objected. Does not wait.
    func learn(_ text: String, reply: String)
    /// What `order` gave or what was learnt a moment ago was not what they wanted. `all`: everything learnt is forgotten. Does not wait.
    func wrong(all: Bool)
    /// `learn` has led to something that `wrong` can forget.
    var hasLearnt: Bool { get }
    /// Nothing more is done, by nobody, until `lift`. Does not wait.
    func halt(_ what: Halt)
    /// The person has said something new. A single task stays halted. False when it could not be done.
    func lift() async -> Bool
    /// What the AI does for the sentence before ends at once, also in the middle of a long wait, and what comes next may move the hands.
    /// The tasks in the background go on. It takes its turn among the halts and lifts. False when nobody can say whether they move again.
    func breakOff() async -> Bool
    /// The person has begun to speak to the bar, or still does. What only watches the screen for the AI ends with that. Does not wait.
    func theySpeak()
}

extension Hands {
    public func look(in _: String) async -> Things? { nil }
    public var nameInFront: String? { front }
    public func handled(within: Duration) async -> [Handled]? { nil }
    public func order(_: String, isOver _: Bool) async -> Known? { nil }
    public func clearStep(of _: String) async -> Order? { nil }
    public func learn(_: String, reply _: String) {}
    public func wrong(all _: Bool) {}
    public var hasLearnt: Bool { false }
    public func halt(_: Halt) {}
    public func lift() async -> Bool { true }
    public func breakOff() async -> Bool {
        halt(.talk)
        return await lift()
    }
    public func theySpeak() {}
}
