import Foundation

/// Joins the parts: what is heard goes to the AI together with the screen, its answer goes to the voice, and the bar shows
/// where things stand.
@MainActor public final class Conversation: BarActions {
    public let state = BarState()
    /// Called when the person closes the bar.
    public var onQuit: (() -> Void)?
    /// Called when the person has changed "Work without asking", to keep it.
    public var onWorksAlone: ((Bool) -> Void)?

    private let ears: any Ears
    private let voice: any Voice
    private let mind: any Mind
    private let screen: any Screen
    /// Does simple commands without the AI.
    private let reactions: Reactions?

    /// What the AI answers when the words were not meant for it.
    private static let nothing = "(nothing)"
    /// And when they told it in their own way that they talk to somebody else for a while.
    private static let aside = "(aside)"
    /// From the first sound of a sentence to its first words. Words that come sooner after the voice can be the voice.
    private static let hearingTakes = Duration.seconds(1)
    private static let questionIsNewFor = Duration.milliseconds(700)
    /// So often one sentence may be sent before it has ended. Somebody who looks for words pauses many times.
    private static let mostDrafts = 2
    /// The voice waits no longer than this for whoever speaks, or for the AI to say whether it was meant.
    var longestPause = Duration.seconds(9)
    /// A film or other people go on. For so long only "stop" and its name pause the voice again.
    private static let heedlessFor = Duration.seconds(45)
    private static let oldAnswerTakes = Duration.seconds(2)
    /// While it saves the plan: so many sentences in a row that were not meant for it cost something, or else a film would use up all of
    /// it. After the first number only what sounds like an order is sent, after the second nothing without its name.
    private static let straysAtFirst = 4, straysAtMost = 10
    /// The small models answer nearly everything that friends say to each other, and with this they leave out two of three. ChatGPT's
    /// still answered all of 34 real orders and questions then, and Claude's most of them.
    private static let perhaps = """

        (This does not sound like an order. Perhaps it was said to a friend in the room, or in a film. Answer it only if it is what one \
        asks an assistant on a computer: about this screen, about its work, or something to know, such as a fact or the weather. To small \
        talk and all else your whole answer is (nothing).)
        """
    /// For so long after an order the next sentence is most likely for it too, and the AI does not hear any doubt: with it on every such
    /// sentence, Claude's small model did two orders of 43 less.
    var staysNear = Duration.seconds(60)
    /// When nobody has spoken for so long, the film is over.
    var quietAfter = Duration.seconds(600)
    /// Whoever says the same order again after this long is only waiting for it.
    var repeatsAfter = Duration.seconds(5)
    /// So long nothing is heard or seen of an order before it says that it takes a moment.
    var tellsAfter = Duration.seconds(8)
    /// So long one step may take before they hear that it goes on, and so often they hear it that soon. After that it is rare, since a
    /// command can take an hour.
    var stillAfter = Duration.seconds(9), rarely = Duration.seconds(60)
    private static let mostSigns = 3
    /// The step for which these signs are given, by the time when it began.
    private var signsFor: ContinuousClock.Instant?
    /// When they have last heard that it is at it. Whoever says "come on" again so soon after that knows it.
    private var signed: ContinuousClock.Instant?
    var signsApart = Duration.seconds(10)
    /// When something has last come from the AI. It has thought for half a minute, but never longer. When so long nothing has come from it,
    /// its program may hang, and "come on" is no longer kept from it: a new message ends what it is at.
    private var lived = ContinuousClock.now
    var silentFor = Duration.seconds(60)
    /// And when nobody says anything either, it lets the AI go on by itself after so long, once for each order.
    var hangsAfter = Duration.seconds(90)
    private var hasHung: ContinuousClock.Instant?
    /// So often the engine hears that they still speak, and so long after each time it takes them to do so, see `src/changes.rs`.
    private static let speaksAgain = Duration.milliseconds(500)
    var speaksFor = Duration.seconds(1)
    /// So long after a pause behind "Hello?" it answers. The ear waits longer than that before it calls the sentence over.
    var answersCallAfter = Duration.milliseconds(300)
    /// So long after the beginning of a pause what the AI has ready and does no harm is done, although they may go on: behind words that
    /// lack nothing, and behind others. The pause has a quarter of a second behind it by then.
    var lacksNothing = Duration.milliseconds(350), couldBeAll = Duration.milliseconds(750)
    /// No ear waits longer for the rest of a sentence.
    private static let quietAtMost = Duration.seconds(3)
    private static let unsureFor = Duration.seconds(3), unsureAgainAfter = Duration.seconds(30)

    // The AI.
    private var awake = false
    /// It has failed, and must be started again before it hears anything.
    private var isDown = false
    private var answering = false
    /// It answers what they have said. Else something in the background has ended.
    private var wasAsked = false
    /// They have been told that it is done, and nothing is left to do but perhaps a last look of the AI.
    private var isSettled = false
    /// The next piece begins a new answer.
    private var newAnswer = true
    private var sentences = Sentences()
    /// The beginning of an answer that may turn out to be `nothing`.
    private var held = ""
    private var questions: [BarState.Question] = []
    /// What the AI does now, or empty, and when that began.
    private var doing = "", doingSince = ContinuousClock.now
    /// What it is thinking about, in a few words, and since when it has been thinking.
    private var thinks = "", thinksSince: ContinuousClock.Instant?
    /// After so many seconds of thinking it shows how long it has been at it.
    static let countsAfter = 3
    /// That step is over, or was for the sentence before. The bar only shows that it thinks.
    private var isPast = false

    // Messages on their way to it. They leave in the order in which they were said, though each waits for its picture.
    private var sending: Task<Void, Never>?
    private var waiting = 0
    /// Another round begins when what waits is not to be sent any more.
    private var round = 0
    /// What the person said last, until it has been answered.
    private var unanswered: (text: String, sentence: Reactions.Sentence?)?
    /// The sentence that is being spoken, when the AI has it already.
    private var draft: Draft?
    private var drafts = 0
    /// The sentence of the draft is over, but the engine has not said yet whether it knows it.
    private var undecided: (text: String, sentence: Reactions.Sentence)?
    /// Why the last picture could not be taken.
    private var blind: String?

    // The microphone.
    private var wantsEars = true
    private var isOpeningEars = false
    /// The person is in the middle of a sentence.
    private var hearing = false
    /// When somebody began to speak whose first words are not known yet. Or it was a noise.
    private var began: ContinuousClock.Instant?
    /// The sentence that is being heard began while the voice spoke. Nil between two sentences.
    private var beganInVoice: Bool?
    /// It has silenced the voice.
    private var cutVoice = false
    /// They pause, and these are all their words so far. `waits`: the AI is to begin with them as soon as nothing is in the way any more.
    private var quiet: (text: String, since: ContinuousClock.Instant, waits: Bool)?
    /// The AI has begun to do something for these first words of the sentence that is being heard.
    private var begun: String?
    /// They have only called it so far, "Hello?", and pause.
    private var call: (said: [String], since: ContinuousClock.Instant, isAnswered: Bool)?

    // The voice.
    private var talking = false
    private var stoppedTalking: ContinuousClock.Instant?
    /// What it was given since it was last silent.
    private var voiced: [String] = []
    /// Came while the person was speaking. It is said after them.
    private var late: [String] = []
    /// It is the answer to the sentence before.
    private var isLateOld = false
    /// The person spoke over the answer: the rest of it is only shown.
    private var hushed = false
    /// Since when the voice is silent in the middle of a sentence, because somebody speaks.
    private var paused: ContinuousClock.Instant?
    /// What paused it was not for it.
    private var heedless: ContinuousClock.Instant?
    /// The voice has not said all when a sentence goes to the AI. With the first word of a new answer the rest is dropped. If
    /// there is none, the voice goes on.
    private var mayReplace = false
    /// The spoken sentence that the AI has now, until it is clear whether it was for Eyeline.
    private var judged: String?

