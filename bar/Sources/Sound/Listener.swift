import AVFoundation
import BarCore
import Speech

/// Listens and writes down what the person says, on this Mac only.
@MainActor public final class Listener: Ears {
    public var onHeard: ((Heard) -> Void)?
    public var onFlow: ((Flow) -> Void)?

    private let microphone: any Microphone
    private let names: Names
    private let ear: OwnEar?
    private var locale = Locale(identifier: "en_US")
    private var isOpen = false
    private var listening: Task<Void, Never>?
    private var turn = Turn()
    private var transcript: (any Transcript)?
    /// A turn that is over, while its last words are written.
    private var ending: Ending?

    private struct Ending {
        var transcript: any Transcript
        var words: String
        var isUnsure: Bool
        var loudness: Float?
        var whose: Whose
        var speech: [Piece]
        /// It went on for so many pieces.
        var length: Int
    }
    /// The last sound before somebody speaks, so that their first word is whole.
    private var before: [Piece] = []
    private var settling: Task<Void, Never>?
    private var level: Float = 0
    private var troubles = 0
    private var nearness = Nearness()
    /// How loud the turn is, piece by piece. Empty when macOS has worked on its sound.
    private var loudness: [Float] = []
    private var isCleaned = false
    /// The words of the turn are a guess.
    private var isUnsure = false
    /// How loud the last sentences were, until it is known whether they were for Eyeline.
    private var heard: [(words: String, loudness: Float?, speech: [Piece])] = []

    // Among others it follows only the owner, if it knows their voice.
    private var owner: (any KnowsVoice)?
    /// Finds out whose Eyeline it is. Nil once that is known.
    private var newcomer: Newcomer?
    private var whose = Whose()
    /// The last seconds, and what of them was speech since the last pause.
    private var recent: [Piece] = [], speech: [Piece] = []
    /// So many pieces of speech have come since the last look.
    private var unseen = 0
    private var isLooking = false
    private var quietFor = 0.0, clock = 0.0
    /// Others have been heard, and may go on until then.
    private var crowdUntil = 0.0
    /// So much of the transcript is the owner's for sure.
    private var ownersCount = 0
    /// The last look that found somebody else: its pieces, how much it was like the owner, and how much those before it were.
    private var others: (pieces: [Int], likeness: Float, usual: Float)?
    /// `before` holds what the owner has said while somebody else was still believed to speak. All of it is needed.
    private var hasOwners = false
    private var ownersLevel: Float?, othersLevel: Float?, ownersLevels: [Float] = []
    /// A look that was begun before belongs to somebody who has finished.
    private var speaker = 0
    /// Numbers only, no words and no sound: to see afterwards why somebody was not heard.
    private let notes: HearingNotes?

    /// A look needs 0.6 seconds of speech, comes again after 0.3, and takes 1.5 at most.
    private static let looksAt = 12, looksAgain = 6, looksBack = 30, looksBackShort = 18

    /// Whether the ear of its own is on this Mac. Without it, macOS listens.
    public static var hasOwnEar: Bool { OwnEar.isHere }

    /// `names` are written the way they are given here: "ClickUp", not "click up".
    public convenience init(microphone: any Microphone, names: [String] = []) {
        self.init(microphone: microphone, names: names, ear: .find(names: names), owner: Owner.find(), newcomer: .find(), notes: HearingNotes())
    }

    /// Without an ear of its own, it has the one of macOS.
    init(
        microphone: any Microphone, names: [String], ear: OwnEar?, owner: (any KnowsVoice)? = nil, newcomer: Newcomer? = nil,
        notes: HearingNotes? = nil
    ) {
        (self.owner, self.newcomer) = (owner, newcomer)
        self.notes = notes
        if let notes { ear?.onDoubt = { notes.write($0) } }
        self.microphone = microphone
        self.names = Names(names)
        self.ear = ear
    }

