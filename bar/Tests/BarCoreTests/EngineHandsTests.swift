import Foundation
import Testing
@testable import BarCore

/// Stands in for the engine.
private final class FakeEngine: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var reply: (Int, String)?
    /// For some paths another one.
    nonisolated(unsafe) static var replies: [String: (Int, String)] = [:]
    nonisolated(unsafe) static var asked: [(URLRequest, [String: Any])] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        var body = Data()
        if let stream = request.httpBodyStream {
            stream.open()
            var some = [UInt8](repeating: 0, count: 4096)
            while case let count = stream.read(&some, maxLength: some.count), count > 0 { body += some.prefix(count) }
        }
        let sent = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] ?? [:]
        Self.asked.append((request, sent))
        // The engine takes one action or an array of them, with nothing around it.
        // Or `actions`, and beside them what holds for all of them.
        let path = request.url?.path ?? "", isAction = path != "/act" || sent["type"] is String || sent["actions"] is [[String: Any]]
        guard let (status, text) = isAction ? Self.replies[path] ?? Self.reply : (400, #"{"ok":false,"error":"bad action: missing field `type`"}"#) else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        client?.urlProtocol(
            self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!,
            cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(text.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

@MainActor @Suite(.serialized) struct EngineHandsTests {
    private let hands: EngineHands

    init() {
        let settings = URLSessionConfiguration.ephemeral
        settings.protocolClasses = [FakeEngine.self]
        hands = EngineHands(
            engine: URL(string: "http://127.0.0.1:7878")!, token: { "t" }, session: URLSession(configuration: settings),
            patience: .milliseconds(200))
        (FakeEngine.asked, FakeEngine.replies) = ([], [:])
    }

    /// What it was asked, without the wakes.
    private var paths: [String] { FakeEngine.asked.compactMap { $0.0.url?.path } }

    @Test func seesWhatCanBeClicked() async {
        FakeEngine.reply = (200, #"""
            {"app":"Mail","window":"Inbox","picture":{"w":1280,"h":720},"elements":[{"id":17,"role":"button","label":"Archive",
            "value":null,"x":554,"y":85,"w":80,"h":26,"enabled":true,"focused":false}]}
            """#)
        let archive = Thing(id: 17, role: "button", label: "Archive", x: 554, y: 85, w: 80, h: 26)
        #expect(await hands.look() == Things(app: "Mail", window: "Inbox", elements: [archive], picture: .init(w: 1280, h: 720)))
        let (request, _) = FakeEngine.asked[0]
        #expect(request.url?.path() == "/elements" && request.url?.query() == "preset=claude")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer t")
        FakeEngine.reply = (409, #"{"error":"no window"}"#)
        #expect(await hands.look() == nil)
    }

    @Test func seesWhatCanBeClickedInAnotherApp() async {
        FakeEngine.reply = (200, #"{"app":"Chat & Co","window":"general","elements":[]}"#)
        #expect(await hands.look(in: "Chat & Co") == Things(app: "Chat & Co", window: "general", elements: []))
        #expect(FakeEngine.asked[0].0.url?.path() == "/elements" && FakeEngine.asked[0].0.url?.query() == "preset=claude&app=Chat%20%26%20Co")
        FakeEngine.reply = (404, #"{"error":"no app called Chat is running"}"#)
        #expect(await hands.look(in: "Chat") == nil)
    }

    @Test func hearsWhatTheAIHasDone() async {
        FakeEngine.reply = (200, #"""
            {"done":[{"doing":"click","app":"Mail","role":"button","label":"Archive","worked":true},
            {"doing":"key","app":"Mail","key":"k","modifiers":["meta"],"worked":true},{"doing":"type","app":"Mail","worked":false}]}
            """#)
        #expect(await hands.handled(within: .seconds(2.5)) == [
            Handled("click", app: "Mail", role: "button", label: "Archive"), Handled("key", app: "Mail", key: "k", modifiers: ["meta"]),
            Handled("type", app: "Mail", worked: false),
        ])
        #expect(FakeEngine.asked[0].0.url?.path() == "/done" && FakeEngine.asked[0].0.url?.query() == "within=2500")
        // An older engine does not know the question.
        FakeEngine.reply = (404, #"{"error":"not found"}"#)
        #expect(await hands.handled(within: .seconds(1)) == nil)
    }

    @Test func stopsAndLiftsArriveInTheirOrder() async {
        FakeEngine.reply = (200, #"{"ok":true,"halted":true}"#)
        hands.halt(.talk)
        hands.halt(.everything)
        hands.halt(.task("a"))
        #expect(await hands.lift())
        #expect(FakeEngine.asked.allSatisfy { $0.0.url?.path() == "/halt" && $0.0.httpMethod == "POST" })
        #expect(FakeEngine.asked.map { NSDictionary(dictionary: $0.1) } == [
            ["task": ""], [:], ["task": "a"], ["off": true], ["task": "", "off": true],
        ])
        FakeEngine.reply = nil
        let start = ContinuousClock.now
        #expect(await hands.lift() && ContinuousClock.now - start < .milliseconds(150), "no engine, so nothing is stopped")
    }

    /// Right after one another, and what the bar does itself comes only behind them.
    @Test func whatEndsTheOldWorkArrivesBeforeTheNew() async {
        FakeEngine.reply = (200, #"{"ok":true}"#)
        async let isFree = hands.breakOff()
        async let outcome = hands.act(.scroll(3), in: nil)
        let done = await (isFree, outcome)
        #expect(done.0 && done.1 == .done(byMouse: false))
        #expect(paths == ["/halt", "/halt", "/act"])
        #expect(FakeEngine.asked.prefix(2).map { NSDictionary(dictionary: $0.1) } == [["task": ""], ["task": "", "off": true]])
        #expect(FakeEngine.asked.allSatisfy { $0.0.value(forHTTPHeaderField: "X-Eyeline-Session") == "bar" })
        FakeEngine.reply = nil
        let start = ContinuousClock.now
        #expect(await hands.breakOff() && ContinuousClock.now - start < .milliseconds(150), "no engine, so nothing goes on")
    }

    @Test func tellsThatTheySpeak() async {
        FakeEngine.reply = (200, #"{"ok":true}"#)
        hands.theySpeak()
        for _ in 0..<100 where FakeEngine.asked.isEmpty { try? await Task.sleep(for: .milliseconds(10)) }
        #expect(paths == ["/changes/end"] && FakeEngine.asked[0].0.httpMethod == "POST" && FakeEngine.asked[0].1.isEmpty)
        #expect(FakeEngine.asked[0].0.value(forHTTPHeaderField: "Authorization") == "Bearer t")
    }

    @Test func asksForOneThingAtATime() async {
        FakeEngine.reply = (200, #"{"ok":true,"did":[{"by":"background","result":"done"}]}"#)
        #expect(await hands.act(.click(Thing(id: 17, role: "button", label: "Archive")), in: "com.apple.mail") == .done(byMouse: false))
        _ = await hands.act(.openApp("Notes"), in: "com.apple.mail")
        _ = await hands.act(.openFolder("/Users/me/Ads"), in: nil)
        _ = await hands.act(.scroll(-10), in: "com.apple.mail")
        _ = await hands.act(.key("t", ["meta"]), in: "com.apple.mail")
        _ = await hands.act(.type("hello"), in: "com.apple.mail")
        let sent = FakeEngine.asked.map { NSDictionary(dictionary: $0.1) }
        #expect(sent == [
            ["type": "click", "element": 17], ["type": "open_app", "app": "Notes", "front": true],
            ["type": "open", "path": "/Users/me/Ads", "front": true], ["type": "scroll", "dy": -10, "app": "com.apple.mail"],
            ["type": "key", "key": "t", "modifiers": ["meta"], "app": "com.apple.mail"],
            ["type": "type", "text": "hello", "app": "com.apple.mail"],
        ])
        FakeEngine.reply = (200, #"{"ok":true,"by":"mouse"}"#)
        #expect(await hands.act(.scroll(3), in: nil) == .done(byMouse: true))
    }

    @Test(arguments: [
        (403, "the owner has not let AIs use the mouse and keyboard; they can, in the Eyeline window", "I may not click or type yet. You can allow it in Eyeline's window, which a right click on me opens."),
        (403, "eyeline is paused; its owner has to resume it", "Eyeline is paused."), (423, "eyeline is paused by its owner", "Eyeline is paused."),
        (409, "the owner is using the mouse or keyboard right now; try again in a few seconds", "You are busy there, so I left it alone."),
        // Both as the engine writes them: src/input/driver.rs and src/quiet/ax.rs.
        (503, "cannot control input (no permission); on macOS, allow eyeline under Privacy & Security > System & App Protection Override (Accessibility on macOS 15 and older), then try again",
         "macOS does not let me click or type yet. Please switch on Eyeline in System Settings, Privacy & Security, System & App Protection Override."),
        (409, "macOS lets eyeline control only the apps that its owner chose; they can add this one, or allow all, under Privacy & Security > System & App Protection Override",
         "macOS lets me use only the apps that you chose. You can add this one in System Settings, Privacy & Security, System & App Protection Override."),
    ])
    func tellsWhatOnlyThePersonCanChange(status: Int, reason: String, told: String) async {
        FakeEngine.reply = (status, #"{"ok":false,"error":"\#(reason)"}"#)
        #expect(await hands.act(.scroll(3), in: nil) == .refused(told))
    }

    @Test func leavesOtherTroubleToTheAI() async {
        FakeEngine.reply = (409, #"{"error":"that control is no longer there"}"#)
        #expect(await hands.act(.scroll(3), in: nil) == .failed("that control is no longer there"))
        #expect(FakeEngine.asked.count == 1, "nothing is tried twice: it may have worked")
        FakeEngine.reply = nil
        #expect(await hands.act(.scroll(3), in: nil) == .failed("Eyeline does not answer."))
    }

    @Test func theAppInFrontIsWokenOnceTheMicrophoneOpens() async {
        FakeEngine.reply = (200, #"{"ok":true}"#)
        hands.staysReady = true
        try? await Task.sleep(for: .milliseconds(50))
        #expect(FakeEngine.asked.map { "\($0.0.httpMethod!) \($0.0.url!.path)" } == ["POST /wake"])
        hands.staysReady = false
        try? await Task.sleep(for: .milliseconds(50))
        #expect(FakeEngine.asked.count == 1)
    }

    @Test func asksWhatTheEngineKnows() async {
        FakeEngine.reply = (200, #"""
            {"id":7,"steps":[{"type":"open","path":"/Users/me/Ads","front":true},{"type":"wait","ms":300}],"doing":"Opening Ads",
            "done":"opened the folder /Users/me/Ads","rest":"and tell me what is new","hint":"(Look\nat the dates.)"}
            """#)
        let steps = [#"{"front":true,"path":"/Users/me/Ads","type":"open"}"#, #"{"ms":300,"type":"wait"}"#]
        let order = Order(steps: steps, doing: "Opening Ads", done: "opened the folder /Users/me/Ads", rest: "and tell me what is new")
        #expect(await hands.order("Open the ads and tell me what is new", isOver: true) == Known(order: order, hint: "(Look at the dates.)"))
        let (request, sent) = FakeEngine.asked[0]
        #expect(request.httpMethod == "POST" && request.url?.path == "/order" && request.value(forHTTPHeaderField: "Authorization") == "Bearer t")
        #expect(Set(sent.keys) == ["text", "front", "is_over", "presses"] && sent["text"] as? String == "Open the ads and tell me what is new" && sent["is_over"] as? Bool == true)
        #expect(sent["front"] as? String == hands.front)

        FakeEngine.reply = (200, #"{"more":true}"#)
        #expect(await hands.order("Open the", isOver: false) == Known(isMore: true) && FakeEngine.asked[1].1["is_over"] as? Bool == false)
        FakeEngine.reply = (200, "{}")
        #expect(await hands.order("What is this", isOver: false) == Known())
        // Half of the steps would be another order.
        FakeEngine.reply = (200, #"{"id":7,"steps":[{"type":"open","path":"/a"},"click"],"doing":"","done":"","rest":""}"#)
        #expect(await hands.order("Open it", isOver: true) == Known())
        // What was pressed in the pause was right, and nobody has to read that.
        FakeEngine.reply = (200, #"{"id":8,"steps":[{"type":"wait","ms":1}],"doing":"Done","done":"nothing more","rest":""}"#)
        #expect(await hands.order("the ads", isOver: true) == Known(order: Order(steps: [#"{"ms":1,"type":"wait"}"#], doing: "", done: "")))
        FakeEngine.reply = (500, #"{"error":"no"}"#)
        #expect(await hands.order("Open it", isOver: true) == nil)
        let start = ContinuousClock.now
        FakeEngine.reply = nil
        #expect(await hands.order("Open it", isOver: true) == nil && .now - start < .milliseconds(150), "nobody waits for an engine that starts")
    }

    @Test func sendsTheStepsOfAnOrderAsOneList() async {
        let steps = [#"{"path":"/Users/me/Ads","type":"open"}"#, #"{"key":"f","modifiers":["meta"],"type":"key"}"#, #"{"text":"cats","type":"type"}"#]
        FakeEngine.reply = (200, #"{"ok":true,"did":[{"by":"background","result":"done"}]}"#)
        #expect(await hands.act(.steps(steps), in: "com.apple.mail") == .done(byMouse: false))
        #expect(NSDictionary(dictionary: FakeEngine.asked[0].1) == ["actions": [
            ["type": "open", "path": "/Users/me/Ads"], ["type": "key", "key": "f", "modifiers": ["meta"]], ["type": "type", "text": "cats"],
        ]])
        #expect(FakeEngine.asked[0].0.value(forHTTPHeaderField: "X-Eyeline-Session") == "bar")

        // Stopped by its own check, whatever words that is told in.
        FakeEngine.reply = (409, #"{"ok":false,"error":"STOPPED before action 3: the owner has moved it.","did":[{"by":"x"},{"by":"x"}],"look":true}"#)
        #expect(await hands.act(.steps(steps), in: nil) == .failed(
            #"2 of 3 steps were done, then: STOPPED before action 3: the owner has moved it. Not done: [{"text":"cats","type":"type"}]"#))
        FakeEngine.reply = (409, #"{"ok":false,"error":"the owner is using the mouse or keyboard right now","did":[]}"#)
        #expect(await hands.act(.steps(steps), in: nil) == .refused("You are busy there, so I left it alone."))
        FakeEngine.reply = (404, #"{"ok":false,"error":"no app is called that"}"#)
        #expect(await hands.act(.steps([steps[0]]), in: nil) == .failed("0 of 1 steps were done, then: no app is called that Not done: [\(steps[0])]"))
    }

    @Test(arguments: [404, 405]) func anOlderEngineIsNotAskedAgainAndAgain(status: Int) async {
        let settings = URLSessionConfiguration.ephemeral
        settings.protocolClasses = [FakeEngine.self]
        let hands = EngineHands(
            engine: URL(string: "http://127.0.0.1:7878")!, token: { "t" }, session: URLSession(configuration: settings), patience: .zero, oldFor: .milliseconds(300))
        FakeEngine.reply = (status, #"{"error":"not found"}"#)
        for _ in 0..<3 { #expect(await hands.order("Open it", isOver: true) == nil) }
        hands.learn("Open it", reply: "Done.")
        hands.wrong(all: false)
        #expect(await hands.act(.scroll(3), in: nil) != .done(byMouse: false))
        #expect(paths == ["/order", "/act"])
        // It was started anew, perhaps as a newer one.
        FakeEngine.reply = nil
        _ = await hands.act(.scroll(3), in: nil)
        FakeEngine.reply = (200, #"{"more":true}"#)
        #expect(await hands.order("Open it", isOver: false) == Known(isMore: true))

        FakeEngine.reply = (status, #"{"error":"not found"}"#)
        #expect(await hands.order("Open it", isOver: true) == nil)
        FakeEngine.reply = (200, #"{"more":true}"#)
        #expect(await hands.order("Open it", isOver: false) == nil)
        try? await Task.sleep(for: .milliseconds(320))
        #expect(await hands.order("Open it", isOver: false) == Known(isMore: true), "after a minute it is asked again")
    }

    @Test func whatIsLearntAndForgottenArrivesInItsOrderAndBeforeTheNextQuestion() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "routines-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let settings = URLSessionConfiguration.ephemeral
        settings.protocolClasses = [FakeEngine.self]
        let hands = EngineHands(engine: URL(string: "http://127.0.0.1:7878")!, token: { "t" }, session: URLSession(configuration: settings), routines: file)
        FakeEngine.reply = (200, "{}")
        FakeEngine.replies = ["/order/learn": (200, #"{"learnt":false}"#)]
        hands.learn("Write to Kim", reply: "Done.")
        hands.wrong(all: false)
        _ = await hands.order("Open it", isOver: true)
        #expect(paths == ["/order/learn", "/order/wrong", "/order"] && !hands.hasLearnt)
        #expect(NSDictionary(dictionary: FakeEngine.asked[0].1) == ["text": "Write to Kim", "reply": "Done."] && FakeEngine.asked[1].1.isEmpty)

        FakeEngine.replies = ["/order/learn": (200, #"{"learnt":true}"#)]
        hands.learn("Write to Kim", reply: "Done.")
        _ = await hands.order("Open it", isOver: true)
        #expect(hands.hasLearnt)
        hands.wrong(all: true)
        #expect(!hands.hasLearnt)
        _ = await hands.order("Open it", isOver: true)
        #expect(NSDictionary(dictionary: FakeEngine.asked[5].1) == ["all": true])
        // What it has learnt before this start.
        try Data("[]".utf8).write(to: file)
        #expect(hands.hasLearnt)
    }

    @Test func waitsForAnEngineThatIsJustStarting() async {
        FakeEngine.reply = nil
        async let outcome = hands.act(.scroll(3), in: nil)
        try? await Task.sleep(for: .milliseconds(80))
        FakeEngine.reply = (200, #"{"ok":true,"did":[{"by":"background","result":"done"}]}"#)
        #expect(await outcome == .done(byMouse: false))
    }
}
