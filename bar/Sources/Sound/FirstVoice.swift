import Foundation

/// Finds out whose Eyeline it is from the first sentences that were for it, so that nobody has to read anything aloud. It
/// waits until most of them are one voice. Where several people use it by turns, it does not decide, and hears them all.
///
/// Orders are short, and two short ones of the same person are often not much alike. But each is like what lies between all
/// the others. That alone is not enough: the middle of two people is like both of them.
struct FirstVoice {
    /// One look for each sentence, at all of it.
    private var sentences: [[Float]] = []

    /// So many have to be one voice, and so many are remembered.
    private static let needs = 6, most = 15
    /// A sentence of one person is more like the middle of their others than this.
    private static let likeTheMiddle: Float = 0.4
    /// And it is more like most of them than this, one by one. Two people are less alike.
    private static let likeEach: Float = 0.25
    /// The search begins with those that are so much like the most usual one.
    private static let near: Float = 0.2

    /// The look at one sentence that was for Eyeline. Once it is sure, it gives the voice.
    mutating func heard(_ look: [Float]) -> [Float]? {
        sentences = (sentences + [look]).suffix(Self.most)
        let all = sentences
        guard all.count >= Self.needs else { return nil }
        let friendliness = all.map { one in all.reduce(0) { $0 + alike(one, $1) } }
        let usual = all[friendliness.indices.max { friendliness[$0] < friendliness[$1] }!]
        var one = all.map { alike($0, usual) >= Self.near }
        for _ in 0..<4 {
            let next = all.indices.map { at in
                let others = all.indices.filter { $0 != at && one[$0] }.map { all[$0] }
                return !others.isEmpty && alike(all[at], Self.middle(of: others)) >= Self.likeTheMiddle
            }
            if next == one { break }
            one = next
        }
        let voice = zip(all, one).filter(\.1).map(\.0)
        guard voice.count >= Self.needs, voice.count * 4 >= all.count * 3 else { return nil }
        let isOnePerson = voice.allSatisfy { look in
            (voice.count { alike(look, $0) >= Self.likeEach } - 1) * 10 >= (voice.count - 1) * 6
        }
        return isOnePerson ? Self.middle(of: voice) : nil
    }

    private static func middle(of voices: [[Float]]) -> [Float] {
        VoiceModel.even(voices.dropFirst().reduce(voices[0]) { zip($0, $1).map(+) })
    }
}

/// Looks at the sentences that were for Eyeline, as long as it knows nobody's voice. Nothing of them is kept but numbers.
@MainActor final class Newcomer {
    private let looker: Looker
    private let keep: ([Float]) throws -> any KnowsVoice
    private var first = FirstVoice()
    private var working: Task<Void, Never>?

    /// Less speech than half a second says nothing.
    private static let least = 8_000

    /// Nil when there is no model for it, or a voice is known already.
    static func find() -> Newcomer? {
        guard Owner.find() == nil, let model = Models.folder("who", with: "README.md") else { return nil }
        return Newcomer(model: model) { try Owner.new($0, model: model) }
    }

    init(model: URL, keep: @escaping ([Float]) throws -> any KnowsVoice) {
        looker = Looker(folder: model)
        self.keep = keep
    }

    /// One after the other. `isFound` gets the owner as soon as it is sure.
    func hear(_ speech: [Float], isFound: @escaping (any KnowsVoice) -> Void) {
        let before = working
        working = Task {
            await before?.value
            guard speech.count >= Self.least, let look = await looker.look(speech), let voice = first.heard(look),
                let owner = try? keep(voice)
            else { return }
            await looker.rest()
            isFound(owner)
        }
    }
}
