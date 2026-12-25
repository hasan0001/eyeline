import BarCore
import Foundation
import Speech
import Testing
@testable import Sound

/// By the words alone, as the two ears wrote them down for the voice Piya and for English voices with an accent.
struct BengaliWordsTests {
    @Test(arguments: [
        ("Prom ta open coru.", 0.44, "room ta open koro.", 0.64), ("Next Tao Bijjao.", 0.67, "next aao bhi Jaao", 0.33),
        ("Eta delete corona.", 0.66, "eta delete koro na.", 0.80), ("Scroll Danguru.", 0.65, "ral den koro.", 0.40),
        ("Screenshot ta copy kores lao ke paste guru.", 0.79, "screenshot ta copy kore lao ke page koro.", 0.63),
        ("to make your makeshunte pacho.", 0.67, "tumi ki amakey shuntey pachchho?", 0.77), ("Tamo.", 0.58, "thaamu", 0.30),
        ("Google Dr. Open Core spelling mistake gulokikoro.", 0.71, "Google daak ta open kore spelling mistei gulo thik koro.", 0.68),
    ] as [(String, Float, String, Double)])
    func knowsBengali(guess: String, certainty: Float, heard: String, sure: Double) {
        #expect(Bengali.isLikely(guess, certainty: certainty, isWhole: true))
        #expect(Bengali.isBengali(heard, certainty: sure, guess: guess))
    }

    /// The second ear does not even have to hear these.
    @Test(arguments: [
        ("Open Figma and duplicate the first frame.", 1), ("Undo that.", 0.73), ("Stop.", 0.66), ("OK, stop talking.", 0.84), ("Yes, send it.", 0.79),
        ("Tomorrow I am going to the market with my friend.", 0.8), ("Close this window.", 0.7), ("Eyeline, stop.", 0.7), ("Call Robird and tum him and ask about the match.", 0.86),
    ] as [(String, Float)])
    func leavesEnglishAlone(guess: String, certainty: Float) {
        #expect(!Bengali.isLikely(guess, certainty: certainty, isWhole: true) && !Bengali.isLikely(guess, certainty: certainty, isWhole: false))
    }

    /// It has heard them, because the English ear was in doubt.
    @Test(arguments: [
        ("Change the font to Monser.", "Change the font to Mansar.", 0.75), ("One Bogad.", "And do that.", 0.25),
        ("Riklizat e ui check it as tolan.", "Realize that, ei oi check, ei asto lan.", 0.15), ("Tamatugo, please.", "sama to go please", 0.57),
        ("Tama to go, flees.", "Yeah, Amar to go, please.", 0.29), ("Coro is the name of the file.", "koro is the name of the file.", 0.85),
        ("Amur has sent a message, please read it.", "Amar has sent a message, please read it.", 0.82), ("Oondo Down.", "bondhu Dao", 0.62),
        ("Reply Dowt will check it at so launch.", "reply Dao debil check ek gach to launch", 0.43),
    ] as [(String, String, Double)])
    func neverTakesEnglishForBengali(guess: String, heard: String, sure: Double) {
        #expect(!Bengali.isBengali(heard, certainty: sure, guess: guess))
    }

    @Test func knowsHowBengalisSayStop() {
        for stop in ["thamo.", "thaamu", "accha thamo", "thamo thamo.", "thak thak", "accha thak.", "high line thaman.", "I line thamo", "bondho koro.", "kotha bondho koro.", "chup koro"] {
            #expect(Bengali.meansStop(stop), "\(stop)")
        }
        for other in ["gaan ta bondho koro", "ei tab ta bondho koro.", "na", "accha", "ektu thamo tarpor open koro", "Haa."] {
            #expect(!Bengali.meansStop(other), "\(other)")
        }
    }

    /// The second ear writes "ei line", which is also "this line".
    @Test func knowsItsNameInBengali() {
        #expect(Bengali.withName("ei line gaan ta bondho koro", guess: "Eyeline, Ganta Bundhokuru.") == "Eyeline, ei line gaan ta bondho koro")
        #expect(Bengali.withName("ei line ta delete koro", guess: "E line ta delete guru.") == "ei line ta delete koro")
        #expect(Bengali.withName("I line chrome ta open koro", guess: "Eyeline, Romta open colo.") == "I line chrome ta open koro")
    }