    // Whoever speaks is let finish.
    /// The sentence that the AI has got last, and when. Nothing has come of it yet, as long as `hasActed` is false.
    private var lastSpoken: (text: String, sentence: Reactions.Sentence?, at: ContinuousClock.Instant)?
    private var hasActed = false
    /// What they have ordered last, since when, when they have heard last that it is at it, and whether something of it was seen or heard.
    /// `all`: together with what it was at already, unless this has taken its place.
    private var atWork: (text: String, all: String, since: ContinuousClock.Instant, heard: ContinuousClock.Instant, shows: Bool)?
    /// They had not finished after all. What they say now belongs to it.
    private var unfinished: (text: String, sentence: Reactions.Sentence?)?
    /// How often that was so in this sentence. A film would become one endless sentence.
    private var joins = 0
    private static let mostJoins = 3
    /// What they say now could belong to it as well, but so far it sounds like "hurry up", and that must not end the work.
    private var mayJoin = false
    private var handsWait = false
    /// When the engine has heard last that they speak.
    private var spokeAt: ContinuousClock.Instant?
    /// What has been stopped already by the sentence that is being heard.
    private var stopped = Stopped.nothing
    private enum Stopped: Int { case nothing, talk, everything }
    /// Somebody who goes on so soon after a sentence had not finished it.
    private static let goesOnWithin = Duration.seconds(4)

    /// Sentences that the AI has got, until something comes of them. Only then they count as orders.
    private var orders = 0
    private let usageFile: URL?
    /// Called when they are signed out of their AI. Perhaps there is another one that they can use at once.
    public var onSignedOut: (() -> Void)?
    /// Called when the person has changed "Save usage", to keep it.
    public var onSaving: ((Saving) -> Void)?

    /// To be said once, in a quiet moment.
    private var news: [String] = []
    private static let knowsOwner = "I know your voice now and listen only to you. You can switch that off in my menu."

    // While the person talks to somebody else.
    /// They have called it by its name, so the answer to that is spoken.
    private var wasCalled = false
    /// What is taken in now was spoken and not typed.
    private var isSpoken = false
    /// So many sentences with its name are on their way.
    private var callsWaiting = 0
    /// It has asked something back. Until then an answer needs no name.
    private var asksUntil: ContinuousClock.Instant?

    // Whether the AI is asked at all, while it saves the plan.
    /// Rises with each spoken sentence that the AI has nothing to say to, and falls with each that it answers.
    private var strays = 0
    /// When somebody last spoke who did not mean Eyeline, as it seems.
    private var lastStray: ContinuousClock.Instant?
    /// When something was last done for the person, or somebody said its name.
    private var lastOrder: ContinuousClock.Instant?
    /// The AI has heard that the last sentence was perhaps not for it.
    private var isDoubted = false
    /// The last sentence that nothing came of. Whoever says it once more means it.
    private var unheeded: String?
    private var lastTold: String?
    private var wasUnsure: ContinuousClock.Instant?
    /// What was only shown meanwhile. They hear it when they come back.
    private var missed: [String] = []
    private static let answersWithin = Duration.seconds(12)
    /// Another app has the microphone too.
    private var othersListen = false
    private static let needsOK = "I need your OK for this.", here = "I'm here.", still = "Still on it."

    private var busy: Bool { isAnswering || waiting > 0 || undecided != nil }
    /// It has said that it is done and may still look whether all is well. Nobody sees that, but it could begin something.
    private var isLooking: Bool { answering && isSettled }
    /// The AI answers, and not only for itself.
    private var isAnswering: Bool { answering && !isSettled }

    /// Without `hands`, everything goes to the AI.
    /// `habits`: the file in which it keeps how the person's own words were carried out. `usage`: the one for how much they
    /// have used it.
    public init(
        ears: any Ears, voice: any Voice, mind: any Mind, screen: any Screen, hands: (any Hands)? = nil, habits: URL? = nil, usage: URL? = nil, name: String
    ) {
        self.ears = ears
        self.voice = voice
        self.mind = mind
        self.screen = screen
        reactions = hands.map { Reactions($0, habits: Habits(file: habits)) }
        usageFile = usage
        state.mind = name
        state.usage = Usage.read(usage)
        state.canSaveUsage = mind.canSaveUsage
        ears.onHeard = { [weak self] in self?.hear($0) }
        ears.onFlow = { [weak self] in self?.follow($0) }
        reactions?.onChange = { [weak self] in self?.settle() }
        reactions?.onActs = { [weak self] in self?.tellIfItGoesOn() }
        reactions?.onSay = { [weak self] in self?.sayMyself($0) }
        reactions?.onNeedsAI = { [weak self] in self?.sendEarly($0) }
        reactions?.onAnswer = { [weak self] in self?.decide($0, isKnown: $1) }
        mind.onThought = { [weak self] in self?.follow($0) }
        voice.onSilence = { [weak self] in self?.spoke() }
    }

    /// What their eyes rest on. "Click this" and "what is this" mean that.
    public func follow(eyes lookedAt: @escaping () -> Thing?) { reactions?.lookedAt = lookedAt }
    /// They have clicked it with their eyes.
    public func press(_ thing: Thing) { reactions?.press(thing) }
    /// What it does cannot be taken back, or others see it. A blink alone is not enough for that.
    public static func isRisky(_ thing: Thing) -> Bool { Risky.isRisky(thing.label) || Risky.sends(thing.label) }

    /// `isMuted`: the microphone stays off until the person switches it on.
    public func begin(isMuted: Bool = false) {
        mind.worksAlone = state.worksAlone
        saveUsage()
        mind.start()
        wantsEars = !isMuted
        if wantsEars { openEars() }
        // The engine has to be there before the first "scroll down".
        tryScreen()
    }

    /// Whoever has not let Eyeline see the screen is told so at once, and not only after they have said something.
    private func tryScreen() {
        Task {
            guard let reason = await screen.trouble(), state.problem == nil else { return }
            (state.problem, blind) = (reason, reason)
        }
    }

    // MARK: What the person does

    public func toggleMicrophone() {
        wantsEars = !state.hears
        if wantsEars {
            setAside(false)
            strays = 0
            if othersListen { stepAsideForCall() }
            openEars()
        } else {
            ears.close()
            deafen()
            settle()
        }
    }

    public func send(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        leaveToAI()
        dropDraft()
        hush()
        take(text, reactions == nil ? nil : Reactions.Sentence())
    }

    private func take(_ text: String, _ sentence: Reactions.Sentence?) {
        state.heard = text
        reactions?.said(text, sentence)
        let isOn = busy || talking || cutVoice || sentence?.endedScroll == true
        let isAtIt = isAnswering || waiting > 0 || reactions?.isAt(besides: sentence) == true
        if meansStop(text), isOn || state.tasks.isEmpty {
            stop()
        } else if meansStop(text) {
            // Nothing else goes on, so this is for the tasks. Their hands must not wait until the AI has understood it.
            state.tasks.forEach { stopTask($0.id) }
            pass(on: text + "\n(All that went on in the background has just been stopped.)", nil, isCertain: true)
        } else if state.worksAlone, agreement(text) == false {
            // It was about to get its yes.
            questions.forEach { decide($0, allow: false) }
            pass(on: text, sentence, isInstead: Aside.replaces(text))
        } else if !state.worksAlone, let question = questions.first, let yes = agreement(text) {
            if paused != nil { hush() }
            hushed = false
            // A yes needs a click, since anybody in the room can say one. A no does not.
            if yes { give(["Please press Allow."]) } else { decide(question, allow: false) }
        } else if isDown, let unanswered, Driving.wantsAgain(text, order: unanswered.text) {
            // A new start may know nothing of what they had ordered. While they sign in, it waits for that.
            isSpoken = false
            if state.signIn != .waiting { retry() }
        } else if hasCome(text) {
            // They hear it when they have finished, and the AI need not know.
        } else if isAtIt, let what = nothingNew(text) {
            // "Hello?", or the same order once more, while it is at it. The AI would begin anew because of that. It can be the one that
            // waits, for their yes.
            if let sign = questions.isEmpty || state.worksAlone ? sign(what) : Self.needsOK { give([sign]) }
            atWork?.heard = .now
        } else if isAtIt, onlyAgrees(text) {
            // So it would because of that, and nobody waits for an answer to it.
        } else if isSpoken, onlyCalls(text) {
            answerCall()
        } else {
            pass(on: text, sentence, isInstead: Aside.replaces(text))
        }
    }