    public func open() async throws {
        guard !isOpen else { return }
        isOpen = true
        do {
            if await ear?.prepare() != true {
                locale = try await Self.installedEnglish()
                AppleTranscript.warmUp(locale: locale)
            }
            // The first look after a start takes longer, and nobody should have to wait for it.
            if let owner { Task { _ = await owner.likeness((0..<16_000).map { _ in .random(in: -0.01...0.01) }) } }
            let sound = try await microphone.open()
            guard isOpen else { return microphone.close() }
            notes?.write("microphone on")
            listening = Task { [weak self] in await self?.listen(to: sound) }
        } catch {
            close()
            throw error
        }
    }

    public func close() {
        if listening != nil { notes?.write("microphone off") }
        isOpen = false
        microphone.close()
        listening?.cancel()
        listening = nil
        settling?.cancel()
        [transcript, ending?.transcript].forEach { $0?.cancel() }
        transcript = nil
        ending = nil
        turn = Turn()
        before = []
        level = 0
        (whose, recent, speech, unseen, speaker, others) = (Whose(), [], [], 0, speaker + 1, nil)
    }

    /// Another app has a microphone open too, or has none any more. Only for the notes.
    public func others(listen: Bool) { notes?.write(listen ? "call begins" : "call ends") }

    /// How far the AI is, among the times of what was heard. Only for the notes.
    public func note(_ moment: String) { notes?.write("AI\t\(moment)") }

    private func listen(to sound: AsyncThrowingStream<RawSound, any Error>) async {
        var slicer = Slicer()
        do {
            for try await sound in sound {
                slicer.cut(sound).forEach(hear)
            }
        } catch {
            stop(because: error.localizedDescription)
        }
    }

    private func hear(_ piece: Piece) {
        guard isOpen else { return }
        let isOther = follow(piece)
        let step = turn.hear(piece.loudness, for: piece.seconds, isOther: isOther)
        if step == .begin { (loudness, isCleaned) = ([], false) }
        if step == .begin || step == .speech || step == .resume {
            loudness.append(piece.loudness)
            isCleaned = isCleaned || piece.isCleaned
        }
        show(step == .speech || step == .begin || step == .resume ? piece.loudness : -100)
        switch step {
        case .quiet, .pause:
            before.append(piece)
            // Among others the owner may be heard a little late.
            before.removeFirst(max(before.count - (hasOwners ? 60 : clock < crowdUntil ? 16 : 6), 0))
            if step == .pause, !turn.words.isEmpty, isOwner, !isUnsure { onFlow?(.pause(turn.words)) }
        case .begin, .resume:
            // First what was said before.
            end()
            if step == .begin { begin() }
            if isOwner { onFlow?(.begins) }
            (before + [piece]).forEach { transcript?.add($0) }
            (before, hasOwners) = ([], false)
        case .speech:
            transcript?.add(piece)
        case .breath:
            transcript?.add(piece)
            transcript?.flush()
            if followsOwner, whose.answer == .unknown, !isLooking, unseen > 0, speech.count >= 6 { look() }
        case .over:
            finish()
        }
    }

    // MARK: Whose voice it is

    private var isOwner: Bool { !followsOwner || whose.answer == .owner }

    /// It has learnt somebody's voice, and listens only to them unless `hearsAnybody`.
    public var knowsOwner: Bool { owner != nil }
    public var hearsAnybody = false { didSet { (whose, speech, unseen, speaker) = (Whose(), [], 0, speaker + 1) } }
    private var followsOwner: Bool { owner != nil && !hearsAnybody }