    /// Neither ear is sure. The AI knows that words may be wrong, but it cannot know what it never gets.
    @MainActor @Test func theBetterGuessGoesOn() {
        func better(_ guess: String, _ certainty: Double, _ second: Opinion) -> String { OwnEar.better(of: Words(text: guess), certainty, second).words.text }
        #expect(better("Go back to Celeste page.", 0.79, .words("Go back to the last page.", certainty: 0.86)) == "Go back to the last page.")
        #expect(better("Change the font to Monsart.", 0.87, .words("change the font to Mansa art.", certainty: 0.4)) == "Change the font to Monsart.")
        #expect(better("Honut na djirm e chronografa.", 0.37, .words("kono bondhu ekhono khabar khay nai.", certainty: 0.63)) == "kono bondhu ekhono khabar khay nai.")
        #expect(better("", 0, .words("close this", certainty: 0.3)) == "close this")
        for silent in [Opinion.nothing, .late, .failed] { #expect(better("Sto", 0.4, silent) == "Sto") }
    }

    @Test func theNotesTellWhyThereWereNoWords() {
        #expect([Opinion.words("na", certainty: 0.456), .nothing, .late, .failed].map(\.number) == ["0.46", "no words", "late", "failed"])
    }

    /// A Bengali order ends with its verb.
    @Test func waitsForTheVerb() {
        #expect(Turn.patience(after: "ei file ta tomke pathao", isBengali: true) == 0.6)
        #expect(Turn.patience(after: "ei file ta", isBengali: true) == 1.2)
        // In English the last word would lead on.
        #expect(Turn.patience(after: "screen a ki dekha jachche bolo to", isBengali: true) == 1.2)
    }
}

let hasBengali = ConditionTrait.enabled("Apple's model for Bengali, or the ear of its own, is not on this Mac") {
    guard OwnEar.isHere else { return false }
    return await SpeechTranscriber.installedLocales.contains { $0.identifier == "bn_IN" }
}

@MainActor @Suite(.serialized, hasBengali) struct BengaliTests {
    private let tape = Tape()

    /// What the ears say about it, one after the other.
    private func hear(hearsBengali: Bool = true, _ play: (Tape) async throws -> Void) async throws -> (all: [Heard], flow: [Flow]) {
        let listener = try await listener(hearsBengali: hearsBengali)
        var all: [Heard] = [], flow: [Flow] = []
        listener.onHeard = { if case .level = $0 {} else { all.append($0) } }
        listener.onFlow = { flow.append($0) }
        try await listener.open()
        try await play(tape)
        listener.close()
        return (all, flow)
    }

    private func listener(hearsBengali: Bool = true) async throws -> Listener {
        let ear = try #require(OwnEar.find(names: ["ClickUp"], hearsBengali: hearsBengali))
        for _ in 0..<300 where await !ear.prepare() {}
        return Listener(microphone: tape, names: ["ClickUp"], ear: ear)
    }

    private func said(_ all: [Heard]) -> [String] { all.compactMap { if let text = $0.sentence { text } else { nil } } }

    @Test func hearsBothLanguagesWithoutASwitch() async throws {
        let (all, flow) = try await hear {
            try await $0.speak("এই ডিজাইন টা দেখে বলো কোথায় ভুল আছে", as: "Piya")
            try await $0.beQuiet(for: 1.7)
            try await $0.speak("Go to the next tab.")
            try await $0.beQuiet(for: 1.7)
        }
        let said = said(all)
        #expect(said.count == 2 && said[0].hasPrefix("ei design ta dekhe bolo") && said.last == "Go to the next tab.", "\(said)")
        // Nothing is done at once for the Bengali one.
        #expect(flow.filter { if case .breath = $0 { true } else { false } } == [.breath("Go to the next tab.")], "\(flow)")
    }

    /// Its name has to stay, because it counts while the owner talks to somebody else.
    @Test func stopsWhenItIsCalledInBengali() async throws {
        let (all, _) = try await hear {
            try await $0.speak("আইলাইন থামো", as: "Piya")
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said(all) == ["Eyeline, stop."], "\(all)")
    }

    @Test(arguments: ["থামো", "বন্ধ করো", "থাক থাক"]) func stopsInBengali(_ stop: String) async throws {
        let (all, _) = try await hear {
            try await $0.speak(stop, as: "Piya")
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said(all) == ["Stop."] && all.contains(.words("Stop.")), "\(all)")
    }

    @MainActor private final class Knows: KnowsVoice {
        let likeness: Float
        init(_ likeness: Float) { self.likeness = likeness }
        func likeness(_: [Float]) async -> Float? { likeness }
        func sentenceEnded(isOwners _: Bool) {}
    }

