import Foundation

/// Does what `Reflexes` finds in a sentence, one thing after the other, as soon as the person pauses.
@MainActor final class Reactions {
    /// One sentence and what has become of it.
    final class Sentence {
        fileprivate var text = ""
        fileprivate var moment = Moment.speaking
        /// So many of its words have been dealt with.
        fileprivate var read = 0
        fileprivate var last: Deed?
        fileprivate var rest = Reflexes.Rest.nothing
        fileprivate var done: [String] = []
        fileprivate var troubles: [String] = []
        /// Something did not work. The AI has to do it.
        fileprivate var failed = false
        /// Only the person can help. Nothing more is tried for this sentence.
        fileprivate var refused = false
        /// It put an end to "keep going".
        fileprivate(set) var endedScroll = false
        /// What the engine has said to the words that were left, by these words, and whether it knew that no more would come.
        fileprivate var answers: [[String]: (known: Known, isOver: Bool)] = [:]
        /// The words that the engine is asked about now, and what waits for its answer.
        fileprivate var question: [String]?
        fileprivate var lookup: Task<Void, Never>?
        /// The engine takes its time over it, so the AI may begin meanwhile.
        fileprivate var takesLong = false
        /// The engine leaves all of the words to the AI, whatever it did first: "What is on my calendar?"
        fileprivate var isAQuestion = false
        /// The AI has it and goes on with it. What the engine still says comes too late.
        fileprivate var isTheAIs = false
        fileprivate var hint = ""
        /// So many orders of the engine have been begun for it.
        fileprivate(set) var orders = 0
        /// It is certain that the AI has to hear it.
        var isForAI: Bool { rest == .ai || failed }
        /// The AI has to hear it if the engine does not know it either.
        var isAsked: Bool { rest == .needsOrder }
        /// The AI can begin before the sentence is over.
        var goesEarly: Bool { isForAI || (isAsked && takesLong) }
    }

    /// What the AI is busy with, and what can be learnt from it.
    private struct Asked {
        var text: String, sentence: Sentence, at = ContinuousClock.now
        /// It has done something, and nothing but clicks and shortcuts.
        var acts = false, isOnlyClicks = true
        /// What they were told when it was done. The AI may still have a last look.
        var reply: String?
    }

    var onChange: (() -> Void)?
    /// The person pauses, and now it is certain that the AI has to hear the sentence.
    var onNeedsAI: ((String) -> Void)?
    /// The engine has said whether it knows the words that were left. True: it does, and that is being done now.
    var onAnswer: ((Sentence, Bool) -> Void)?
    /// For the person to hear.
    var onSay: ((String) -> Void)?
    /// What their eyes rest on, when a camera follows them.
    var lookedAt: () -> Thing? = { nil }
    /// What it does now, or has done a moment ago. Or empty.
    private(set) var doing = "" { didSet { if doing != oldValue { onChange?() } } }
    private(set) var sentence = Sentence()

    private let hands: any Hands
    private var reflexes = Reflexes(apps: Apps([]))
    private var apps: [String] = []
    /// When `reflexes.things` was looked up.
    private var looked = ContinuousClock.now
    /// The work under way. Each piece waits for the one before.
    private var work: Task<Void, Never>?
    private var isFinding = false
    /// Another round begins when what waits is not to be done any more.
    private var round = 0
    private var scrolling: Task<Void, Never>?
    private var acted: ContinuousClock.Instant?
    /// Done for sentences that the AI has not heard of.
    private var untold: [String] = []
    /// How the person's own words were carried out before.
    let habits: Habits
    /// The sentence that the AI is busy with, when something can be learnt from what it does.
    private var asked: Asked?
    /// The engine was asked for this one last. What the AI does since then is in its record.
    private weak var recorded: Sentence?
    /// How often they have said that something was wrong.
    private var corrections = 0
    private var isHalted = false