    /// True when this piece is somebody else, or as faint as those who are not at the microphone.
    private func follow(_ piece: Piece) -> Bool {
        guard followsOwner else {
            // Three seconds of each sentence are enough to find out whose Eyeline it is.
            if newcomer != nil, speech.count < 60, turn.isLoud(piece.loudness) { speech.append(piece) }
            return false
        }
        clock += piece.seconds
        var piece = piece
        piece.number = (recent.last?.number ?? 0) + 1
        recent.append(piece)
        recent.removeFirst(max(recent.count - 60, 0))
        guard turn.isLoud(piece.loudness) else {
            quietFor += piece.seconds
            return whose.answer == .other
        }
        if quietFor >= 0.35 {
            // Perhaps somebody new. Who has not finished their sentence stays the owner until a look says otherwise.
            (speech, unseen, speaker, hasOwners) = ([], 0, speaker + 1, false)
            if turn.isIdle { whose = Whose() }
        }
        quietFor = 0
        speech.append(piece)
        speech.removeFirst(max(speech.count - Self.looksBack, 0))
        unseen += 1
        if !isLooking, speech.count >= Self.looksAt, unseen >= Self.looksAgain { look() }
        return whose.answer == .other || isFaint
    }

    /// Others are near, and this is much fainter than the owner is.
    private var isFaint: Bool {
        guard whose.answer == .owner, clock < crowdUntil, let ownersLevel else { return false }
        return recent.suffix(3).allSatisfy { $0.loudness < ownersLevel - 16 }
    }

    private func look() {
        guard let owner else { return }
        (isLooking, unseen) = (true, 0)
        // Whoever comes after somebody else is found sooner in a short piece.
        let pieces = Array(speech.suffix(whose.answer == .unknown ? Self.looksBack : Self.looksBackShort)), speaker = speaker
        let count = transcript?.count ?? 0
        Task {
            let likeness = await owner.likeness(pieces.flatMap(\.samples))
            isLooking = false
            guard isOpen, speaker == self.speaker else { return }
            if likeness ?? 1 >= Whose.other { ownersCount = count }
            judge(likeness, pieces)
        }
    }

    private func judge(_ likeness: Float?, _ pieces: [Piece]) {
        let was = whose.answer, seconds = pieces.reduce(0) { $0 + $1.seconds }
        // Without an answer everybody is heard, rather than nobody.
        if let likeness { whose.look(likeness, seconds: seconds) } else { whose.trust() }
        if was == .unknown, whose.answer == .other, callsByName(turn.words) { whose.trust() }
        let level = pieces.map(\.loudness).sorted()[pieces.count * 4 / 5]
        notes?.write("look", seconds, likeness, level, pieces.last?.isCleaned == true, whose.answer)
        if whose.answer == .owner, likeness ?? 0 >= Whose.other { ownersLevel = max(level, (ownersLevel ?? level) - 2) }
        if whose.answer == .other {
            crowdUntil = clock + 60
            if let likeness { others = (pieces.map(\.number), likeness, others.map { $0.usual * 0.7 + $0.likeness * 0.3 } ?? likeness) }
            othersLevel = othersLevel.map { $0 * 0.7 + level * 0.3 } ?? level
        }
        switch (was, whose.answer) {
        case (.unknown, .owner):
            guard !turn.isIdle else { return }
            onFlow?(.begins)
            guard !turn.words.isEmpty else { return }
            onHeard?(.words(turn.words))
            if turn.isSettled, turn.isStill { breathe() }
            if turn.isPaused, !isUnsure { onFlow?(.pause(turn.words)) }
        case (.unknown, .other):
            drop()
        case (.owner, .other):
            transcript?.cut(to: ownersCount, quieterThan: between ?? -100)
        case (.other, .owner):
            (before, hasOwners) = (Array(recent[beginning(of: pieces, likeness ?? 0.5)...]), true)
        default: break
        }
    }

    /// Louder than this is the owner, when they are clearly louder than the others.
    private var between: Float? {
        guard let ownersLevel, let othersLevel, ownersLevel - othersLevel >= 5 else { return nil }
        return (ownersLevel + othersLevel) / 2
    }

