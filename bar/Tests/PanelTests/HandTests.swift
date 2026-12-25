import AppKit
import BarCore
import Testing
@testable import Panel

/// Stands in for the engine. Each question gets the next reply; without one it cannot be connected to.
private final class FakeEngine: URLProtocol, @unchecked Sendable {
    struct Reply {
        var status = 200
        var body = ""
        var after = 0.0
    }
    nonisolated(unsafe) static var replies: [Reply] = []
    nonisolated(unsafe) static var asked: [URLRequest] = []
    /// Of the test that runs. A test that is over can still ask once more, which is not for the next one to count.
    nonisolated(unsafe) static var port = 7878

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let isOver = request.url?.port != Self.port
        if !isOver { Self.asked.append(request) }
        guard !isOver, !Self.replies.isEmpty else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        let reply = Self.replies.removeFirst()
        Thread.sleep(forTimeInterval: reply.after)
        let answer = HTTPURLResponse(url: request.url!, statusCode: reply.status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: answer, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(reply.body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    static func hand(_ seq: Int, _ doing: String = "click", x: Double = 100, y: Double = 200) -> String {
        #"{"seq":\#(seq),"x":\#(x),"y":\#(y),"doing":"\#(doing)","app":"Mail","by":"background"}"#
    }
}

@MainActor private func news(pause: Duration = .seconds(60)) -> HandNews {
    let settings = URLSessionConfiguration.ephemeral
    settings.protocolClasses = [FakeEngine.self]
    FakeEngine.asked = []
    FakeEngine.port += 1
    return HandNews(engine: URL(string: "http://127.0.0.1:\(FakeEngine.port)")!, token: { "secret" }, session: URLSession(configuration: settings), pause: pause)
}

@MainActor private func until(_ isSo: () -> Bool) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while !isSo() {
        try #require(ContinuousClock.now < deadline)
        try await Task.sleep(for: .milliseconds(5))
    }
}

/// They share the stand-in for the engine.
@MainActor @Suite(.serialized) struct TheNewsOfTheHand {
    @Test func whatItDidBeforeAnyoneLookedIsNotShown() async throws {
        FakeEngine.replies = [
            .init(body: FakeEngine.hand(7)), .init(body: FakeEngine.hand(8, "type", x: 30)), .init(body: FakeEngine.hand(9, "still", x: 30)),
        ]
        let news = news()
        var seen: [Hand?] = []
        let following = Task { await news.follow { seen.append($0) } }
        try await until { seen.count == 3 }
        following.cancel()
        #expect(seen == [
            Hand(seq: 8, place: CGPoint(x: 30, y: 200), doing: .type), Hand(seq: 9, place: CGPoint(x: 30, y: 200), doing: .still), nil,
        ])
        #expect(FakeEngine.asked.map { $0.url?.query() } == ["after=0", "after=7", "after=8", "after=9"])
        #expect(FakeEngine.asked.allSatisfy { $0.value(forHTTPHeaderField: "Authorization") == "Bearer secret" })
        #expect(FakeEngine.asked[0].url?.path() == "/hand")
    }

    @Test func theFirstActionIsShownWhenSomebodyWaitedForIt() async throws {
        FakeEngine.replies = [.init(body: FakeEngine.hand(1), after: 0.6)]
        let news = news()
        var seen: [Hand?] = []
        let following = Task { await news.follow { seen.append($0) } }
        try await until { !seen.isEmpty }
        following.cancel()
        #expect(seen.first??.seq == 1)
    }

    @Test(arguments: [404, 403, nil])
    func anEngineWithoutAHandIsAskedRarely(status: Int?) async throws {
        FakeEngine.replies = status.map { [.init(status: $0, body: "{}")] } ?? []
        let news = news()
        var seen: [Hand?] = []
        let following = Task { await news.follow { seen.append($0) } }
        try await until { !seen.isEmpty }
        try await Task.sleep(for: .milliseconds(300))
        #expect(seen == [nil])
        #expect(FakeEngine.asked.count == 1)

        // It is asked again as soon as the AI begins to work.
        FakeEngine.replies = [.init(body: FakeEngine.hand(3)), .init(body: FakeEngine.hand(4))]
        news.wake()
        try await until { seen.count > 1 }
        #expect(seen[1]?.seq == 4)
        following.cancel()
        try await until { following.isCancelled }
    }

    @Test func anEngineThatDoesNotWaitIsNotAskedAllTheTime() async throws {
        FakeEngine.replies = Array(repeating: .init(body: FakeEngine.hand(0, "still")), count: 200)
        let news = news()
        let following = Task { await news.follow { _ in } }
        try await Task.sleep(for: .milliseconds(700))
        following.cancel()
        #expect(FakeEngine.asked.count <= 2)
    }
}