    /// A list older than this is read again before a click, and an even older one before anything is made of it.
    private static let fresh = Duration.milliseconds(500), known = Duration.seconds(1)
    private static let actedFor = Duration.seconds(60)
    private static let shownFor = Duration.seconds(1.2), appearsWithin = Duration.seconds(1.5)
    /// Nearly always the engine has answered by then. The AI waits no longer than that before it begins.
    private static let answersWithin = Duration.milliseconds(80)
    private static let passwordApps = ["com.1password", "com.agilebits", "com.apple.passwords", "com.apple.keychainaccess", "com.bitwarden", "com.lastpass", "com.dashlane"]

    init(_ hands: any Hands, habits: Habits = Habits()) { (self.hands, self.habits) = (hands, habits) }

    /// While the microphone is open.
    var staysReady: Bool {
        get { hands.staysReady }
        set { if newValue != hands.staysReady { hands.staysReady = newValue } }
    }

    // MARK: What the person says

    /// Somebody begins to speak, or goes on. Nothing goes on by itself now, and what was seen before is old.
    func begin() {
        if scrolling != nil { sentence.endedScroll = true }
        stopScrolling()
        // What was found out about the words so far waits until they have finished.
        if sentence.moment == .pause { sentence.moment = .speaking }
        guard sentence.text.isEmpty else { return }
        hands.getReady()
        reflexes.things = nil
        reflexes.folders = [:]
    }

    private func stopScrolling() {
        scrolling?.cancel()
        scrolling = nil
    }

    func hear(_ text: String, _ moment: Moment) {
        // The recogniser sets a comma after the last word, and nobody has said anything.
        let isSame = sentence.moment == .pause && Reflexes.count(text) == Reflexes.count(sentence.text)
        sentence.text = text
        sentence.moment = isSame ? max(moment, .pause) : moment
        advance(sentence)
    }

    /// The person had not finished this one after all, and what they say now belongs to it.
    func goOn(with sentence: Sentence) {
        sentence.isTheAIs = false
        self.sentence = sentence
    }

    /// It is an order of its own that needs no AI, as far as anybody can tell before looking at the screen.
    func isSimple(_ text: String) -> Bool {
        guard !Reflexes.goesOn(text) else { return false }
        let reading = reflexes.read(text, .over)
        return reading.rest.isOpen || (reading.rest == .nothing && !reading.steps.isEmpty) || !habits.known(text).isEmpty
    }

    /// They have taken this one back. What was done for it already is told to the AI, and what they say now is another sentence.
    func takeBack(_ sentence: Sentence) -> Sentence {
        untold += sentence.done
        return Sentence()
    }

    /// What comes next is another sentence.
    func end() -> Sentence {
        defer { sentence = Sentence() }
        return sentence
    }

    /// The sentence is over, and this is all of it.
    func finish(_ sentence: Sentence, _ text: String) {
        sentence.text = text
        sentence.moment = .over
        advance(sentence)
    }

    /// Waits until everything that can be done for a finished sentence has been done. True when the AI has to hear it too.
    func needsAI(_ sentence: Sentence) async -> Bool {
        let mine = round
        await settled()
        // Each time can need one more look: at the screen, for a folder. After a "stop" nothing more is done for it.
        for _ in 0..<8 where sentence.rest.isOpen && mine == round {
            advance(sentence)
            await sentence.lookup?.value
            await settled()
        }
        if sentence.failed || sentence.rest != .nothing {
            sentence.isTheAIs = true
            return true
        }
        untold += sentence.done + sentence.troubles
        return false
    }

    /// Waits until the engine has said whether it knows a finished sentence, but not until that is done.
    func answer(on sentence: Sentence) async {
        for _ in 0..<4 where sentence.isAsked { await sentence.lookup?.value }
    }

    /// The same, but only for as long as it takes nearly always.
    func quickAnswer(on sentence: Sentence) async {
        let end = ContinuousClock.now + Self.answersWithin
        while sentence.isAsked, .now < end { try? await Task.sleep(for: .milliseconds(3)) }
    }