    /// "Hello?", "can you hear me?" while nothing goes on.
    private func onlyCalls(_ text: String) -> Bool {
        // What came while they spoke is the better sign.
        guard asksWhetherItIsThere(text), !busy, doing.isEmpty, late.isEmpty, questions.isEmpty, !talking || voiced.last == Self.here, !isDown, !state.isAside
        else { return false }
        let isFresh = { (since: ContinuousClock.Instant?) in since.map { ContinuousClock.now - $0 < Self.heedlessFor } ?? false }
        // The AI has just had nothing to say. Whoever says the same once more means it.
        let isStray = isFresh(lastStray) && unheeded.map { words($0) != words(text) } ?? false
        // Then a film is on, or friends are there.
        let isForOthers = isFresh(heedless) || isStray || strays >= Self.straysAtFirst
        return !isForOthers || callsByName(text)
    }

    /// Nobody has to ask the AI whether it is there.
    private func answerCall() {
        // What it has asked them stays, for they may answer it next.
        if !answering, !isAsking { state.reply = Self.here }
        give([Self.here])
    }

    /// They pause behind it, and may go on.
    private func hearCall(_ text: String) {
        guard onlyCalls(text) else { return }
        let now = ContinuousClock.now
        call = (words(text), now, false)
        Task {
            try? await Task.sleep(for: answersCallAfter)
            guard call?.since == now, call?.isAnswered == false, onlyCalls(text) else { return }
            call?.isAnswered = true
            answerCall()
        }
    }

    /// "Okay", and they answer nothing with it.
    private func onlyAgrees(_ text: String) -> Bool { Aside.onlyAgrees(text) && !mayAnswer(text) }

    /// The AI has asked them something. Only what answers that, or another order, puts an end to it: they may think aloud first, or a film
    /// is on.
    private func mayAnswer(_ text: String) -> Bool {
        if busy, newAnswer, let order = atWork, Aside.answers(order.text) { return false }
        // "Say yes and I send it." Nobody knows yet that nothing comes behind that.
        return hasAsked || (answering && !newAnswer && isPast && Aside.saysYes(text))
    }

    /// "Come on", a question about the work, or the same order once more, while it is at it.
    private func nothingNew(_ text: String) -> Driving? {
        guard let order = atWork else { return nil }
        if stepSince == nil, ContinuousClock.now - max(lived, order.since) > silentFor { return nil }
        let isLate = ContinuousClock.now - order.since > repeatsAfter
        let what = Driving.nothingNew(text, order: order.all, doing: doing, isLate: isLate)
        // "Go on" can be the answer to what it has asked them.
        if what == .on, !asksWhetherItWorks(text), mayAnswer(text) { return nil }
        return what
    }

    /// What they hear then, at once and without the AI. Nil: they have just heard it.
    private func sign(_ what: Driving) -> String? {
        if what == .on, let signed, ContinuousClock.now - signed < signsApart { return nil }
        signed = .now
        // "Typing", as they read it. Where they read a title of the AI's own, "Fill in all rows", what it does stands behind it.
        let isStep = { (step: String) in step != "Thinking" && (step.split { " ,".contains($0) }.first ?? "").hasSuffix("ing") }
        let step = [state.doing, isPast ? "" : Thought.known(doing)].first(where: isStep) ?? "Working out the next step"
        let doing = step.prefix(1).lowercased() + step.dropFirst()
        return switch what {
        case .on, .whether: Self.still
        case .what: "I'm \(doing)."
        case .howLong: "I can't say how long. I'm \(doing)."
        }
    }

    /// What they wait for has come while they said "come on".
    private func hasCome(_ text: String) -> Bool { !late.isEmpty && nothingNew(text) != nil }

    /// Nobody knows whether it has heard them when an AI thinks for long.
    private func tellThatItTakesAMoment(_ since: ContinuousClock.Instant) {
        Task {
            try? await Task.sleep(until: since + tellsAfter)
            while let order = atWork, order.since == since, !order.shows, isAnswering || waiting > 0 {
                if .now < order.heard + tellsAfter {
                    try? await Task.sleep(until: order.heard + tellsAfter)
                } else if !mayGiveSign {
                    try? await Task.sleep(for: .milliseconds(100))
                } else {
                    atWork?.shows = true
                    signed = .now
                    give(["This takes me a moment."])
                }
            }
        }
    }

    /// Not into their words, nor into its own.
    private var mayGiveSign: Bool { !talking && !hearing && began == nil && !state.isAside && questions.isEmpty && state.hears }

    /// Since when it does the same for them, the AI or the eye itself. Nil: it is at no step, or only thinks.
    private var stepSince: ContinuousClock.Instant? {
        let isStep = !doing.isEmpty && !isPast && Thought.known(doing) != Thought.thinking
        return isAnswering && wasAsked && isStep ? doingSince : reactions?.actsSince
    }

    /// One step can take half a minute: a look at what happens, a wait for a button. Nobody knows then whether it is still at it.
    private func tellIfItGoesOn() {
        // What the bar does itself meanwhile is no new step of the AI, which has its signs already.
        guard let since = stepSince, since != signsFor else { return }
        signsFor = since
        Task {
            var signs = 0
            while stepSince == since {
                let next = max(since, stoppedTalking ?? since) + (signs < Self.mostSigns ? stillAfter : rarely)
                if .now < next {
                    try? await Task.sleep(until: next)
                } else if !mayGiveSign {
                    try? await Task.sleep(for: .milliseconds(100))
                } else {
                    signs += 1
                    signed = .now
                    give([Self.still])
                }
            }
        }
    }

    // MARK: While they talk to somebody else

    public func setAside(_ on: Bool) {
        guard state.isAside != on else { return }
        (state.isAside, state.isInCall, wasCalled, asksUntil, missed) = (on, false, false, nil, [])
        if on {
            hush()
            heedless = nil
            // It came while they were saying so.
            (missed, late) = (late, [])
        }
        settle()
    }

    /// Another app has begun to listen, or has ended: they are in a call, or dictate to it. What they say then is not for Eyeline,
    /// unless they call it by its name. Whoever has turned it back meanwhile is not turned away a second time.
    public func setOthersListen(_ on: Bool) {
        guard othersListen != on else { return }
        othersListen = on
        if on {
            guard !state.isAside else { return }
            leaveToAI()
            dropDraft()
            stepAsideForCall()
        } else if state.isInCall {
            let missed = missed
            setAside(false)
            if hearing, !talking { late += missed } else { give(missed) }
        }
    }

    private func stepAsideForCall() {
        setAside(true)
        state.isInCall = true
        settle()
    }

    /// Everything, or only what is said to its name while they talk to somebody else.
    private func isForIt(_ text: String) -> Bool {
        guard state.isAside else { return true }
        guard !callsByName(text), !Aside.ends(text) else { return true }
        guard let asksUntil, ContinuousClock.now < asksUntil else { return false }
        // Whoever has begun to answer can take their time.
        self.asksUntil = .now + Self.answersWithin
        return true
    }

    private enum Worth { case all, some, none }

    /// Whether a spoken sentence is worth what it costs, while it saves the plan. `some`: perhaps it was not for Eyeline, and the AI is
    /// asked about that too. But when it has had nothing to say more often than something, a film is on, or friends are there. Then it
    /// is only asked about what sounds like an order, and at last only when somebody says "Eyeline". The first order opens everything
    /// again.
    private func worth(_ text: String) -> Worth {
        saveUsage()
        if let lastStray, ContinuousClock.now - lastStray > quietAfter { strays = 0 }
        guard mind.savesUsage, !callsByName(text), words(text) != unheeded.map(words) else {
            (strays, lastOrder) = (0, .now)
            return .all
        }
        if strays >= Self.straysAtMost { return .none }
        // Whoever was asked something is likely to answer. But the AI may have asked a film.
        if Aside.orders(text) || (isAsking && !isDoubted) || !questions.isEmpty { return .all }
        if strays >= Self.straysAtFirst, doing.isEmpty { return .none }
        let isNear = lastOrder.map { ContinuousClock.now - $0 < staysNear } ?? false
        return isNear && strays == 0 ? .all : .some
    }

    private var isAsking: Bool { state.reply.trimmingCharacters(in: .whitespaces).hasSuffix("?") }
    /// The same, though it may have said more behind it: "Shall I send it? It goes to three people."
    private var hasAsked: Bool { state.reply.split(whereSeparator: \.isWhitespace).contains { $0.hasSuffix("?") } }