    /// Everything that is said while the voice is like the owner's, or not, and how often the second ear was asked.
    private func hear(from likeness: Float, _ play: (Tape) async throws -> Void) async throws -> (said: [String], asked: Int) {
        let ear = try #require(OwnEar.find(names: []))
        for _ in 0..<300 where await !ear.prepare() {}
        let listener = Listener(microphone: tape, names: [], ear: ear, owner: Knows(likeness))
        var said: [String] = [], asked = 0
        listener.onHeard = { if let text = $0.sentence { said.append(text) } }
        ear.onDoubt = { _ in asked += 1 }
        try await listener.open()
        try await play(tape)
        listener.close()
        return (said, asked)
    }

    /// "Thak" is so short that the English ear writes "Ta", and is not sure of it at all.
    @Test func losesNoShortWordOfTheOwner() async throws {
        func thak(_ tape: Tape) async throws {
            try await tape.speak("থাক", as: "Piya")
            try await tape.beQuiet(for: 1.7)
        }
        let owner = try await hear(from: 0.6, thak), other = try await hear(from: 0, thak)
        #expect(owner.said.count == 1 && other.said.isEmpty, "\(owner.said) \(other.said)")
    }

    /// Other people and noises, all day long.
    @Test func asksTheSecondEarOnlyForTheOwner() async throws {
        func sentence(_ tape: Tape) async throws {
            try await tape.speak("ভিডিও টা রেন্ডার করে শেষ হলে আমাকে জানাও", as: "Piya")
            try await tape.beQuiet(for: 1.7)
        }
        let owner = try await hear(from: 0.6, sentence), other = try await hear(from: 0, sentence)
        #expect(owner.asked > 0 && owner.said.count == 1 && other.asked == 0 && other.said.isEmpty, "\(owner) \(other)")
    }

    /// As it was before.
    @Test func withoutTheModelItWritesWhatItUnderstands() async throws {
        let (all, flow) = try await hear(hearsBengali: false) {
            try await $0.speak("এই ডিজাইন টা দেখে বলো কোথায় ভুল আছে", as: "Piya")
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said(all).count == 1 && !said(all)[0].contains("dekhe") && flow.contains { if case .breath = $0 { true } else { false } })
    }

    @Test(arguments: ["Tara", "Tessa"]) func hearsEnglishWithAnAccentAsEnglish(voice: String) async throws {
        let ear = try #require(OwnEar.find(names: []))
        for _ in 0..<300 where await !ear.prepare() {}
        for text in ["Undo that.", "Stop.", "Tomorrow I am going to the market with my friend.", "Open the garden folder and look at it."] {
            var slicer = Slicer()
            let (samples, rate) = try Tape.voice(text, as: voice)
            let words = try #require(await ear.read(slicer.cut(RawSound(samples: samples, rate: rate)).flatMap(\.samples)))
            #expect(!words.isBengali, "\(words.text)")
        }
    }

    /// Listens only to the one with this voice.
    private func listener(to voice: String) async throws -> (listener: Listener, heard: Notes) {
        let model = try #require(Models.folder("who", with: "README.md")), ear = try #require(OwnEar.find(names: []))
        let sentences = voice == "Piya"
            ? ["ক্যালেন্ডার টা খুলে কালকের মিটিং গুলো বলো আর সব মেইল পড়ে শোনাও", "আমি এখন কথা বলছি একটু চুপ থাকো তারপর আবার কাজ শুরু করো",
               "গত মাসের ইনভয়েস টা খুঁজে বের করো আর আমাকে পাঠিয়ে দাও", "এই লেখাটা কপি করে নোটস এ পেস্ট করো আর সেভ করে রাখো"]
            : ["The calendar is on the left side of the screen.", "Please move the second clip a little to the right.",
               "I would like to see the numbers of last week.", "Can you read the last message to me again?"]
        let sounds = try sentences.map { text in
            var slicer = Slicer()
            let (samples, rate) = try Tape.voice(text, as: voice)
            return slicer.cut(RawSound(samples: samples, rate: rate)).flatMap(\.samples)
        }
        for _ in 0..<300 where await !ear.prepare() {}
        // The first Bengali sentence takes longer on a busy Mac, and this is not about that.
        if voice == "Piya" { _ = await ear.read(sounds[0]) }
        let owner = Owner(model: model, voice: try await Owner.learn(from: sounds, model: model).voice)
        let listener = Listener(microphone: tape, names: [], ear: ear, owner: owner), heard = Notes()
        listener.onHeard = { if case .level = $0 {} else { heard.all.append($0) } }
        listener.onFlow = { heard.flow.append($0) }
        try await listener.open()
        return (listener, heard)
    }