    /// The person has finished, and the AI has the sentence already. But the engine may still know it.
    func isUndecided(_ sentence: Sentence) -> Bool {
        guard !sentence.isAQuestion, !sentence.isTheAIs else { return false }
        let left = Reflexes.count(Reflexes.left(sentence.text, after: sentence.read))
        return sentence.question == left || sentence.answers[left]?.known.isMore == true
    }

    /// Nobody waits for the engine any longer.
    func leaveToAI(_ sentence: Sentence) { sentence.isTheAIs = true }

    /// Waits for everything that is under way on the screen.
    func settled() async {
        while let now = work {
            await now.value
            if work == now { work = nil }
        }
    }

    /// `all`: also for the tasks in the background.
    func stop(all: Bool = false) {
        halt(all ? .everything : .talk)
        asked = nil
        corrections += 1
        habits.correct()
        hands.wrong(all: false)
        round += 1
        stopScrolling()
        sentence = Sentence()
        doing = ""
    }

    func halt(_ what: Halt) {
        if case .task = what {} else { isHalted = true }
        hands.halt(what)
    }

    /// They have said something new, so the hands may move again. Before anybody gets it.
    func lift() async {
        guard isHalted else { return }
        isHalted = false
        if await !hands.lift() { isHalted = true }
    }

    // MARK: What the AI is told

    /// So that it does nothing twice, and knows what "undo that" means.
    func note(on sentence: Sentence) -> String {
        var note = ""
        if !untold.isEmpty { note += "\n(Since your last answer, done for me without you: \(untold.joined(separator: ", ")).)" }
        if !sentence.done.isEmpty { note += "\n(Already done of this: \(sentence.done.joined(separator: ", ")).)" }
        if !sentence.troubles.isEmpty { note += "\n(\(sentence.troubles.joined(separator: " ")))" }
        if !sentence.hint.isEmpty { note += "\n" + sentence.hint }
        return note
    }

    func told() { untold = [] }

    /// What can be used in the app in front, for an AI that would otherwise have to ask first, which takes it a second or two.
    /// Nothing when the sentence wants nothing done, or when the app is slow to answer.
    func controls(for text: String) async -> String {
        let eyes = meant(by: text)
        guard Reflexes.wantsHands(text) else { return eyes }
        readApps()
        let front = Likeness.plain(hands.nameInFront ?? "")
        let named = reflexes.appsNamed(in: text).first { Likeness.plain($0) != front && !Habits.isVault($0) }
        let look = Task { await hands.look() }, lookThere = named.map { app in Task { await hands.look(in: app) } }
        let limit = Task {
            try? await Task.sleep(for: Self.controlsTake)
            look.cancel()
            lookThere?.cancel()
        }
        defer { limit.cancel() }
        let here = await look.value, there = await lookThere?.value
        guard !Task.isCancelled else { return eyes }
        return eyes + (here.map(Self.inFront) ?? "") + (there.map { Self.elsewhere($0, than: here) } ?? "")
    }

    /// "What is this?" means what they look at.
    private func meant(by text: String) -> String {
        guard !Reflexes.shows.isDisjoint(with: text.lowercased().split { !$0.isLetter }.map(String.init)), let thing = lookedAt() else { return "" }
        return "\n(\"This\" may be what their eyes rest on, as far as a webcam can tell: \(Self.line(thing)), at \(Int(thing.x)), \(Int(thing.y)).)"
    }

    /// They have clicked it with their eyes.
    func press(_ thing: Thing) { run(Reflexes.click(thing), for: Sentence()) }

    private static func inFront(_ things: Things) -> String {
        let usable = things.elements.filter { $0.enabled && !($0.label.isEmpty && !$0.focused) }.prefix(mostControls)
        guard !usable.isEmpty else { return "" }
        let list = usable.map(line).joined(separator: " | ")
        return "\n(What act can use now in the app in front, app \"\(things.app)\", by the number to give as element: \(list). "
            + "So do not call elements first; name the app too.)"
    }