    /// Where the owner has begun, among others who were talking already, after a look that found them. The look before it found
    /// somebody else, but the more it was like the owner, the more of its end was them already. On a busy Mac it can be long ago.
    private func beginning(of pieces: [Piece], _ likeness: Float) -> Int {
        func place(_ number: Int?) -> Int? { number.flatMap { number in recent.lastIndex { $0.number == number } } }
        var begins = (place(pieces.first?.number) ?? recent.endIndex) - 3
        if let others {
            let share = min(max((others.likeness - others.usual) / max(likeness - others.usual, 0.1), 0), 0.8)
            let at = min(Int(Float(others.pieces.count) * (1 - share)), others.pieces.count - 1)
            begins = place(others.pieces[at]) ?? begins
        }
        // Not before the last pause. With more speech than that, there was none.
        if speech.count < Self.looksBack { begins = max(begins, place(speech.first?.number) ?? 0) }
        let near = max(begins - 4, 0)..<max(min(begins + 6, recent.endIndex), 0)
        if let between, let louder = recent.indices.first(where: { $0 >= near.lowerBound - 6 && recent[$0].loudness > between }) { return max(louder - 2, 0) }
        // Between two people it is mostly quiet for a moment.
        if let quiet = near.filter({ !turn.isLoud(recent[$0].loudness) }).min(by: { recent[$0].loudness < recent[$1].loudness }) { return quiet }
        return max(begins - 3, 0)
    }

    /// Nobody has said anything to Eyeline.
    private func drop() {
        settling?.cancel()
        transcript?.cancel()
        transcript = nil
        before = []
        turn = Turn(after: turn)
    }

    /// Only what can be seen, and only when it changes: this is called 20 times a second, all day.
    private func show(_ loudness: Float) {
        let level = (min(max((loudness + 55) / 45, 0), 1) * 16).rounded() / 16
        guard level != self.level else { return }
        self.level = level
        onHeard?(.level(level))
    }

    private func begin() {
        ownersCount = 0
        let transcript: any Transcript = if let ear, ear.isReady { OwnTranscript(ear) } else { AppleTranscript(locale: locale) }
        transcript.onText = { [weak self] in self?.read() }
        transcript.onTrouble = { [weak self] in self?.recover() }
        transcript.interest = { [weak self] in self?.interest ?? .none }
        self.transcript = transcript
    }

    private func read() {
        guard let transcript else { return }
        let words = words(of: transcript), text = words.text
        // A noise has no voice, so what the owner says is no noise. But it does not replace what was understood.
        let counts = !words.isUnsure || (followsOwner && whose.answer == .owner && (turn.words.isEmpty || isUnsure)) || mayStop(text)
        if counts, Self.isSpeech(text), text != turn.words, !isFar(text, usualLoudness) {
            (turn.words, turn.isBengali, isUnsure) = (text, words.isBengali, words.isUnsure)
            if isOwner || mayStop(text) { onHeard?(.words(text)) }
        }
        // The words come one by one, a few milliseconds apart: "Go", "Go back".
        guard transcript.isCaughtUp, turn.isStill, !turn.isSettled else { return }
        settling?.cancel()
        settling = Task {
            try? await Task.sleep(for: .milliseconds(20))
            guard !Task.isCancelled, turn.isStill, !turn.isSettled else { return }
            turn.isSettled = true
            if !turn.words.isEmpty, isOwner { breathe() }
        }
    }

    /// What can be done at once is done in a breath, but only in English, and only when it was understood.
    private func breathe() {
        if !turn.isBengali, !isUnsure { onFlow?(.breath(turn.words)) }
    }

    /// The rest of Eyeline knows "stop" only in English. All other Bengali is for the AI, as it was said.
    private func words(of transcript: any Transcript) -> Words {
        guard transcript.isBengali else {
            return Words(text: names.correct(Tidy.text(transcript.text)), isUnsure: transcript.isUnsure)
        }
        if Bengali.meansStop(transcript.text) { return Words(text: callsByName(transcript.text) ? "Eyeline, stop." : "Stop.") }
        return Words(text: names.correct(transcript.text), isBengali: true)
    }

