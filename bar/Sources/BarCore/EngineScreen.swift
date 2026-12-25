import Foundation

/// The screen as Eyeline's engine sees it. Starts the engine when it is not running.
@MainActor public final class EngineScreen: Screen {
    private let engine: URL
    private let token: () -> String?
    private let start: () -> Void
    private let session: URLSession
    /// The number of the last picture given.
    private var last: String?

    private static let patience = Duration.seconds(8)
    /// Keeps nothing on disk. The usual session would store the pictures of the screen in a cache.
    public static let forgetful: URLSession = {
        let settings = URLSessionConfiguration.ephemeral
        settings.urlCache = nil
        return URLSession(configuration: settings)
    }()

    /// `token` is read anew for each picture, since a new engine may have a new one.
    public init(
        engine: URL, token: @escaping () -> String?, session: URLSession = EngineScreen.forgetful, start: @escaping () -> Void
    ) {
        self.engine = engine
        self.token = token
        self.session = session
        self.start = start
    }

    public func warm() {
        // Nobody gets to see this one, so the engine must not take it for what the AI knows.
        Task { _ = try? await ask("frame", Self.view + [.init(name: "unseen", value: "1")]) }
    }

    public func trouble() async -> String? {
        // Each time the engine waits three seconds for its first picture. Meanwhile macOS may be asking the person.
        for _ in 0..<10 {
            guard let (answer, _) = try? await ask("frame", Self.view), answer.statusCode == 204 else { return nil }
            if let reason = await whyBlind() { return reason }
        }
        return nil
    }

    /// The engine has no picture at all, which is so for as long as macOS has not allowed it. Nil: it does not say why.
    private func whyBlind() async -> String? {
        let place = "System Settings, Privacy & Security, Screen & System Audio Recording"
        let stats = (try? await ask("stats")).flatMap { try? JSONSerialization.jsonObject(with: $0.1) as? [String: Any] }
        guard let reason = stats?["capture_error"] as? String else { return nil }
        // What macOS says is in the person's language. In English it is known.
        return reason.contains("declined")
            ? "I can't see the screen yet: switch on Eyeline in \(place), and choose Quit & Reopen when macOS asks."
            : "I can't see the screen (\(reason)). Please look whether Eyeline is switched on in \(place)."
    }

    public func forget() { last = nil }

    public func now() async -> Sight {
        do {
            // The same size as `eyeline mcp` takes for the coordinates of `act`.
            let (answer, picture) = try await ask("frame", Self.view + (last.map { [.init(name: "after", value: $0)] } ?? []))
            switch answer.statusCode {
            case 200:
                last = answer.value(forHTTPHeaderField: "X-Seq")
                return .picture(picture)
            // Without an older picture there is nothing that it could be the same as.
            case 204:
                if last != nil { return .same }
                return .failed(await whyBlind() ?? "I can't see the screen yet. Try again in a moment.")
            default:
                let reason = try? JSONDecoder().decode([String: String].self, from: picture)["error"]
                return .failed("I can't see the screen: \(reason ?? "Eyeline gave no picture").")
            }
        } catch {
            return .failed("I can't see the screen: Eyeline does not answer.")
        }
    }

    private static let view = [URLQueryItem(name: "preset", value: "claude"), .init(name: "min_change", value: "0.002")]

    private func ask(_ what: String, _ query: [URLQueryItem] = []) async throws -> (HTTPURLResponse, Data) {
        var request = URLRequest(url: engine.appending(path: what).appending(queryItems: query))
        request.timeoutInterval = 5
        request.setValue("Eyeline Bar", forHTTPHeaderField: "X-Eyeline-Client")
        let deadline = ContinuousClock.now + Self.patience
        var started = false
        while true {
            request.setValue(token().map { "Bearer \($0)" }, forHTTPHeaderField: "Authorization")
            do {
                let (body, answer) = try await session.data(for: request)
                return (answer as! HTTPURLResponse, body)
            } catch let error as URLError where error.code == .cannotConnectToHost && .now < deadline {
                if !started { start() }
                started = true
                try await Task.sleep(for: .milliseconds(150))
            }
        }
    }
}