    /// The one that they name, when it is not in front after all.
    private static func elsewhere(_ things: Things, than here: Things?) -> String {
        let usable = things.elements.filter { $0.enabled && !$0.label.isEmpty }.prefix(mostElsewhere)
        guard !usable.isEmpty, things.app != here?.app, !Habits.isVault(things.app) else { return "" }
        return "\n(And in \(things.app), which is not in front: \(usable.map(line).joined(separator: " | ")))"
    }

    private static func line(_ thing: Thing) -> String { "\(thing.id) \(thing.role) \"\(thing.label.prefix(50))\"" + (thing.focused ? ", focused" : "") }

    private static let controlsTake = Duration.milliseconds(450), mostControls = 90, mostElsewhere = 60

    /// The AI does something itself.
    func mindActs(_ what: String) {
        acted = .now
        if Self.isLooking(what) { return }
        guard Self.isActing(what) else { return asked = nil }
        asked?.acts = true
        if !Self.isClicking(what) { asked?.isOnlyClicks = false }
    }

    // MARK: What the AI does is learnt

    /// The AI hears the sentence now. While it still works on another one, nobody can tell what it does for which.
    func asks(_ text: String, _ sentence: Sentence?, isBusy: Bool) {
        asked = nil
        if let sentence, !isBusy, sentence.done.isEmpty { asked = Asked(text: text, sentence: sentence) }
    }

    /// The person has said something, for the AI or not. It can also be about what the AI does at this moment.
    func said(_ text: String, _ sentence: Sentence?) {
        guard habits.hear(text, sentence) else { return }
        corrections += 1
        // What was just done for this very sentence is not what it speaks against.
        if sentence?.orders ?? 0 == 0 { hands.wrong(all: false) }
        if asked?.sentence !== sentence { asked = nil }
    }

    /// It is not that simple.
    func learnsNothing() { asked = nil }

    /// The AI has finished, and said this.
    func answered(_ reply: String) {
        guard let asked else { return }
        self.asked = nil
        let (text, sentence) = (asked.text, asked.sentence), reply = reply.trimmingCharacters(in: .whitespacesAndNewlines)
        // It asks back, or it could not do it.
        guard !reply.hasSuffix("?"), Self.regrets.isDisjoint(with: Likeness.plain(reply)) else { return }
        // The engine knows what was done, if nothing went before that and nobody has asked it for something else since.
        if asked.acts, recorded === sentence, !sentence.failed { hands.learn(text, reply: reply) }
        guard asked.isOnlyClicks, Habits.phrase(text) != nil else { return }
        let before = corrections
        Task {
            let did = await hands.handled(within: .now - asked.at) ?? []
            if before == corrections { habits.learn(text, did, by: sentence) }
        }
    }

    /// It is done, and they have been told so.
    func isDone(_ reply: String) { asked?.reply = reply }

    var hasLearnt: Bool { !habits.all.isEmpty || hands.hasLearnt }

    func forgetAll() {
        habits.forgetAll()
        hands.wrong(all: true)
    }

    private static let regrets: Set = ["sorry", "cannot", "cant", "couldnt", "unable", "failed", "unfortunately"]

    /// Nothing changes by it. In the words in which every AI tells of it, as below.
    static func isLooking(_ what: String) -> Bool { looking.contains(what) }

    /// Clicks and shortcuts.
    private static func isClicking(_ what: String) -> Bool {
        what.lowercased().split(separator: ", ").allSatisfy { ["clicking", "pressing keys"].contains($0) }
    }

    /// Everything that is done by the engine, which keeps a record of it.
    private static func isActing(_ what: String) -> Bool {
        what.lowercased().split(separator: ", ").allSatisfy { acting.contains(String($0)) || $0.hasPrefix("opening ") }
    }
    private static let acting: Set = ["clicking", "pressing keys", "typing", "scrolling", "dragging", "using the mouse", "working it out"]
    private static let looking: Set = [
        "Looking at the screen", "Looking for the right button", "Waiting for the screen to change", "Watching the screen", "Waiting", "Thinking",
        "Reading its notes", "Making a note", "Sorting its memory",
    ]

    // MARK: Doing it