    /// How much it matters what is said now, when the ear does not understand it.
    private var interest: Interest {
        guard followsOwner else { return loudness.count >= 16 ? .full : .some }
        return switch whose.answer {
        case .owner: .full
        case .other: .none
        // Before the first look, and for a word that is too short for one, it goes by how loud the owner is.
        case .unknown: isAsLoud(speech, within: 12) ?? true && (whose.best == -1 || whose.best >= 0.08) ? .some : .none
        }
    }

    /// As loud as the owner usually is. Nil when that is not known yet.
    private func isAsLoud(_ speech: [Piece], within range: Float) -> Bool? {
        let usual = ownersLevels.sorted()
        return usual.isEmpty ? nil : (speech.map(\.loudness).max() ?? -100) > usual[usual.count / 2] - range
    }

    private func finish() {
        settling?.cancel()
        let words = turn.words, isGuess = isUnsure, loud = usualLoudness
        isUnsure = false
        turn = Turn(after: turn)
        guard let transcript else { return }
        self.transcript = nil
        transcript.onText = nil
        transcript.onTrouble = nil
        // What is still to be read belongs to this one.
        let interest = interest
        transcript.interest = { interest }
        end()
        ending = Ending(transcript: transcript, words: words, isUnsure: isGuess, loudness: loud, whose: whose, speech: speech, length: loudness.count)
        // Whoever goes on talking after the owner stays somebody else until there is a pause.
        (whose, speaker, unseen) = (Whose(isOther: whose.answer == .other), speaker + 1, 0)
        if newcomer != nil { speech = [] }
        // The whole sentence is heard once more, and sometimes better: "Can do that" becomes "Undo that".
        Task {
            // It was too short to be sure whose it is.
            if followsOwner, let owner, let ending, ending.whose.answer == .unknown, !ending.whose.wasOwner, ending.speech.count >= 5,
                let likeness = await owner.likeness(ending.speech.flatMap(\.samples)), self.ending?.transcript === transcript
            {
                self.ending?.whose.look(likeness, seconds: Double(ending.speech.count) * 0.05)
            }
            await transcript.finish()
            if ending?.transcript === transcript { end() }
        }
        Task {
            repeat { try? await Task.sleep(for: .milliseconds(300)) } while transcript.isInDoubt
            if ending?.transcript === transcript { end() }
        }
    }

    private func end() {
        guard let ending else { return }
        let transcript = ending.transcript, words = ending.words, loud = ending.loudness
        self.ending = nil
        let last = self.words(of: transcript)
        transcript.cancel()
        let isBetter = Self.isSpeech(last.text) && (!last.isUnsure || words.isEmpty)
        let said = isBetter ? last.text : words, isGuess = isBetter ? last.isUnsure : ending.isUnsure
        guard !said.isEmpty else {
            if ending.whose.wasOwner { note("no words", ending) }
            return
        }
        // A bump against the microphone is over at once.
        if last.isUnsure, words.isEmpty, !followsOwner, ending.length < 10 { return }
        troubles = 0
        guard isOwners(said, ending) else { return }
        // Its words were heard already, or it is near enough.
        if words.isEmpty, isFar(said, loud) { return nearness.refuse() }
        heard = (heard + [(said, loud, newcomer == nil ? [] : ending.speech)]).suffix(8)
        onHeard?(isGuess ? .guess(said) : .said(said))
    }

    public func learn(_ sentence: String, wasForEyeline: Bool) {
        guard let at = heard.lastIndex(where: { $0.words == sentence }) else { return }
        let sentence = heard.remove(at: at)
        if let loudness = sentence.loudness { nearness.learn(loudness, isPerson: wasForEyeline) }
        guard wasForEyeline, let newcomer, !sentence.speech.isEmpty else { return }
        newcomer.hear(sentence.speech.flatMap(\.samples)) { [weak self] owner in
            guard let self, self.owner == nil else { return }
            (self.owner, self.newcomer) = (owner, nil)
            (whose, speech, unseen, speaker) = (Whose(), [], 0, speaker + 1)
            if !hearsAnybody { onHeard?(.knowsOwner) }
        }
    }