    /// "Thank you" costs as much as an order, and nobody waits for an answer.
    private func needsNoAnswer(_ text: String) -> Bool {
        mind.savesUsage && Aside.isThanks(text) && !hasAsked && questions.isEmpty && doing.isEmpty && waiting == 1 && !isAnswering
    }

    /// Nobody gets the sentence. They may have meant it after all, and can say the name. Friends who go on talking do not see that all
    /// the time.
    private func refuse(_ text: String) {
        (unheeded, lastStray) = (text, .now)
        withdraw()
        isUnsure()
    }

    /// The sentence goes to nobody.
    private func withdraw() {
        waiting -= 1
        if waiting == 0 { unanswered = nil }
        mayReplace = false
        reactions?.learnsNothing()
        if !hearing { goOn() }
        approve()
    }

    private func isUnsure() {
        guard wasUnsure.map({ ContinuousClock.now - $0 > Self.unsureAgainAfter }) ?? true else { return }
        (wasUnsure, state.isUnsure) = (.now, true)
        Task {
            try? await Task.sleep(for: Self.unsureFor)
            state.isUnsure = false
        }
    }

    /// They talk to somebody else, and have not asked for this answer.
    private var isSilent: Bool { state.isAside && !wasCalled }

    /// A spoken sentence. True: it was only about whether to listen.
    private func turns(_ text: String, _ sentence: Reactions.Sentence?) -> Bool {
        asksUntil = nil
        if state.isAside {
            guard Aside.ends(text) else { return false }
            let missed = missed
            // The call goes on, so its name alone is for the next sentence only.
            if state.isInCall, Aside.isOnlyItsName(text) {
                (self.missed, asksUntil) = ([], .now + Self.answersWithin)
            } else {
                setAside(false)
            }
            // It is said when this sentence is over, which is now.
            guard !Aside.hasMore(text) else {
                late += missed
                return false
            }
            state.heard = text
            if missed.isEmpty, !answering { state.reply = Self.here }
            late += [Self.here] + missed
            if !questions.isEmpty, !state.worksAlone { late.append(Self.needsOK) }
            return true
        }
        guard Aside.begins(text) else { return false }
        setAside(true)
        state.heard = text
        guard Aside.hasOrder(text) else { return true }
        pass(on: text + "\n(They talk to other people now. Do what this sentence orders. Go on with your work and do not wait for them.)", nil)
        return true
    }

    public func answer(_ question: BarState.Question, allow: Bool) {
        if !state.questionIsNew { decide(question, allow: allow) }
    }

    private func decide(_ question: BarState.Question, allow: Bool) {
        guard questions.contains(question) else { return }
        mind.answer(id: question.id, allow: allow)
        forget(question.id)
    }

    public func setWorksAlone(_ on: Bool) {
        state.worksAlone = on
        mind.worksAlone = on
        onWorksAlone?(on)
        approve()
        settle()
    }

    /// Says yes to everything while it works alone. But not while the person speaks, since that can be a "stop", and not
    /// before the AI has heard what they said.
    private func approve() {
        guard state.worksAlone, !hearing, began == nil, waiting == 0, draft == nil else { return }
        questions.forEach { decide($0, allow: true) }
    }

    public func setSaving(_ saving: Saving) {
        state.saving = saving
        saveUsage()
        onSaving?(saving)
    }

    private func saveUsage() {
        let saves = state.usage.saves(state.mind, state.saving)
        if mind.savesUsage != saves { mind.savesUsage = saves }
    }

    private func countOrders() {
        state.usage.count(orders)
        if orders > 0 { state.usage.write(usageFile) }
        orders = 0
    }

    public func stop() { stop(all: false) }

    /// `all`: also what goes on in the background.
    private func stop(all: Bool) {
        if all { state.tasks.forEach { stopTask($0.id) } }
        // They want to hear nothing now.
        call?.isAnswered = true
        (lastSpoken, unfinished) = (nil, nil)
        reactions?.stop(all: all)
        hush()
        late = []
        dropWaiting()
        // Whoever stops an order has meant it, though nothing has come of it.
        (unanswered, judged, undecided, orders) = (nil, nil, nil, 0)
        questions.forEach { decide($0, allow: false) }
        if draft != nil { screen.forget() }
        // Also when nothing seems to go on: an answer may be about to begin.
        mind.interrupt()
        mind.forget()
        draft = nil
        (answering, isSettled) = (false, false)
        (doing, thinks) = ("", "")
        settle()
    }

    public func stopTask(_ id: String) {
        reactions?.halt(.task(id))
        mind.stopTask(id)
    }

    public var hasLearnt: Bool { reactions?.hasLearnt ?? false }

    public func forgetHabits() {
        reactions?.forgetAll()
        sayMyself("I have forgotten what I had learnt.")
    }

    /// What the AI could not answer is said to it again.
    public func retry() {
        if state.problem != nil, state.problem == blind { tryScreen() }
        (state.problem, state.signIn) = (nil, .no)
        if isDown {
            if let unanswered { pass(on: unanswered.text, unanswered.sentence) } else { wake() }
        }
        if wantsEars, !state.hears { openEars() }
        settle()
    }

    public func signIn() {
        guard state.signIn == .needed else { return }
        (state.signIn, state.problem) = (.waiting, "Approve it on the page in your browser. Then I go on by myself.")
        settle()
        Task {
            let isDone = await mind.signIn()
            guard state.signIn == .waiting else { return }
            if isDone { return retry() }
            (state.signIn, state.problem) = (.needed, "That did not work. You are still signed out of \(state.mind).")
            settle()
        }
    }

    public func cancelSignIn() {
        guard state.signIn == .waiting else { return }
        (state.signIn, state.problem) = (.needed, signedOut)
        mind.cancelSignIn()
        settle()
    }

    private var signedOut: String { "You are signed out of \(state.mind)." }

    public func quit() {
        wantsEars = false
        mind.cancelSignIn()
        voice.hush()
        ears.close()
        mind.stop()
        onQuit?()
    }

    // MARK: What the microphone hears

    private func openEars() {
        guard !isOpeningEars else { return }
        isOpeningEars = true
        Task {
            do {
                try await ears.open()
                state.hears = wantsEars
                if !wantsEars { ears.close() }
            } catch {
                state.problem = error.localizedDescription
            }
            isOpeningEars = false
            settle()
        }
    }

    /// No more comes from the microphone, not even the end of a sentence.
    private func deafen() {
        state.hears = false
        state.level = 0
        heardAll()
    }

    private func hear(_ heard: Heard) {
        switch heard {
        case .level(let level):
            state.level = level
        case .words(let text):
            guard !isOwnVoice(text), !beginsOwnVoice(text), isForIt(text) else { return }
            leaveToAI()
            if !hearing { screen.warm() }
            let isNew = !hearing
            hearing = true
            if let call, !call.isAnswered, call.said != words(text) { self.call = nil }
            if !stops(text), isNew || mayJoin {
                // Their yes to what it has asked must not wait.
                let answers = agreement(text) != nil && mayAnswer(text)
                let mayDrive = mayAskWhetherItWorks(text) || (!answers && Driving.mayBe(text, order: atWork?.all ?? ""))
                letThemFinish(text, asks: mayDrive)
            }
            tellThatTheySpeak()
            let whole = whole(text)
            state.heard = whole
            if let quiet, words(quiet.text) != words(whole) { endQuiet() }
            if let draft, !draft.mayBeSame(as: whole) { goOnFromDraft() }
            react(to: whole, .speaking)
            if talking, paused == nil, interrupts(text) {
                pause()
                cutVoice = true
            }
        case .said(let text): hearAll(text, isGuess: false)
        case .guess(let text): hearAll(text, isGuess: true)
        case .knowsOwner:
            news.append(Self.knowsOwner)
            settle()
        case .failed(let reason):
            deafen()
            state.problem = reason
            settle()
        }
    }