@Test func whatIsNewToTheBarIsNoError() throws {
    func hand(_ text: String) throws -> Hand { try JSONDecoder().decode(Hand.self, from: Data(text.utf8)) }
    #expect(try hand(#"{"seq":1,"x":5,"y":6,"doing":"juggle"}"#) == Hand(seq: 1, place: CGPoint(x: 5, y: 6), doing: .still))
    #expect(try hand(#"{"seq":2,"doing":"key"}"#) == Hand(seq: 2, place: nil, doing: .key))
    #expect(try hand(FakeEngine.hand(3, "open", x: 0, y: 0)).place == nil)
}

@MainActor @Test func theTipPointsAtThePlaceOnEveryDisplay() {
    let cursor = HandCursor()
    cursor.isCalm = true
    // A main display of 1080 points, one to the right of it and one above.
    for (x, y, tip) in [(10.0, 20.0, CGPoint(x: 10, y: 1060)), (2500, 1000, CGPoint(x: 2500, y: 80)), (-300, -500, CGPoint(x: -300, y: 1580))] {
        cursor.show(Hand(seq: 1, place: CGPoint(x: x, y: y), doing: .click), height: 1080)
        #expect(cursor.tip == tip)
        #expect(CGPoint(x: cursor.window.frame.midX, y: cursor.window.frame.midY) == tip)
    }
    #expect(!cursor.window.isVisible)
    cursor.hide()
}

@MainActor @Test func itIsInNobodysWay() {
    let window = HandCursor().window
    #expect(window.ignoresMouseEvents)
    #expect(!window.canBecomeKey && !window.canBecomeMain)
    #expect(window.level > .statusBar)
    #expect(window.collectionBehavior.isSuperset(of: [.canJoinAllSpaces, .fullScreenAuxiliary]))
    #expect(window.frame.width < 100 && window.frame.height < 100)
}

@MainActor @Test func itIsThereWithinAMomentAndGoesAfterTheLastAction() async throws {
    let cursor = HandCursor()
    cursor.isCalm = false
    cursor.show(Hand(seq: 1, place: CGPoint(x: 10, y: 10), doing: .click), height: 1000)
    #expect(cursor.isThere && cursor.tip == CGPoint(x: 10, y: 990))

    // The tests share one thread, so one of many tries has to do it.
    var times = [Duration.seconds(9)]
    for step in 1...40 where times.min()! > .milliseconds(150) {
        let clock = ContinuousClock(), began = clock.now, goal = CGPoint(x: 1800.0 * Double(step % 2), y: 500)
        cursor.show(Hand(seq: step, place: goal, doing: .scroll), height: 1000)
        try await until { cursor.tip.x == goal.x }
        times.append(clock.now - began)
    }
    #expect(times.min()! <= .milliseconds(150) && times.min()! > .milliseconds(80), "\(times)")
    #expect(cursor.signs == .scroll)

    let clock = ContinuousClock(), ended = clock.now
    cursor.show(Hand(seq: 9, place: nil, doing: .still), height: 1000)
    try await until { !cursor.isThere }
    #expect(clock.now - ended > .seconds(1.4))
}

@MainActor @Test func withoutMotionItDoesNotGlide() {
    let cursor = HandCursor()
    cursor.isCalm = true
    for x in [10.0, 900] {
        cursor.show(Hand(seq: 1, place: CGPoint(x: x, y: 10), doing: .click), height: 1000)
        #expect(cursor.tip.x == CGFloat(x))
    }
    cursor.hide()
}