    private func readApps() {
        guard apps != hands.apps else { return }
        apps = hands.apps
        reflexes.apps = Apps(apps)
    }

    private func advance(_ sentence: Sentence) {
        readApps()
        reflexes.hasActed = acted.map { .now - $0 < Self.actedFor } ?? false
        if .now - looked > Self.known { reflexes.things = nil }
        reflexes.lookedAt = lookedAt()
        while true {
            let reading = reflexes.read(sentence.text, sentence.moment, from: sentence.read, after: sentence.last)
            guard let step = reading.steps.first, !sentence.refused, !sentence.failed else {
                // What the person has not allowed is not tried a second time.
                sentence.rest = reading.steps.isEmpty ? reading.rest : sentence.refused ? .nothing : .ai
                break
            }
            // Whoever speaks is let finish. All that it takes is known by then, so a short pause is enough.
            guard sentence.moment >= .pause else {
                sentence.rest = .more
                break
            }
            sentence.read = step.end
            sentence.last = step.reflex.deed
            sentence.rest = .nothing
            run(step.reflex, for: sentence)
            // What comes after it happens on another screen.
            if case .scroll = step.reflex.deed {} else { reflexes.things = nil }
        }
        repeatHabit(sentence)
        takeOrder(sentence)
        find(for: sentence)
    }

    /// Nobody here knows these words. But perhaps the engine does.
    private func takeOrder(_ sentence: Sentence) {
        guard sentence.rest == .ai, sentence.moment >= .pause, !sentence.refused, !sentence.failed, !sentence.isAQuestion, !sentence.isTheAIs else { return }
        let left = Reflexes.left(sentence.text, after: sentence.read), words = Reflexes.count(left), isOver = sentence.moment == .over
        guard !words.isEmpty else { return }
        guard let (known, wasOver) = sentence.answers[words], !known.isMore || wasOver || !isOver else {
            sentence.rest = .needsOrder
            return ask(left, words, for: sentence)
        }
        // Whoever speaks is let finish, also when only the words show that something has to come.
        if !isOver, known.isMore || (known.order != nil && Ending(of: sentence.text) == .hanging) { return sentence.rest = .more }
        sentence.hint = known.hint
        guard let order = known.order, !order.steps.isEmpty else { return }
        let rest = Reflexes.count(order.rest)
        sentence.orders += 1
        run(Reflex(deed: .steps(order.steps), doing: order.doing, done: order.done), for: sentence)
        // What comes after it happens on another screen.
        reflexes.things = nil
        guard rest.count < words.count else { return sentence.isAQuestion = true }
        sentence.read = Reflexes.count(sentence.text).count - rest.count
        sentence.last = .steps(order.steps)
        // It has said already that it does not know the rest. But that can be something as simple as "scroll down".
        if !rest.isEmpty { sentence.answers[rest] = (Known(hint: known.hint), true) }
        advance(sentence)
    }

    /// Beside everything else, since the AI must not wait for it.
    private func ask(_ left: String, _ words: [String], for sentence: Sentence) {
        guard sentence.question != words else { return }
        sentence.lookup?.cancel()
        (sentence.question, sentence.takesLong) = (words, false)
        let mine = round
        sentence.lookup = Task {
            // What was said before these words is done first, and then another app can be in front.
            await settled()
            guard mine == round, !Task.isCancelled else { return }
            let late = Task {
                try? await Task.sleep(for: Self.answersWithin)
                guard !Task.isCancelled, mine == round, sentence.question == words else { return }
                sentence.takesLong = true
                beginEarly(sentence)
            }
            let isOver = sentence.moment == .over
            // With the question the engine begins a new record, so what was done for the last sentence is learnt before that.
            if let asked, asked.sentence !== sentence, let reply = asked.reply { answered(reply) }
            recorded = sentence
            let known = await hands.order(left, isOver: isOver)
            late.cancel()
            guard mine == round, !Task.isCancelled else { return }
            // Without an answer there is no record either.
            if known == nil, recorded === sentence { recorded = nil }
            sentence.question = nil
            sentence.answers[words] = (known ?? Known(), isOver)
            // They have taken it back, or it was only a guess.
            guard self.sentence === sentence || sentence.moment == .over else { return }
            let before = sentence.orders
            advance(sentence)
            onAnswer?(sentence, sentence.orders > before)
            beginEarly(sentence)
        }
    }