    /// Without the pauses. Nil when it is too short to say, or says nothing.
    private var usualLoudness: Float? {
        guard loudness.count >= 6, !isCleaned else { return nil }
        return loudness.sorted()[loudness.count * 7 / 10]
    }

    /// "Stop" is too short to be sure whose it is, and must not wait for that. Only somebody else for sure cannot say it.
    private func mayStop(_ text: String) -> Bool {
        guard whose.answer == .unknown, meansStop(text) || Bengali.meansStop(text) else { return false }
        return whose.best >= 0.08 || (speech.map(\.loudness).max() ?? -100) > (ownersLevel ?? 0) - 12
    }

    private func isOwners(_ said: String, _ ending: Ending) -> Bool {
        guard followsOwner else { return true }
        if ending.whose.answer == .unknown, ending.whose.best >= 0.08, meansStop(said) { return true }
        let isOwners = ending.whose.mayBeOwner(isAsLoud: isAsLoud(ending.speech, within: 10) ?? false) || callsByName(said)
        owner?.sentenceEnded(isOwners: ending.whose.wasOwner)
        let level = note(isOwners ? "said" : "left out", ending)
        if ending.whose.wasOwner, !isCleaned { ownersLevels = (ownersLevels + [level]).suffix(20) }
        return isOwners
    }

    /// Returns how loud it was.
    @discardableResult private func note(_ what: String, _ ending: Ending) -> Float {
        let level = ending.speech.map(\.loudness).max() ?? -100
        notes?.write(what, Double(ending.speech.count) * 0.05, ending.whose.best, level, isCleaned, ending.whose.answer)
        return level
    }

    /// Somebody else in the room, who does not call it by its name. Only for whom it does not know by their voice.
    private func isFar(_ words: String, _ loudness: Float?) -> Bool {
        guard owner == nil, let loudness, nearness.isFar(loudness) else { return false }
        return !callsByName(words)
    }

    /// The recogniser broke. Pass on the words it had and begin again.
    private func recover() {
        troubles += 1
        finish()
        if troubles > 3 { stop(because: "Speech recognition stopped working. Switch the microphone on again.") }
    }

    private func stop(because reason: String) {
        guard isOpen else { return }
        close()
        onHeard?(.failed(reason))
    }

    /// Not only "um".
    static func isSpeech(_ text: String) -> Bool {
        let words = text.lowercased().split { !$0.isLetter && !$0.isNumber && $0 != "'" }
        return words.contains { !["um", "uh", "uhm", "umm", "hm", "hmm", "mm", "ah", "er"].contains($0) }
    }

    /// The English of this Mac when its model is here, else American English.
    private static func installedEnglish() async throws -> Locale {
        let installed = await SpeechTranscriber.installedLocales
        for language in Locale.preferredLanguages where language.hasPrefix("en") {
            if let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: language)),
                installed.contains(where: { $0.identifier == locale.identifier })
            { return locale }
        }
        let american = Locale(identifier: "en_US")
        if installed.contains(where: { $0.identifier == american.identifier }) { return american }
        guard SpeechTranscriber.isAvailable else { throw Trouble("This Mac cannot recognise speech by itself.") }
        // The first time on a new Mac, Apple's model has to come from Apple.
        do {
            let transcriber = SpeechTranscriber(locale: american, preset: .progressiveTranscription)
            try await AssetInventory.assetInstallationRequest(supporting: [transcriber])?.downloadAndInstall()
        } catch {
            throw Trouble("The speech model from Apple could not be downloaded. Check the internet connection and try again.")
        }
        return american
    }
}