    /// The person has finished.
    private func hearAll(_ text: String, isGuess: Bool) {
        let isOwn = isOwnVoice(text), isForIt = !isOwn && isForIt(text)
        if isForIt { leaveToAI() }
        if isForIt, mayJoin {
            // The same order so soon can be meant twice.
            let drives = atWork.flatMap { Driving.nothingNew(text, order: $0.all, doing: "", isLate: false) } != nil
            letThemFinish(text, asks: drives)
        }
        if isForIt, !isGuess { partFromFirst(text) }
        var sentence = reactions?.end()
        if isForIt {
            let part = text, text = whole(part)
            if unfinished == nil { joins = 0 }
            if let first = unfinished, text == part {
                // It is another sentence after all.
                if Aside.begins(part) { takeSpoken(first.text, first.sentence) }
                sentence = sentence.flatMap { reactions?.takeBack($0) }
            }
            unfinished = nil
            if isGuess {
                // The hands do not get it.
                _ = sentence.map { reactions?.takeBack($0) }
                sentence = nil
            }
            if let old = sentence, let new = reactions?.hearsAnother(old, text) {
                sentence = new
                goOnFromDraft()
            }
            if Aside.begins(text) || state.isAside { dropDraft() }
            if stops(text) || begun.map({ words($0) == words(text) }) ?? false {
                state.heard = text
            } else if draft == nil, turns(text, sentence) {
                // Nothing more to do.
            } else if let draft, draft.isSame(as: text) { finish(draft, sentence) } else {
                goOnFromDraft()
                takeSpoken(text, sentence)
            }
        }
        heardAll()
    }

    private func follow(_ flow: Flow) {
        switch flow {
        case .begins:
            endQuiet()
            reactions?.begin()
            if call?.isAnswered == false { call = nil }
            guard !isVoiceNear, !hearing, !state.isAside else { return }
            let now = ContinuousClock.now
            began = now
            Task {
                try? await Task.sleep(for: Self.hearingTakes)
                guard began == now else { return }
                began = nil
                approve()
            }
        case .breath(let text):
            if !isOwnVoice(text), isForIt(text) { react(to: whole(text), .breath) }
        case .pause(let text):
            guard !isOwnVoice(text), isForIt(text) else { return }
            partFromFirst(text)
            react(to: whole(text), .pause)
            rest(behind: whole(text))
            sendEarly(whole(text))
            hearCall(whole(text))
        }
    }

    /// A yes, a no and a stop are not for the hands.
    private func react(to text: String, _ moment: Moment) {
        if questions.isEmpty, !meansStop(text), !Aside.begins(text) { reactions?.hear(text, moment) }
    }

    /// Two words may be a cough or a door. Three are somebody who speaks.
    private func interrupts(_ text: String) -> Bool {
        if meansStop(text) { return true }
        let said = words(text)
        if let heedless, ContinuousClock.now - heedless < Self.heedlessFor { return said.contains("eyeline") }
        return said.count > 2
    }

    // MARK: Letting them finish

    private var isOn: Bool { busy || talking || cutVoice || !doing.isEmpty || !(reactions?.doing ?? "").isEmpty }

    /// They speak again. If that is soon after a sentence and nothing has come of it, they had only paused: the AI forgets what
    /// it has begun and gets the whole. If it works already, its next step waits until they have finished. `asks`: they may only
    /// want to know whether it is at it. Then the AI goes on thinking until they say something else, and so it does for an "okay".
    private func letThemFinish(_ text: String, asks: Bool) {
        guard busy || isLooking else { return }
        // "Write to Kim." "Hello." "Press." "Okay."
        let nudges = (asks || onlyAgrees(text)) && !(lastSpoken.map { canEnd($0.text, with: text) || (!asks && takesName($0.text)) } ?? false)
        let isSoon = lastSpoken.map { mayJoin || ContinuousClock.now - $0.at < Self.goesOnWithin } ?? false
        let belongs = busy && isSoon && !hasActed && draft == nil && joins < Self.mostJoins
        mayJoin = belongs && nudges
        if belongs, !nudges, let first = lastSpoken {
            if let sentence = first.sentence { reactions?.goOn(with: sentence) }
            (unfinished, lastSpoken, judged) = ((first.text, first.sentence), nil, nil)
            joins += 1
            reactions?.learnsNothing()
            orders = max(0, orders - 1)
            state.usage.sentAgain()
            dropWaiting()
            mind.interrupt()
            screen.forget()
            (answering, isSettled, handsWait, thinks) = (false, false, false, "")
            settle()
        } else if !handsWait {
            handsWait = true
            mind.letHandsWait(true)
        }
    }

    /// What only watches the screen for the AI ends with their first word, and nothing like it begins while they go on.
    private func tellThatTheySpeak() {
        guard answering, spokeAt.map({ ContinuousClock.now - $0 >= Self.speaksAgain }) ?? true else { return }
        spokeAt = .now
        reactions?.theySpeak()
    }

    /// Stops as soon as the word is there, and not only when they have finished. True when they say nothing else and that has
    /// been done.
    private func stops(_ text: String) -> Bool {
        guard meansStop(text) else { return false }
        let all = meansStopAll(text), wanted = all ? Stopped.everything : .talk
        if stopped.rawValue < wanted.rawValue, all || isOn || (isLooking && state.tasks.isEmpty) {
            stop(all: all)
            stopped = wanted
        }
        return stopped != .nothing
    }

    private func takeSpoken(_ text: String, _ sentence: Reactions.Sentence?) {
        let isFree = !busy
        isSpoken = true
        take(text, sentence)
        isSpoken = false
        // Whoever goes on after a "stop" says something new. And work that was going on before must not end with the sentence.
        if isFree, !meansStop(text) { lastSpoken = (text, sentence, .now) }
    }

    /// "Scroll down" is an order of its own, also soon after another sentence, and it is not to wait for the AI. The AI gets the
    /// first one again.
    private func partFromFirst(_ text: String) {
        guard let first = unfinished, let reactions, Ending(of: first.text) != .hanging, reactions.isSimple(text) else { return }
        unfinished = nil
        reactions.goOn(with: Reactions.Sentence())
        takeSpoken(first.text, first.sentence)
    }

    /// Together with what they had said before the pause.
    private func whole(_ text: String) -> String {
        // "No, don't" takes the order back.
        guard let first = unfinished?.text, !meansStop(text), agreement(text) != false, !Aside.begins(text) else { return text }
        let begun = first.trimmingCharacters(in: CharacterSet(charactersIn: ".!?… "))
        let isI = words(text).first.map { $0 == "i" || $0.hasPrefix("i'") } ?? false
        return begun + (begun.hasSuffix(",") ? " " : ", ") + (isI ? text : text.prefix(1).lowercased() + text.dropFirst())
    }

    /// Nothing more comes of the sentence that was being heard.
    private func heardAll() {
        stopped = .nothing
        (quiet, begun) = (nil, nil)
        dropDraft()
        if let first = unfinished {
            // It was only a cough.
            unfinished = nil
            takeSpoken(first.text, first.sentence)
        }
        if handsWait {
            handsWait = false
            let telling = sending
            Task {
                await telling?.value
                // Until then the engine takes them to speak, and a watch that began now would end at once.
                if let spokeAt { try? await Task.sleep(until: spokeAt + speaksFor) }
                if !handsWait, draft == nil { mind.letHandsWait(false) }
            }
        }
        drafts = 0
        _ = reactions?.end()
        hearing = false
        began = nil
        beganInVoice = nil
        cutVoice = false
        (call, mayJoin) = (nil, false)
        if !mayReplace { goOn() }
        sayLate(isNew: waiting > 0 || undecided != nil)
        approve()
    }

    /// Says what came while they spoke. `isNew`: the AI has got something new meanwhile, and the old answer is said only if that was not
    /// for Eyeline.
    private func sayLate(isNew: Bool) {
        let late = late, isOld = isLateOld && !late.isEmpty && questions.isEmpty
        (self.late, isLateOld) = ([], false)
        give(late)
        // "Okay" orders nothing.
        let isOkay = atWork.map { agreement($0.text) == true || Aside.isThanks($0.text) } ?? false
        guard isOld, isNew, !isOkay else { return }
        mayReplace = true
        pause()
    }

    private func isOwnVoice(_ text: String) -> Bool {
        let inVoice = beganInVoice ?? isVoiceNear
        beganInVoice = inVoice
        return (inVoice && isEcho(text, of: voiced)) || isAnswered(text)
    }