    private func beginEarly(_ sentence: Sentence) {
        if self.sentence === sentence, sentence.moment == .pause, sentence.goesEarly { onNeedsAI?(sentence.text) }
    }

    /// The rules have no answer. But perhaps these words did something before, and the same thing is there now.
    private func repeatHabit(_ sentence: Sentence) {
        guard sentence.rest == .ai, sentence.read == 0, sentence.orders == 0, !sentence.refused, !sentence.failed else { return }
        let known = habits.known(sentence.text)
        guard !known.isEmpty else { return }
        guard let things = reflexes.things else { return sentence.rest = .needsThings }
        guard let habit = known.last(where: { $0.app == things.app }), let first = habit.steps.first, let deed = Self.deed(first, in: things) else { return }
        guard sentence.moment == .over || (sentence.moment == .pause && !habits.canGoOn(sentence.text)) else { return sentence.rest = .more }
        sentence.read = Reflexes.count(sentence.text).count
        sentence.rest = .nothing
        reflexes.things = nil
        run(Reflex(deed: deed, doing: Self.words(first).doing, done: habit.steps.map { Self.words($0).done }.joined(separator: ", ")), for: sentence, by: habit)
    }

    private static func deed(_ step: Habits.Step, in things: Things) -> Deed? {
        if let key = step.key { return .key(key, step.held ?? []) }
        return Habits.thing(for: step, in: things).map(Deed.click)
    }

    private static func words(_ step: Habits.Step) -> (doing: String, done: String) {
        guard let label = step.label else { return ("Pressing keys", "pressed \(((step.held ?? []) + [step.key ?? ""]).joined(separator: "+"))") }
        let name = label.count > 40 ? label.prefix(38) + "…" : label[...]
        return ("Clicking \(name)", "clicked “\(name)”")
    }

    /// How it went, and with which step. Nil when somebody has said "stop" before it was done.
    private func carryOut(_ habit: Habits.Habit, _ first: Deed, for sentence: Sentence, _ mine: Int) async -> (Outcome, doing: String)? {
        for (at, step) in habit.steps.enumerated() {
            let deed = at == 0 ? first : await appears(step, in: habit.app)
            guard mine == round else { return nil }
            var outcome: Outcome? = .failed("it is not there")
            if let deed { outcome = await carryOut(deed, mine) } else { habits.forget(habit) }
            guard let outcome else { return nil }
            guard case .done = outcome else {
                // The AI goes on from here.
                sentence.done += habit.steps[..<at].map { Self.words($0).done }
                return (outcome, Self.words(step).doing)
            }
        }
        habits.used(habit, by: sentence)
        return (.done(byMouse: false), "")
    }

    /// A menu takes a moment to open.
    private func appears(_ step: Habits.Step, in app: String) async -> Deed? {
        if step.key != nil { return Self.deed(step, in: Things(app: app, elements: [])) }
        let end = ContinuousClock.now + Self.appearsWithin
        repeat {
            if let things = await hands.look(), things.app == app, let deed = Self.deed(step, in: things) {
                looked = .now
                return deed
            }
            try? await Task.sleep(for: .milliseconds(60))
        } while .now < end
        return nil
    }

    /// Looks up what it takes to understand the sentence. Only then, since that costs the app in front some work.
    private func find(for sentence: Sentence) {
        guard !isFinding, sentence.rest.isOpen, !sentence.isAsked, !sentence.refused, !sentence.failed else { return }
        isFinding = true
        let before = work, rest = sentence.rest
        work = Task {
            await before?.value
            if case .needsFolder(let name) = rest {
                reflexes.folders[name] = await hands.folders(named: name)
            } else {
                await look()
            }
            isFinding = false
            guard self.sentence.rest.isOpen else { return }
            advance(self.sentence)
            beginEarly(self.sentence)
        }
    }