    @MainActor private final class Notes {
        var all: [Heard] = [], flow: [Flow] = []
    }

    nonisolated private static let knowsVoices = Models.folder("who", with: "README.md") != nil

    @Test(.enabled(if: knowsVoices)) func leavesOutSomebodyElseWhoSpeaksBengali() async throws {
        let (listener, heard) = try await listener(to: "Rishi")
        for other in ["ভিডিও টা রেন্ডার করে শেষ হলে আমাকে জানাও", "আচ্ছা থামো", "বন্ধ করো"] {
            try await tape.speak(other, as: "Piya")
            try await tape.beQuiet(for: 1.7)
        }
        #expect(heard.all.isEmpty && heard.flow.isEmpty, "\(heard.all) \(heard.flow)")
        listener.close()
    }

    @Test(.enabled(if: knowsVoices)) func followsItsOwnerInBengali() async throws {
        let (listener, heard) = try await listener(to: "Piya")
        try await tape.speak("He never came back to the little house by the river.", as: "Rishi")
        try await tape.speak("ভিডিও টা রেন্ডার করে শেষ হলে আমাকে জানাও", as: "Piya")
        try await tape.beQuiet(for: 1.7)
        #expect(said(heard.all).count == 1 && said(heard.all)[0].hasPrefix("video") && said(heard.all)[0].contains("shesh hole amakey janao"), "\(heard.all)")
        #expect(!heard.all.contains { if case .words(let text) = $0 { text.contains("river") } else { false } })
        listener.close()
    }

    // MARK: With the rest of Eyeline

    @MainActor private final class Mouth: Voice {
        var onSilence: (() -> Void)?
        var isTalking = false, hushed = 0
        func say(_: String) { isTalking = true }
        func hush() { (isTalking, hushed) = (false, hushed + 1) }
        func pause() {}
        func resume() {}
    }

    @MainActor private final class Brain: Mind {
        var onThought: ((Thought) -> Void)?
        var told: [String] = [], interrupted = 0, worksAlone = false
        func start() { onThought?(.ready) }
        func tell(_ message: Message) { told.append(message.text) }
        func answer(id _: String, allow _: Bool) {}
        func interrupt() { interrupted += 1 }
        func stop() {}
    }

    @MainActor private final class Wall: Screen {
        func warm() {}
        func now() async -> Sight { .same }
        func forget() {}
    }

    /// Everything that Bengali could be mistaken for is there to be clicked.
    @MainActor private final class Fists: Hands {
        let apps = ["Google Chrome", "Notes", "Slack", "YouTube"], front: String? = "Safari"
        var staysReady = false, deeds: [Deed] = []
        func getReady() {}
        func look() async -> Things? {
            Things(app: "Safari", elements: ["Send", "Delete", "Copy", "Share", "Page", "Open", "Tom"].enumerated().map { Thing(id: $0, role: "button", label: $1) })
        }
        func folders(named _: String) async -> [Folder] { [] }
        func act(_ deed: Deed, in _: String?) async -> Outcome {
            deeds.append(deed)
            return .done(byMouse: false)
        }
    }

    @Test func doesNothingByItselfForABengaliSentenceAndStopsForABengaliStop() async throws {
        let voice = Mouth(), mind = Brain(), hands = Fists()
        let conversation = Conversation(ears: try await listener(), voice: voice, mind: mind, screen: Wall(), hands: hands, name: "Claude")
        conversation.begin()
        while !conversation.state.hears { try await Task.sleep(for: .milliseconds(20)) }
        let orders = ["এটা ডিলিট করো না", "Scroll down করো", "শেয়ার বাটনে ক্লিক করো", "মেসেজ টা সেন্ড করো"]
        for order in orders {
            try await tape.speak(order, as: "Piya")
            try await tape.beQuiet(for: 1.7)
            mind.onThought?(.done)
        }
        try await tape.speak("Scroll down.")
        try await tape.beQuiet(for: 1.7)
        #expect(hands.deeds == [.scroll(10)], "only the English one: \(hands.deeds)")
        #expect(mind.told.count == orders.count && mind.told.first?.contains("delete koro na") == true, "\(mind.told)")

        mind.onThought?(.saying("This is a long answer that nobody wants to hear. "))
        #expect(voice.isTalking)
        try await tape.speak("থামো", as: "Piya")
        try await tape.beQuiet(for: 1.7)
        #expect(!voice.isTalking && mind.interrupted > 0)
        conversation.quit()
    }
}