    /// The words come one by one, and the first one alone could be an answer to it: "Now or later?" "Now." The end of the sentence tells.
    private func beginsOwnVoice(_ text: String) -> Bool {
        beganInVoice == true && !meansStop(text) && voiced.contains { words($0).starts(with: words(text)) }
    }

    /// Their "Hello?" has got its answer before the ear has called it over. At the end it may read "Hi" there, and the microphone may have
    /// heard the answer too.
    private func isAnswered(_ text: String) -> Bool {
        guard let call, call.isAnswered else { return false }
        let said = words(text)
        return said.indices.contains { last in
            let behind = said[(last + 1)...].joined(separator: " ")
            return asksWhetherItIsThere(said[...last].joined(separator: " ")) && (behind.isEmpty || isEcho(behind, of: voiced))
        }
    }

    private var isVoiceNear: Bool {
        talking || stoppedTalking.map { ContinuousClock.now - $0 < Self.hearingTakes } ?? false
    }

    // MARK: What goes to the AI

    private func wake() {
        isDown = false
        (state.problem, state.signIn) = (nil, .no)
        mind.start()
    }

    /// `isCertain`: it was meant for Eyeline. `isInstead`: it takes the place of what the AI is at.
    private func pass(on text: String, _ sentence: Reactions.Sentence?, isCertain: Bool = false, isInstead: Bool = false) {
        unanswered = (text, sentence)
        (lastSpoken, hasActed) = (nil, false)
        let now = ContinuousClock.now, before = atWork
        // What they add or ask meanwhile is no reason to forget what it is at.
        let all = before.flatMap { isInstead || !busy ? nil : $0.all + " " + text } ?? text
        atWork = (text, all, now, now, false)
        if let sentence { reactions?.finish(sentence, text) }
        // As long as the engine is asked, it waits like one for the AI.
        let isForAI = sentence?.isForAI ?? true, isAsked = sentence?.isAsked ?? false, isCalled = isSpoken && state.isAside
        let isSpoken = isSpoken
        let onTop = begun.map { "\n(You had “\($0)” of this already and have begun with it. What you have done for that is done: go on from there.)" } ?? ""
        begun = nil
        // Perhaps it was not for Eyeline. And what the hands do alone leaves the answer that is still to come its voice.
        if talking, sentence?.isForHands != true { mayReplace = true } else if isForAI { hush() }
        // "No, the blue one." In a film it is no order, but then nothing goes on that it could be about.
        if Aside.orders(text) || (isInstead && busy) { tellThatItTakesAMoment(now) }
        if isForAI || isAsked { waiting += 1 }
        if isCalled { callsWaiting += 1 }
        let earlier = sending, mine = round
        sending = Task {
            await earlier?.value
            defer { if isCalled { callsWaiting -= 1 } }
            guard mine == round else { return }
            if let reactions, let sentence {
                var waits = isForAI || isAsked
                if isAsked {
                    await reactions.quickAnswer(on: sentence)
                    guard mine == round else { return }
                    if sentence.isAsked, waiting == 1, !answering, !talking, mayBegin(), mind.hold() {
                        // The AI begins meanwhile, as in a pause.
                        waiting = 0
                        undecided = (text, sentence)
                        return begin(Draft(text), sentence)
                    }
                    await reactions.answer(on: sentence)
                    guard mine == round else { return }
                    if !sentence.isForAI {
                        // The hands do it now, which is nothing that the AI is thinking about.
                        waits = false
                        waiting -= 1
                        approve()
                        settle()
                    }
                }
                let needsAI = await reactions.needsAI(sentence)
                guard mine == round else { return }
                if needsAI, !isForAI {
                    if !waits { waiting += 1 }
                    if !talking { hush() }
                }
                guard needsAI else {
                    // The AI is still at the one before.
                    if isAnswering || waiting > 0, atWork?.since == now, var before {
                        before.heard = .now
                        atWork = before
                        if !before.shows { tellThatItTakesAMoment(before.since) }
                    }
                    state.usage.count(1, alone: true)
                    state.usage.write(usageFile)
                    if unanswered?.sentence === sentence { unanswered = nil }
                    ears.learn(text, wasForEyeline: true)
                    lastOrder = .now
                    mayReplace = false
                    goOn()
                    return settle()
                }
            }
            var worth = Worth.all
            // What the hands have begun is not to be doubted either.
            let isUntouched = sentence.map { $0.isForAI || ($0.isAsked && $0.orders == 0) } ?? !isCertain
            if isSpoken, !isCalled, isUntouched {
                worth = self.worth(text)
                let isOver = needsNoAnswer(text)
                if isOver { withdraw() } else if worth == .none { refuse(text) }
                if isOver || worth == .none { return settle() }
            }
            (lastTold, isDoubted) = (isSpoken ? text : nil, worth == .some)
            if isDown {
                // While they sign in, the text waits for that.
                guard state.signIn != .waiting else {
                    dropWaiting()
                    return settle()
                }
                wake()
            }
            // It has failed again already. The text waits for "Try again".
            guard mine == round else { return }
            if mayReplace { await endOfOldAnswer(mine) }
            await reactions?.lift()
            guard mine == round else { return }
            async let controls = reactions?.controls(for: text)
            let sight = await screen.now(), list = await controls ?? ""
            guard mine == round else { return screen.forget() }
            // The last thing before it hears them: as soon as its long wait is over, it would go on with the old work. And one that arrives
            // later would end the new work.
            if isInstead, worth == .all, answering { await reactions?.breakOff() }
            guard mine == round else { return screen.forget() }
            waiting -= 1
            wasCalled = isCalled || (isAnswering && wasCalled)
            reactions?.asks(text, sentence, isBusy: isAnswering)
            beginAnswer()
            judged = (isForAI || (isAsked && sentence?.orders == 0)) && sentence != nil && doing.isEmpty ? text : nil
            orders += 1
            // A window of the plan may have ended meanwhile.
            saveUsage()
            mind.tell(message(text + onTop + note(on: sentence) + list + (worth == .some ? Self.perhaps : ""), sight))
            reactions?.told()
            approve()
            settle()
        }
        if isForAI || isAsked { settle() }
    }