    private func look() async {
        // Without an answer nothing on the screen has a name, and the AI has to look for itself.
        reflexes.things = await hands.look() ?? Things(app: "", elements: [])
        looked = .now
    }

    private func run(_ reflex: Reflex, for sentence: Sentence, by habit: Habits.Habit? = nil) {
        stopScrolling()
        doing = reflex.doing
        let before = work, mine = round
        work = Task {
            await before?.value
            guard mine == round else { return }
            await lift()
            guard mine == round else { return }
            guard !sentence.refused, !sentence.failed else {
                if doing == reflex.doing { doing = "" }
                return
            }
            let went = if let habit { await carryOut(habit, reflex.deed, for: sentence, mine) } else { await carryOut(reflex.deed, mine).map { ($0, reflex.doing) } }
            guard let (outcome, doing) = went else { return }
            switch outcome {
            case .done:
                acted = .now
                sentence.done.append(reflex.done)
                if let says = reflex.says { onSay?(says) }
                if case .scroll(let steps) = reflex.deed { reflexes.lastScroll = steps } else { reflexes.lastScroll = 0 }
                if reflex.goesOn, mine == round { goOn(reflex.deed) }
            case .refused(let reason):
                sentence.refused = true
                sentence.troubles.append("\(doing) was not possible, and I know why: \(reason)")
                onSay?(reason)
            case .failed(let reason):
                sentence.failed = true
                sentence.troubles.append("\(doing) did not work: \(reason)")
                if case .steps = reflex.deed { beginEarly(sentence) }
            }
            clear(reflex.doing)
        }
    }

    /// Nil when somebody has said "stop" before it was done.
    private func carryOut(_ deed: Deed, _ mine: Int) async -> Outcome? {
        let front = hands.front
        switch deed {
        case .openApp, .openFolder: return await hands.act(deed, in: nil)
        case .steps(let steps) where Self.beginsByOpening(steps) || !Self.passwordApps.contains(where: { front?.lowercased().hasPrefix($0) ?? false }):
            let outcome = await hands.act(deed, in: front)
            // A "stop" in the middle of them is nothing that went wrong.
            guard mine == round else { return nil }
            if case .failed = outcome { hands.wrong(all: false) }
            return outcome
        case _ where Self.passwordApps.contains(where: { front?.lowercased().hasPrefix($0) ?? false }):
            return .failed("the bar leaves password apps alone")
        case .click(let thing) where .now - looked > Self.fresh:
            let now = await hands.look()
            guard mine == round else { return nil }
            guard let same = now?.elements.first(where: { $0.id == thing.id }), same.label == thing.label, same.role == thing.role, same.enabled
            else { return .failed("“\(thing.label)” is not there any more") }
            return await hands.act(.click(same), in: front)
        default: return await hands.act(deed, in: front)
        }
    }

    /// What follows happens in another app than the one in front.
    private static func beginsByOpening(_ steps: [String]) -> Bool {
        struct Step: Decodable { var type: String }
        let first = steps.first.flatMap { try? JSONDecoder().decode(Step.self, from: Data($0.utf8)) }
        return first.map { ["open", "open_app"].contains($0.type) } ?? false
    }

    private func goOn(_ deed: Deed) {
        scrolling = Task {
            for _ in 0..<60 {
                try? await Task.sleep(for: .milliseconds(500))
                guard !Task.isCancelled, case .done = await hands.act(deed, in: hands.front) else { return }
            }
        }
    }

    /// What was done stays to be read for a moment.
    private func clear(_ what: String) {
        Task {
            try? await Task.sleep(for: Self.shownFor)
            if doing == what { doing = "" }
        }
    }
}

extension Reflexes.Rest {
    /// Something has to be looked up first.
    fileprivate var isOpen: Bool {
        switch self {
        case .needsThings, .needsFolder, .needsOrder: true
        case .nothing, .more, .ai: false
        }
    }
}
