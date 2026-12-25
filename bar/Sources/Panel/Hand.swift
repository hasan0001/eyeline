import Foundation

/// What Eyeline's hand did last, as its engine tells it.
struct Hand: Equatable, Sendable {
    enum Doing: String, Sendable {
        case click, type, scroll, drag, key, open, still
    }

    var seq: Int
    /// In points of the whole desktop, from the top left of the main display. Keys have no place.
    var place: CGPoint?
    var doing: Doing
}

extension Hand: Decodable {
    private enum Key: CodingKey { case seq, x, y, doing }

    init(from decoder: any Decoder) throws {
        let box = try decoder.container(keyedBy: Key.self)
        seq = try box.decode(Int.self, forKey: .seq)
        // Opening an app has no place, and is told as the corner of the desktop.
        if let x = try box.decodeIfPresent(Double.self, forKey: .x), let y = try box.decodeIfPresent(Double.self, forKey: .y),
           x != 0 || y != 0 {
            place = CGPoint(x: x, y: y)
        }
        // An engine that is newer than this may know more.
        doing = try box.decodeIfPresent(String.self, forKey: .doing).flatMap(Doing.init) ?? .still
    }
}

/// Asks the engine what its hand does. Each question waits there until there is something new, so that the answer comes at
/// once and nothing is asked in vain.
@MainActor public final class HandNews {
    private let address: URL
    private let token: () -> String?
    private let session: URLSession
    /// How long it leaves an engine alone that knows no hand, or that is not there.
    private let pause: Duration
    private var resting: Task<Void, any Error>?

    /// `token` is read anew for each question, since a new engine may have a new one.
    public init(engine: URL, token: @escaping () -> String?, session: URLSession, pause: Duration = .seconds(30)) {
        address = engine.appending(path: "hand")
        (self.token, self.session, self.pause) = (token, session, pause)
    }

    /// The AI begins to work, so the engine may be there now.
    func wake() { resting?.cancel() }

    /// Goes on until its task is cancelled. `show` gets nil when there is no engine any more.
    func follow(_ show: (Hand?) -> Void) async {
        var last: Int?
        while !Task.isCancelled {
            let asked = ContinuousClock.now, answer = await ask(after: last ?? 0)
            let isQuick = ContinuousClock.now - asked < .milliseconds(500)
            switch answer {
            case .nothing:
                show(nil)
                last = nil
                await rest()
            case .same:
                last = last ?? 0
                // An engine that does not wait must not be asked all the time.
                if isQuick { try? await Task.sleep(for: .seconds(1)) }
            case .new(let hand):
                // The first answer, when it comes at once, is what the hand did before anyone looked.
                if last != nil || !isQuick { show(hand) }
                last = hand.seq
            }
        }
    }

    private func rest() async {
        let resting = Task { [pause] in try await Task.sleep(for: pause) }
        self.resting = resting
        await withTaskCancellationHandler { _ = await resting.result } onCancel: { resting.cancel() }
    }

    private enum Answer {
        case new(Hand), same
        /// There is no engine, or it knows no hand, or it is paused.
        case nothing
    }

    private func ask(after seq: Int) async -> Answer {
        var request = URLRequest(url: address.appending(queryItems: [.init(name: "after", value: String(seq))]))
        // The engine answers after 20 s at the latest.
        request.timeoutInterval = 30
        request.setValue("Eyeline Bar", forHTTPHeaderField: "X-Eyeline-Client")
        request.setValue(token().map { "Bearer \($0)" }, forHTTPHeaderField: "Authorization")
        guard let (body, answer) = try? await session.data(for: request), let answer = answer as? HTTPURLResponse else { return .nothing }
        if answer.statusCode == 204 { return .same }
        guard answer.statusCode == 200, let hand = try? JSONDecoder().decode(Hand.self, from: body) else { return .nothing }
        return hand.seq == seq ? .same : .new(hand)
    }
}
