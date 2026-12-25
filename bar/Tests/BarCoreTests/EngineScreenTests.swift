import Foundation
import Testing
@testable import BarCore

/// Stands in for the engine: answers from `replies`, or cannot be connected to while there is none.
private final class FakeEngine: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var replies: [(Int, String)] = []
    nonisolated(unsafe) static var asked: [URLRequest] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        Self.asked.append(request)
        guard !Self.replies.isEmpty else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
            return
        }
        let (status, body) = Self.replies.removeFirst()
        let answer = HTTPURLResponse(
            url: request.url!, statusCode: status, httpVersion: nil, headerFields: ["X-Seq": "7"])!
        client?.urlProtocol(self, didReceive: answer, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

@MainActor @Test func theScreenComesFromTheEngineWhichIsStartedWhenNeeded() async {
    let settings = URLSessionConfiguration.ephemeral
    settings.protocolClasses = [FakeEngine.self]
    var starts = 0
    let screen = EngineScreen(
        engine: URL(string: "http://127.0.0.1:7878")!, token: { "t\(starts)" }, session: URLSession(configuration: settings)
    ) {
        starts += 1
        FakeEngine.replies = [(200, "jpeg"), (204, ""), (403, #"{"error":"eyeline is paused"}"#)]
    }
    #expect(await screen.now() == .picture(Data("jpeg".utf8)))
    #expect(starts == 1 && FakeEngine.asked.last?.value(forHTTPHeaderField: "Authorization") == "Bearer t1")
    #expect(FakeEngine.asked.last?.url?.query() == "preset=claude&min_change=0.002")
    #expect(await screen.now() == .same)
    #expect(FakeEngine.asked.last?.url?.query()?.hasSuffix("&after=7") == true)
    #expect(await screen.now() == .failed("I can't see the screen: eyeline is paused."))
    FakeEngine.replies = [(200, "jpeg")]
    screen.forget()
    _ = await screen.now()
    #expect(FakeEngine.asked.last?.url?.query()?.contains("after") == false)

    // On a Mac that has not allowed it, the engine has no picture at all, and says so only when it is asked.
    let declined = #"{"capture_error":"The user declined TCCs for application, window, display capture"}"#
    let told = "I can't see the screen yet: switch on Eyeline in System Settings, Privacy & Security, "
        + "Screen & System Audio Recording, and choose Quit & Reopen when macOS asks."
    screen.forget()
    FakeEngine.replies = [(204, ""), (200, declined), (204, ""), (200, declined)]
    #expect(await screen.now() == .failed(told))
    #expect(FakeEngine.asked.last?.url?.path() == "/stats")
    #expect(await screen.trouble() == told)
    // In another language nobody knows for certain that it is this.
    FakeEngine.replies = [(204, ""), (200, #"{"capture_error":"Der Benutzer hat abgelehnt"}"#)]
    let other = await screen.trouble()
    #expect(other?.contains("(Der Benutzer hat abgelehnt)") == true && other?.contains("Screen & System Audio Recording") == true)
    // It has only just started. That is no trouble yet, but a question about the screen cannot be answered.
    let silent = #"{"capture_error":null}"#
    FakeEngine.replies = [(204, ""), (200, silent)]
    #expect(await screen.now() == .failed("I can't see the screen yet. Try again in a moment."))
    FakeEngine.replies = [(204, ""), (200, silent), (204, ""), (200, silent), (200, "jpeg")]
    #expect(await screen.trouble() == nil && FakeEngine.replies.isEmpty)
    FakeEngine.replies = [(204, ""), (200, silent), (204, ""), (200, declined)]
    #expect(await screen.trouble() == told)
    FakeEngine.replies = [(200, "jpeg")]
    #expect(await screen.trouble() == nil)
    // Pictures of the screen must not end up in a cache on disk.
    #expect(EngineScreen.forgetful.configuration.urlCache == nil)
}