    /// What still comes of the old answer must not be taken for the new one. But work that goes on is not waited for, nor an answer of
    /// which not a word has come: then the voice only says that it is at it.
    private func endOfOldAnswer(_ mine: Int) async {
        let start = ContinuousClock.now
        while isAnswering, !newAnswer, doing.isEmpty, mine == round, ContinuousClock.now - start < Self.oldAnswerTakes {
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    /// From here on it is a new answer, whatever came of the old one.
    private func beginAnswer() {
        (answering, wasAsked, isSettled, isPast) = (true, true, false, true)
        // It has not thought about this one yet.
        (thinks, thinksSince, state.thinksFor) = ("", nil, 0)
        newAnswer = true
        hushed = false
        held = ""
        _ = sentences.rest()
    }

    private func note(on sentence: Reactions.Sentence?) -> String {
        sentence.flatMap { reactions?.note(on: $0) } ?? ""
    }

    // MARK: What goes to the AI early

    /// The person pauses and may have finished. The AI can begin, and nothing of that is shown, said or done before it is certain.
    private func sendEarly(_ text: String) {
        guard mayBegin(), drafts < Self.mostDrafts, !meansStop(text), !asksWhetherItIsThere(text), !hasCome(text), !Aside.begins(text),
            // It works on the beginning, and gets the rest of it when they have finished.
            begun == nil,
            // Nobody waits for an answer to that, and mostly the order comes behind it.
            !onlyAgrees(text),
            Ending(of: text) != .hanging, reactions?.sentence.goesEarly ?? true
        else { return }
        // It is silent while they speak over it, and goes on if that was not for Eyeline.
        guard !busy, !answering, !talking || paused != nil else {
            quiet?.waits = true
            return
        }
        guard mind.hold() else { return }
        drafts += 1
        begin(Draft(text), reactions?.sentence)
    }

    private func mayBegin() -> Bool {
        // What comes from the background in the meantime would be lost with the draft.
        awake && !isDown && draft == nil && questions.isEmpty && state.tasks.isEmpty && !state.isAside
    }

    /// They pause behind these words. When that is long enough, what the AI has ready may go out if it does no harm. Not when the words
    /// themselves speak of something that does.
    private func rest(behind text: String) {
        endQuiet()
        let now = ContinuousClock.now
        quiet = (text, now, false)
        let ending = Ending(of: text)
        guard ending != .hanging, Ending.needsNoCare(text) else { return }
        let after = ending == .whole ? lacksNothing : couldBeAll
        Task {
            try? await Task.sleep(until: now + after)
            // The engine may still know it, or the AI begins only now.
            while quiet?.since == now, .now < now + Self.quietAtMost, !letHarmlessOut() { try? await Task.sleep(for: .milliseconds(20)) }
        }
    }

    private func letHarmlessOut() -> Bool {
        guard let draft, draft.isTold, undecided == nil, questions.isEmpty, reactions?.sentence.isForAI ?? true else { return false }
        mind.letHarmlessOut(true)
        return true
    }

    /// They speak again.
    private func endQuiet() {
        if quiet != nil, draft != nil { mind.letHarmlessOut(false) }
        quiet = nil
    }

    /// They still pause, and what was in the way has ended: an answer, or the voice.
    private func sendAfterAll() {
        guard let quiet, quiet.waits, .now < quiet.since + Self.quietAtMost else { return }
        self.quiet?.waits = false
        sendEarly(quiet.text)
    }

    /// The person goes on. When the AI has done something for the beginning, that stays, and it hears the whole like whatever is said while
    /// it works. Else it forgets what it has begun.
    private func goOnFromDraft() {
        guard let draft, draft.hasActed, undecided == nil else { return dropDraft() }
        self.draft = nil
        let sentence = reactions?.sentence, now = ContinuousClock.now
        if let sentence { reactions?.leaveToAI(sentence) }
        reactions?.learnsNothing()
        reactions?.told()
        (unanswered, lastTold, begun) = ((draft.text, sentence), draft.text, draft.text)
        atWork = (draft.text, draft.text, now, now, false)
        orders += 1
        beginAnswer()
        // Nobody asks whether they had finished: something has come of it.
        (lastSpoken, hasActed, handsWait) = (nil, true, true)
        mind.letHandsWait(true)
        draft.thoughts.forEach(follow)
        settle()
    }

    private func begin(_ draft: Draft, _ sentence: Reactions.Sentence?) {
        self.draft = draft
        let text = draft.text, before = sending, mine = round
        sending = Task {
            await before?.value
            await reactions?.settled()
            guard mine == round else { return }
            await reactions?.lift()
            guard mine == round else { return }
            async let controls = reactions?.controls(for: text)
            let sight = await screen.now(), list = await controls ?? ""
            guard mine == round else { return screen.forget() }
            if self.draft == nil {
                waiting -= 1
                beginAnswer()
            }
            self.draft?.isTold = true
            judged = text
            reactions?.asks(text, sentence, isBusy: false)
            mind.tell(message(text + note(on: sentence) + list, sight))
            if self.draft == nil { reactions?.told() }
            settle()
        }
    }

    /// The person had finished. The answer that was begun counts, unless the engine still says that it knows the sentence.
    private func finish(_ draft: Draft, _ sentence: Reactions.Sentence?) {
        state.heard = draft.text
        reactions?.said(draft.text, sentence)
        unanswered = (draft.text, sentence)
        guard let reactions, let sentence, reactions.isUndecided(sentence) else { return release(draft, sentence) }
        // Meanwhile the AI thinks about it, and only its hands and its voice wait.
        undecided = (draft.text, sentence)
        reactions.finish(sentence, draft.text)
        decide(sentence, isKnown: false)
        settle()
    }

    /// The engine has answered. The AI does not get what the engine knows, or no longer.
    private func decide(_ sentence: Reactions.Sentence, isKnown: Bool) {
        guard let undecided, undecided.sentence === sentence else {
            if isKnown, sentence === reactions?.sentence { dropDraft() }
            return
        }
        guard !sentence.isAsked else { return }
        if sentence.isForAI, !isKnown { return leaveToAI() }
        self.undecided = nil
        dropDraft()
        pass(on: undecided.text, sentence)
        approve()
    }

    /// Nobody waits for the engine any longer.
    private func leaveToAI() {
        guard let undecided else { return }
        self.undecided = nil
        if let draft, !undecided.sentence.isNews {
            release(draft, undecided.sentence)
        } else {
            // The engine has done something for it meanwhile. The AI would do that once more.
            dropDraft()
            reactions?.leaveToAI(undecided.sentence)
            pass(on: undecided.text, undecided.sentence)
            lastSpoken = (undecided.text, undecided.sentence, .now)
        }
        approve()
    }

    /// What the AI has done with it so far happens now.
    private func release(_ draft: Draft, _ sentence: Reactions.Sentence?) {
        self.draft = nil
        if let sentence { reactions?.leaveToAI(sentence) }
        let now = ContinuousClock.now
        (lastSpoken, hasActed) = ((draft.text, sentence, now), draft.hasActed)
        atWork = (draft.text, draft.text, now, now, false)
        lastTold = draft.text
        // Before anything of the new answer gets among it.
        if isLateOld { sayLate(isNew: true) }
        // It is silent because they speak, and the new answer takes its place.
        if talking { mayReplace = true }
        if Aside.orders(draft.text) { tellThatItTakesAMoment(now) }
        orders += 1
        if draft.isTold {
            reactions?.told()
            beginAnswer()
        } else {
            waiting += 1
        }
        mind.release()
        draft.thoughts.forEach(follow)
        settle()
    }

    /// The person goes on, or it is done without the AI, so that must forget what it has begun.
    private func dropDraft() {
        guard let draft, undecided == nil else { return }
        round += 1
        reactions?.learnsNothing()
        if draft.isTold {
            judged = nil
            state.usage.sentAgain()
            mind.interrupt()
            screen.forget()
        } else {
            mind.release()
        }
        self.draft = nil
    }

    private func message(_ text: String, _ sight: Sight) -> Message {
        if state.problem == blind { state.problem = nil }
        blind = nil
        switch sight {
        case .picture(let picture): return Message(text: text, picture: picture)
        case .same: return Message(text: text)
        case .failed(let reason):
            state.problem = reason
            blind = reason
            return Message(text: text + "\n(There is no picture: the screen cannot be seen right now.)")
        }
    }

    private func dropWaiting() {
        round += 1
        waiting = 0
    }

    // MARK: What the AI does

    private func follow(_ thought: Thought) {
        lived = .now
        if draft?.keep(thought) == true { return }
        switch thought {
        case .ready:
            awake = true
        case .saying(let piece):
            atWork?.shows = true
            say(piece)
        case .doing(let what):
            // It has a last look by itself.
            if isSettled, Reactions.isLooking(Thought.known(what)) { return }
            // What it is thinking about is no step. It does not even say that the sentence was meant for it.
            if Thought.known(what) == Thought.thinking, what != Thought.thinking {
                thinks = Thought.shown(what)
                break
            }
            thinks = ""
            isSettled = false
            hasActed = true
            // Work that was going on already says nothing about what has been said meanwhile.
            if doing.isEmpty { isMeant(acts: true) }
            sayRest()
            answering = true
            (doing, isPast, doingSince) = (what, false, .now)
            if !Reactions.isLooking(Thought.known(what)) { atWork?.shows = true }
            reactions?.mindActs(Thought.known(what))
            tellIfItGoesOn()
        case .asks(let id, let what):
            isSettled = false
            hasActed = true
            isMeant(acts: true)
            reactions?.learnsNothing()
            questions.append(BarState.Question(id: id, text: what))
            if state.worksAlone { approve() } else if !isSilent {
                hushed = false
                speak([Self.needsOK])
            }
        case .askedNoMore(let id):
            forget(id)
        case .background(let errands):
            state.tasks = errands
        case .account(let account):
            if let small = state.usage.learn(account, of: state.mind, state.saving, canSave: state.canSaveUsage) { news.append(small) }
            state.usage.write(usageFile)
            saveUsage()
        case .plan(let plan):
            if let full = state.usage.learn(plan, of: state.mind, state.saving, canSave: state.canSaveUsage) { news.append(full) }
            state.usage.write(usageFile)
            saveUsage()
        case .share(let share):
            if let much = state.usage.learn(share, of: state.mind, state.saving, canSave: state.canSaveUsage) {
                news.append(much)
                state.usage.write(usageFile)
            }
        case .settled:
            guard answering else { return }
            hasActed = true
            isMeant()
            sayRest()
            doing = ""
            isSettled = true
            reactions?.isDone(state.reply)
            // Whatever they say now is something new.
            lastSpoken = nil
        case .done:
            if held.trimmingCharacters(in: .whitespacesAndNewlines) == Self.aside {
                isMeant()
                setAside(true)
            }
            sayRest()
            if wasCalled, state.reply.trimmingCharacters(in: .whitespaces).hasSuffix("?") { asksUntil = .now + Self.answersWithin }
            wasCalled = false
            // It may have worked on it for long.
            if !doing.isEmpty { lastOrder = .now }
            reactions?.answered(newAnswer ? "" : state.reply)
            end()
            if waiting == 0 {
                unanswered = nil
                isNotMeant()
            }
        case .failed(let reason): fall(reason)
        case .signedOut:
            fall(signedOut)
            state.signIn = .needed
            onSignedOut?()
        case .wentOut: draft?.hasActed = true
        }
        settle()
        sendAfterAll()
    }

    private func end() {
        (answering, wasAsked, isSettled) = (false, false, false)
        newAnswer = true
        hushed = false
        (doing, thinks) = ("", "")
    }

    private func say(_ piece: String) {
        (answering, isPast) = (true, true)
        held += piece
        // Not shown or said until it is clear that this is an answer.
        let begun = held.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !Self.nothing.hasPrefix(begun), !Self.aside.hasPrefix(begun) else { return }
        isSettled = false
        if newAnswer {
            hasActed = true
            isMeant()
            newAnswer = false
            state.reply = ""
            // Only the last answer is told when they come back.
            if isSilent { missed = [] }
        }
        state.reply += held
        speak(sentences.add(held))
        held = ""
    }

    /// The AI does something about the sentence, so it was for Eyeline. What the voice had still to say is over.
    private func isMeant(acts: Bool = false) {
        // Not when only something has ended that went on in the background.
        if orders > 0 { strays = acts ? 0 : max(0, strays - 1) }
        if acts { lastOrder = .now }
        unheeded = nil
        countOrders()
        if let judged { ears.learn(judged, wasForEyeline: true) }
        judged = nil
        if mayReplace { dropOldWords() }
    }

    /// There is something new to say, or to do.
    private func dropOldWords() {
        (mayReplace, heedless) = (false, nil)
        if talking {
            voice.hush()
            spoke()
        }
    }

    /// The AI has nothing to say to it: a film, or other people.
    private func isNotMeant() {
        if let judged {
            ears.learn(judged, wasForEyeline: false)
            if mayReplace { heedless = .now }
        }
        judged = nil
        if orders > 0, let lastTold {
            (lastStray, unheeded) = (.now, lastTold)
            if mind.savesUsage {
                strays += orders
                isUnsure()
            }
        }
        orders = 0
        mayReplace = false
        if !hearing { goOn() }
    }

    private func sayRest() {
        held = ""
        speak(sentences.rest())
        if let last = state.reply.last, !last.isWhitespace { state.reply += " " }
    }

    private func fall(_ reason: String) {
        (judged, undecided, strays) = (nil, nil, 0)
        reactions?.learnsNothing()
        hush()
        late = []
        dropWaiting()
        end()
        if draft != nil {
            // Its program may go on running, and the first step of the next answer would wait for the sentence that was spoken just now.
            draft = nil
            mind.release()
        }
        awake = false
        isDown = true
        // A new start remembers no picture.
        screen.forget()
        questions = []
        state.tasks = []
        (state.problem, state.signIn) = (reason, .no)
    }

    // MARK: What the voice says

    private func speak(_ sentences: [String]) {
        if isSilent {
            missed += sentences
            return
        }
        if hushed { return }
        guard hearing, !talking else { return give(sentences) }
        isLateOld = isLateOld || (wasAsked && !sentences.isEmpty)
        late += sentences
    }

    /// The bar itself has something to say.
    private func sayMyself(_ sentence: String) {
        if !answering { state.reply = sentence }
        if isSilent, callsWaiting == 0 { return }
        if hearing { late.append(sentence) } else { give([sentence]) }
    }

    private func give(_ sentences: [String]) {
        guard !sentences.isEmpty else { return }
        if !isVoiceNear { voiced = [] }
        voiced += sentences
        talking = true
        sentences.forEach(voice.say)
        settle()
    }

    /// Somebody speaks. Not for long, if nothing comes of it.
    private func pause() {
        let now = ContinuousClock.now
        paused = now
        voice.pause()
        settle()
        Task {
            try? await Task.sleep(for: longestPause)
            guard paused == now else { return }
            if hearing {
                // It has no end, and would pause the voice again with its next word.
                heedless = .now
            } else if mayReplace, let order = atWork, Aside.orders(order.text) {
                // They have ordered something else meanwhile, and the AI only takes its time.
                dropOldWords()
                tellThatItTakesAMoment(order.since)
            }
            goOn()
        }
    }

    /// It was not for Eyeline.
    private func goOn() {
        guard paused != nil else { return }
        paused = nil
        voice.resume()
        settle()
    }

    private func spoke() {
        // Its last sound may have ended just as somebody began. The next answer must not wait for them.
        if paused != nil { voice.resume() }
        paused = nil
        talking = false
        stoppedTalking = .now
        settle()
        sendAfterAll()
    }

    private func hush() {
        if talking {
            voice.hush()
            spoke()
        }
        mayReplace = false
        hushed = answering
        _ = sentences.rest()
    }

    // MARK: What the bar shows

    private func forget(_ id: String) {
        questions.removeAll { $0.id == id }
        settle()
    }

    private func settle() {
        reactions?.staysReady = state.hears
        let now = reactions?.doing ?? ""
        let does = !now.isEmpty ? now : isPast ? "" : Thought.shown(doing)
        let question = state.worksAlone ? nil : questions.first
        if state.question != question {
            state.question = question
            state.questionIsNew = state.question != nil
            Task { [question = state.question] in
                try? await Task.sleep(for: Self.questionIsNewFor)
                if state.question == question { state.questionIsNew = false }
            }
        }
        state.mode = mode
        // A word that stands still looks as if nothing went on.
        let isThinking = now.isEmpty && (does.isEmpty ? mode == .thinking : does == Thought.thinking)
        state.doing = isThinking && !thinks.isEmpty ? thinks : does
        if isThinking != (thinksSince != nil) { countThinking(isThinking) }
        // Not into a sentence, an answer or a talk with others, and not over a question that waits for an answer.
        if !news.isEmpty, awake, !busy, !answering, !talking, !hearing, began == nil, doing.isEmpty, questions.isEmpty, !state.isAside,
            state.problem == nil, !isAsking
        {
            sayMyself(news.removeFirst())
        }
    }

    private func countThinking(_ on: Bool) {
        state.thinksFor = 0
        let since = ContinuousClock.now
        thinksSince = on ? since : nil
        guard on else { return }
        Task { [weak self] in
            for seconds in Self.countsAfter... {
                try? await Task.sleep(until: since + .seconds(seconds))
                guard let self, thinksSince == since else { return }
                state.thinksFor = seconds
                goOnIfItHangs()
            }
        }
    }

    /// "Thinking" stands there, and nothing has come from the AI for much longer than it ever thinks. The new message ends what it is at. A
    /// program that does not even hear that says so ten seconds later.
    private func goOnIfItHangs() {
        guard let order = atWork, order.since != hasHung, ContinuousClock.now - max(lived, order.since) >= hangsAfter else { return }
        guard awake, state.problem == nil, questions.isEmpty, !state.isAside, !hearing, began == nil, draft == nil, undecided == nil else { return }
        let ordered = unanswered
        isSpoken = false
        pass(on: "Go on.", nil)
        atWork?.shows = true
        hasHung = atWork?.since
        // Whoever says "try again" after that means what they had ordered.
        unanswered = ordered ?? unanswered
        give(["That took too long. I'm trying again."])
        settle()
    }

    private var mode: BarState.Mode {
        if state.question != nil { return .asking }
        if talking, paused == nil { return .speaking }
        if busy { return .thinking }
        if !awake, state.problem == nil { return .waking }
        return state.hears ? .listening : .muted
    }
}
